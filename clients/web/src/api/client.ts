import type { PatternDefinition, Vec2 } from '../types';

export interface ServerPatternReference {
  id: number;
  ownerUserId?: number | null;
  status: string;
}

export interface PatternResponse extends ServerPatternReference {
  ownerUserId: number | null;
  authorUserId: number;
  name: string;
  definition: PatternDefinition;
  rejectReason: string | null;
  submittedAt: string | null;
  reviewedAt: string | null;
  reviewedByUserId: number | null;
  createdAt: string;
  updatedAt: string;
}

export interface MeResponse {
  id: number;
  issuer: string;
  subject: string;
  isAdmin: boolean;
}

export interface ProposalResponse {
  id: number;
  patternId: number;
  proposerUserId: number;
  definition: PatternDefinition;
  status: string;
  rejectReason: string | null;
  createdAt: string;
  reviewedAt: string | null;
  reviewedByUserId: number | null;
}

export interface ServerDeltaReference {
  stale: boolean;
}

export interface DeltaResponse extends ServerDeltaReference {
  id: number;
  patternId: number;
  pointDeltas: Record<string, Vec2>;
  baseUpdatedAt: string;
  createdAt: string;
  updatedAt: string;
}

export class ApiError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

export interface DaisyApiClient {
  me(): Promise<MeResponse>;
  listPatterns(): Promise<PatternResponse[]>;
  getPattern(id: number): Promise<PatternResponse>;
  createPattern(definition: PatternDefinition): Promise<PatternResponse>;
  updatePattern(id: number, definition: PatternDefinition): Promise<PatternResponse>;
  deletePattern(id: number): Promise<void>;
  submitPattern(id: number): Promise<PatternResponse>;
  rescindPattern(id: number): Promise<PatternResponse>;
  createProposal(id: number, definition: PatternDefinition): Promise<ProposalResponse>;
  listSubmissionQueue(): Promise<PatternResponse[]>;
  approveSubmission(id: number): Promise<PatternResponse>;
  rejectSubmission(id: number, reason: string): Promise<PatternResponse>;
  listProposalQueue(): Promise<ProposalResponse[]>;
  approveProposal(id: number): Promise<ProposalResponse>;
  rejectProposal(id: number, reason: string): Promise<ProposalResponse>;
  getPatternDelta(id: number): Promise<DeltaResponse | null>;
  putPatternDelta(id: number, pointDeltas: Record<string, Vec2>): Promise<DeltaResponse>;
  deletePatternDelta(id: number): Promise<void>;
}

function normalizeBaseUrl(baseUrl: string): string {
  if (!baseUrl.trim()) throw new Error('Daisy API URL is not configured');
  return baseUrl.replace(/\/+$/, '');
}

function isLoopbackHostname(hostname: string): boolean {
  return hostname === 'localhost' || hostname === '127.0.0.1' || hostname === '::1' || hostname === '[::1]';
}

export function validateApiBaseUrl(baseUrl: string): void {
  let url: URL;
  try {
    url = new URL(baseUrl);
  } catch {
    throw new Error('Daisy API URL is not a valid absolute URL');
  }
  if (url.username || url.password) throw new Error('Daisy API URL must not contain credentials');
  if (url.search || url.hash) throw new Error('Daisy API URL must not contain a query or fragment');
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && isLoopbackHostname(url.hostname))) {
    throw new Error('Daisy API URL must use HTTPS outside loopback development');
  }
}

async function errorMessage(response: Response): Promise<string> {
  try {
    const body = (await response.json()) as unknown;
    if (typeof body === 'object' && body !== null) {
      const record = body as Record<string, unknown>;
      if (typeof record.error === 'string') return record.error;
      if (typeof record.message === 'string') return record.message;
    }
  } catch {
    // Fall through to status text.
  }
  return response.statusText || `HTTP ${response.status}`;
}

