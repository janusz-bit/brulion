import { lazy, Suspense, useEffect, useSyncExternalStore } from 'react';
import type { WasmSnapshotPersistence } from '@/rpc';
import { useAppStore } from '@/store/appStore';

// Browser-only: the dialog and its styles load when saving is first paused.
const WasmPersistenceDialog = lazy(() => import('./WasmPersistenceDialog'));

export interface WasmPersistenceGateProps {
  /** The browser build's snapshot persistence (`initWebRuntime().persistence`). */
  persistence: WasmSnapshotPersistence;
}

/**
 * The browser build's guard over the stored notebook. While saving is paused — the storage could
 * not be read, the stored snapshot cannot be restored, or another tab is the one that saves — it
 * shows the dialog that says so and holds the choices. When the notebook in memory was replaced
 * from storage (a retry that worked, a takeover), it loads the app's state again.
 */
export function WasmPersistenceGate({ persistence }: WasmPersistenceGateProps) {
  const state = useSyncExternalStore(persistence.subscribe, persistence.getState);
  const generation = state.generation;
  useEffect(() => {
    if (generation > 0) {
      void useAppStore.getState().bootstrap();
    }
  }, [generation]);

  if (!state.blocked) {
    return null;
  }
  return (
    // The scrim alone already keeps the pointer off the notebook underneath.
    <Suspense fallback={<div className="b-modal-backdrop" data-testid="persistence-scrim" />}>
      <WasmPersistenceDialog persistence={persistence} block={state.blocked} />
    </Suspense>
  );
}
