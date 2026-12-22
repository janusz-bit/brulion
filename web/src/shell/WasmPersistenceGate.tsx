import { lazy, Suspense, useEffect, useSyncExternalStore } from 'react';
import type { WasmSnapshotPersistence } from '@/rpc';
import { useAppStore } from '@/store/appStore';

// Browser-only: the dialog, save-error notice, and dialog styles load when saving is first paused or fails.
const WasmPersistenceDialog = lazy(() => import('./WasmPersistenceDialog'));

export interface WasmPersistenceGateProps {
  /** The browser build's snapshot persistence (`initWebRuntime().persistence`). */
  persistence: WasmSnapshotPersistence;
}

/**
 * The browser build's guard over the stored notebook. While saving is paused — the storage could
 * not be read, the stored snapshot cannot be restored, or another tab is the one that saves — it
 * shows the blocking dialog that says so and holds the choices. While saving fails (for example
 * `QuotaExceededError`), it shows a non-blocking banner with Retry and Export snapshot (JSON).
 * When the notebook in memory was replaced from storage (a retry that worked, a takeover), it
 * loads the app's state again.
 */
export function WasmPersistenceGate({ persistence }: WasmPersistenceGateProps) {
  const state = useSyncExternalStore(persistence.subscribe, persistence.getState);
  const generation = state.generation;
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  useEffect(() => {
    if (generation > 0) {
      void useAppStore.getState().bootstrap();
    }
  }, [generation]);

  // Under the lock screen the dialog would be unseen, and still take the focus from the PIN's field
  // and its keys. It comes after the unlock; nothing is saved by a paused tab meanwhile.
  if (isLocked || (!state.blocked && !state.saveError)) {
    return null;
  }
  return (
    // The scrim alone already keeps the pointer off the notebook underneath while saving is blocked.
    <Suspense
      fallback={
        state.blocked ? <div className="b-modal-backdrop" data-testid="persistence-scrim" /> : null
      }
    >
      <WasmPersistenceDialog
        persistence={persistence}
        block={state.blocked}
        saveError={state.saveError}
      />
    </Suspense>
  );
}
