/**
 * Client for the indexer REST API. The base URL comes from `VITE_API_URL` at
 * build time; without it, requests go to `/api` on the same origin, which the
 * dev server proxies to the indexer (see vite.config.ts).
 */

/** `GET /health`, as served by `src/api/handlers.rs`. */
export interface Health {
  status: string;
  database: string;
  ingestion: string;
  latest_ledger: number | null;
}

/** A request that did not produce the expected response. */
export class ApiRequestError extends Error {
  /** HTTP status, or `null` when the request never got a response. */
  readonly status: number | null;

  constructor(message: string, status: number | null) {
    super(message);
    this.name = 'ApiRequestError';
    this.status = status;
  }
}

export function apiBaseUrl(env: ImportMetaEnv = import.meta.env): string {
  const configured = env.VITE_API_URL?.trim();
  return (configured || '/api').replace(/\/+$/, '');
}

async function getJson(
  path: string,
  signal?: AbortSignal,
  acceptBody: (body: unknown) => boolean = () => false,
): Promise<unknown> {
  const url = `${apiBaseUrl()}${path}`;
  let response: Response;
  try {
    response = await fetch(url, { headers: { Accept: 'application/json' }, signal });
  } catch (cause) {
    if (cause instanceof DOMException && cause.name === 'AbortError') throw cause;
    throw new ApiRequestError(`Cannot reach the indexer API at ${url}`, null);
  }

  const body: unknown = await response.json().catch(() => null);
  if (!response.ok && !acceptBody(body)) {
    // The API answers errors with `{ "error": "...", "code": "..." }`.
    const message =
      isRecord(body) && typeof body.error === 'string'
        ? body.error
        : `The indexer API answered ${response.status} ${response.statusText}`.trim();
    throw new ApiRequestError(message, response.status);
  }
  return body;
}

export async function fetchHealth(signal?: AbortSignal): Promise<Health> {
  // An indexer without its database answers 503 with a normal health body.
  const body = await getJson('/health', signal, isHealthBody);
  if (!isHealthBody(body)) {
    throw new ApiRequestError('The /health response is not in the expected format', null);
  }
  return {
    status: body.status,
    database: body.database,
    ingestion: body.ingestion,
    latest_ledger: typeof body.latest_ledger === 'number' ? body.latest_ledger : null,
  };
}

function isHealthBody(body: unknown): body is Omit<Health, 'latest_ledger'> & { latest_ledger?: number | null } {
  return (
    isRecord(body) &&
    typeof body.status === 'string' &&
    typeof body.database === 'string' &&
    typeof body.ingestion === 'string' &&
    (body.latest_ledger === null || body.latest_ledger === undefined || typeof body.latest_ledger === 'number')
  );
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}
