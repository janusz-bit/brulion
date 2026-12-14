import type { BrulionClient } from './client';

/**
 * The client the browser build's parity layer (`browserParity.ts`) reads the notebook through.
 * Kept apart from that layer so the shell can register its client without loading it: the layer
 * is fetched on first use, on the WASM path only (docs/PERFORMANCE.md "Cold start").
 */
let activeBrowserClient: BrulionClient | null = null;

export function registerActiveBrowserClient(client: BrulionClient | null): void {
  activeBrowserClient = client;
}

export function getActiveBrowserClient(): BrulionClient | null {
  return activeBrowserClient;
}

/**
 * The browser build's parity layer (WebDAV/AI/GitHub/CalDAV over `fetch`, TF-IDF search, PDF
 * parsing), fetched on first use. Only the WASM/browser path calls it, so a Tauri start never
 * fetches or parses the layer; it never appears in the entry chunk (`bundleSplit.test.ts`).
 */
export function loadBrowserParity(): Promise<typeof import('./browserParity')> {
  return import('./browserParity');
}
