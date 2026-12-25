import { afterEach, describe, expect, it, vi } from 'vitest';
import { createApiClient } from './client';
import { createBlankPattern } from '../board/editing';

describe('authenticated API client', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('attaches bearer tokens only for the configured API origin', async () => {
    const calls: Array<{ url: string; authorization: string | null }> = [];
    vi.stubGlobal('fetch', vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      const request = input instanceof Request ? input : null;
      calls.push({ url, authorization: request?.headers.get('authorization') ?? null });
      return new Response(JSON.stringify([]), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const client = createApiClient('http://127.0.0.1:3000', async () => 'secret-token');
    await client.listPatterns();
    expect(calls[0].url).toBe('http://127.0.0.1:3000/patterns');
  });

  it('sets an abort signal for bounded API requests', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify([]), { status: 200 })));
    const client = createApiClient('http://127.0.0.1:3000', async () => 'token');
    await client.listPatterns();
    const init = vi.mocked(fetch).mock.calls[0][1];
    expect(init?.signal).toBeInstanceOf(AbortSignal);
  });

  it('creates, updates, reads, and deletes private patterns', async () => {
    const seen: Array<{ method: string; url: string; body: string | null; authorization: string | null }> = [];
    vi.stubGlobal('fetch', vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const headers = new Headers(init?.headers);
      seen.push({ method: init?.method ?? 'GET', url: String(input), body: typeof init?.body === 'string' ? init.body : null, authorization: headers.get('authorization') });
      if ((init?.method ?? 'GET') === 'DELETE') return new Response(null, { status: 204 });
      return new Response(JSON.stringify({ id: 7 }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const client = createApiClient('http://127.0.0.1:3000', async () => 'token');
    const definition = createBlankPattern();
    await client.createPattern(definition);
    await client.updatePattern(7, definition);
    await client.getPattern(7);
    await client.deletePattern(7);
    expect(seen.map((call) => call.method)).toEqual(['POST', 'PATCH', 'GET', 'DELETE']);
    expect(seen.every((call) => call.authorization === 'Bearer token')).toBe(true);
    expect(seen[0].body).toContain('Untitled pattern');
  });


  it('serializes lifecycle, proposal, admin review, and delta requests', async () => {
    const seen: Array<{ method: string; url: string; body: string | null }> = [];
    vi.stubGlobal('fetch', vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      seen.push({ method: init?.method ?? 'GET', url: String(input), body: typeof init?.body === 'string' ? init.body : null });
      if ((init?.method ?? 'GET') === 'DELETE') return new Response(null, { status: 204 });
      if (String(input).endsWith('/submissions') || String(input).endsWith('/proposals')) {
        return new Response(JSON.stringify([]), { status: 200, headers: { 'content-type': 'application/json' } });
      }
      return new Response(JSON.stringify({ id: 7 }), { status: 200, headers: { 'content-type': 'application/json' } });
    }));
    const client = createApiClient('http://127.0.0.1:3000', async () => 'token');
    const definition = createBlankPattern();
    await client.submitPattern(7);
    await client.rescindPattern(7);
    await client.createProposal(7, definition);
    await client.listSubmissionQueue();
    await client.approveSubmission(7);
    await client.rejectSubmission(7, 'not ready');
    await client.listProposalQueue();
    await client.approveProposal(11);
    await client.rejectProposal(11, 'not an improvement');
    await client.getPatternDelta(7);
    await client.putPatternDelta(7, { 'CB Waist': { x: 2, y: -1 } });
    await client.deletePatternDelta(7);

    expect(seen.map((call) => `${call.method} ${call.url.replace('http://127.0.0.1:3000', '')}`)).toEqual([
      'POST /patterns/7/submit',
      'POST /patterns/7/rescind',
      'POST /patterns/7/proposals',
      'GET /admin/submissions',
      'POST /admin/submissions/7/approve',
      'POST /admin/submissions/7/reject',
      'GET /admin/proposals',
      'POST /admin/proposals/11/approve',
      'POST /admin/proposals/11/reject',
      'GET /patterns/7/delta',
      'PUT /patterns/7/delta',
      'DELETE /patterns/7/delta',
    ]);
    expect(seen[5].body).toBe(JSON.stringify({ reason: 'not ready' }));
    expect(seen[8].body).toBe(JSON.stringify({ reason: 'not an improvement' }));
    expect(seen[10].body).toBe(JSON.stringify({ pointDeltas: { 'CB Waist': { x: 2, y: -1 } } }));
  });

  it('treats a missing alteration overlay as empty but preserves other delta errors', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ error: 'alteration overlay not found' }), { status: 404 })));
    const client = createApiClient('http://127.0.0.1:3000', async () => 'token');
    await expect(client.getPatternDelta(7)).resolves.toBeNull();

    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ error: 'validation failed' }), { status: 409 })));
    await expect(client.getPatternDelta(7)).rejects.toThrow('validation failed');
  });

  it('turns aborted slow requests into controlled timeout errors', async () => {
    vi.useFakeTimers();
    vi.stubGlobal('fetch', vi.fn((_input: RequestInfo | URL, init?: RequestInit) => new Promise((_resolve, reject) => {
      init?.signal?.addEventListener('abort', () => reject(new DOMException('aborted', 'AbortError')));
    })));
    const client = createApiClient('http://127.0.0.1:3000', async () => 'token');
    const pending = client.listPatterns();
    const assertion = expect(pending).rejects.toThrow(/timed out/i);
    await vi.advanceTimersByTimeAsync(10_000);
    await assertion;
    vi.useRealTimers();
  });

  it('rejects credentialed, malformed, and non-loopback plain-HTTP API URLs', () => {
    expect(() => createApiClient('http://api.example.com', async () => null)).toThrow(/https/i);
    expect(() => createApiClient('https://user:password@api.example.com', async () => null)).toThrow(/credentials/i);
    expect(() => createApiClient('https://api.example.com/api?token=fixture', async () => null)).toThrow(/query|fragment/i);
    expect(() => createApiClient('not a url', async () => null)).toThrow(/valid absolute url/i);
  });

  it('surfaces backend error messages and missing sign-in', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ error: 'validation failed' }), { status: 422 })));
    const client = createApiClient('http://127.0.0.1:3000', async () => 'token');
    await expect(client.listPatterns()).rejects.toThrow('validation failed');
    const unauthenticated = createApiClient('http://127.0.0.1:3000', async () => null);
    await expect(unauthenticated.listPatterns()).rejects.toThrow(/sign in/i);
  });
});
