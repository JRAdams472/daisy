import '@testing-library/jest-dom/vitest';
import { afterEach, vi } from 'vitest';
import { cleanup } from '@testing-library/react';

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  localStorage.clear();
});

// jsdom does not implement Canvas 2D. A small proxy-backed context lets the
// board execute its real drawing path in tests while remaining deterministic.
const noop = () => undefined;
const canvasContext = new Proxy(
  {
    canvas: null,
    measureText: (text: string) => ({ width: text.length * 6 }),
  },
  {
    get(target, property) {
      if (property in target) return (target as Record<PropertyKey, unknown>)[property];
      return noop;
    },
    set() {
      return true;
    },
  },
);
Object.defineProperty(HTMLCanvasElement.prototype, 'getContext', {
  value: () => canvasContext,
  writable: true,
});

class TestResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}
Object.defineProperty(globalThis, 'ResizeObserver', { value: TestResizeObserver, writable: true });

if (!Element.prototype.setPointerCapture) {
  Object.defineProperty(Element.prototype, 'setPointerCapture', { value: () => undefined, writable: true });
  Object.defineProperty(Element.prototype, 'releasePointerCapture', { value: () => undefined, writable: true });
}

Object.defineProperty(HTMLAnchorElement.prototype, 'click', { value: () => undefined, writable: true });
