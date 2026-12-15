/**
 * Storage keys shared by the browser WebDAV sync engine (`browserWebdavSync.ts`, lazily loaded)
 * and `nativeBridge.ts` (entry chunk), so the deletion guard's pending list can be read on start
 * without loading the browser parity chunk.
 */

/** Deletions held back by the browser sync's mass-deletion guard (`BrowserPendingDeletions`). */
export const KEY_BROWSER_SYNC_PENDING = 'brulion:browser-sync-pending';

/** Per server and notebook: the listing of the last browser sync (`BrowserSyncState`). */
export const KEY_BROWSER_SYNC_STATE_PREFIX = 'brulion:browser-sync-state:';

export interface BrowserPendingDeletions {
  /** The sync state (server + notebook) the deletions belong to. */
  stateKey: string;
  items: Array<{ path: string; direction: 'local' | 'remote' }>;
}

/** The deletions the browser sync is waiting to have confirmed (empty when none). */
export function readBrowserPendingDeletions(): BrowserPendingDeletions['items'] {
  try {
    if (typeof localStorage === 'undefined') return [];
    const raw = localStorage.getItem(KEY_BROWSER_SYNC_PENDING);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as Partial<BrowserPendingDeletions> | null;
    if (!parsed || !Array.isArray(parsed.items)) return [];
    return parsed.items
      .filter((item) => Boolean(item && typeof item.path === 'string'))
      .map((item) => ({
        path: item.path,
        direction: item.direction === 'remote' ? 'remote' : 'local',
      }));
  } catch {
    return [];
  }
}
