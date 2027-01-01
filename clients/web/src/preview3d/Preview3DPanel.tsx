import { useEffect, useMemo, useRef, useState } from 'react';
import type { EvaluationOptions } from '../types/generated/EvaluationOptions';
import type { PatternDefinition } from '../types/generated/PatternDefinition';
import { Preview3DController, type Preview3DSnapshot } from './controller';
import { DEFAULT_CLOTH_OPTIONS, DEFAULT_DRAPE_OPTIONS, DEFAULT_PREVIEW_OPTIONS, SELF_COLLISION_CONTACT_THICKNESS_MM } from './defaults';
import { buildAccurateScene, buildFastScene, MeshPayloadError } from './meshbuild';
import type { ViewerScene } from './Viewer3D';
import { Viewer3D } from './Viewer3D';
import type { FabricVisualSettings, WeaveFamily } from './fabricVisual';
import { DEFAULT_FABRIC_VISUAL, validateFabricVisualSettings, WEAVE_FAMILIES } from './fabricVisual';

export interface Preview3DPanelProps {
  controller: Preview3DController;
  pattern: PatternDefinition;
  evaluation: EvaluationOptions;
}

function formatMm(value: number): string {
  return `${value.toFixed(value < 10 ? 2 : 0)} mm`;
}

function formatSeconds(ms: number): string {
  return `${(ms / 1000).toFixed(1)} s`;
}

/** The 3D preview panel: mode controls, viewport, diagnostics, and every
 * loading/empty/error/incomplete state. All contract behavior lives in the
 * controller; this component is a thin reactive shell. */
