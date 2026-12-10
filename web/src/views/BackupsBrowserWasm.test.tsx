import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  bootstrapWasmModule,
  BrulionClient,
  createMemoryStorage,
  createMockTransport,
  persistSnapshotNow,
  type WasmAppShellInstance,
  type WasmBridge,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BackupsView } from './BackupsView';
import { SettingsView } from './SettingsView';

type Globals = typeof globalThis & { __BRULION_WASM__?: WasmBridge };

interface Download {
  name: string;
  blob: Blob;
}

function readBlobText(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsText(blob);
  });
}

function readBlobBytes(blob: Blob): Promise<Uint8Array> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(new Uint8Array(reader.result as ArrayBuffer));
    reader.onerror = () => reject(reader.error);
    reader.readAsArrayBuffer(blob);
  });
}

describe('Browser WASM backups: Download ZIP and browser snapshot JSON', () => {
  const downloads: Download[] = [];
  let blobsByUrl: Map<string, Blob>;
  let bridge: Required<Pick<WasmBridge, 'exportSnapshot' | 'importSnapshot' | 'readBackupBytes'>> &
    WasmBridge;
  let snapshot: string;

  const installBridge = (next: WasmBridge | undefined) => {
    (globalThis as Globals).__BRULION_WASM__ = next;
    window.__BRULION_WASM__ = next;
  };

  beforeEach(async () => {
    window.localStorage.clear();
    downloads.length = 0;
    blobsByUrl = new Map();
    snapshot = JSON.stringify({ version: 1, files: { 'Żółw.md': '# Żółw' } });

    let seq = 0;
    URL.createObjectURL = vi.fn((blob: Blob) => {
      const url = `blob:test/${++seq}`;
      blobsByUrl.set(url, blob);
      return url;
    }) as typeof URL.createObjectURL;
    URL.revokeObjectURL = vi.fn();
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      const blob = blobsByUrl.get(this.getAttribute('href') ?? '');
      if (blob) downloads.push({ name: this.download, blob });
    });

    bridge = {
      rpc: () => '{}',
      subscribe: () => () => {},
      exportSnapshot: vi.fn(() => snapshot),
      importSnapshot: vi.fn((json: string) => {
        const parsed = JSON.parse(json) as { files?: unknown };
        if (!parsed.files) throw new Error('snapshot has no files');
        snapshot = json;
      }),
      readBackupBytes: vi.fn((name: string) => new TextEncoder().encode(`PK:${name}`)),
    };

    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    await useAppStore.getState().loadBackups();
  });

  afterEach(() => {
    installBridge(undefined);
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  const firstBackupName = () => useAppStore.getState().backupsInfo!.backups[0]!.name;

  const openSettingsBackups = async () => {
    render(<SettingsView />);
    const view = await screen.findByTestId('settings-view');
    fireEvent.click(within(view).getByTestId('settings-nav-backups'));
    return within(view).findByTestId('settings-backups-section');
  };

  const pickFile = (content: string, name = 'kopia-żółwia.json') => {
    const file = new File([content], name, { type: 'application/json' });
    fireEvent.change(screen.getByTestId('settings-snapshot-import-input'), {
      target: { files: [file] },
    });
  };

  const toastMessages = () => useAppStore.getState().toasts.map((toast) => toast.message);

  it('offers neither download nor the snapshot card outside browser WASM', async () => {
    const section = await openSettingsBackups();
    expect(within(section).queryByTestId(`backup-download-${firstBackupName()}`)).toBeNull();
    expect(within(section).queryByTestId('settings-browser-snapshot-card')).toBeNull();
  });

  it('hides Download ZIP when the WASM bundle cannot read backup bytes yet', async () => {
    installBridge({ ...bridge, readBackupBytes: undefined });
    const section = await openSettingsBackups();
    expect(within(section).queryByTestId(`backup-download-${firstBackupName()}`)).toBeNull();
    expect(within(section).getByTestId('settings-browser-snapshot-card')).toBeInTheDocument();
  });

  it('downloads a backup as a ZIP from Settings → Backups', async () => {
    installBridge(bridge);
    const name = firstBackupName();
    const section = await openSettingsBackups();

    fireEvent.click(within(section).getByTestId(`backup-download-${name}`));

    expect(bridge.readBackupBytes).toHaveBeenCalledWith(name);
    expect(downloads).toHaveLength(1);
    expect(downloads[0]!.name).toBe(name);
    expect(downloads[0]!.blob.type).toBe('application/zip');
    expect(new TextDecoder().decode(await readBlobBytes(downloads[0]!.blob))).toBe(`PK:${name}`);
  });

  it('downloads a backup and shows the snapshot card in the maintenance Backups tab', async () => {
    installBridge(bridge);
    const name = firstBackupName();
    render(<BackupsView initialTab="backups" />);

    fireEvent.click(await screen.findByTestId(`backup-download-${name}`));
    expect(downloads.map((d) => d.name)).toEqual([name]);
    expect(screen.getByTestId('settings-browser-snapshot-card')).toBeInTheDocument();
  });

  it('reports a failed backup read instead of downloading', async () => {
    installBridge({
      ...bridge,
      readBackupBytes: () => {
        throw new Error('brak pliku');
      },
    });
    const section = await openSettingsBackups();
    fireEvent.click(within(section).getByTestId(`backup-download-${firstBackupName()}`));

    expect(downloads).toHaveLength(0);
    expect(toastMessages().some((m) => m.includes('brak pliku'))).toBe(true);
  });

  it('exports the browser snapshot as a dated JSON file', async () => {
    installBridge(bridge);
    await openSettingsBackups();

    fireEvent.click(screen.getByTestId('settings-snapshot-export-btn'));

    expect(downloads).toHaveLength(1);
    expect(downloads[0]!.name).toMatch(/^brulion-snapshot-\d{4}-\d{2}-\d{2}\.json$/);
    expect(downloads[0]!.blob.type).toBe('application/json');
    expect(await readBlobText(downloads[0]!.blob)).toBe(snapshot);
    expect(toastMessages().some((m) => m.includes(downloads[0]!.name))).toBe(true);
  });

  it('imports a snapshot, persists it for the next reload and reloads the app state', async () => {
    installBridge(bridge);
    await openSettingsBackups();
    const bootstrap = vi.fn(async () => {});
    act(() => useAppStore.setState({ bootstrap }));
    const imported = JSON.stringify({ version: 1, files: { 'Gęś.md': '# Gęś' } });

    pickFile(imported);

    await waitFor(() => expect(bootstrap).toHaveBeenCalledTimes(1));
    expect(bridge.importSnapshot).toHaveBeenCalledWith(imported);
    expect(snapshot).toBe(imported);
    await waitFor(() => {
      expect(window.localStorage.getItem('brulion:wasm:snapshot:v1')).toBe(imported);
    });
    await waitFor(() => {
      expect(toastMessages().some((m) => m.includes('kopia-żółwia.json'))).toBe(true);
    });
  });

  it('rejects a file that is not JSON without touching the notebook', async () => {
    installBridge(bridge);
    await openSettingsBackups();
    const bootstrap = vi.fn(async () => {});
    act(() => useAppStore.setState({ bootstrap }));
    const before = snapshot;

    pickFile('to nie jest { json');

    await waitFor(() => {
      expect(toastMessages().some((m) => m.includes('nieprawidłowy JSON'))).toBe(true);
    });
    expect(bridge.importSnapshot).not.toHaveBeenCalled();
    expect(bootstrap).not.toHaveBeenCalled();
    expect(snapshot).toBe(before);
    expect(window.localStorage.getItem('brulion:wasm:snapshot:v1')).toBeNull();
  });

  it('puts the previous notebook back when the shell rejects valid JSON', async () => {
    installBridge(bridge);
    await openSettingsBackups();
    const bootstrap = vi.fn(async () => {});
    act(() => useAppStore.setState({ bootstrap }));
    const before = snapshot;

    pickFile(JSON.stringify({ unrelated: true }));

    await waitFor(() => {
      expect(toastMessages().some((m) => m.includes('snapshot has no files'))).toBe(true);
    });
    expect(bridge.importSnapshot).toHaveBeenLastCalledWith(before);
    expect(snapshot).toBe(before);
    expect(bootstrap).not.toHaveBeenCalled();
    expect(window.localStorage.getItem('brulion:wasm:snapshot:v1')).toBeNull();
  });
});

