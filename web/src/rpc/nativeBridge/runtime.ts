import { convertFileSrc } from '@tauri-apps/api/core';
import type { UnlistenFn } from '@tauri-apps/api/event';
import type { PlatformKind } from '../protocol';
import { isTauriRuntime } from '../transports/tauri';
import { invoke, normalizeDialogExtensions } from './internal';

export { ANDROID_PLUGIN_NAME, retireAndroidPage } from './internal';

const SAFE_EXTERNAL_URL_PREFIXES = ['https://', 'http://', 'mailto:'] as const;

const PASSTHROUGH_ASSET_URL_PREFIXES = ['data:', 'blob:', 'http:', 'https:', 'asset:'] as const;

export interface PickVaultDirectoryOptions {
  defaultPath?: string;
  title?: string;
}

export interface PickImportFileOptions {
  defaultPath?: string;
  title?: string;
  extensions?: string[];
  filterName?: string;
}

export function isDesktopTauri(platform: PlatformKind): boolean {
  return isTauriRuntime() && platform !== 'android' && platform !== 'ios' && platform !== 'web';
}

export function isAndroidTauri(platform: PlatformKind): boolean {
  return isTauriRuntime() && platform === 'android';
}

export function isSafeExternalUrl(url: string): boolean {
  const lower = url.trim().toLowerCase();
  return SAFE_EXTERNAL_URL_PREFIXES.some((prefix) => lower.startsWith(prefix));
}

function hasPassthroughAssetScheme(url: string): boolean {
  const lower = url.trim().toLowerCase();
  return PASSTHROUGH_ASSET_URL_PREFIXES.some((prefix) => lower.startsWith(prefix));
}

function openUrlInBrowser(url: string): void {
  if (typeof window !== 'undefined' && typeof window.open === 'function') {
    window.open(url, '_blank', 'noopener,noreferrer');
  }
}

export function safeUnlisten(fn: UnlistenFn | null | undefined): void {
  if (!fn) {
    return;
  }
  try {
    void Promise.resolve(fn()).catch(() => {});
  } catch {
    // Ignore listener teardown errors outside an active Tauri webview.
  }
}

/**
 * Opens the native desktop directory picker via `tauri-plugin-dialog` (`plugin:dialog|open`).
 * Returns `null` when cancelled, unavailable, or outside a Tauri runtime.
 */
export async function pickVaultDirectory(
  options?: PickVaultDirectoryOptions,
): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  const dialogOptions: {
    directory: true;
    multiple: false;
    defaultPath?: string;
    title?: string;
  } = {
    directory: true,
    multiple: false,
  };

  if (options?.defaultPath) {
    dialogOptions.defaultPath = options.defaultPath;
  }
  if (options?.title) {
    dialogOptions.title = options.title;
  }

  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string') {
      const trimmed = selected.trim();
      return trimmed.length > 0 ? trimmed : null;
    }
    if (Array.isArray(selected)) {
      const first = selected.find(
        (entry): entry is string => typeof entry === 'string' && entry.trim().length > 0,
      );
      return first ? first.trim() : null;
    }
    return null;
  } catch {
    return null;
  }
}

/**
 * Opens the native file picker via `tauri-plugin-dialog` (`plugin:dialog|open`).
 * Returns `null` when cancelled, unavailable, or outside a Tauri runtime.
 */
export async function pickImportFile(options?: PickImportFileOptions): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  const normalizedExts = normalizeDialogExtensions(options?.extensions);
  const dialogOptions: {
    directory: false;
    multiple: false;
    defaultPath?: string;
    title?: string;
    filters?: Array<{ name: string; extensions: string[] }>;
  } = {
    directory: false,
    multiple: false,
  };

  if (options?.defaultPath) {
    dialogOptions.defaultPath = options.defaultPath;
  }
  if (options?.title) {
    dialogOptions.title = options.title;
  }
  if (normalizedExts.length > 0) {
    dialogOptions.filters = [
      {
        name: options?.filterName?.trim() || 'Supported files',
        extensions: normalizedExts,
      },
    ];
  }

  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string') {
      const trimmed = selected.trim();
      return trimmed.length > 0 ? trimmed : null;
    }
    if (Array.isArray(selected)) {
      const first = selected.find(
        (entry): entry is string => typeof entry === 'string' && entry.trim().length > 0,
      );
      return first ? first.trim() : null;
    }
    return null;
  } catch {
    return null;
  }
}

