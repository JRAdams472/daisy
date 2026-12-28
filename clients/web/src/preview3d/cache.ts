import type { DrapeWorkResponse } from '../types/generated/DrapeWorkResponse';

export interface CachedAccurateResult {
  key: string;
  canonicalInput: string;
  response: DrapeWorkResponse;
  cachedAt: number;
  approximateBytes: number;
}

function approximateResponseBytes(response: DrapeWorkResponse): number {
  let bytes = 0;
  for (const instance of response.artifact.instances) {
    // 3 f64 per vertex, 3 u32 indices per triangle, 2 f64 per uv.
    bytes += instance.positionsMm.length * 24;
    bytes += instance.triangles.length * 12;
    bytes += instance.uvsMm.length * 16;
  }
  bytes += response.state.positionsMm.length * 24;
  bytes += response.state.velocitiesMmPerS.length * 24;
  return bytes;
}

/** Bounded in-memory LRU cache for accurate drape results. Memory bounds are
 * part of the N10 contract: cached meshes are large, so both entry count and
 * total approximate bytes are capped, and the cache is never persisted to
 * browser storage (measurement-derived geometry must not leak across
 * sessions). */
export class AccurateResultCache {
  private entries = new Map<string, CachedAccurateResult>();
  private totalBytes = 0;

  constructor(
    readonly maxEntries: number = 4,
    readonly maxBytes: number = 48 * 1024 * 1024,
  ) {}

  get size(): number {
    return this.entries.size;
  }

  get bytes(): number {
    return this.totalBytes;
  }

  /** Lookup by hash key, verified against the full canonical input. Keys are
   * 32-bit FNV hashes, so a collision is theoretically possible; verifying
   * the canonical input on hit means a collision degrades to a recompute
   * (a cache miss) and can never serve geometry built from different
   * inputs. */
  get(key: string, canonicalInput: string): CachedAccurateResult | undefined {
    const entry = this.entries.get(key);
    if (!entry) return undefined;
    if (entry.canonicalInput !== canonicalInput) return undefined;
    // LRU refresh: reinsert at the end.
    this.entries.delete(key);
    this.entries.set(key, entry);
    return entry;
  }

  has(key: string): boolean {
    return this.entries.has(key);
  }

  put(
    key: string,
    canonicalInput: string,
    response: DrapeWorkResponse,
    now: number = Date.now(),
  ): CachedAccurateResult {
    if (this.entries.has(key)) {
      this.totalBytes -= this.entries.get(key)!.approximateBytes;
      this.entries.delete(key);
    }
    const entry: CachedAccurateResult = {
      key,
      canonicalInput,
      response,
      cachedAt: now,
      approximateBytes: approximateResponseBytes(response),
    };
    this.entries.set(key, entry);
    this.totalBytes += entry.approximateBytes;
    this.evictOverflow();
    return entry;
  }

  private evictOverflow(): void {
    while (
      this.entries.size > this.maxEntries ||
      (this.totalBytes > this.maxBytes && this.entries.size > 0)
    ) {
      const oldestKey = this.entries.keys().next().value;
      if (oldestKey === undefined) break;
      const oldest = this.entries.get(oldestKey)!;
      this.totalBytes -= oldest.approximateBytes;
      this.entries.delete(oldestKey);
    }
  }

  clear(): void {
    this.entries.clear();
    this.totalBytes = 0;
  }
}