describe('WASM bridge plumbing for backups', () => {
  afterEach(() => {
    (globalThis as Globals).__BRULION_WASM__ = undefined;
    window.__BRULION_WASM__ = undefined;
  });

  const shell = (extra: Partial<WasmAppShellInstance>): WasmAppShellInstance => ({
    rpc: () => '{}',
    subscribe: () => 1,
    unsubscribe: () => {},
    export_snapshot: () => '{}',
    import_snapshot: () => {},
    dispose: () => {},
    ...extra,
  });

  it('maps read_backup_bytes onto the bridge when the shell has it', async () => {
    const read = vi.fn((name: string) => new Uint8Array([name.length]));
    const instance = shell({ read_backup_bytes: read });
    const bridge = await bootstrapWasmModule({
      default: async () => {},
      WasmAppShell: function () {
        return instance;
      } as unknown as new () => WasmAppShellInstance,
    });
    expect(bridge.readBackupBytes?.('kopia.zip')).toEqual(new Uint8Array([9]));
    expect(read).toHaveBeenCalledWith('kopia.zip');
  });

  it('leaves readBackupBytes undefined for an older shell', async () => {
    const instance = shell({});
    const bridge = await bootstrapWasmModule({
      default: async () => {},
      WasmAppShell: function () {
        return instance;
      } as unknown as new () => WasmAppShellInstance,
    });
    expect(bridge.readBackupBytes).toBeUndefined();
  });

  it('persistSnapshotNow writes straight to the given storage', async () => {
    const storage = createMemoryStorage();
    await persistSnapshotNow('{"files":{}}', storage);
    expect(await storage.load()).toBe('{"files":{}}');
  });
});
