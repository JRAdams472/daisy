import { readFileSync } from 'node:fs';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { PatternDefinition, RenderedPattern } from '../types';
import type { WorkbenchSnapshot } from '../app/state';
import { createDefaultProfile } from '../measurements/profiles';
import { ProfilePanel } from './ProfilePanel';
import { InspectorPanel } from './InspectorPanel';
import { LayersPanel } from './LayersPanel';
import { PrintPanel } from './PrintPanel';

const registry = JSON.parse(readFileSync('../../data/measurement-registry-v1.json', 'utf8')) as import('../types').MeasurementRegistry;
const chart = JSON.parse(readFileSync('../../data/size-chart-v1.json', 'utf8')) as import('../types').SizeChart;

function definition(): PatternDefinition {
  return {
    schemaVersion: 1,
    meta: { name: 'Fixture', tags: [] },
    parameters: {
      waist: { kind: 'body', defaultMm: 680, minMm: 500, maxMm: 1200 },
      sizeIndex: { kind: 'body', defaultMm: 12 },
    },
    layers: [{ id: 'main', visible: true }, { id: 'construction', visible: true }],
    points: { P1: { layer: 'main', x: '10', y: '20', roles: [] } },
    segments: {},
    curves: {},
    pieces: [],
    ops: [],
  };
}

function renderPattern(): RenderedPattern {
  return { parameters: {}, points: { P1: { x: 10, y: 20 } }, segments: {}, curves: {}, pieces: [] };
}

function snapshot(): WorkbenchSnapshot {
  return { definition: definition(), pointDeltas: { P1: { x: 2, y: 3 } } };
}

describe('ProfilePanel', () => {
  it('selects, edits, creates, deletes, and validates measurement profiles', () => {
    const def = definition();
    const first = createDefaultProfile(def, registry, 'First', 'first');
    const second = createDefaultProfile(def, registry, 'Second', 'second');
    const onSelect = vi.fn(); const onCreate = vi.fn(); const onDelete = vi.fn(); const onUpdate = vi.fn(); const onImport = vi.fn();
    render(<ProfilePanel definition={def} registry={registry} chart={chart} profiles={[first, second]} activeProfile={first} units="metric" onSelect={onSelect} onCreate={onCreate} onDelete={onDelete} onUpdate={onUpdate} onImport={onImport} importMeasurements={() => { throw new Error('not used'); }} />);
    fireEvent.change(screen.getByLabelText('Profile'), { target: { value: 'second' } });
    expect(onSelect).toHaveBeenCalledWith('second');
    fireEvent.change(screen.getByLabelText('Size for new profile'), { target: { value: '16' } });
    fireEvent.click(screen.getByRole('button', { name: 'New' }));
    expect(onCreate).toHaveBeenCalledWith('16');
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(onDelete).toHaveBeenCalled();
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Custom fit' } });
    expect(onUpdate).toHaveBeenCalledWith(expect.objectContaining({ name: 'Custom fit' }));
    fireEvent.blur(screen.getByLabelText('waist measurement'), { target: { value: '70 cm' } });
    expect(onUpdate).toHaveBeenCalledWith(expect.objectContaining({ values: expect.objectContaining({ waist: 700 }) }));
    expect(screen.getByText(/size index/i)).toBeInTheDocument();
    // Registry metadata rendering: human names replace raw keys and measuring
    // instructions reach the row tooltip.
    expect(screen.getByText('Waist circumference')).toBeInTheDocument();
    const waistLabel = screen.getByText('Waist circumference').closest('span');
    expect(waistLabel?.getAttribute('title')?.length).toBeGreaterThan(10);
  });
});

