import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { KernelPrintResult, PatternDefinition, PrintWorkRequest, RenderedPattern, UnitSystem, Vec2 } from './types';
import { createWorkbenchSnapshot, WorkbenchSnapshot } from './app/state';
import { fetchStarterPattern, STARTER_PATTERNS } from './app/starters';
import { BoardCanvas, Tool } from './components/BoardCanvas';
import { ProfilePanel } from './components/ProfilePanel';
import { InspectorPanel } from './components/InspectorPanel';
import { LayersPanel } from './components/LayersPanel';
import { PrintPanel } from './components/PrintPanel';
import { LibraryPanel, AuthControls } from './components/LibraryPanel';
import { Camera, cameraForBounds, fitCamera } from './board/camera';
import { activeLayerId, createBlankPattern, deleteEntities, renamePattern, updatePointExpressions } from './board/editing';
import { canRedo, canUndo, commit, createHistory, redo, undo } from './board/history';
import type { EntityRef } from './board/hit';
import { loadKernel, Kernel } from './kernel/wasm';
import { performPreviewWork as performPreviewWorkWasm } from './kernel-wasm/pattern_kernel';
import { Preview3DController } from './preview3d/controller';
import { createFastPreviewExecutor } from './preview3d/fastExecutor';
import { DrapeWorkerClient } from './preview3d/workerClient';
import { Preview3DPanel } from './preview3d/Preview3DPanel';
import { createDefaultProfile, createProfileFromSize, MeasurementProfile } from './measurements/profiles';
import type { MeasurementRegistry } from './types';
import { loadProfiles, saveProfiles } from './measurements/storage';
import {
  createProjectEnvelope,
  loadAutosaveProject,
  parseProjectEnvelope,
  saveAutosaveProject,
  serializeProjectEnvelope,
} from './project/envelope';
import { createApiClient, DaisyApiClient, ServerDeltaReference, ServerPatternReference, validateApiBaseUrl } from './api/client';
import { DaisyAuth, loadOidcConfig, oidcConfigProblems } from './auth/oidc';

interface BootState {
  kernel: Kernel;
  snapshot: WorkbenchSnapshot;
  units: UnitSystem;
  serverPatternId: number | null;
  render: RenderedPattern;
}

function viewportSize() {
  return { width: Math.max(360, window.innerWidth - 620), height: Math.max(360, window.innerHeight - 88) };
}

function renderBounds(render: RenderedPattern) {
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const point of Object.values(render.points)) {
    minX = Math.min(minX, point.x);
    minY = Math.min(minY, point.y);
    maxX = Math.max(maxX, point.x);
    maxY = Math.max(maxY, point.y);
  }
  if (!Number.isFinite(minX)) return null;
  const pad = 60;
  return { minX: minX - pad, minY: minY - pad, maxX: maxX + pad, maxY: maxY + pad };
}

function evaluationRequest(
  snapshot: WorkbenchSnapshot,
  profile: MeasurementProfile | undefined,
  units: UnitSystem,
  print: PrintWorkRequest | null = null,
) {
  return {
    pattern: snapshot.definition,
    evaluation: {
      units,
      overrides: profile?.values ?? {},
      pointDeltas: snapshot.pointDeltas,
    },
    print,
  };
}

function mergeProfileDefaults(
  definition: PatternDefinition,
  profile: MeasurementProfile,
  registry: MeasurementRegistry,
): MeasurementProfile {
  const fallback = createDefaultProfile(definition, registry, profile.name, profile.id);
  return { ...profile, values: { ...fallback.values, ...profile.values } };
}