/**
 * Reveals or opens a local file or directory path in the host OS file manager via
 * `tauri-plugin-opener` (`plugin:opener|reveal_item_in_dir`, falling back to `open_path`).
 * Returns `false` outside a Tauri runtime or when the host rejects the call.
 */
export async function openExternalPath(path: string): Promise<boolean> {
  const trimmed = path.trim();
  if (!trimmed || !isTauriRuntime()) {
    return false;
  }

  try {
    await invoke<void>('plugin:opener|reveal_item_in_dir', { paths: [trimmed] });
    return true;
  } catch {
    try {
      await invoke<void>('plugin:opener|open_path', { path: trimmed });
      return true;
    } catch {
      return false;
    }
  }
}

/**
 * Opens an external URL (`https://`, `http://`, `mailto:`) via `tauri-plugin-opener` on Tauri,
 * falling back to `window.open` on web or if the native opener fails.
 */
export async function openExternalUrl(url: string): Promise<void> {
  const trimmed = url.trim();
  if (!isSafeExternalUrl(trimmed)) {
    return;
  }

  if (isTauriRuntime()) {
    try {
      await invoke<void>('plugin:opener|open_url', { url: trimmed });
      return;
    } catch {
      // Fall back to standard browser opening if opener fails.
    }
  }

  openUrlInBrowser(trimmed);
}

/**
 * Resolves a vault attachment URL for `<img>` / media rendering.
 * Preserves existing `data:`/`blob:`/`http:`/`https:`/`asset:` preview URLs and converts
 * relative vault paths through Tauri's asset protocol (`convertFileSrc`) when in Tauri.
 */
export function resolveVaultAssetUrl(
  vaultPath: string,
  relPath: string,
  previewUrl?: string,
): string | undefined {
  if (typeof previewUrl === 'string' && hasPassthroughAssetScheme(previewUrl)) {
    return previewUrl.trim();
  }

  if (!isTauriRuntime()) {
    return undefined;
  }

  const trimmedVault = vaultPath.trim();
  const cleanRel = relPath
    .trim()
    .replace(/^(?:\.[\\/])+/, '')
    .replace(/^[\\/]+/, '');
  if (!trimmedVault || !cleanRel) {
    return undefined;
  }

  const sep = trimmedVault.includes('\\') && !trimmedVault.includes('/') ? '\\' : '/';
  const normalizedRel =
    sep === '\\' ? cleanRel.replaceAll('/', '\\') : cleanRel.replaceAll('\\', '/');
  const cleanVault = trimmedVault === '/' ? '/' : trimmedVault.replace(/[\\/]+$/, '');
  if (!cleanVault) {
    return undefined;
  }

  const fullPath = cleanVault === '/' ? `/${normalizedRel}` : `${cleanVault}${sep}${normalizedRel}`;
  try {
    return convertFileSrc(fullPath);
  } catch {
    return undefined;
  }
}

export async function pickLocalFile(options?: {
  title?: string;
  extensions?: string[];
  filterName?: string;
}): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const dialogOptions: {
    directory: false;
    multiple: false;
    title?: string;
    filters?: Array<{ name: string; extensions: string[] }>;
  } = {
    directory: false,
    multiple: false,
  };
  if (options?.title) {
    dialogOptions.title = options.title;
  }
  if (options?.extensions && options.extensions.length > 0) {
    dialogOptions.filters = [
      {
        name: options.filterName ?? 'Files',
        extensions: options.extensions,
      },
    ];
  }
  try {
    const selected = await invoke<string | string[] | null>('plugin:dialog|open', {
      options: dialogOptions,
    });
    if (typeof selected === 'string' && selected.trim().length > 0) {
      return selected.trim();
    }
    if (Array.isArray(selected) && typeof selected[0] === 'string' && selected[0].trim().length > 0) {
      return selected[0].trim();
    }
    return null;
  } catch {
    return null;
  }
}
