import { useRef, useState } from 'react';
import type { MeasurementImportResult, MeasurementRegistry, PatternDefinition, SizeChart, UnitSystem } from '../types';
import {
  isDimensionlessMeasurement,
  MeasurementProfile,
  measurementKeysForPattern,
  validateProfile,
} from '../measurements/profiles';
import { exportProfileJson, importProfileJson } from '../measurements/storage';
import { formatLength, parseLength } from '../board/units';

interface ProfilePanelProps {
  definition: PatternDefinition;
  registry: MeasurementRegistry;
  chart: SizeChart;
  profiles: MeasurementProfile[];
  activeProfile: MeasurementProfile;
  units: UnitSystem;
  onSelect(id: string): void;
  onCreate(sizeName: string): void;
  onDelete(): void;
  onUpdate(profile: MeasurementProfile): void;
  onImport(profile: MeasurementProfile): void;
  importMeasurements(xml: string): MeasurementImportResult;
}

function formatMeasurement(value: number, key: string, units: UnitSystem): string {
  if (isDimensionlessMeasurement(key)) return String(value);
  return formatLength(value, units);
}

function parseMeasurement(input: string, key: string, units: UnitSystem): number {
  if (isDimensionlessMeasurement(key)) {
    const value = Number(input.trim());
    if (!Number.isFinite(value) || value <= 0) throw new Error(`Cannot parse ${key}`);
    return value;
  }
  const value = parseLength(input, units);
  if (!Number.isFinite(value) || value <= 0) throw new Error(`Cannot parse ${key}`);
  return value;
}

function MeasurementValueInput({
  measurementKey,
  value,
  units,
  onChange,
}: {
  measurementKey: string;
  value: number | undefined;
  units: UnitSystem;
  onChange(value: number): void;
}) {
  const apply = (text: string) => {
    try {
      onChange(parseMeasurement(text, measurementKey, units));
    } catch {
      // Invalid text remains in the input for correction.
    }
  };
  return (
    <input
      key={`${measurementKey}:${value}:${units}`}
      className="measurement-input"
      defaultValue={value === undefined ? '' : formatMeasurement(value, measurementKey, units)}
      aria-label={`${measurementKey} measurement`}
      onBlur={(event) => apply(event.target.value)}
      onKeyDown={(event) => {
        if (event.key === 'Enter') apply((event.target as HTMLInputElement).value);
      }}
    />
  );
}

