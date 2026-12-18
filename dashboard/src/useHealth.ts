import { useCallback, useEffect, useRef, useState } from 'react';
import { fetchHealth, type Health } from './api';

export type HealthState =
  | { kind: 'loading' }
  | { kind: 'error'; message: string }
  | { kind: 'ready'; health: Health; checkedAt: Date };

/**
 * Loads `GET /health` on mount and whenever `refresh` is called. A request
 * still in flight is cancelled when a new one starts or the component
 * unmounts, so a slow response never overwrites a newer one.
 */
export function useHealth(): { state: HealthState; refresh: () => void } {
  const [state, setState] = useState<HealthState>({ kind: 'loading' });
  const inFlight = useRef<AbortController | null>(null);

  const refresh = useCallback(() => {
    inFlight.current?.abort();
    const controller = new AbortController();
    inFlight.current = controller;
    setState({ kind: 'loading' });

    fetchHealth(controller.signal).then(
      (health) => {
        if (!controller.signal.aborted) setState({ kind: 'ready', health, checkedAt: new Date() });
      },
      (error: unknown) => {
        if (controller.signal.aborted) return;
        setState({
          kind: 'error',
          message: error instanceof Error ? error.message : String(error),
        });
      },
    );
  }, []);

  useEffect(() => {
    refresh();
    return () => inFlight.current?.abort();
  }, [refresh]);

  return { state, refresh };
}
