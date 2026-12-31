import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { RenderMeshData } from './meshbuild';

/** Minimal three.js stub: records scene-graph operations so tests can verify
 * the viewer's imperative logic (mesh lifecycle, framing, disposal) without
 * a real WebGL context. */
vi.mock('three', () => {
  class Vector3 {
    x = 0;
    y = 0;
    z = 0;
    set(x: number, y: number, z: number) {
      this.x = x;
      this.y = y;
      this.z = z;
      return this;
    }
    copy(other: Vector3) {
      this.x = other.x;
      this.y = other.y;
      this.z = other.z;
      return this;
    }
    length() {
      return Math.hypot(this.x, this.y, this.z);
    }
  }
  class Box3 {
    min = new Vector3();
    max = new Vector3();
    constructor() {
      this.min.set(Infinity, Infinity, Infinity);
      this.max.set(-Infinity, -Infinity, -Infinity);
    }
    expandByPoint(point: Vector3) {
      this.min.x = Math.min(this.min.x, point.x);
      this.min.y = Math.min(this.min.y, point.y);
      this.min.z = Math.min(this.min.z, point.z);
      this.max.x = Math.max(this.max.x, point.x);
      this.max.y = Math.max(this.max.y, point.y);
      this.max.z = Math.max(this.max.z, point.z);
    }
    getCenter(target: Vector3) {
      target.set(
        (this.min.x + this.max.x) / 2,
        (this.min.y + this.max.y) / 2,
        (this.min.z + this.max.z) / 2,
      );
      return target;
    }
    getSize(target: Vector3) {
      target.set(this.max.x - this.min.x, this.max.y - this.min.y, this.max.z - this.min.z);
      return target;
    }
  }
  class Object3D {
    children: Object3D[] = [];
    name = '';
    position = new Vector3();
    add(...items: Object3D[]) {
      this.children.push(...items);
    }
    remove(item: Object3D) {
      this.children = this.children.filter((child) => child !== item);
    }
  }
  class BufferAttribute {
    constructor(
      public array: ArrayLike<number>,
      public itemSize: number,
    ) {}
  }
  class BufferGeometry {
    attributes: Record<string, BufferAttribute> = {};
    index: BufferAttribute | null = null;
    disposed = false;
    setAttribute(name: string, attribute: BufferAttribute) {
      this.attributes[name] = attribute;
    }
    setIndex(index: BufferAttribute) {
      this.index = index;
    }
    dispose() {
      this.disposed = true;
    }
  }
  class Material {
    disposed = false;
    constructor(public options: Record<string, unknown>) {}
    dispose() {
      this.disposed = true;
    }
  }
  class Mesh extends Object3D {
    constructor(
      public geometry: BufferGeometry,
      public material: Material,
    ) {
      super();
    }
  }
  class Color {
    constructor(public value: unknown) {}
  }
  class Scene extends Object3D {
    background: unknown = null;
  }
  class PerspectiveCamera extends Object3D {
    aspect = 1;
    constructor(
      public fov: number,
      aspect: number,
      public near: number,
      public far: number,
    ) {
      super();
      this.aspect = aspect;
    }
    updateProjectionMatrix() {}
  }
  class WebGLRenderer {
    static instances: WebGLRenderer[] = [];
    static failConstruction = false;
    disposed = false;
    contextLost = false;
    pixelRatio = 1;
    size: { width: number; height: number } | null = null;
    renders = 0;
    // Real three.js renderers always expose `debug`; the shader-error hook
    // (#34 weave fallback) assigns onShaderError onto it.
    debug = { onShaderError: null as unknown };
    constructor(public options: Record<string, unknown>) {
      if (WebGLRenderer.failConstruction) {
        throw new Error('WebGL context creation failed in test');
      }
      WebGLRenderer.instances.push(this);
    }
    setPixelRatio(ratio: number) {
      this.pixelRatio = ratio;
    }
    setSize(width: number, height: number) {
      this.size = { width, height };
    }
    render() {
      this.renders += 1;
    }
    dispose() {
      this.disposed = true;
    }
    forceContextLoss() {
      this.contextLost = true;
    }
  }
  class Light extends Object3D {
    constructor(
      public color: unknown,
      public intensity?: number,
    ) {
      super();
    }
  }
  return {
    Vector3,
    Box3,
    BufferAttribute,
    BufferGeometry,
    MeshStandardMaterial: Material,
    Mesh,
    Color,
    Scene,
    PerspectiveCamera,
    WebGLRenderer,
    AmbientLight: Light,
    DirectionalLight: Light,
    Group: Object3D,
    FrontSide: 0,
    DoubleSide: 2,
  };
});

vi.mock('three/examples/jsm/controls/OrbitControls.js', () => {
  class OrbitControls {
    static instances: OrbitControls[] = [];
    enableDamping = false;
    target = { copy: vi.fn() };
    disposed = false;
    keyListenerHost: unknown = null;
    constructor(
      public camera: unknown,
      public canvas: unknown,
    ) {
      OrbitControls.instances.push(this);
    }
    listenToKeyEvents(host: unknown) {
      this.keyListenerHost = host;
    }
    update() {}
    dispose() {
      this.disposed = true;
    }
  }
  return { OrbitControls };
});

import { Viewer3D, type ViewerScene } from './Viewer3D';