export function Preview3DPanel({ controller, pattern, evaluation }: Preview3DPanelProps) {
  const [snapshot, setSnapshot] = useState<Preview3DSnapshot | null>(null);
  const [showForm, setShowForm] = useState(true);
  // Visual-only fabric appearance (#34): never part of kernel requests,
  // never invalidates physics caches.
  const [fabricVisual, setFabricVisual] = useState<FabricVisualSettings>(DEFAULT_FABRIC_VISUAL);
  // Physics input (#65): unlike weave/color, self-collision is part of the
  // accurate-job identity, so toggling it invalidates the cache key and any
  // in-flight job through the controller's ordinary input-change path.
  const [selfCollision, setSelfCollision] = useState(false);
  const [resetToken, setResetToken] = useState(0);
  const [sceneError, setSceneError] = useState<string | null>(null);

  useEffect(() => controller.subscribe(setSnapshot), [controller]);

  // Push input identity into the controller whenever the pattern or
  // measurement inputs change. The controller discards stale work itself.
  useEffect(() => {
    // 60-step batches give roughly one-second progress updates in wasm and
    // bound cancellation latency to about a second. The value is part of
    // cache identity (resume chains diverge slightly from uninterrupted
    // runs), so it must be constant for cache correctness.
    controller.setInputs({
      pattern,
      evaluation,
      preview: DEFAULT_PREVIEW_OPTIONS,
      cloth: {
        ...DEFAULT_CLOTH_OPTIONS,
        // 25 mm is the resolution validated end-to-end by the N9 evidence:
        // canonical garments reach equilibrium in roughly 660-800 steps and
        // 12-19 wasm seconds. The 15 mm cloth default nearly triples vertex
        // counts, pushing wall time past a minute without a validated
        // accuracy benefit for interactive use.
        targetEdgeLengthMm: 25,
      },
      drape: {
        fabric: {
          ...DEFAULT_DRAPE_OPTIONS.fabric,
          selfCollision,
          // The 2 mm legacy default sits outside the measured viable
          // thickness envelope and fails explicitly; the toggle pairs with
          // the validated mid-envelope value so first use works. This only
          // affects the collision path — form contacts use the material
          // radius — and the thickness is part of cache identity.
          contactThicknessMm: selfCollision
            ? SELF_COLLISION_CONTACT_THICKNESS_MM
            : DEFAULT_DRAPE_OPTIONS.fabric.contactThicknessMm,
        },
        solver: { ...DEFAULT_DRAPE_OPTIONS.solver, batchSteps: 60 },
      },
    });
  }, [controller, pattern, evaluation, selfCollision]);

  // Debounced fast preview regeneration: the fast path is synchronous and
  // costs tens of milliseconds, so regenerating on every keystroke would
  // waste work; regenerating after a short idle keeps the preview current.
  const fastDebounce = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    if (fastDebounce.current) clearTimeout(fastDebounce.current);
    fastDebounce.current = setTimeout(() => {
      controller.refreshFastPreview();
    }, 250);
    return () => {
      if (fastDebounce.current) clearTimeout(fastDebounce.current);
    };
  }, [controller, pattern, evaluation]);

  // Build the displayed scene: accurate result when present, otherwise the
  // fast geometric preview. Both are labeled distinctly in the UI.
  const scene: ViewerScene | null = useMemo(() => {
    if (!snapshot) return null;
    setSceneError(null);
    try {
      if (snapshot.accurate.kind === 'complete' || snapshot.accurate.kind === 'incomplete') {
        const built = buildAccurateScene(snapshot.accurate.response.artifact);
        const form =
          snapshot.fast.kind === 'ready' ? buildFastScene(snapshot.fast.preview).form : null;
        return { pieces: built.pieces, form, showForm, fabricVisual };
      }
      if (snapshot.fast.kind === 'ready') {
        const built = buildFastScene(snapshot.fast.preview);
        return { pieces: built.pieces, form: built.form, showForm, fabricVisual };
      }
      return null;
    } catch (error) {
      if (error instanceof MeshPayloadError) {
        setSceneError(error.message);
        return null;
      }
      throw error;
    }
  }, [snapshot, showForm, fabricVisual]);

  const accurate = snapshot?.accurate ?? { kind: 'idle' as const };
  const fast = snapshot?.fast ?? { kind: 'idle' as const };
  const running = accurate.kind === 'running';
  const showAccurateResult = accurate.kind === 'complete' || accurate.kind === 'incomplete';
  // #34 honest fast-mode behavior: the geometric preview carries no
  // flat-pattern UVs, so weave detail cannot apply to it. The control is
  // never silently inert — the fallback is stated in the status line.
  const weaveUnavailableInFastPreview =
    fabricVisual.weaveEnabled && !showAccurateResult && fast.kind === 'ready';

  return (
    <div className="preview3d-panel">
      <div className="preview3d-toolbar" role="toolbar" aria-label="3D preview controls">
        <button
          type="button"
          className="button"
          onClick={() => controller.startAccurate()}
          disabled={running}
        >
          {running ? 'Draping…' : 'Run accurate drape'}
        </button>
        {running ? (
          <button type="button" className="button button-quiet" onClick={() => controller.cancelAccurate()}>
            Cancel
          </button>
        ) : null}
        {accurate.kind === 'cancelled' || accurate.kind === 'failed' || accurate.kind === 'incomplete' ? (
          <button type="button" className="button button-quiet" onClick={() => controller.startAccurate()}>
            Retry
          </button>
        ) : null}
        <label className="check-inline">
          <input type="checkbox" checked={showForm} onChange={(event) => setShowForm(event.target.checked)} />
          Dress form
        </label>
        <label className="check-inline">
          <input
            type="checkbox"
            checked={selfCollision}
            onChange={(event) => setSelfCollision(event.target.checked)}
          />
          Self-collision
        </label>
        <label className="check-inline">
          <input
            type="checkbox"
            checked={fabricVisual.weaveEnabled}
            onChange={(event) => setFabricVisual((current) => ({ ...current, weaveEnabled: event.target.checked }))}
          />
          Weave detail
        </label>
        <label className="check-inline">
          Weave
          <select
            aria-label="Weave family"
            value={fabricVisual.family}
            onChange={(event) => {
              const family = event.target.value as WeaveFamily;
              setFabricVisual((current) => {
                const next = { ...current, family };
                // Validation is defensive: the control only produces valid
                // values, but the contract validation path stays exercised.
                const checked = validateFabricVisualSettings(next);
                return checked.ok ? checked.settings : current;
              });
            }}
          >
            {WEAVE_FAMILIES.map((family) => (
              <option key={family.value} value={family.value}>
                {family.label}
              </option>
            ))}
          </select>
        </label>
        <label className="check-inline">
          Fabric color
          <input
            type="color"
            aria-label="Fabric color"
            value={fabricVisual.colorHex}
            onChange={(event) => setFabricVisual((current) => ({ ...current, colorHex: event.target.value }))}
          />
        </label>
        <button type="button" className="button button-quiet" onClick={() => setResetToken((token) => token + 1)}>
          Reset view
        </button>
      </div>

      <div className="preview3d-status" role="status" aria-live="polite">
        {accurate.kind === 'running' ? (
          <span>
            Accurate drape in progress: {accurate.progress.stage} stage, step {accurate.progress.stepIndex} of{' '}
            {accurate.progress.maxTotalSteps}
          </span>
        ) : accurate.kind === 'complete' ? (
          <span>
            Accurate drape complete{accurate.cacheHit ? ' (cached result)' : ''}
          </span>
        ) : accurate.kind === 'incomplete' ? (
          <span>Accurate drape did not reach equilibrium within the step budget — this is not a final result</span>
        ) : accurate.kind === 'failed' ? (
          <span>Accurate drape failed: {accurate.reason}</span>
        ) : accurate.kind === 'cancelled' ? (
          <span>Accurate drape cancelled</span>
        ) : accurate.kind === 'unavailable' ? (
          <span>Accurate drape is not supported here: {accurate.reason}</span>
        ) : fast.kind === 'ready' ? (
          <span>
            Approximate geometric preview — not a physical fit validation
            {weaveUnavailableInFastPreview
              ? ' — weave detail needs flat-pattern UVs, so the fast preview renders in solid color'
              : ''}
          </span>
        ) : fast.kind === 'loading' ? (
          <span>Generating fast preview…</span>
        ) : fast.kind === 'error' ? (
          <span>Fast preview unavailable: {fast.message}</span>
        ) : (
          <span>Preparing preview…</span>
        )}
      </div>

      {accurate.kind === 'running' ? (
        <progress
          className="preview3d-progress"
          value={accurate.progress.stepIndex}
          max={accurate.progress.maxTotalSteps}
          aria-label="Accurate drape progress"
        />
      ) : null}

      {sceneError ? (
        <div className="panel-note" role="alert">Preview geometry error: {sceneError}</div>
      ) : null}

      <Viewer3D scene={scene} resetViewToken={resetToken} />

      {!showAccurateResult ? (
        <p className="preview3d-hint">
          Fast mode is an approximate geometric wrap for editing feedback. Use the accurate drape action for the
          physically constrained cloth simulation.
        </p>
      ) : null}

      {selfCollision ? (
        <p className="preview3d-hint">
          Self-collision prevents overlapping panels from passing through each other and applies to the next
          accurate drape. It uses a {SELF_COLLISION_CONTACT_THICKNESS_MM} mm contact thickness — the viable
          envelope for canonical garments is 0.4-1.2 mm, and thicker contact cannot separate interleaved panels.
          Draping takes longer with self-collision enabled.
        </p>
      ) : null}

      {showAccurateResult && snapshot ? (
        <AccurateDiagnostics snapshot={snapshot} />
      ) : null}
    </div>
  );
}

