import { HealthWidget } from './components/HealthWidget';
import { apiBaseUrl } from './api';
import { useHealth } from './useHealth';

export function App() {
  const { state, refresh } = useHealth();

  return (
    <div className="mx-auto max-w-5xl px-4 py-8 sm:px-6">
      <header className="mb-6">
        <h1 className="text-xl font-semibold tracking-tight">Soroban SQL Sync</h1>
        <p className="mt-1 text-sm text-slate-600">
          Sync status of the indexer at <code className="font-mono">{apiBaseUrl()}</code>
        </p>
      </header>
      <main className="grid gap-6 md:grid-cols-3">
        <div className="md:col-span-1">
          <HealthWidget state={state} onRefresh={refresh} />
        </div>
      </main>
    </div>
  );
}