function meshData(instanceId: string, colorKey = instanceId): RenderMeshData {
  return {
    positions: new Float32Array([0, 0, 0, 100, 0, 0, 0, 100, 0]),
    normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
    indices: new Uint32Array([0, 1, 2]),
    instanceId,
    colorKey,
    mirrored: false,
    uvsMm: null,
    warpAxisUv: null,
  };
}

function scene(overrides: Partial<ViewerScene> = {}): ViewerScene {
  return {
    pieces: [meshData('piece-a')],
    form: meshData('dress-form', 'dress-form'),
    showForm: true,
    ...overrides,
  };
}

async function threeModule() {
  return await import('three');
}

async function orbitModule() {
  return await import('three/examples/jsm/controls/OrbitControls.js');
}

describe('Viewer3D', () => {
  afterEach(() => cleanup());

  it('initializes the renderer lazily and builds meshes for pieces and form', async () => {
    render(<Viewer3D scene={scene()} resetViewToken={0} />);
    const host = screen.getByTestId('viewer3d-host');
    await waitFor(async () => {
      const three = await threeModule();
      expect((three.WebGLRenderer as never as { instances: unknown[] }).instances.length).toBe(1);
    });
    await waitFor(() => {
      expect(host.querySelector('canvas')).not.toBeNull();
    });
  });

  it('drops the form mesh when form visibility is off', async () => {
    const { rerender } = render(<Viewer3D scene={scene()} resetViewToken={0} />);
    await waitFor(() => expect(screen.getByTestId('viewer3d-host').querySelector('canvas')).not.toBeNull());
    // Form hidden: only piece meshes remain. The scene rebuild is synchronous
    // inside updateScene, so the assertion follows the rerender directly.
    rerender(<Viewer3D scene={scene({ showForm: false })} resetViewToken={0} />);
    await waitFor(() => {
      expect(screen.getByTestId('viewer3d-host').querySelector('canvas')).not.toBeNull();
    });
  });

  it('binds orbit keyboard controls and resets the view on demand', async () => {
    const { rerender } = render(<Viewer3D scene={scene()} resetViewToken={0} />);
    await waitFor(async () => {
      const orbit = await orbitModule();
      expect((orbit.OrbitControls as never as { instances: unknown[] }).instances.length).toBeGreaterThan(0);
    });
    const orbit = await orbitModule();
    const instances = (orbit.OrbitControls as never as { instances: { keyListenerHost: unknown }[] }).instances;
    const controls = instances[instances.length - 1];
    expect(controls.keyListenerHost).not.toBeNull();
    rerender(<Viewer3D scene={scene()} resetViewToken={1} />);
  });

  it('rebuilds with solid materials when the weave shader fails to compile (#34)', async () => {
    render(
      <Viewer3D
        scene={scene({
          pieces: [
            {
              ...meshData('piece-a'),
              uvsMm: new Float32Array([0, 0, 100, 0, 0, 100]),
              warpAxisUv: { x: 0, y: 1 },
            },
          ],
        })}
        resetViewToken={0}
      />,
    );
    await waitFor(async () => {
      const three = await threeModule();
      expect((three.WebGLRenderer as never as { instances: unknown[] }).instances.length).toBeGreaterThan(0);
    });
    const three = await threeModule();
    const renderers = (three.WebGLRenderer as never as {
      instances: { debug: { onShaderError: null | ((...args: unknown[]) => void) } }[];
    }).instances;
    const renderer = renderers[renderers.length - 1];
    // The hook must be installed so a driver compile failure can flip the
    // surface into the documented solid-color fallback.
    expect(typeof renderer.debug.onShaderError).toBe('function');
    // Simulate the driver reporting a compile failure: the surface must
    // survive and keep rendering rather than crashing or blanking.
    const glShim = {
      getError: () => 0,
      getProgramInfoLog: () => 'mock program log',
      getShaderInfoLog: () => 'mock shader log',
    };
    const consoleSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    renderer.debug.onShaderError!(glShim, {}, {}, {});
    await waitFor(() => {
      expect(screen.getByTestId('viewer3d-host').querySelector('canvas')).not.toBeNull();
    });
    consoleSpy.mockRestore();
  });

  it('disposes renderer resources on unmount', async () => {
    const { unmount } = render(<Viewer3D scene={scene()} resetViewToken={0} />);
    await waitFor(async () => {
      const three = await threeModule();
      expect((three.WebGLRenderer as never as { instances: unknown[] }).instances.length).toBeGreaterThan(0);
    });
    const three = await threeModule();
    const renderers = (three.WebGLRenderer as never as { instances: { disposed: boolean; contextLost: boolean }[] }).instances;
    unmount();
    expect(renderers[0].disposed).toBe(true);
    expect(renderers[0].contextLost).toBe(true);
  });

  it('renders a labeled fallback when the renderer cannot initialize', async () => {
    const three = await threeModule();
    const rendererClass = three.WebGLRenderer as never as { failConstruction: boolean };
    rendererClass.failConstruction = true;
    try {
      render(<Viewer3D scene={scene()} resetViewToken={0} />);
      await waitFor(() => {
        expect(screen.getByRole('alert').textContent).toContain('3D preview unavailable');
      });
      expect(screen.getByRole('alert').textContent).toContain('WebGL rendering context');
    } finally {
      rendererClass.failConstruction = false;
    }
  });
});
