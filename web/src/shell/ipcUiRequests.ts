/**
 * The remote control's requests for the window (`brulion://ipc-ui-request`, docs/TAURI.md), as
 * the main window hears them. The DOM bridge that answers them (`ipcDomBridge.ts` +
 * `ipcDomInput.ts`) is a chunk of its own, fetched with the first request: a start of the app
 * whose remote control is off, or not used, never fetches or parses it (docs/PERFORMANCE.md
 * "Cold start").
 *
 * Requests that come while the chunk loads wait for it and are answered in the order they came:
 * each takes its turn on the one load. A load that fails is answered as a failure (and tried
 * again with the next request), never left to time out.
 */

import { ipcUiReply, type IpcUiRequestPayload } from '@/rpc';

type IpcDomBridge = typeof import('./ipcDomBridge');

let bridge: Promise<IpcDomBridge> | null = null;

/** The DOM bridge, loaded once. */
export function loadIpcDomBridge(): Promise<IpcDomBridge> {
  if (!bridge) {
    const load = import('./ipcDomBridge');
    bridge = load;
    load.catch(() => {
      if (bridge === load) bridge = null;
    });
  }
  return bridge;
}

/** Answers one request of the remote control, loading the DOM bridge first if need be. */
export function handleIpcUiRequest(req: IpcUiRequestPayload): void {
  loadIpcDomBridge().then(
    (dom) => dom.handleIncomingIpcUiRequest(req),
    (err: unknown) => {
      void ipcUiReply({
        reqId: req.reqId,
        ok: false,
        errorCode: 'failed',
        errorMessage: `The window could not load its remote control: ${err instanceof Error ? err.message : String(err)}`,
      });
    },
  );
}