export function ProfilePanel(props: ProfilePanelProps) {
  const { activeProfile, definition, units } = props;
  const fileRef = useRef<HTMLInputElement>(null);
  const externalFileRef = useRef<HTMLInputElement>(null);
  const [importReport, setImportReport] = useState<MeasurementImportResult | null>(null);
  const [newKey, setNewKey] = useState('');
  const [createSize, setCreateSize] = useState('12');
  const [newValue, setNewValue] = useState('');
  const [message, setMessage] = useState('');
  const issues = validateProfile(activeProfile, definition, props.registry);
  const keys = measurementKeysForPattern(definition, activeProfile.values);

  const patch = (partial: Partial<MeasurementProfile>) => props.onUpdate({ ...activeProfile, ...partial });
  const setMeasurement = (key: string, value: number) => patch({ values: { ...activeProfile.values, [key]: value } });

  const exportFile = () => {
    const blob = new Blob([exportProfileJson(activeProfile)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = `${activeProfile.name.trim() || 'measurement-profile'}.json`;
    anchor.click();
    URL.revokeObjectURL(url);
  };

  const importFile = async (file: File | undefined) => {
    if (!file) return;
    try {
      if (file.size > 256 * 1024) throw new Error('Measurement profile files must be 256 KiB or smaller');
      const imported = importProfileJson(await file.text());
      if (Object.values(imported.values).some((value) => value <= 0)) {
        throw new Error('Invalid profile JSON: measurements must be positive');
      }
      props.onImport(imported);
      setMessage('');
    } catch (error) {
      setMessage(error instanceof Error ? error.message : String(error));
    }
    if (fileRef.current) fileRef.current.value = '';
  };

  // External measurement-file import (#46): parse through the kernel, create
  // a new profile from the canonical millimetre values, and surface the
  // deterministic unsupported report plus validation warnings. Personal
  // metadata never reaches the client — the kernel strips it structurally.
  const importMeasurementFile = async (file: File | undefined) => {
    if (!file) return;
    setImportReport(null);
    try {
      if (file.size > 256 * 1024) throw new Error('Measurement files must be 256 KiB or smaller');
      const result = props.importMeasurements(await file.text());
      const count = Object.keys(result.valuesMm).length;
      if (count === 0) {
        throw new Error('No measurements could be imported — every entry is listed in the unsupported report');
      }
      const profile: MeasurementProfile = {
        id: `profile-imported-${Date.now()}`,
        name: 'Imported measurements',
        values: { ...result.valuesMm },
      };
      props.onImport(profile);
      setImportReport(result);
      setMessage('');
    } catch (error) {
      setMessage(error instanceof Error ? error.message : String(error));
    }
    if (externalFileRef.current) externalFileRef.current.value = '';
  };

  const addMeasurement = () => {
    const key = newKey.trim();
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(key)) {
      setMessage('Measurement keys must start with a letter or underscore and contain only letters, numbers, and underscores');
      return;
    }
    try {
      setMeasurement(key, parseMeasurement(newValue, key, units));
      setNewKey('');
      setNewValue('');
      setMessage('');
    } catch {
      setMessage('Enter a valid initial measurement value');
    }
  };

  return (
    <section className="panel-section" aria-labelledby="measurements-heading">
      <div className="panel-heading-row">
        <h2 id="measurements-heading">Measurements</h2>
        <span className="profile-create">
          <select
            aria-label="Size for new profile"
            value={createSize}
            onChange={(event) => setCreateSize(event.target.value)}
          >
            {props.chart.sizes.map((size) => (
              <option key={size.name} value={size.name}>Size {size.name}</option>
            ))}
          </select>
          <button type="button" className="button button-quiet" onClick={() => props.onCreate(createSize)}>New</button>
        </span>
      </div>
      <label className="field-label">
        Profile
        <select value={activeProfile.id} onChange={(event) => props.onSelect(event.target.value)}>
          {props.profiles.map((profile) => (
            <option key={profile.id} value={profile.id}>{profile.name}</option>
          ))}
        </select>
      </label>
      <div className="button-row">
        <button type="button" className="button button-quiet" disabled={props.profiles.length <= 1} onClick={props.onDelete}>Delete</button>
        <button type="button" className="button button-quiet" onClick={exportFile}>Export</button>
        <button type="button" className="button button-quiet" onClick={() => fileRef.current?.click()}>Import</button>
        <input ref={fileRef} type="file" accept="application/json,.json" hidden onChange={(event) => void importFile(event.target.files?.[0])} />
        <button type="button" className="button button-quiet" onClick={() => externalFileRef.current?.click()}>Import measurements file</button>
        <input ref={externalFileRef} type="file" accept=".vit,.xml,text/xml" hidden onChange={(event) => void importMeasurementFile(event.target.files?.[0])} />
      </div>
      <label className="field-label">
        Name
        <input value={activeProfile.name} onChange={(event) => patch({ name: event.target.value })} />
      </label>

      <div className="measurement-list">
        {keys.map((key) => {
          const parameter = definition.parameters[key];
          const entry = props.registry.entries.find((candidate) => candidate.key === key);
          const dimensionless = isDimensionlessMeasurement(key);
          return (
            <div key={key} className="measurement-row">
              <span title={entry ? entry.instruction : dimensionless ? 'Dimensionless size selector' : `${key} in canonical millimetres`}>
                {entry ? entry.name : key}
                {dimensionless ? <small> size</small> : null}
                {entry && !entry.bodyData ? <small className="measurement-nonbody" title="Garment or grading preference, not a body measurement"> pref</small> : null}
              </span>
              <MeasurementValueInput measurementKey={key} value={activeProfile.values[key]} units={units} onChange={(value) => setMeasurement(key, value)} />
              {parameter ? null : <small className="warning-text">unused</small>}
            </div>
          );
        })}
      </div>

      <details className="add-measurement">
        <summary>Add measurement</summary>
        <input placeholder="key" value={newKey} onChange={(event) => setNewKey(event.target.value)} />
        <div className="button-row">
          <input placeholder={isDimensionlessMeasurement(newKey.trim()) ? 'value' : units === 'metric' ? 'cm' : 'inches'} value={newValue} onChange={(event) => setNewValue(event.target.value)} />
          <button type="button" className="button button-quiet" onClick={addMeasurement}>Add</button>
        </div>
      </details>

      {message ? <div className="error-text" role="alert">{message}</div> : null}
      {importReport ? (
        <div className="panel-note" role="status" aria-label="measurement import report">
          <p>
            Imported {Object.keys(importReport.valuesMm).length} of {importReport.entriesExamined} measurements
            into a new profile. Personal metadata in the file is stripped at import and never stored.
          </p>
          {importReport.warnings.map((issue) => (
            <p key={`warning-${issue.key}`} className="error-text">{issue.message}</p>
          ))}
          {importReport.unsupported.length > 0 ? (
            <details open>
              <summary>Unsupported entries ({importReport.unsupported.length}) — reported, never silently dropped</summary>
              <ul>
                {importReport.unsupported.map((entry, index) => (
                  <li key={`${entry.name}-${index}`}><code>{entry.name}</code>: {entry.reason}</li>
                ))}
              </ul>
            </details>
          ) : null}
        </div>
      ) : null}
      {issues.length > 0 ? (
        <div className="validation-list" aria-label="Measurement validation">
          {issues.map((issue, index) => (
            <div key={`${issue.key}:${index}`} className={issue.severity === 'error' ? 'error-text' : 'warning-text'}>
              {issue.severity === 'error' ? 'Error' : 'Warning'}: {issue.message}
            </div>
          ))}
        </div>
      ) : null}
    </section>
  );
}
