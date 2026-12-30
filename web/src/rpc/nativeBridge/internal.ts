import { type PluginListener, invoke as tauriInvoke } from '@tauri-apps/api/core';
import type {
  TauriCommandArgs,
  TauriCommandName,
  TauriCommandResult,
  TauriEmptyArgs,
} from '../tauriCommands.generated';

export const ANDROID_PLUGIN_NAME = 'brulion-android';

let androidPageRetired = false;

/**
 * This page's window is gone and another page has the new one: Back, the bars, the widgets and
 * whatever else the plugin does are not its to set any more. The plugin cannot tell the two pages
 * apart, their commands look the same.
 */
export function retireAndroidPage(): void {
  androidPageRetired = true;
}

export const invoke = ((...call: Parameters<typeof tauriInvoke>) =>
  androidPageRetired && call[0].startsWith(`plugin:${ANDROID_PLUGIN_NAME}|`)
    ? new Promise(() => {}) // Its answers go to the new page in any case.
    : tauriInvoke(...call)) as typeof tauriInvoke;

type InvokeTypedCall<A> = [A] extends [TauriEmptyArgs]
  ? [args?: TauriEmptyArgs]
  : {
        [K in keyof A]-?: undefined extends A[K] ? never : K;
      }[keyof A] extends never
    ? [args?: A]
    : [args: A];

/**
 * Calls a registered Tauri command with compile-time checking of command name, argument keys,
 * argument types, and return type against `web/src/rpc/tauriCommands.generated.ts`.
 */
export function invokeTyped<K extends TauriCommandName>(
  cmd: K,
  ...call: InvokeTypedCall<TauriCommandArgs<K>>
): Promise<TauriCommandResult<K>> {
  return invoke<TauriCommandResult<K>>(cmd, call[0] as Record<string, unknown> | undefined);
}

export function safeUnregister(handle: PluginListener | null | undefined): void {
  if (!handle) {
    return;
  }
  try {
    void Promise.resolve(handle.unregister()).catch(() => {});
  } catch {
    // Ignore plugin listener teardown errors outside an active Tauri webview.
  }
}

export function normalizeDialogExtensions(rawExtensions?: string[]): string[] {
  if (!Array.isArray(rawExtensions)) {
    return [];
  }
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of rawExtensions) {
    if (typeof raw !== 'string') continue;
    const trimmed = raw.trim();
    if (!trimmed) continue;
    const dotIdx = trimmed.lastIndexOf('.');
    const ext = (dotIdx >= 0 ? trimmed.slice(dotIdx + 1) : trimmed)
      .replace(/^\*+/, '')
      .toLowerCase();
    if (/^[a-z0-9]{1,12}$/.test(ext) && !seen.has(ext)) {
      seen.add(ext);
      out.push(ext);
    }
  }
  return out;
}

export function parseLocalDateTimeMs(date: string, time: string): number | null {
  const dateMatch = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date.trim());
  const timeMatch = /^(\d{1,2}):(\d{2})(?::\d{2})?$/.exec(time.trim());
  if (!dateMatch || !timeMatch) {
    return null;
  }

  const year = Number(dateMatch[1]);
  const month = Number(dateMatch[2]);
  const day = Number(dateMatch[3]);
  const hours = Number(timeMatch[1]);
  const minutes = Number(timeMatch[2]);

  if (month < 1 || month > 12 || day < 1 || day > 31 || hours < 0 || hours > 23 || minutes < 0 || minutes > 59) {
    return null;
  }

  const dt = new Date(year, month - 1, day, hours, minutes, 0, 0);
  if (
    dt.getFullYear() !== year ||
    dt.getMonth() !== month - 1 ||
    dt.getDate() !== day ||
    dt.getHours() !== hours ||
    dt.getMinutes() !== minutes
  ) {
    return null;
  }

  const ms = dt.getTime();
  return Number.isFinite(ms) ? ms : null;
}

export function extractNativeErrorMessage(err: unknown): string {
  if (typeof err === 'string' && err.trim().length > 0) {
    return err.trim();
  }
  if (err && typeof err === 'object' && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim().length > 0) {
      return msg.trim();
    }
  }
  return 'Unknown sync error';
}

export const MEDIA_SEMANTIC_NATIVE_ONLY_MSG =
  'PDF inspection, media tools, web picture download, document scanning, and local semantic search require the native Desktop or Android Tauri app.';
