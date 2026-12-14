/**
 * Render faults made on purpose, for the tests of the real app (docs/TAURI.md "When a view fails
 * to render").
 *
 * An end-to-end test has to see a view fail in the real window, and no view fails on request. So
 * every `ErrorBoundary` renders a `RenderFaultProbe` before its content, and the probe throws
 * while its boundary's name is armed here.
 *
 * Nothing in the app arms a fault: no setting, command, shortcut, link or window global. The one
 * caller of `setInjectedRenderFault` is the remote control's DOM bridge (`ipcDomBridge.ts`, a
 * chunk fetched with the remote control's first request), when a client writes the
 * `data-render-fault` attribute with `setProperty` — `renderFaults.test.ts` keeps it the only one.
 * A reload of the page forgets every fault.
 */

import { useSyncExternalStore } from 'react';

/** The attribute a remote-control client writes (`setProperty`) to arm and disarm a fault. */
export const RENDER_FAULT_ATTRIBUTE = 'data-render-fault';

const armed = new Set<string>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * Arms (or disarms) the fault of the boundaries called `name` — a boundary's scope (`view`,
 * `inspector`, `root`) or its full name (`view:tasks`, `overlay:shortcuts`). For the remote
 * control's DOM bridge and unit tests only.
 */
export function setInjectedRenderFault(name: string, on: boolean): void {
  const key = name.trim();
  if (!key || armed.has(key) === on) return;
  if (on) armed.add(key);
  else armed.delete(key);
  for (const listener of listeners) listener();
}

/** Disarms every fault. */
export function clearInjectedRenderFaults(): void {
  if (armed.size === 0) return;
  armed.clear();
  for (const listener of listeners) listener();
}

/** What `setProperty` of `data-render-fault` does: the old value's fault ends, the new one's begins. */
export function applyRenderFaultAttribute(before: string | null, after: string | null): void {
  if (before && before !== after) setInjectedRenderFault(before, false);
  if (after) setInjectedRenderFault(after, true);
}

/** Throws while a fault is armed for `scope` or for `scope:name`. Renders nothing. */
export function RenderFaultProbe({ scope, name }: { scope: string; name?: string | undefined }): null {
  const full = name ? `${scope}:${name}` : scope;
  const hit = useSyncExternalStore(
    subscribe,
    () => armed.has(scope) || armed.has(full),
    () => false,
  );
  if (hit) {
    throw new Error(`Render fault injected by the remote control into "${full}"`);
  }
  return null;
}
