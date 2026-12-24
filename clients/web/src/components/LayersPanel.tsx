import { useState } from 'react';
import type { WorkbenchSnapshot } from '../app/state';
import { addLayer, renameLayer, setLayerVisibility } from '../board/editing';

interface LayersPanelProps {
  snapshot: WorkbenchSnapshot;
  activeLayer: string;
  onActiveLayerChange(layerId: string): void;
  onCommit(snapshot: WorkbenchSnapshot): void;
}

export function LayersPanel({ snapshot, activeLayer, onActiveLayerChange, onCommit }: LayersPanelProps) {
  const [newLayerName, setNewLayerName] = useState('');
  const [error, setError] = useState<string | null>(null);

  const commitSafely = (operation: () => WorkbenchSnapshot) => {
    try {
      onCommit(operation());
      setError(null);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };

  const add = () => {
    commitSafely(() => ({ ...snapshot, definition: addLayer(snapshot.definition, newLayerName) }));
    setNewLayerName('');
  };

  return (
    <section className="panel-section" aria-labelledby="layers-heading">
      <h2 id="layers-heading">Layers</h2>
      <div className="layer-list">
        {snapshot.definition.layers.map((layer) => (
          <div key={layer.id} className="layer-row">
            <label className="layer-visibility" title="Show or hide layer">
              <input
                aria-label="Show or hide layer"
                type="checkbox"
                checked={layer.visible ?? true}
                onChange={(event) => commitSafely(() => ({ ...snapshot, definition: setLayerVisibility(snapshot.definition, layer.id, event.target.checked) }))}
              />
            </label>
            <label className="layer-active" title="Draw new geometry on this layer">
              <input aria-label="Draw new geometry on this layer" type="radio" name="active-layer" checked={activeLayer === layer.id} onChange={() => onActiveLayerChange(layer.id)} />
            </label>
            <input
              className="layer-name"
              defaultValue={layer.id}
              key={layer.id}
              aria-label={`${layer.id} layer name`}
              onBlur={(event) => {
                const nextId = event.target.value;
                if (nextId !== layer.id) {
                  commitSafely(() => ({ ...snapshot, definition: renameLayer(snapshot.definition, layer.id, nextId) }));
                  if (activeLayer === layer.id) onActiveLayerChange(nextId.trim() || layer.id);
                }
              }}
            />
          </div>
        ))}
      </div>
      <div className="button-row layer-add-row">
        <input placeholder="New layer" value={newLayerName} onChange={(event) => setNewLayerName(event.target.value)} />
        <button type="button" className="button button-quiet" onClick={add}>Add</button>
      </div>
      {error ? <div className="error-text" role="alert">{error}</div> : null}
    </section>
  );
}
