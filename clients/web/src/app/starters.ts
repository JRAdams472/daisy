import type { PatternDefinition } from '../types';

export interface StarterPatternInfo {
  id: 'skirt' | 'bodice' | 'trouser';
  label: string;
  description: string;
}

export const STARTER_PATTERNS: StarterPatternInfo[] = [
  { id: 'skirt', label: 'Skirt block', description: 'Two-piece skirt with darts and production markings' },
  { id: 'bodice', label: 'Bodice block', description: 'Back and front bodice with bust and waist shaping' },
  { id: 'trouser', label: 'Trouser block', description: 'Front and back trouser legs with crease and hem references' },
];

const cache = new Map<string, Promise<PatternDefinition>>();

export function fetchStarterPattern(id: StarterPatternInfo['id']): Promise<PatternDefinition> {
  let pending = cache.get(id);
  if (!pending) {
    pending = fetch(`/patterns/${id}.json`).then(async (response) => {
      if (!response.ok) throw new Error(`Could not load the bundled ${id} pattern`);
      return (await response.json()) as PatternDefinition;
    });
    cache.set(id, pending);
  }
  return pending;
}

export function clearStarterPatternCache() {
  cache.clear();
}
