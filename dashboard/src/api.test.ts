import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiRequestError, apiBaseUrl, fetchHealth } from './api';

function respond(status: number, body: unknown) {
  return vi.fn().mockResolvedValue(
    new Response(typeof body === 'string' ? body : JSON.stringify(body), {
      status,
      headers: { 'Content-Type': 'application/json' },
    }),
  );
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
});

describe('apiBaseUrl', () => {
  it('uses VITE_API_URL without a trailing slash', () => {
    expect(apiBaseUrl({ VITE_API_URL: 'https://indexer.example.com/' } as ImportMetaEnv)).toBe(
      'https://indexer.example.com',
    );
  });

  it('falls back to the /api dev proxy when VITE_API_URL is unset or blank', () => {
    expect(apiBaseUrl({} as ImportMetaEnv)).toBe('/api');
    expect(apiBaseUrl({ VITE_API_URL: '  ' } as ImportMetaEnv)).toBe('/api');
  });
});

describe('fetchHealth', () => {
  it('requests /health under VITE_API_URL and returns the body', async () => {
    vi.stubEnv('VITE_API_URL', 'http://localhost:3000');
    const fetchMock = respond(200, {
      status: 'ok',
      database: 'connected',
      ingestion: 'idle',
      latest_ledger: 51234,
    });
    vi.stubGlobal('fetch', fetchMock);

    await expect(fetchHealth()).resolves.toEqual({
      status: 'ok',
      database: 'connected',
      ingestion: 'idle',
      latest_ledger: 51234,
    });
    expect(fetchMock).toHaveBeenCalledWith('http://localhost:3000/health', expect.any(Object));
  });

  it('treats a missing latest_ledger as null', async () => {
    vi.stubGlobal('fetch', respond(200, { status: 'ok', database: 'connected', ingestion: 'idle' }));
    await expect(fetchHealth()).resolves.toMatchObject({ latest_ledger: null });
  });

  it('returns the health body of a 503 when the database is unavailable', async () => {
    const body = { status: 'unavailable', database: 'unavailable', ingestion: 'stalled', latest_ledger: null };
    vi.stubGlobal('fetch', respond(503, body));
    await expect(fetchHealth()).resolves.toEqual(body);
  });

  it('surfaces the API error message', async () => {
    vi.stubGlobal(
      'fetch',
      respond(500, { error: 'An internal server error occurred', code: 'internal_error' }),
    );
    const error = await fetchHealth().catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiRequestError);
    expect(error).toMatchObject({ message: 'An internal server error occurred', status: 500 });
  });

  it('reports an unreachable API with the URL it tried', async () => {
    vi.stubEnv('VITE_API_URL', 'http://localhost:3000');
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')));
    await expect(fetchHealth()).rejects.toMatchObject({
      message: 'Cannot reach the indexer API at http://localhost:3000/health',
      status: null,
    });
  });

  it('rejects a body that is not a health response', async () => {
    vi.stubGlobal('fetch', respond(200, '<!doctype html><html></html>'));
    await expect(fetchHealth()).rejects.toBeInstanceOf(ApiRequestError);
  });
});
