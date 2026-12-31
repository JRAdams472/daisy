import { useEffect, useRef, useState } from 'react';
import type { RenderMeshData } from './meshbuild';
import type { FabricVisualSettings } from './fabricVisual';
import { DEFAULT_FABRIC_VISUAL } from './fabricVisual';
import { createSolidFallbackMaterial, createWeaveMaterial, weaveEligibility } from './weaveMaterial';

export interface ViewerScene {
  pieces: RenderMeshData[];
  form: RenderMeshData | null;
  showForm: boolean;
  /** Visual-only fabric appearance (#34). Never part of physics state. */
  fabricVisual?: FabricVisualSettings;
}

export type ViewerStatus =
  | { kind: 'loading-renderer' }
  | { kind: 'ready' }
  | { kind: 'unavailable'; reason: string };

interface Viewer3DProps {
  scene: ViewerScene | null;
  resetViewToken: number;
  onStatusChange?: (status: ViewerStatus) => void;
}

/** Lazy-loaded three.js surface. The heavy rendering dependency is imported
 * dynamically so it lands in a separate chunk and never blocks the initial
 * drafting bundle; WebGL/context failures surface as a controlled fallback
 * state rather than a crash. */
export function Viewer3D({ scene, resetViewToken, onStatusChange }: Viewer3DProps) {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const [status, setStatus] = useState<ViewerStatus>({ kind: 'loading-renderer' });
  const sceneRef = useRef(scene);
  sceneRef.current = scene;
  const apiRef = useRef<null | {
    updateScene(scene: ViewerScene | null): void;
    resetView(): void;
  }>(null);

  useEffect(() => {
    let disposed = false;
    let cleanup: (() => void) | undefined;
    setStatus({ kind: 'loading-renderer' });
    onStatusChange?.({ kind: 'loading-renderer' });

    (async () => {
      try {
        const api = await createThreeSurface(hostRef.current!);
        if (disposed) {
          api.dispose();
          return;
        }
        apiRef.current = api;
        api.updateScene(sceneRef.current);
        setStatus({ kind: 'ready' });
        onStatusChange?.({ kind: 'ready' });
        cleanup = () => api.dispose();
      } catch (error) {
        if (disposed) return;
        const reason = error instanceof Error ? error.message : String(error);
        setStatus({ kind: 'unavailable', reason });
        onStatusChange?.({ kind: 'unavailable', reason });
      }
    })();

    return () => {
      disposed = true;
      apiRef.current = null;
      cleanup?.();
    };
    // The surface initializes once per mount; scene updates flow through
    // the imperative api reference below.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    apiRef.current?.updateScene(scene ?? null);
  }, [scene]);

  useEffect(() => {
    apiRef.current?.resetView();
  }, [resetViewToken]);

  if (status.kind === 'unavailable') {
    return (
      <div className="viewer3d-fallback" role="alert">
        <strong>3D preview unavailable.</strong>
        <p>This browser could not create a WebGL rendering context: {status.reason}</p>
      </div>
    );
  }

  return (
    <div
      ref={hostRef}
      className="viewer3d-host"
      data-testid="viewer3d-host"
      aria-label="3D garment preview viewport"
    />
  );
}

interface ThreeSurface {
  updateScene(scene: ViewerScene | null): void;
  resetView(): void;
  dispose(): void;
}

