import type { HealthState } from '../useHealth';

type Tone = 'good' | 'warn' | 'bad' | 'neutral';

// Values the API reports today ("ok", "connected", "idle") plus the ones a
// real health check is expected to add (#23). Anything else is shown as-is
// with a neutral colour.
const TONES: Record<string, Tone> = {
  ok: 'good',
  healthy: 'good',
  connected: 'good',
  running: 'good',
  syncing: 'good',
  idle: 'warn',
  starting: 'warn',
  degraded: 'warn',
  lagging: 'warn',
  stalled: 'bad',
  error: 'bad',
  failed: 'bad',
  down: 'bad',
  disconnected: 'bad',
  unhealthy: 'bad',
};

const TONE_CLASSES: Record<Tone, string> = {
  good: 'bg-emerald-50 text-emerald-800 ring-emerald-600/20',
  warn: 'bg-amber-50 text-amber-800 ring-amber-600/20',
  bad: 'bg-red-50 text-red-800 ring-red-600/20',
  neutral: 'bg-slate-100 text-slate-700 ring-slate-500/20',
};

const DOT_CLASSES: Record<Tone, string> = {
  good: 'bg-emerald-500',
  warn: 'bg-amber-500',
  bad: 'bg-red-500',
  neutral: 'bg-slate-400',
};

export function toneOf(value: string): Tone {
  return TONES[value.trim().toLowerCase()] ?? 'neutral';
}

function StatusPill({ value }: { value: string }) {
  const tone = toneOf(value);
  return (
    <span
      data-tone={tone}
      className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-sm font-medium ring-1 ring-inset ${TONE_CLASSES[tone]}`}
    >
      <span aria-hidden="true" className={`size-1.5 rounded-full ${DOT_CLASSES[tone]}`} />
      {value}
    </span>
  );
}

interface HealthWidgetProps {
  state: HealthState;
  onRefresh: () => void;
}

export function HealthWidget({ state, onRefresh }: HealthWidgetProps) {
  const loading = state.kind === 'loading';

  return (
    <section
      aria-labelledby="health-heading"
      aria-busy={loading}
      className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm"
    >
      <div className="flex items-center justify-between gap-4">
        <h2 id="health-heading" className="text-base font-semibold">
          Indexer health
        </h2>
        <button
          type="button"
          onClick={onRefresh}
          disabled={loading}
          className="rounded-md px-2.5 py-1 text-sm font-medium text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600 disabled:cursor-not-allowed disabled:opacity-50"
        >
          Refresh
        </button>
      </div>

      {state.kind === 'loading' && (
        <div role="status" className="mt-4 space-y-3" data-testid="health-loading">
          <span className="sr-only">Loading indexer health…</span>
          {[0, 1, 2, 3].map((i) => (
            <div key={i} aria-hidden="true" className="flex justify-between">
              <div className="h-4 w-24 animate-pulse rounded bg-slate-200" />
              <div className="h-4 w-20 animate-pulse rounded bg-slate-200" />
            </div>
          ))}
        </div>
      )}

      {state.kind === 'error' && (
        <div role="alert" className="mt-4 rounded-lg bg-red-50 p-4 text-sm text-red-800">
          <p className="font-medium">Cannot load indexer health</p>
          <p className="mt-1 break-words">{state.message}</p>
        </div>
      )}

      {state.kind === 'ready' && (
        <>
          <dl className="mt-4 divide-y divide-slate-100 text-sm">
            <div className="flex items-center justify-between py-2">
              <dt className="text-slate-600">Status</dt>
              <dd>
                <StatusPill value={state.health.status} />
              </dd>
            </div>
            <div className="flex items-center justify-between py-2">
              <dt className="text-slate-600">Database</dt>
              <dd>
                <StatusPill value={state.health.database} />
              </dd>
            </div>
            <div className="flex items-center justify-between py-2">
              <dt className="text-slate-600">Ingestion</dt>
              <dd>
                <StatusPill value={state.health.ingestion} />
              </dd>
            </div>
            <div className="flex items-center justify-between py-2">
              <dt className="text-slate-600">Latest ledger</dt>
              <dd className="font-mono tabular-nums">
                {state.health.latest_ledger === null
                  ? 'none yet'
                  : state.health.latest_ledger.toLocaleString('en-US')}
              </dd>
            </div>
          </dl>
          <p className="mt-3 text-xs text-slate-500">
            Checked at <time dateTime={state.checkedAt.toISOString()}>{state.checkedAt.toLocaleTimeString()}</time>
          </p>
        </>
      )}
    </section>
  );
}