export function App() {
  const [boot, setBoot] = useState<BootState | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);
  const [history, setHistory] = useState(() => createHistory(createWorkbenchSnapshot(createBlankPattern())));
  const [camera, setCamera] = useState<Camera>(() => fitCamera(900, 1100, viewportSize()));
  const [tool, setTool] = useState<Tool>('select');
  const [units, setUnits] = useState<UnitSystem>('metric');
  const [snapEnabled, setSnapEnabled] = useState(true);
  const [showAnnotations, setShowAnnotations] = useState(true);
  const [alterationMode, setAlterationMode] = useState(false);
  const [showSeamAllowance, setShowSeamAllowance] = useState(true);
  const [selection, setSelection] = useState<EntityRef[]>([]);
  const [profiles, setProfiles] = useState<MeasurementProfile[]>([]);
  const [activeProfileId, setActiveProfileId] = useState('profile-default');
  const [activeLayer, setActiveLayer] = useState('main');
  const [serverPatternId, setServerPatternId] = useState<number | null>(null);
  const [serverPattern, setServerPattern] = useState<ServerPatternReference | null>(null);
  const [serverDelta, setServerDelta] = useState<ServerDeltaReference | null>(null);
  const [editError, setEditError] = useState<string | null>(null);
  const [projectMessage, setProjectMessage] = useState<string | null>(null);
  const [leftPanelOpen, setLeftPanelOpen] = useState(false);
  const [rightPanelOpen, setRightPanelOpen] = useState(false);
  const [authState, setAuthState] = useState({ configured: false, signedIn: false, loading: true, error: null as string | null, subject: null as string | null, isAdmin: false });
  const [boardView, setBoardView] = useState<'2d' | '3d'>('2d');
  const fileInputRef = useRef<HTMLInputElement>(null);

  // One preview controller per app instance: owns fast/accurate state,
  // bounded cache, and the worker lifecycle. The worker client is terminated
  // when the app unmounts so the browser never leaks wasm worker threads.
  const preview3d = useMemo(() => {
    const controller = new Preview3DController(
      createFastPreviewExecutor({
        performPreviewWork: (requestJson: string) => performPreviewWorkWasm(requestJson),
      }),
      new DrapeWorkerClient(),
      undefined,
      { workers: typeof Worker !== 'undefined' },
    );
    return controller;
  }, []);
  useEffect(() => () => preview3d.dispose(), [preview3d]);

  const snapshot = history.present;
  const activeProfile = profiles.find((profile) => profile.id === activeProfileId) ?? profiles[0];

  // Evaluation inputs shared with the 3D preview. Identical in shape to the
  // drafting evaluation so fast preview geometry matches the board exactly.
  const previewEvaluation = useMemo(
    () => ({
      units,
      overrides: activeProfile?.values ?? {},
      pointDeltas: snapshot.pointDeltas,
    }),
    [units, activeProfile, snapshot.pointDeltas],
  );

  const oidcConfig = useMemo(() => loadOidcConfig(), []);
  const authRef = useRef<DaisyAuth | null>(null);
  if (!authRef.current && oidcConfig) {
    const problems = oidcConfigProblems(oidcConfig);
    if (problems.length === 0) authRef.current = new DaisyAuth(oidcConfig);
  }
  const apiBaseUrl = import.meta.env.VITE_API_BASE_URL || 'http://127.0.0.1:3000';
  const apiConfigError = useMemo(() => {
    try {
      validateApiBaseUrl(apiBaseUrl);
      return null;
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  }, [apiBaseUrl]);
  const apiRef = useRef<DaisyApiClient | null>(null);
  if (!apiRef.current && authRef.current && !apiConfigError) {
    apiRef.current = createApiClient(apiBaseUrl, () => authRef.current!.accessToken());
  }

  const registry = useMemo(() => boot?.kernel.measurementRegistry() ?? null, [boot]);

  const kernelWork = useCallback(
    (candidate: WorkbenchSnapshot, profile = activeProfile, unitSystem = units, print: PrintWorkRequest | null = null) => {
      if (!boot) throw new Error('The drafting kernel is still loading');
      return boot.kernel.performKernelWork(evaluationRequest(candidate, profile, unitSystem, print));
    },
    [activeProfile, boot, units],
  );

  const frameRender = useCallback((render: RenderedPattern) => {
    const bounds = renderBounds(render);
    setCamera(bounds ? cameraForBounds(bounds, viewportSize()) : fitCamera(900, 1100, viewportSize()));
  }, []);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const kernel = await loadKernel();
        const registry = kernel.measurementRegistry();
        const autosave = loadAutosaveProject();
        const definition = autosave?.pattern ?? (await fetchStarterPattern('skirt'));
        const initialUnits = autosave?.units ?? 'metric';
        const initialSnapshot = createWorkbenchSnapshot(definition);
        initialSnapshot.pointDeltas = autosave?.pointDeltas ?? {};
        const loadedProfiles = loadProfiles(definition, registry).map((profile) => mergeProfileDefaults(definition, profile, registry));
        const selectedProfile = loadedProfiles.find((profile) => profile.id === autosave?.activeProfileId) ?? loadedProfiles[0];
        const render = kernel.performKernelWork(evaluationRequest(initialSnapshot, selectedProfile, initialUnits)).render;
        if (cancelled) return;
        setProfiles(loadedProfiles);
        setActiveProfileId(selectedProfile?.id ?? 'profile-default');
        setUnits(initialUnits);
        setServerPatternId(autosave?.serverPatternId ?? null);
        setServerPattern(autosave?.serverPattern ?? null);
        setServerDelta(autosave?.serverDelta ?? null);
        setActiveLayer(activeLayerId(definition));
        setBoot({ kernel, snapshot: initialSnapshot, units: initialUnits, serverPatternId: autosave?.serverPatternId ?? null, render });
        setHistory(createHistory(initialSnapshot));
        frameRender(render);
      } catch (error) {
        if (!cancelled) setBootError(error instanceof Error ? error.message : String(error));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [frameRender]);

  useEffect(() => {
    if (!oidcConfig) {
      setAuthState({ configured: false, signedIn: false, loading: false, error: null, subject: null, isAdmin: false });
      return;
    }
    const problems = oidcConfigProblems(oidcConfig);
    if (problems.length > 0 || !authRef.current) {
      setAuthState({ configured: true, signedIn: false, loading: false, error: problems.join('; ') || 'OIDC is not configured correctly', subject: null, isAdmin: false });
      return;
    }
    let cancelled = false;
    (async () => {
      try {
        await authRef.current!.completeSignIn();
        const user = await authRef.current!.currentUser();
        if (!cancelled) {
          setAuthState({ configured: true, signedIn: !!user, loading: false, error: authRef.current!.silentRenewError(), subject: user?.profile.sub ?? null, isAdmin: false });
        }
      } catch (error) {
        if (!cancelled) setAuthState({ configured: true, signedIn: false, loading: false, error: error instanceof Error ? error.message : String(error), subject: null, isAdmin: false });
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [oidcConfig]);

  useEffect(() => {
    if (!authState.signedIn || !apiRef.current) {
      setAuthState((current) => (current.isAdmin ? { ...current, isAdmin: false } : current));
      return;
    }
    let cancelled = false;
    apiRef.current.me()
      .then((user) => {
        if (!cancelled) setAuthState((current) => ({ ...current, isAdmin: user.isAdmin }));
      })
      .catch((error) => {
        if (!cancelled) {
          setAuthState((current) => ({
            ...current,
            isAdmin: false,
            error: error instanceof Error ? error.message : String(error),
          }));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [authState.signedIn]);

  useEffect(() => {
    if (profiles.length > 0) saveProfiles(profiles);
  }, [profiles]);

  useEffect(() => {
    if (!boot) return;
    const timer = window.setTimeout(() => {
      saveAutosaveProject(createProjectEnvelope({
        pattern: snapshot.definition,
        pointDeltas: snapshot.pointDeltas,
        activeProfileId,
        units,
        serverPatternId,
        serverPattern,
        serverDelta,
      }));
    }, 300);
    return () => window.clearTimeout(timer);
  }, [activeProfileId, boot, serverDelta, serverPattern, serverPatternId, snapshot, units]);

  const evaluated = useMemo(() => {
    if (!boot) return { response: null, error: null as string | null };
    try {
      return { response: kernelWork(snapshot), error: null as string | null };
    } catch (error) {
      return { response: null, error: error instanceof Error ? error.message : String(error) };
    }
  }, [boot, kernelWork, snapshot]);
  const [renderCache, setRenderCache] = useState<RenderedPattern | null>(null);
  useEffect(() => {
    if (evaluated.response) setRenderCache(evaluated.response.render);
  }, [evaluated.response]);
  const render = evaluated.response?.render ?? renderCache ?? boot?.render ?? null;

  const validateCandidate = useCallback(
    (candidate: WorkbenchSnapshot): string | null => {
      try {
        kernelWork(candidate);
        return null;
      } catch (error) {
        return error instanceof Error ? error.message : String(error);
      }
    },
    [kernelWork],
  );

  const commitSnapshot = useCallback(
    (next: WorkbenchSnapshot, base?: WorkbenchSnapshot) => {
      const error = validateCandidate(next);
      if (error) {
        setEditError(error);
        return;
      }
      setEditError(null);
      setHistory((current) => {
        const previous = base ?? current.present;
        return { present: next, past: [...current.past.slice(-99), previous], future: [] };
      });
    },
    [validateCandidate],
  );

  const previewSnapshot = useCallback((next: WorkbenchSnapshot) => {
    setHistory((current) => ({ ...current, present: next }));
  }, []);

  const doUndo = useCallback(() => {
    setEditError(null);
    setHistory((current) => undo(current));
  }, []);
  const doRedo = useCallback(() => {
    setEditError(null);
    setHistory((current) => redo(current));
  }, []);

  const deleteSelection = useCallback(() => {
    if (selection.length === 0) return;
    try {
      commitSnapshot({ ...snapshot, definition: deleteEntities(snapshot.definition, selection) });
      setSelection([]);
    } catch (error) {
      setEditError(error instanceof Error ? error.message : String(error));
    }
  }, [commitSnapshot, selection, snapshot]);

  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName)) return;
      const modifier = event.ctrlKey || event.metaKey;
      if (modifier && event.key.toLowerCase() === 'z' && !event.shiftKey) {
        event.preventDefault();
        doUndo();
      } else if ((modifier && event.key.toLowerCase() === 'z' && event.shiftKey) || (modifier && event.key.toLowerCase() === 'y')) {
        event.preventDefault();
        doRedo();
      }
    };
    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, [doRedo, doUndo]);

  const replacePattern = useCallback(
    (
      definition: PatternDefinition,
      nextServerPatternId: number | null,
      deltas: Record<string, Vec2> = {},
      nextServerPattern: ServerPatternReference | null = null,
      nextServerDelta: ServerDeltaReference | null = null,
    ) => {
      const next = { definition, pointDeltas: deltas };
      const error = validateCandidate(next);
      if (error) throw new Error(error);
      const nextRender = kernelWork(next).render;
      setHistory(createHistory(next));
      setSelection([]);
      setServerPatternId(nextServerPatternId);
      setServerPattern(nextServerPattern);
      setServerDelta(nextServerDelta);
      setActiveLayer(activeLayerId(definition));
      setProfiles((current) => {
        const merged =
          current.length > 0 && registry
            ? current.map((profile) => mergeProfileDefaults(definition, profile, registry))
            : [createDefaultProfile(definition, registry ?? boot!.kernel.measurementRegistry())];
        return merged;
      });
      frameRender(nextRender);
      setEditError(null);
    },
    [frameRender, kernelWork, validateCandidate, registry, boot],
  );

  const loadStarter = async (id: (typeof STARTER_PATTERNS)[number]['id']) => {
    setProjectMessage(null);
    try {
      replacePattern(await fetchStarterPattern(id), null);
      setProjectMessage('Starter pattern loaded');
    } catch (error) {
      setProjectMessage(error instanceof Error ? error.message : String(error));
    }
  };

  const newBlank = () => {
    try {
      replacePattern(createBlankPattern(), null);
      setProjectMessage('Blank pattern ready');
    } catch (error) {
      setProjectMessage(error instanceof Error ? error.message : String(error));
    }
  };

  const saveProjectFile = () => {
    const envelope = createProjectEnvelope({ pattern: snapshot.definition, pointDeltas: snapshot.pointDeltas, activeProfileId, units, serverPatternId, serverPattern, serverDelta });
    const blob = new Blob([serializeProjectEnvelope(envelope)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = `${snapshot.definition.meta.name.replace(/[^a-z0-9]+/gi, '-').replace(/^-|-$/g, '') || 'daisy-project'}.daisy.json`;
    anchor.click();
    URL.revokeObjectURL(url);
  };

  const openProjectFile = async (file: File | undefined) => {
    if (!file) return;
    try {
      if (file.size > 2 * 1024 * 1024) throw new Error('Project files must be 2 MiB or smaller');
      const envelope = parseProjectEnvelope(await file.text());
      setUnits(envelope.units);
      setActiveProfileId(envelope.activeProfileId);
      replacePattern(envelope.pattern, envelope.serverPatternId, envelope.pointDeltas, envelope.serverPattern, envelope.serverDelta);
      setProjectMessage('Project opened');
    } catch (error) {
      setProjectMessage(error instanceof Error ? error.message : String(error));
    }
    if (fileInputRef.current) fileInputRef.current.value = '';
  };

  const applyPointExpressions = (name: string, x: string, y: string): boolean => {
    try {
      const next = { ...snapshot, definition: updatePointExpressions(snapshot.definition, name, x, y) };
      const error = validateCandidate(next);
      if (error) {
        setEditError(error);
        return false;
      }
      commitSnapshot(next);
      return true;
    } catch (error) {
      setEditError(error instanceof Error ? error.message : String(error));
      return false;
    }
  };

  const updateDeltas = (deltas: Record<string, Vec2>, commitChange: boolean) => {
    const next = { ...snapshot, pointDeltas: deltas };
    if (commitChange) commitSnapshot(next);
    else previewSnapshot(next);
  };

  const generatePrint = async (settings: PrintWorkRequest): Promise<KernelPrintResult> => {
    const response = kernelWork(snapshot, activeProfile, units, settings);
    if (!response.print) throw new Error('The kernel did not return print output');
    return response.print;
  };

  const authControls: AuthControls = {
    configured: authState.configured,
    signedIn: authState.signedIn,
    loading: authState.loading,
    error: [authState.error, apiConfigError].filter(Boolean).join('; ') || null,
    subject: authState.subject,
    isAdmin: authState.isAdmin,
    signIn: async () => {
      if (!authRef.current) throw new Error('OIDC is not configured');
      await authRef.current.signIn();
    },
    signOut: async () => {
      if (!authRef.current) return;
      await authRef.current.signOut();
      setAuthState((current) => ({ ...current, signedIn: false, subject: null, isAdmin: false }));
    },
  };

  if (bootError) {
    return (
      <main className="boot-screen">
        <div className="boot-card">
          <h1>Daisy could not start</h1>
          <p>{bootError}</p>
        </div>
      </main>
    );
  }
  if (!boot || !render) {
    return (
      <main className="boot-screen">
        <div className="boot-card" aria-live="polite">
          <div className="loading-mark" aria-hidden="true" />
          <h1>Preparing the drafting table</h1>
          <p>Loading the pattern kernel and bundled blocks.</p>
        </div>
      </main>
    );
  }

  return (
    <main className="app-shell">
      <header className="topbar">
        <div className="brand-lockup">
          <div className="brand-mark" aria-hidden="true">D</div>
          <div>
            <h1>Daisy</h1>
            <span>Parametric drafting studio</span>
          </div>
        </div>
        <input
          className="project-name-input"
          aria-label="Pattern name"
          value={snapshot.definition.meta.name}
          onChange={(event) => {
            try {
              commitSnapshot({ ...snapshot, definition: renamePattern(snapshot.definition, event.target.value) });
            } catch (error) {
              setEditError(error instanceof Error ? error.message : String(error));
            }
          }}
        />
        <div className="mobile-panel-buttons">
          <button type="button" className="button button-quiet" aria-expanded={leftPanelOpen} onClick={() => setLeftPanelOpen((open) => !open)}>Setup</button>
          <button type="button" className="button button-quiet" aria-expanded={rightPanelOpen} onClick={() => setRightPanelOpen((open) => !open)}>Details</button>
        </div>
        <div className="toolbar-group" aria-label="Drafting tools">
          {(['select', 'line', 'curve'] as Tool[]).map((candidate) => (
            <button key={candidate} type="button" className={`tool-button ${tool === candidate ? 'active' : ''}`} onClick={() => setTool(candidate)}>
              {candidate === 'select' ? 'Select' : candidate === 'line' ? 'Line' : 'Curve'}
            </button>
          ))}
        </div>
        <div className="toolbar-group">
          <button type="button" className="button button-quiet" disabled={!canUndo(history)} onClick={doUndo}>Undo</button>
          <button type="button" className="button button-quiet" disabled={!canRedo(history)} onClick={doRedo}>Redo</button>
        </div>
        <label className="field-inline">
          Units
          <select value={units} onChange={(event) => setUnits(event.target.value as UnitSystem)}>
            <option value="metric">Metric</option>
            <option value="imperial">Imperial</option>
          </select>
        </label>
        <label className="check-inline"><input type="checkbox" checked={snapEnabled} onChange={(event) => setSnapEnabled(event.target.checked)} /> Snap</label>
        <label className="check-inline"><input type="checkbox" checked={showAnnotations} onChange={(event) => setShowAnnotations(event.target.checked)} /> Labels</label>
        <label className="check-inline alteration-toggle"><input type="checkbox" checked={alterationMode} onChange={(event) => setAlterationMode(event.target.checked)} /> Alterations</label>
      </header>

      <div className="workspace-grid">
        <aside className={`left-sidebar ${leftPanelOpen ? 'open' : ''}`}>
          <section className="panel-section" aria-labelledby="start-heading">
            <h2 id="start-heading">Start</h2>
            <div className="starter-list">
              {STARTER_PATTERNS.map((starter) => (
                <button key={starter.id} type="button" className="starter-card" onClick={() => void loadStarter(starter.id)}>
                  <strong>{starter.label}</strong>
                  <span>{starter.description}</span>
                </button>
              ))}
            </div>
            <div className="button-row project-actions">
              <button type="button" className="button button-quiet" onClick={newBlank}>Blank</button>
              <button type="button" className="button button-quiet" onClick={() => fileInputRef.current?.click()}>Open</button>
              <button type="button" className="button button-quiet" onClick={saveProjectFile}>Save</button>
              <input ref={fileInputRef} type="file" accept=".json,.daisy.json,application/json" hidden onChange={(event) => void openProjectFile(event.target.files?.[0])} />
            </div>
            {projectMessage ? <div className="panel-note" role="status">{projectMessage}</div> : null}
          </section>
          <ProfilePanel
            definition={snapshot.definition}
            registry={registry ?? boot.kernel.measurementRegistry()}
            chart={boot.kernel.sizeChart()}
            profiles={profiles}
            activeProfile={activeProfile}
            units={units}
            onSelect={setActiveProfileId}
            onCreate={(sizeName) => {
              const profile = createProfileFromSize(
                snapshot.definition,
                boot.kernel.sizeChart(),
                sizeName,
                `Size ${sizeName} profile`,
                `profile-${Date.now()}`,
              );
              setProfiles((current) => [...current, profile]);
              setActiveProfileId(profile.id);
            }}
            onDelete={() => {
              if (profiles.length <= 1) return;
              const remaining = profiles.filter((profile) => profile.id !== activeProfile.id);
              setProfiles(remaining);
              setActiveProfileId(remaining[0].id);
            }}
            onUpdate={(profile) => setProfiles((current) => current.map((candidate) => (candidate.id === profile.id ? profile : candidate)))}
            importMeasurements={(xml) => boot.kernel.importMeasurements(xml)}
            onImport={(profile) => {
              const imported = { ...profile, id: `profile-${Date.now()}` };
              setProfiles((current) => [...current, imported]);
              setActiveProfileId(imported.id);
            }}
          />
        </aside>

        <section className="board-area" aria-label="Drafting board area">
          <div className="board-view-toggle" role="tablist" aria-label="Board view">
            <button
              type="button"
              role="tab"
              aria-selected={boardView === '2d'}
              className={`board-view-tab ${boardView === '2d' ? 'active' : ''}`}
              onClick={() => setBoardView('2d')}
            >
              2D Board
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={boardView === '3d'}
              className={`board-view-tab ${boardView === '3d' ? 'active' : ''}`}
              onClick={() => setBoardView('3d')}
            >
              3D Preview
            </button>
          </div>
          {boardView === '2d' ? (
            <BoardCanvas
              snapshot={snapshot}
              render={render}
              camera={camera}
              units={units}
              tool={tool}
              snapEnabled={snapEnabled}
              showAnnotations={showAnnotations}
              alterationMode={alterationMode}
              showSeamAllowance={showSeamAllowance}
              selection={selection}
              activeLayer={activeLayer}
              onCameraChange={setCamera}
              onPreview={previewSnapshot}
              onCommit={commitSnapshot}
              onSelectionChange={setSelection}
              onDeleteSelection={deleteSelection}
              onEditError={setEditError}
            />
          ) : (
            <Preview3DPanel
              controller={preview3d}
              pattern={snapshot.definition}
              evaluation={previewEvaluation}
            />
          )}
          {evaluated.error ? <div className="floating-error" role="alert">Pattern evaluation error: {evaluated.error}</div> : null}
        </section>

        <aside className={`right-sidebar ${rightPanelOpen ? 'open' : ''}`}>
          <InspectorPanel
            snapshot={snapshot}
            render={render}
            selection={selection}
            editorError={editError}
            onApplyPointExpressions={applyPointExpressions}
            onDeltasChange={updateDeltas}
            onDeleteSelection={deleteSelection}
          />
          <LayersPanel snapshot={snapshot} activeLayer={activeLayer} onActiveLayerChange={setActiveLayer} onCommit={commitSnapshot} />
          <section className="panel-section" aria-labelledby="output-heading">
            <h2 id="output-heading">Output</h2>
            <label className="check-inline output-check"><input type="checkbox" checked={showSeamAllowance} onChange={(event) => setShowSeamAllowance(event.target.checked)} /> Seam allowances</label>
          </section>
          <PrintPanel busy={false} error={null} includeSeamAllowance={showSeamAllowance} onGenerate={generatePrint} />
          <LibraryPanel
            auth={authControls}
            api={apiRef.current}
            currentDefinition={snapshot.definition}
            currentPointDeltas={snapshot.pointDeltas}
            serverPatternId={serverPatternId}
            serverPattern={serverPattern}
            serverDelta={serverDelta}
            onOpenServerPattern={(pattern, pointDeltas, delta) => {
              try {
                replacePattern(pattern.definition, pattern.id, pointDeltas, pattern, delta);
                setProjectMessage(pattern.ownerUserId === null ? 'Canonical pattern opened' : 'Private copy opened');
              } catch (error) {
                setProjectMessage(error instanceof Error ? error.message : String(error));
              }
            }}
            onServerPatternSaved={(pattern) => {
              setServerPatternId(pattern.id);
              setServerPattern(pattern);
              setServerDelta(null);
            }}
            onDeltaStateChange={setServerDelta}
            onDiscardDeltas={() => {
              commitSnapshot({ ...snapshot, pointDeltas: {} });
              setServerDelta(null);
            }}
          />
        </aside>
      </div>
    </main>
  );
}