async function createThreeSurface(host: HTMLDivElement): Promise<ThreeSurface> {
  const THREE = await import('three');
  const { OrbitControls } = await import('three/examples/jsm/controls/OrbitControls.js');

  const canvas = document.createElement('canvas');
  let renderer: InstanceType<typeof THREE.WebGLRenderer>;
  try {
    renderer = new THREE.WebGLRenderer({ canvas, antialias: true });
  } catch (error) {
    throw new Error(`WebGL context creation failed: ${error instanceof Error ? error.message : String(error)}`);
  }
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
  host.appendChild(canvas);

  // #34 graceful degradation: if the procedural weave program fails to
  // compile on a low-capability driver, flip permanently to the documented
  // solid-color materials rather than rendering a blank garment. The flag
  // is one-way: once broken, never retry within this surface lifetime.
  let weaveCompileBroken = false;
  let shaderErrorRebuildPending = false;
  renderer.debug.onShaderError = (gl, program, vs, fs) => {
    // Mirror the default diagnostics so root-cause evidence is not lost.
    console.error('THREE.WebGLProgram: shader error', gl.getError(), gl.getProgramInfoLog(program));
    console.error(gl.getShaderInfoLog(vs), gl.getShaderInfoLog(fs));
    if (!weaveCompileBroken) {
      weaveCompileBroken = true;
      // Defer the rebuild: we are inside the render call, and mutating the
      // scene graph here risks inconsistent frame state.
      if (!shaderErrorRebuildPending) {
        shaderErrorRebuildPending = true;
        queueMicrotask(() => {
          shaderErrorRebuildPending = false;
          const snapshot = currentScene;
          currentScene = null;
          updateScene(snapshot);
        });
      }
    }
  };

  const scene = new THREE.Scene();
  scene.background = new THREE.Color('#1e2126');
  const camera = new THREE.PerspectiveCamera(40, 1, 1, 20_000);
  const controls = new OrbitControls(camera, canvas);
  controls.enableDamping = true;
  controls.listenToKeyEvents(host);
  canvas.tabIndex = 0;

  const ambient = new THREE.AmbientLight(0xffffff, 0.55);
  const key = new THREE.DirectionalLight(0xffffff, 1.1);
  key.position.set(300, 600, 400);
  const fill = new THREE.DirectionalLight(0xffffff, 0.4);
  fill.position.set(-400, 200, -300);
  scene.add(ambient, key, fill);

  const group = new THREE.Group();
  scene.add(group);
  const materials: InstanceType<typeof THREE.Material>[] = [];
  const geometries: InstanceType<typeof THREE.BufferGeometry>[] = [];

  function clearGroup(): void {
    while (group.children.length) {
      group.remove(group.children[0]);
    }
    for (const geometry of geometries) geometry.dispose();
    for (const material of materials) material.dispose();
    geometries.length = 0;
    materials.length = 0;
  }

  function addMesh(data: RenderMeshData, options: { translucent?: boolean; doubleSided?: boolean }): void {
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.BufferAttribute(data.positions, 3));
    geometry.setAttribute('normal', new THREE.BufferAttribute(data.normals, 3));
    if (data.uvsMm) {
      geometry.setAttribute('uv', new THREE.BufferAttribute(data.uvsMm, 2));
    }
    geometry.setIndex(new THREE.BufferAttribute(data.indices, 1));
    const isForm = data.colorKey === 'dress-form';
    let material: InstanceType<typeof THREE.Material>;
    if (isForm) {
      material = new THREE.MeshStandardMaterial({
        color: '#8a8f98',
        roughness: 0.9,
        metalness: 0.0,
        side: options.doubleSided === false ? THREE.FrontSide : THREE.DoubleSide,
        transparent: true,
        opacity: 0.28,
        depthWrite: false,
      });
    } else {
      const visual = currentScene?.fabricVisual ?? DEFAULT_FABRIC_VISUAL;
      const eligibility = weaveCompileBroken
        ? ({ eligible: false as const, reason: 'weave shader failed to compile on this device' })
        : weaveEligibility({
            uvsMm: data.uvsMm,
            warpAxisUv: data.warpAxisUv,
            settings: visual,
          });
      // Solid fallback is the documented degradation path: missing UVs,
      // missing warp direction, disabled weave, or low-capability render.
      // The fabric color control governs every rendering path — weave and
      // fallback alike. A fallback that ignores the user's chosen color
      // would make the control silently inert exactly when the user is
      // most likely inspecting it.
      material = (eligibility.eligible
        ? createWeaveMaterial(THREE, visual, { warpAxisUv: eligibility.warpAxis })
        : createSolidFallbackMaterial(THREE, visual)) as InstanceType<typeof THREE.Material>;
      if (options.doubleSided === false) {
        material.side = THREE.FrontSide;
      }
    }
    const mesh = new THREE.Mesh(geometry, material);
    mesh.name = data.instanceId;
    group.add(mesh);
    geometries.push(geometry);
    materials.push(material);
  }

  let currentScene: ViewerScene | null = null;
  let focusCenter = new THREE.Vector3(0, 500, 0);
  let focusRadius = 700;

  let hadContent = false;

  function updateScene(next: ViewerScene | null): void {
    currentScene = next;
    clearGroup();
    if (!next) return;
    if (next.form && next.showForm) {
      addMesh(next.form, { translucent: true, doubleSided: false });
    }
    for (const piece of next.pieces) {
      addMesh(piece, {});
    }
    // Focus bounds across all displayed geometry.
    const box = new THREE.Box3();
    const vector = new THREE.Vector3();
    let any = false;
    const include = (data: RenderMeshData) => {
      for (let index = 0; index < data.positions.length; index += 3) {
        vector.set(data.positions[index], data.positions[index + 1], data.positions[index + 2]);
        box.expandByPoint(vector);
        any = true;
      }
    };
    for (const piece of next.pieces) include(piece);
    if (next.form && next.showForm) include(next.form);
    if (any) {
      box.getCenter(focusCenter);
      focusRadius = Math.max(250, box.getSize(vector).length() / 2);
      // First content arrival reframes the camera: the initial reset ran
      // before any geometry existed and used only the default bounds.
      if (!hadContent) {
        hadContent = true;
        resetView();
      }
    }
  }

  function resetView(): void {
    const distance = focusRadius * 2.6;
    camera.position.set(focusCenter.x + distance * 0.55, focusCenter.y + distance * 0.35, focusCenter.z + distance * 0.75);
    controls.target.copy(focusCenter);
    controls.update();
  }

  function resize(): void {
    const width = host.clientWidth || 640;
    const height = host.clientHeight || 480;
    renderer.setSize(width, height, false);
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
  }
  const resizeObserver = new ResizeObserver(resize);
  resizeObserver.observe(host);
  resize();
  resetView();

  let frame = 0;
  function animate(): void {
    frame = requestAnimationFrame(animate);
    controls.update();
    renderer.render(scene, camera);
  }
  animate();

  return {
    updateScene,
    resetView,
    dispose() {
      cancelAnimationFrame(frame);
      resizeObserver.disconnect();
      controls.dispose();
      clearGroup();
      renderer.dispose();
      renderer.forceContextLoss();
      canvas.remove();
    },
  };
}