/**
 * Authenticated API client. The bearer token is attached only when the request
 * origin is exactly the configured Daisy API origin; it is never sent to a
 * third-party or logged.
 */
export function createApiClient(baseUrlInput: string, getAccessToken: () => Promise<string | null>): DaisyApiClient {
  const baseUrl = normalizeBaseUrl(baseUrlInput);
  validateApiBaseUrl(baseUrl);
  const apiOrigin = new URL(baseUrl, window.location.origin).origin;

  async function request<T>(path: string, init: RequestInit = {}, expectEmpty = false): Promise<T> {
    const url = new URL(`${baseUrl}${path}`, window.location.origin);
    const headers = new Headers(init.headers);
    if (init.body !== undefined && !headers.has('content-type')) headers.set('content-type', 'application/json');
    if (url.origin === apiOrigin) {
      const token = await getAccessToken();
      if (!token) throw new ApiError(401, 'Sign in is required');
      headers.set('authorization', `Bearer ${token}`);
    }
    const controller = new AbortController();
    const timeout = window.setTimeout(() => controller.abort(), 10_000);
    let response: Response;
    try {
      response = await fetch(url, { ...init, headers, signal: controller.signal });
    } catch (error) {
      if (error instanceof DOMException && error.name === 'AbortError') throw new ApiError(408, 'Daisy API request timed out');
      throw error;
    } finally {
      window.clearTimeout(timeout);
    }
    if (!response.ok) throw new ApiError(response.status, await errorMessage(response));
    if (expectEmpty || response.status === 204) return undefined as T;
    return (await response.json()) as T;
  }

  return {
    me: () => request<MeResponse>('/auth/me'),
    listPatterns: () => request<PatternResponse[]>('/patterns'),
    getPattern: (id) => request<PatternResponse>(`/patterns/${id}`),
    createPattern: (definition) => request<PatternResponse>('/patterns', { method: 'POST', body: JSON.stringify({ definition }) }),
    updatePattern: (id, definition) =>
      request<PatternResponse>(`/patterns/${id}`, { method: 'PATCH', body: JSON.stringify({ definition }) }),
    deletePattern: (id) => request<void>(`/patterns/${id}`, { method: 'DELETE' }, true),
    submitPattern: (id) => request<PatternResponse>(`/patterns/${id}/submit`, { method: 'POST' }),
    rescindPattern: (id) => request<PatternResponse>(`/patterns/${id}/rescind`, { method: 'POST' }),
    createProposal: (id, definition) =>
      request<ProposalResponse>(`/patterns/${id}/proposals`, { method: 'POST', body: JSON.stringify({ definition }) }),
    listSubmissionQueue: () => request<PatternResponse[]>('/admin/submissions'),
    approveSubmission: (id) => request<PatternResponse>(`/admin/submissions/${id}/approve`, { method: 'POST' }),
    rejectSubmission: (id, reason) =>
      request<PatternResponse>(`/admin/submissions/${id}/reject`, { method: 'POST', body: JSON.stringify({ reason }) }),
    listProposalQueue: () => request<ProposalResponse[]>('/admin/proposals'),
    approveProposal: (id) => request<ProposalResponse>(`/admin/proposals/${id}/approve`, { method: 'POST' }),
    rejectProposal: (id, reason) =>
      request<ProposalResponse>(`/admin/proposals/${id}/reject`, { method: 'POST', body: JSON.stringify({ reason }) }),
    getPatternDelta: async (id) => {
      try {
        return await request<DeltaResponse>(`/patterns/${id}/delta`);
      } catch (error) {
        if (error instanceof ApiError && error.status === 404) return null;
        throw error;
      }
    },
    putPatternDelta: (id, pointDeltas) =>
      request<DeltaResponse>(`/patterns/${id}/delta`, { method: 'PUT', body: JSON.stringify({ pointDeltas }) }),
    deletePatternDelta: (id) => request<void>(`/patterns/${id}/delta`, { method: 'DELETE' }, true),
  };
}
