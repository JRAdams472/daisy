import type { ClothMeshOptions } from '../types/generated/ClothMeshOptions';
import type { DrapeOptions } from '../types/generated/DrapeOptions';
import type { EvaluationOptions } from '../types/generated/EvaluationOptions';
import type { PatternDefinition } from '../types/generated/PatternDefinition';
import type { PreviewOptions } from '../types/generated/PreviewOptions';

/** Deterministic JSON serialization with sorted object keys. Input objects
 * arrive from different construction paths, so insertion order alone is not
 * a safe cache identity. */
export function canonicalJson(value: unknown): string {
  if (value === null || typeof value !== 'object') {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return `[${value.map((entry) => canonicalJson(entry)).join(',')}]`;
  }
  const record = value as Record<string, unknown>;
  const keys = Object.keys(record).sort();
  const parts = keys
    .filter((key) => record[key] !== undefined)
    .map((key) => `${JSON.stringify(key)}:${canonicalJson(record[key])}`);
  return `{${parts.join(',')}}`;
}

/** Small deterministic string hash (FNV-1a 32-bit, hex). Cache keys are
 * in-memory identity only; they are never persisted or transmitted, so a
 * non-cryptographic hash is sufficient and keeps keys short. */
export function fnv1aHex(input: string): string {
  let hash = 0x811c9dc5;
  for (let index = 0; index < input.length; index += 1) {
    hash ^= input.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, '0');
}

export interface FastPreviewIdentity {
  pattern: PatternDefinition;
  evaluation: EvaluationOptions;
  preview: PreviewOptions;
}

export interface AccurateJobIdentity {
  pattern: PatternDefinition;
  evaluation: EvaluationOptions;
  cloth: ClothMeshOptions;
  drape: DrapeOptions;
}

/** Canonical serialization of every input ADR 0004 requires for accurate
 * drape cache identity: pattern revision (full pattern content), measurement
 * profile (evaluation overrides), mesh resolution (cloth options), and
 * solver/fabric settings (drape options). Stored in cache entries and
 * verified on hit so a hash collision can never serve wrong geometry. */
export function accurateCanonicalInput(identity: AccurateJobIdentity): string {
  return canonicalJson({
    pattern: identity.pattern,
    evaluation: identity.evaluation,
    cloth: identity.cloth,
    drape: identity.drape,
  });
}

export function accurateCacheKey(identity: AccurateJobIdentity): string {
  return fnv1aHex(accurateCanonicalInput(identity));
}

export function fastPreviewKey(identity: FastPreviewIdentity): string {
  return fnv1aHex(
    canonicalJson({
      pattern: identity.pattern,
      evaluation: identity.evaluation,
      preview: identity.preview,
    }),
  );
}
