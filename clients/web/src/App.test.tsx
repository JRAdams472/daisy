import { readFileSync } from 'node:fs';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './App';
import { installKernelForTests, Kernel } from './kernel/wasm';
import type { KernelWorkRequest, KernelWorkResponse, MeasurementRegistry } from './types';

function renderResponse(request: KernelWorkRequest): KernelWorkResponse {
  const pointCount = Object.keys(request.pattern.points).length;
  const points: Record<string, { x: number; y: number }> = {};
  Object.keys(request.pattern.points).forEach((name, index) => {
    points[name] = { x: index * 20, y: index * 10 };
  });
  return {
    evaluation: { parameters: {}, points },
    render: { parameters: {}, points, segments: {}, curves: {}, pieces: [] },
    print: null,
  };
}

function mockKernel(calls: KernelWorkRequest[] = []): Kernel {
  const registry = JSON.parse(readFileSync('../../data/measurement-registry-v1.json', 'utf8')) as MeasurementRegistry;
  const chart = JSON.parse(readFileSync('../../data/size-chart-v1.json', 'utf8')) as import('./types').SizeChart;
  return {
    schemaVersion: 1,
    performKernelWork(request) {
      calls.push(structuredClone(request));
      if (JSON.stringify(request.pattern).includes('bad expression')) throw new Error('expression validation failed');
      return renderResponse(request);
    },
    measurementRegistry: () => registry,
    sizeChart: () => chart,
    importMeasurements: () => { throw new Error('not used in this test'); },
    validateMeasurementValues: () => [],
  };
}

async function patternFetch(name: string) {
  const { readFileSync } = await import('node:fs');
  return JSON.parse(readFileSync(`../../data/patterns/${name}.json`, 'utf8'));
}

describe('Daisy app shell', () => {
  beforeEach(async () => {
    const patterns = Object.fromEntries(await Promise.all(['skirt', 'bodice', 'trouser'].map(async (name) => [name, await patternFetch(name)])));
    vi.stubGlobal('fetch', vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      const match = url.match(/\/patterns\/(skirt|bodice|trouser)\.json/);
      if (match) return new Response(JSON.stringify(patterns[match[1]]), { status: 200 });
      return new Response('not found', { status: 404 });
    }));
  });

  it('loads the bundled skirt starter, measurements, tools, and offline library state', async () => {
    const calls: KernelWorkRequest[] = [];
    installKernelForTests(mockKernel(calls));
    render(<App />);
    expect(await screen.findByDisplayValue('Basic skirt block')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Select' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Line' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Curve' })).toBeInTheDocument();
    expect(screen.getByLabelText('waist measurement')).toHaveValue('68.0 cm');
    expect(screen.getByText(/sign-in is not configured/i)).toBeInTheDocument();
    expect(calls.length).toBeGreaterThan(0);
    expect(calls[0].pattern.meta.name).toBe('Basic skirt block');
    expect(calls[0].evaluation.units).toBe('metric');
  });

  it('updates measurement overrides in canonical millimetres', async () => {
    const calls: KernelWorkRequest[] = [];
    installKernelForTests(mockKernel(calls));
    render(<App />);
    const waist = await screen.findByLabelText('waist measurement');
    fireEvent.blur(waist, { target: { value: '70 cm' } });
    await waitFor(() => expect(calls.at(-1)?.evaluation.overrides.waist).toBe(700));
  });

  it('switches units for display and kernel drafting increments', async () => {
    const calls: KernelWorkRequest[] = [];
    installKernelForTests(mockKernel(calls));
    render(<App />);
    await screen.findByDisplayValue('Basic skirt block');
    fireEvent.change(screen.getByLabelText(/units/i), { target: { value: 'imperial' } });
    await waitFor(() => expect(calls.at(-1)?.evaluation.units).toBe('imperial'));
  });

  it('renames a pattern and uses undo and redo', async () => {
    installKernelForTests(mockKernel());
    render(<App />);
    const input = await screen.findByDisplayValue('Basic skirt block');
    fireEvent.change(input, { target: { value: 'Fit experiment' } });
    expect(await screen.findByDisplayValue('Fit experiment')).toBeInTheDocument();
    const undoButton = screen.getByRole('button', { name: 'Undo' });
    await waitFor(() => expect(undoButton).not.toBeDisabled());
    fireEvent.click(undoButton);
    expect(await screen.findByDisplayValue('Basic skirt block')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Redo' }));
    expect(await screen.findByDisplayValue('Fit experiment')).toBeInTheDocument();
  });

  it('loads blank and bundled starter patterns', async () => {
    installKernelForTests(mockKernel());
    render(<App />);
    await screen.findByDisplayValue('Basic skirt block');
    fireEvent.click(screen.getByRole('button', { name: 'Blank' }));
    expect(await screen.findByDisplayValue('Untitled pattern')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Bodice block/ }));
    expect(await screen.findByDisplayValue('Close-fitting bodice block')).toBeInTheDocument();
    expect(screen.getByText('Starter pattern loaded')).toBeInTheDocument();
  });

  it('opens a valid project envelope and reports malformed files', async () => {
    installKernelForTests(mockKernel());
    render(<App />);
    await screen.findByDisplayValue('Basic skirt block');
    const input = document.querySelector('input[type="file"]') as HTMLInputElement;
    const malformed = new File(['not json'], 'bad.daisy.json', { type: 'application/json' });
    fireEvent.change(input, { target: { files: [malformed] } });
    expect(await screen.findByText(/Invalid project file/i)).toBeInTheDocument();
    const oversized = new File([' '.repeat(2 * 1024 * 1024 + 1)], 'oversized.daisy.json', { type: 'application/json' });
    fireEvent.change(input, { target: { files: [oversized] } });
    expect(await screen.findByText(/2 MiB or smaller/i)).toBeInTheDocument();

    const envelope = {
      kind: 'daisy-project', version: 1,
      pattern: { schemaVersion: 1, meta: { name: 'Opened fixture', tags: [] }, parameters: {}, layers: [{ id: 'main', visible: true }], points: {}, segments: {}, curves: {}, pieces: [], ops: [] },
      pointDeltas: {}, activeProfileId: 'profile-default', units: 'metric', serverPatternId: null, updatedAt: new Date().toISOString(),
    };
    fireEvent.change(input, { target: { files: [new File([JSON.stringify(envelope)], 'opened.daisy.json', { type: 'application/json' })] } });
    expect(await screen.findByDisplayValue('Opened fixture')).toBeInTheDocument();
    expect(screen.getByText('Project opened')).toBeInTheDocument();
  });

  it('uses board option toggles, layer controls, save download, and print errors', async () => {
    installKernelForTests(mockKernel());
    const createObjectUrl = vi.fn(() => 'blob:fixture');
    const revokeObjectUrl = vi.fn();
    Object.defineProperty(URL, 'createObjectURL', { value: createObjectUrl, configurable: true });
    Object.defineProperty(URL, 'revokeObjectURL', { value: revokeObjectUrl, configurable: true });
    render(<App />);
    await screen.findByDisplayValue('Basic skirt block');
    fireEvent.click(screen.getByLabelText('Snap'));
    fireEvent.click(screen.getByLabelText('Labels'));
    fireEvent.click(screen.getByLabelText('Alterations'));
    fireEvent.click(screen.getByLabelText('Seam allowances'));
    fireEvent.click(screen.getAllByLabelText('Show or hide layer')[0]);
    fireEvent.click(screen.getAllByLabelText('Draw new geometry on this layer')[1]);
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(createObjectUrl).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Download PDF' }));
    expect(await screen.findByText(/did not return print output/i)).toBeInTheDocument();
  });
});