describe('InspectorPanel', () => {
  it('applies expression edits and alteration deltas', () => {
    const snap = snapshot();
    const onApply = vi.fn(() => true);
    const onDeltas = vi.fn();
    const onDelete = vi.fn();
    render(<InspectorPanel snapshot={snap} render={renderPattern()} selection={[{ kind: 'point', name: 'P1' }]} editorError="controlled error" onApplyPointExpressions={onApply} onDeltasChange={onDeltas} onDeleteSelection={onDelete} />);
    fireEvent.change(screen.getByLabelText('X expression'), { target: { value: 'waist / 2' } });
    fireEvent.click(screen.getByRole('button', { name: 'Apply expressions' }));
    expect(onApply).toHaveBeenCalledWith('P1', 'waist / 2', '20');
    const dx = screen.getByLabelText(/dx mm/i);
    fireEvent.change(dx, { target: { value: '4' } });
    expect(onDeltas).toHaveBeenCalledWith({ P1: { x: 4, y: 3 } }, true);
    fireEvent.click(screen.getByRole('button', { name: 'Clear delta' }));
    expect(onDeltas).toHaveBeenCalledWith({}, true);
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(onDelete).toHaveBeenCalled();
    expect(screen.getByText('controlled error')).toBeInTheDocument();
    expect(screen.getByText(/Final position/)).toBeInTheDocument();
  });

  it('shows segment and curve reference details', () => {
    const snap = snapshot();
    snap.definition.segments.S1 = { layer: 'main', from: 'P1', to: 'P2', roles: [] };
    snap.definition.curves.C1 = { layer: 'main', tension: 1, through: ['P1', 'P2'], roles: [] };
    const { rerender } = render(<InspectorPanel snapshot={snap} render={renderPattern()} selection={[{ kind: 'segment', name: 'S1' }]} editorError={null} onApplyPointExpressions={vi.fn()} onDeltasChange={vi.fn()} onDeleteSelection={vi.fn()} />);
    expect(screen.getByText('From')).toBeInTheDocument();
    rerender(<InspectorPanel snapshot={snap} render={renderPattern()} selection={[{ kind: 'curve', name: 'C1' }]} editorError={null} onApplyPointExpressions={vi.fn()} onDeltasChange={vi.fn()} onDeleteSelection={vi.fn()} />);
    expect(screen.getByText('Tension')).toBeInTheDocument();
  });
});

