import type { PatternDefinition, Vec2 } from '../types';

export interface WorkbenchSnapshot {
  definition: PatternDefinition;
  pointDeltas: Record<string, Vec2>;
}

export function createWorkbenchSnapshot(definition: PatternDefinition): WorkbenchSnapshot {
  return { definition, pointDeltas: {} };
}
