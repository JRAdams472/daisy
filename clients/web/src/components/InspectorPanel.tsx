import { useEffect, useState } from 'react';
import type { RenderedPattern, Vec2 } from '../types';
import type { WorkbenchSnapshot } from '../app/state';
import type { EntityRef } from '../board/hit';
import { entityLabel } from '../board/hit';
import { updateDelta } from '../board/editing';

interface InspectorPanelProps {
  snapshot: WorkbenchSnapshot;
  render: RenderedPattern;
  selection: EntityRef[];
  editorError: string | null;
  onApplyPointExpressions(name: string, x: string, y: string): boolean;
  onDeltasChange(deltas: Record<string, Vec2>, commit: boolean): void;
  onDeleteSelection(): void;
}

function formatMm(value: number): string {
  return `${Number(value.toFixed(2))} mm`;
}

export function InspectorPanel(props: InspectorPanelProps) {
  const selected = props.selection[0] ?? null;
  const point = selected?.kind === 'point' ? props.snapshot.definition.points[selected.name] : undefined;
  const [xDraft, setXDraft] = useState('');
  const [yDraft, setYDraft] = useState('');

  useEffect(() => {
    if (selected?.kind === 'point' && point) {
      setXDraft(point.x);
      setYDraft(point.y);
    }
  }, [selected?.kind, selected?.name, point?.x, point?.y]);

  const apply = () => {
    if (selected?.kind === 'point') props.onApplyPointExpressions(selected.name, xDraft, yDraft);
  };

  const selectedDelta = selected?.kind === 'point' ? props.snapshot.pointDeltas[selected.name] : undefined;
  const alteredPoints = Object.entries(props.snapshot.pointDeltas);

  const setDelta = (axis: 'x' | 'y', valueText: string) => {
    if (selected?.kind !== 'point') return;
    const value = Number(valueText);
    if (!Number.isFinite(value)) return;
    const current = selectedDelta ?? { x: 0, y: 0 };
    const next = updateDelta(props.snapshot.pointDeltas, selected.name, { ...current, [axis]: value });
    props.onDeltasChange(next, true);
  };

  return (
    <section className="panel-section" aria-labelledby="inspector-heading">
      <div className="panel-heading-row">
        <h2 id="inspector-heading">Inspector</h2>
        <button type="button" className="button button-quiet danger" disabled={props.selection.length === 0} onClick={props.onDeleteSelection}>
          Delete
        </button>
      </div>
      {!selected ? (
        <div className="empty-state">
          <strong>Nothing selected</strong>
          <span>Select a point, line, or curve on the board to inspect its construction.</span>
        </div>
      ) : (
        <div className="inspector-content">
          <div className="inspector-title">{entityLabel(selected)}</div>
          {selected.kind === 'point' && point ? (
            <>
              <label className="field-label expression-label">
                X expression
                <textarea rows={2} value={xDraft} onChange={(event) => setXDraft(event.target.value)} spellCheck={false} />
              </label>
              <label className="field-label expression-label">
                Y expression
                <textarea rows={2} value={yDraft} onChange={(event) => setYDraft(event.target.value)} spellCheck={false} />
              </label>
              <div className="button-row">
                <button type="button" className="button button-primary" onClick={apply}>Apply expressions</button>
                <button type="button" className="button button-quiet" onClick={() => { setXDraft(point.x); setYDraft(point.y); }}>Reset</button>
              </div>
              {props.render.points[selected.name] ? (
                <dl className="detail-list">
                  <div><dt>Final position</dt><dd>{formatMm(props.render.points[selected.name].x)}, {formatMm(props.render.points[selected.name].y)}</dd></div>
                  <div><dt>Layer</dt><dd>{point.layer}</dd></div>
                </dl>
              ) : null}
              <fieldset className="delta-editor">
                <legend>Alteration delta</legend>
                <label>dx mm<input type="number" step="0.1" value={selectedDelta?.x ?? 0} onChange={(event) => setDelta('x', event.target.value)} /></label>
                <label>dy mm<input type="number" step="0.1" value={selectedDelta?.y ?? 0} onChange={(event) => setDelta('y', event.target.value)} /></label>
                <button type="button" className="button button-quiet" disabled={!selectedDelta} onClick={() => props.onDeltasChange(updateDelta(props.snapshot.pointDeltas, selected.name, undefined), true)}>
                  Clear delta
                </button>
              </fieldset>
            </>
          ) : null}

          {selected.kind === 'segment' && props.snapshot.definition.segments[selected.name] ? (
            <dl className="detail-list">
              <div><dt>From</dt><dd>{props.snapshot.definition.segments[selected.name].from}</dd></div>
              <div><dt>To</dt><dd>{props.snapshot.definition.segments[selected.name].to}</dd></div>
              <div><dt>Layer</dt><dd>{props.snapshot.definition.segments[selected.name].layer}</dd></div>
            </dl>
          ) : null}
          {selected.kind === 'curve' && props.snapshot.definition.curves[selected.name] ? (
            <dl className="detail-list">
              <div><dt>Through</dt><dd>{props.snapshot.definition.curves[selected.name].through.join(' -> ')}</dd></div>
              <div><dt>Tension</dt><dd>{props.snapshot.definition.curves[selected.name].tension}</dd></div>
              <div><dt>Layer</dt><dd>{props.snapshot.definition.curves[selected.name].layer}</dd></div>
            </dl>
          ) : null}
        </div>
      )}
      {props.editorError ? <div className="error-text" role="alert">{props.editorError}</div> : null}
      {alteredPoints.length > 0 ? (
        <div className="alteration-list">
          <h3>Alterations</h3>
          {alteredPoints.map(([name, delta]) => (
            <div key={name} className="alteration-row">
              <span>{name}</span>
              <span>{formatMm(delta.x)}, {formatMm(delta.y)}</span>
            </div>
          ))}
        </div>
      ) : null}
    </section>
  );
}