function AccurateDiagnostics({ snapshot }: { snapshot: Preview3DSnapshot }) {
  if (snapshot.accurate.kind !== 'complete' && snapshot.accurate.kind !== 'incomplete') return null;
  const { response } = snapshot.accurate;
  const diagnostics = response.diagnostics;
  const penetration = diagnostics.finalPenetration;
  const strain = diagnostics.finalStrain;
  const stitch = diagnostics.finalStitchSeparation;
  const cacheHit = snapshot.accurate.kind === 'complete' ? snapshot.accurate.cacheHit : false;
  const elapsedMs = snapshot.accurate.elapsedMs;

  return (
    <details className="preview3d-diagnostics" open>
      <summary>Drape diagnostics</summary>
      <dl>
        <dt>Status</dt>
        <dd>{response.status === 'equilibrium' ? 'Equilibrium reached' : 'Incomplete — step limit reached'}</dd>
        <dt>Solver steps</dt>
        <dd>
          {response.state.stepIndex} steps ({diagnostics.simulatedSeconds.toFixed(2)} s simulated)
        </dd>
        <dt>Runtime</dt>
        <dd>{cacheHit ? 'cache hit' : formatSeconds(elapsedMs)}</dd>
        <dt>Cache</dt>
        <dd>{cacheHit ? 'hit' : 'miss — result now cached'}</dd>
        <dt>Penetration</dt>
        <dd>
          {penetration
            ? `${penetration.penetratingVertexCount} vertices, max ${formatMm(penetration.maxPenetrationMm)}`
            : 'n/a'}
        </dd>
        <dt>Stitch separation</dt>
        <dd>
          {stitch ? `p95 ${formatMm(stitch.p95SeparationMm)}, max ${formatMm(stitch.maxSeparationMm)}` : 'n/a'}
        </dd>
        <dt>Strain</dt>
        <dd>
          {strain
            ? `p95 ${(strain.p95Strain * 100).toFixed(1)}%, excess p95 ${formatMm(strain.p95ExcessMm)}`
            : 'n/a'}
        </dd>
        <dt>Self-collision</dt>
        <dd>{diagnostics.fabric.selfCollision ? 'enabled' : 'disabled — overlapping panels can interpenetrate'}</dd>
        {diagnostics.selfCollisionReport ? (
          <>
            <dt>Collision activation</dt>
            <dd>
              {diagnostics.selfCollisionReport.activated
                ? `step ${diagnostics.selfCollisionReport.activationStep ?? '?'}`
                : 'never activated — protection was not engaged'}
            </dd>
            <dt>Crossing pairs</dt>
            <dd>
              {diagnostics.selfCollisionReport.initialCrossingPairs} at activation,{' '}
              {diagnostics.selfCollisionReport.residualCrossingPairs} after repair
              {diagnostics.selfCollisionReport.finalCrossingPairs !== null
                ? `, ${diagnostics.selfCollisionReport.finalCrossingPairs} in the final mesh`
                : ''}
            </dd>
            <dt>Panel separation</dt>
            <dd>
              {diagnostics.selfCollisionReport.proximityInitialPairs} overlapping pairs unwound, deepest overlap{' '}
              {formatMm(diagnostics.selfCollisionReport.proximityMaxDeficitMm)}
              {diagnostics.selfCollisionReport.proximityResidualPairs > 0
                ? ` — ${diagnostics.selfCollisionReport.proximityResidualPairs} pairs could not be separated`
                : ''}
            </dd>
          </>
        ) : null}
        <dt>Fabric</dt>
        <dd>{diagnostics.fabric.surfaceDensityGsm} gsm woven-like default</dd>
      </dl>
    </details>
  );
}
