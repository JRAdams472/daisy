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
