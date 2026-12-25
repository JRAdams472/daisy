import { describe, expect, it } from 'vitest';
import { createBlankPattern } from '../board/editing';
import {
  createProjectEnvelope,
  loadAutosaveProject,
  parseProjectEnvelope,
  saveAutosaveProject,
  serializeProjectEnvelope,
} from './envelope';

describe('project envelopes', () => {
  it('round-trips pattern, units, alterations, and server linkage', () => {
    const envelope = createProjectEnvelope({
      pattern: createBlankPattern('Fixture project'),
      pointDeltas: { P1: { x: 2.5, y: -1 } },
      activeProfileId: 'profile-test',
      units: 'imperial',
      serverPatternId: 42,
    });
    expect(parseProjectEnvelope(serializeProjectEnvelope(envelope))).toMatchObject({
      kind: 'daisy-project',
      version: 1,
      activeProfileId: 'profile-test',
      units: 'imperial',
      serverPatternId: 42,
      pointDeltas: { P1: { x: 2.5, y: -1 } },
    });
  });

  it('round-trips canonical server and alteration linkage metadata', () => {
    const envelope = createProjectEnvelope({
      pattern: createBlankPattern('Canonical fixture'),
      serverPattern: { id: 42, ownerUserId: null, status: 'approved' },
      serverDelta: { stale: true },
    });
    expect(parseProjectEnvelope(serializeProjectEnvelope(envelope))).toMatchObject({
      serverPatternId: 42,
      serverPattern: { id: 42, ownerUserId: null, status: 'approved' },
      serverDelta: { stale: true },
    });
  });

  it('rejects malformed server linkage metadata with controlled errors', () => {
    const valid = JSON.parse(serializeProjectEnvelope(createProjectEnvelope({ pattern: createBlankPattern() }))) as Record<string, unknown>;
    expect(() => parseProjectEnvelope(JSON.stringify({ ...valid, serverPattern: { id: '42', status: 'approved' } }))).toThrow(/server pattern linkage/i);
    expect(() => parseProjectEnvelope(JSON.stringify({ ...valid, serverDelta: { stale: 'yes' } }))).toThrow(/server alteration linkage/i);
  });

  it('autosaves to local storage', () => {
    const envelope = createProjectEnvelope({ pattern: createBlankPattern() });
    saveAutosaveProject(envelope);
    expect(loadAutosaveProject()?.pattern.meta.name).toBe('Untitled pattern');
  });

  it('rejects malformed files with controlled errors', () => {
    expect(() => parseProjectEnvelope('not json')).toThrow(/invalid project file/i);
    expect(() => parseProjectEnvelope('{"kind":"other"}')).toThrow(/not a Daisy project/i);
    expect(() => parseProjectEnvelope(JSON.stringify({ kind: 'daisy-project', version: 99 }))).toThrow(/unsupported/i);
  });
});
