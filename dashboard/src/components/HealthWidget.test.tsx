import { afterEach, describe, expect, it, vi } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { App } from '../App';
import { toneOf } from './HealthWidget';

const healthy = { status: 'ok', database: 'connected', ingestion: 'idle', latest_ledger: 1234567 };

function jsonResponse(status: number, body: unknown) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

/** A fetch whose responses the test releases one at a time. */
function controllableFetch() {
  const pending: Array<(response: Response) => void> = [];
  const fetchMock = vi.fn(
    () => new Promise<Response>((resolve) => pending.push(resolve)),
  );
  return { fetchMock, respond: (response: Response) => pending.shift()!(response) };
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('HealthWidget', () => {
  it('shows a loading state, then the live health data', async () => {
    const { fetchMock, respond } = controllableFetch();
    vi.stubGlobal('fetch', fetchMock);
    render(<App />);

    expect(screen.getByTestId('health-loading')).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Indexer health' })).toHaveAttribute('aria-busy', 'true');
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();

    respond(jsonResponse(200, healthy));

    const status = await screen.findByText('Status');
    const list = status.closest('dl')!;
    expect(within(list).getByText('ok')).toHaveAttribute('data-tone', 'good');
    expect(within(list).getByText('connected')).toHaveAttribute('data-tone', 'good');
    expect(within(list).getByText('idle')).toHaveAttribute('data-tone', 'warn');
    expect(within(list).getByText('1,234,567')).toBeInTheDocument();
    expect(screen.queryByTestId('health-loading')).not.toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledWith('/api/health', expect.any(Object));
  });

  it('says when no ledger has been indexed yet', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(jsonResponse(200, { ...healthy, latest_ledger: null })));
    render(<App />);
    expect(await screen.findByText('none yet')).toBeInTheDocument();
  });

  it('shows an error state distinct from loading, and recovers on refresh', async () => {
    const { fetchMock, respond } = controllableFetch();
    vi.stubGlobal('fetch', fetchMock);
    render(<App />);

    respond(jsonResponse(500, { error: 'An internal server error occurred', code: 'internal_error' }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Cannot load indexer health');
    expect(alert).toHaveTextContent('An internal server error occurred');
    expect(screen.queryByTestId('health-loading')).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    expect(screen.getByTestId('health-loading')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Refresh' })).toBeDisabled();

    respond(jsonResponse(200, healthy));
    expect(await screen.findByText('1,234,567')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('shows an unreachable API as an error', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')));
    render(<App />);
    expect(await screen.findByRole('alert')).toHaveTextContent('Cannot reach the indexer API at /api/health');
  });

  it('colours unknown status values neutrally instead of hiding them', () => {
    expect(toneOf('OK')).toBe('good');
    expect(toneOf('disconnected')).toBe('bad');
    expect(toneOf('something-new')).toBe('neutral');
  });
});
