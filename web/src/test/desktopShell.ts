import { act, waitFor } from '@testing-library/react';
import { expect } from 'vitest';

/** What the shell of the desktop app gets from this window, and the events it sends here. */
export function installShell(label: string) {
  const callbacks = new Map<number, (payload: unknown) => void>();
  const listeners = new Map<string, number>();
  const commands: string[] = [];
  /** What a command answers with, where that is not `null`. */
  const answers = new Map<string, () => Promise<unknown>>();
  let nextId = 1;
  const invoke = async (command: string, args: Record<string, unknown> = {}) => {
    if (command === 'plugin:event|listen') {
      listeners.set(String(args.event), Number(args.handler));
      return nextId++;
    }
    commands.push(command);
    return (await answers.get(command)?.()) ?? null;
  };
  Object.assign(window, {
    __TAURI_INTERNALS__: {
      metadata: { currentWindow: { label }, currentWebview: { label } },
      invoke,
      transformCallback: (callback: (payload: unknown) => void) => {
        callbacks.set(nextId, callback);
        return nextId++;
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      convertFileSrc: (path: string) => path,
    },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
  });
  const hears = (event: string) => waitFor(() => expect(listeners.has(event)).toBe(true));
  const emit = async (event: string) => {
    await hears(event);
    await act(async () => {
      callbacks.get(listeners.get(event)!)!({ event, id: 1, payload: null });
    });
  };
  return { answers, commands, emit };
}

export function removeShell() {
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
}