describe('LayersPanel', () => {
  it('adds, renames, activates, and hides layers', () => {
    const onCommit = vi.fn();
    const onActive = vi.fn();
    render(<LayersPanel snapshot={snapshot()} activeLayer="main" onActiveLayerChange={onActive} onCommit={onCommit} />);
    fireEvent.change(screen.getByPlaceholderText('New layer'), { target: { value: 'markings' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    expect(onCommit).toHaveBeenCalledWith(expect.objectContaining({ definition: expect.objectContaining({ layers: expect.arrayContaining([expect.objectContaining({ id: 'markings' })]) }) }));
    fireEvent.click(screen.getAllByLabelText('Show or hide layer')[0]);
    expect(onCommit).toHaveBeenCalledTimes(2);
    fireEvent.click(screen.getAllByLabelText('Draw new geometry on this layer')[1]);
    expect(onActive).toHaveBeenCalledWith('construction');
    fireEvent.blur(screen.getByLabelText('main layer name'), { target: { value: 'draft' } });
    expect(onCommit).toHaveBeenCalledTimes(3);
  });
});

describe('ProfilePanel measurement-file import (#46)', () => {
  function panelProps(importMeasurements: (xml: string) => import('../types').MeasurementImportResult) {
    const def = definition();
    const first = createDefaultProfile(def, registry, 'First', 'first');
    return {
      def,
      first,
      onImport: vi.fn(),
      renderProps: {
        definition: def, registry, chart, profiles: [first], activeProfile: first, units: 'metric' as const,
        onSelect: vi.fn(), onCreate: vi.fn(), onDelete: vi.fn(), onUpdate: vi.fn(),
      },
      importMeasurements,
    };
  }

  function pickFile(xml: string) {
    const input = document.querySelector('input[accept=".vit,.xml,text/xml"]') as HTMLInputElement;
    const file = new File([xml], 'measurements.vit', { type: 'text/xml' });
    fireEvent.change(input, { target: { files: [file] } });
  }

  it('imports a measurement file into a new profile and surfaces the report', async () => {
    const result = {
      valuesMm: { waist: 680, hip: 940 },
      warnings: [],
      unsupported: [{ name: 'highhip_circ', kind: 'unknownKey' as const, reason: 'not in the registry alias table' }],
      entriesExamined: 3,
    };
    const props = panelProps(() => result);
    render(<ProfilePanel {...props.renderProps} onImport={props.onImport} importMeasurements={props.importMeasurements} />);
    pickFile('<vit/>');
    await waitFor(() => expect(props.onImport).toHaveBeenCalledWith(expect.objectContaining({
      name: 'Imported measurements',
      values: { waist: 680, hip: 940 },
    })));
    expect(await screen.findByText(/Imported 2 of 3 measurements/)).toBeInTheDocument();
    expect(screen.getByText('highhip_circ')).toBeInTheDocument();
    expect(screen.getByText(/stripped at import and never stored/)).toBeInTheDocument();
  });

  it('shows controlled kernel errors without importing', async () => {
    const props = panelProps(() => { throw new Error('unknown measurement unit "furlong"'); });
    render(<ProfilePanel {...props.renderProps} onImport={props.onImport} importMeasurements={props.importMeasurements} />);
    pickFile('<vit/>');
    expect(await screen.findByText(/unknown measurement unit/)).toBeInTheDocument();
    expect(props.onImport).not.toHaveBeenCalled();
  });

  it('refuses files importing zero measurements', async () => {
    const props = panelProps(() => ({ valuesMm: {}, warnings: [], unsupported: [], entriesExamined: 2 }));
    render(<ProfilePanel {...props.renderProps} onImport={props.onImport} importMeasurements={props.importMeasurements} />);
    pickFile('<vit/>');
    expect(await screen.findByText(/No measurements could be imported/)).toBeInTheDocument();
    expect(props.onImport).not.toHaveBeenCalled();
  });
});

describe('PrintPanel', () => {
  it('requests kernel print output and downloads a PDF', async () => {
    const print = {
      content: { primitives: [{ kind: 'line' as const, a: { x: 0, y: 0 }, b: { x: 100, y: 0 }, style: 'outline' as const }], boundsMm: { minX: 0, minY: 0, maxX: 100, maxY: 100 }, pieceSpans: null },
      format: 'a4' as const,
      packed: true,
      page: { widthMm: 210, heightMm: 297 },
      orientation: null,
      tiles: [{ row: 0, col: 0, originXMm: 0, originYMm: 0, widthMm: 200, heightMm: 287 }],
    };
    const onGenerate = vi.fn(async () => print);
    const createObjectUrl = vi.fn(() => 'blob:fixture');
    const revokeObjectUrl = vi.fn();
    Object.defineProperty(URL, 'createObjectURL', { value: createObjectUrl, configurable: true });
    Object.defineProperty(URL, 'revokeObjectURL', { value: revokeObjectUrl, configurable: true });
    render(<PrintPanel busy={false} error={null} includeSeamAllowance={true} onGenerate={onGenerate} />);
    fireEvent.change(screen.getByLabelText('Paper'), { target: { value: 'a4' } });
    fireEvent.click(screen.getByRole('button', { name: 'Download PDF' }));
    await waitFor(() => expect(onGenerate).toHaveBeenCalledWith({ includeSeamAllowance: true, format: 'a4', pack: true, printDate: expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/) }));
    await waitFor(() => expect(createObjectUrl).toHaveBeenCalled());
    expect(revokeObjectUrl).toHaveBeenCalled();
  });

  it('shows controlled generation errors', async () => {
    const onGenerate = vi.fn(async () => { throw new Error('print failed'); });
    render(<PrintPanel busy={false} error={null} includeSeamAllowance={false} onGenerate={onGenerate} />);
    fireEvent.click(screen.getByRole('button', { name: 'Download PDF' }));
    expect(await screen.findByText('print failed')).toBeInTheDocument();
  });
});
