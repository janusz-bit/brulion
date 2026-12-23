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
    // The page starts anew with what was put back: with a PIN that is locked.
    expect(bootstrap).toHaveBeenCalledTimes(1);
    expect(window.localStorage.getItem('brulion:wasm:snapshot:v1')).toBeNull();
  });

  it('leaves the open notebook alone when the shell refused the file before it changed anything', async () => {
    installBridge({ ...bridge, persistenceRevision: () => 7 });
    await openSettingsBackups();
    const bootstrap = vi.fn(async () => {});
    act(() => useAppStore.setState({ bootstrap }));

    pickFile(JSON.stringify({ version: 999 }));

    await waitFor(() => {
      expect(toastMessages().some((m) => m.includes('snapshot has no files'))).toBe(true);
    });
    // Put in place again it would be locked, under a page that shows it as open.
    expect(bridge.importSnapshot).toHaveBeenCalledTimes(1);
    expect(bootstrap).not.toHaveBeenCalled();
  });

  it('starts anew with the imported notebook also when it cannot be saved', async () => {
    installBridge(bridge);
    await openSettingsBackups();
    const bootstrap = vi.fn(async () => {});
    act(() => useAppStore.setState({ bootstrap }));
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('Brak miejsca', 'QuotaExceededError');
    });
    const imported = JSON.stringify({ version: 1, files: { 'Gęś.md': '# Gęś' } });

    pickFile(imported);

    await waitFor(() => {
      expect(toastMessages().some((m) => m.includes('Brak miejsca'))).toBe(true);
    });
    expect(snapshot).toBe(imported);
    expect(bootstrap).toHaveBeenCalledTimes(1);
  });

  describe('notebooks set aside by "Start fresh"', () => {
    const ACTIVE_KEY = 'brulion:wasm:snapshot:v1';
    const OLDER_AT = '2026-12-13T21:05:09.007Z';
    const NEWER_AT = '2026-12-14T08:15:30.250Z';
    const olderKey = `${ACTIVE_KEY}:quarantine:${OLDER_AT}`;
    const newerKey = `${ACTIVE_KEY}:quarantine:${NEWER_AT}`;
    // The older one is a notebook this build cannot open; the newer one is a good one.
    const older = JSON.stringify({ version: 99, notatka: 'Zażółć gęślą jaźń 🦔' });
    const newer = JSON.stringify({ version: 1, files: { 'Gęś.md': '# Gęś ąćęłńóśźż' } });
    const dateLabel = (iso: string) =>
      new Date(iso).toLocaleString('pl', { dateStyle: 'medium', timeStyle: 'short' });
    const sizeLabel = (text: string) => `${new TextEncoder().encode(text).length} B`;

    const seed = () => {
      window.localStorage.setItem(olderKey, older);
      window.localStorage.setItem(newerKey, newer);
    };
    const rows = async () => {
      const section = await screen.findByTestId('quarantined-snapshots');
      return within(section).getAllByTestId('quarantined-snapshot-row');
    };
    const quarantineKeys = () =>
      Object.keys(window.localStorage).filter((key) => key.includes(':quarantine:')).sort();

    it('shows nothing while nothing was set aside', async () => {
      installBridge(bridge);
      render(<BackupsView initialTab="backups" />);
      await screen.findByTestId('settings-browser-snapshot-card');
      await act(async () => {});
      expect(screen.queryByTestId('quarantined-snapshots')).toBeNull();
    });

    it('shows nothing outside browser WASM', async () => {
      seed();
      render(<BackupsView initialTab="backups" />);
      await screen.findByTestId('maintenance-tab-backups');
      await act(async () => {});
      expect(screen.queryByTestId('quarantined-snapshots')).toBeNull();
    });

    it('lists them newest first with their date and size in the Backups view', async () => {
      installBridge(bridge);
      seed();
      render(<BackupsView initialTab="backups" />);

      const list = await rows();
      expect(list).toHaveLength(2);
      expect(list.map((row) => row.getAttribute('data-key'))).toEqual([newerKey, olderKey]);
      expect(within(list[0]!).getByTestId('quarantined-snapshot-date')).toHaveTextContent(
        dateLabel(NEWER_AT),
      );
      expect(within(list[0]!).getByTestId('quarantined-snapshot-size')).toHaveTextContent(
        sizeLabel(newer),
      );
      expect(within(list[1]!).getByTestId('quarantined-snapshot-date')).toHaveTextContent(
        dateLabel(OLDER_AT),
      );
      expect(within(list[1]!).getByTestId('quarantined-snapshot-size')).toHaveTextContent(
        sizeLabel(older),
      );
      for (const row of list) {
        expect(within(row).getByTestId('quarantined-snapshot-download')).toHaveTextContent('Pobierz');
        expect(within(row).getByTestId('quarantined-snapshot-restore')).toHaveTextContent('Przywróć');
        expect(within(row).getByTestId('quarantined-snapshot-delete')).toBeEnabled();
      }
    });

    it('shows the actions as labelled icons at phone width, with the whole date beside them', async () => {
      installBridge(bridge);
      seed();
      const width = window.innerWidth;
      Object.defineProperty(window, 'innerWidth', { value: 412, configurable: true, writable: true });
      try {
        render(<BackupsView initialTab="backups" />);
        const [row] = await rows();
        const date = dateLabel(NEWER_AT);
        for (const [testId, name] of [
          ['quarantined-snapshot-download', `Pobierz: ${date}`],
          ['quarantined-snapshot-restore', `Przywróć: ${date}`],
          ['quarantined-snapshot-delete', `Usuń: ${date}`],
        ] as const) {
          const button = within(row!).getByTestId(testId);
          expect(button).toHaveAccessibleName(name);
          expect(button).toHaveClass('b-btn--icon');
          expect(button.textContent).toBe('');
        }
        expect(within(row!).getByTestId('quarantined-snapshot-date')).toHaveTextContent(date);
      } finally {
        Object.defineProperty(window, 'innerWidth', { value: width, configurable: true, writable: true });
        // `useViewport` marked the document as the phone shell; later tests start from the desktop one.
        document.documentElement.dataset.mobileShell = 'false';
      }
    });

    it('lists them in Settings → Backups too', async () => {
      installBridge(bridge);
      seed();
      const section = await openSettingsBackups();
      const list = await within(section).findAllByTestId('quarantined-snapshot-row');
      expect(list.map((row) => row.getAttribute('data-key'))).toEqual([newerKey, olderKey]);
    });

    it('downloads one byte for byte, named after the time it was set aside', async () => {
      installBridge(bridge);
      seed();
      render(<BackupsView initialTab="backups" />);

      fireEvent.click(within((await rows())[1]!).getByTestId('quarantined-snapshot-download'));

      await waitFor(() => expect(downloads).toHaveLength(1));
      expect(downloads[0]!.name).toBe('brulion-stored-notebook-2026-12-13T21-05-09-007Z.json');
      expect(downloads[0]!.blob.type).toBe('application/json');
      expect(await readBlobText(downloads[0]!.blob)).toBe(older);
      // A download chooses nothing: both copies and the notebook stay.
      expect(quarantineKeys()).toEqual([olderKey, newerKey]);
      expect(bridge.importSnapshot).not.toHaveBeenCalled();
    });

    it('deletes one only after the confirmation dialog', async () => {
      installBridge(bridge);
      seed();
      window.localStorage.setItem(ACTIVE_KEY, snapshot);
      render(<BackupsView initialTab="backups" />);

      fireEvent.click(within((await rows())[1]!).getByTestId('quarantined-snapshot-delete'));
      const dialog = await screen.findByTestId('quarantined-snapshot-confirm');
      expect(screen.getByRole('alertdialog', { name: 'Usunąć ten brulion na stałe?' })).toBe(
        dialog.closest('[role="alertdialog"]'),
      );
      expect(dialog).toHaveTextContent(dateLabel(OLDER_AT));
      expect(dialog).toHaveTextContent(sizeLabel(older));
      // Nothing is removed by asking, nor by "Cancel".
      expect(quarantineKeys()).toEqual([olderKey, newerKey]);
      fireEvent.click(within(dialog).getByTestId('quarantined-snapshot-confirm-cancel'));
      await waitFor(() => expect(screen.queryByTestId('quarantined-snapshot-confirm')).toBeNull());
      expect(quarantineKeys()).toEqual([olderKey, newerKey]);

      fireEvent.click(within((await rows())[1]!).getByTestId('quarantined-snapshot-delete'));
      fireEvent.click(
        within(await screen.findByTestId('quarantined-snapshot-confirm')).getByTestId(
          'quarantined-snapshot-confirm-ok',
        ),
      );

      await waitFor(() => expect(quarantineKeys()).toEqual([newerKey]));
      await waitFor(async () =>
        expect((await rows()).map((row) => row.getAttribute('data-key'))).toEqual([newerKey]),
      );
      expect(screen.queryByTestId('quarantined-snapshot-confirm')).toBeNull();
      expect(window.localStorage.getItem(newerKey)).toBe(newer);
      expect(window.localStorage.getItem(ACTIVE_KEY)).toBe(snapshot);
      expect(bridge.importSnapshot).not.toHaveBeenCalled();
      expect(toastMessages().some((m) => m.includes(dateLabel(OLDER_AT)))).toBe(true);
    });

    it('removes the section with the last copy', async () => {
      installBridge(bridge);
      window.localStorage.setItem(olderKey, older);
      render(<BackupsView initialTab="backups" />);

      fireEvent.click(within((await rows())[0]!).getByTestId('quarantined-snapshot-delete'));
      fireEvent.click(await screen.findByTestId('quarantined-snapshot-confirm-ok'));

      await waitFor(() => expect(screen.queryByTestId('quarantined-snapshots')).toBeNull());
      expect(quarantineKeys()).toEqual([]);
    });

    it('restores one through the snapshot import after the confirmation dialog', async () => {
      installBridge(bridge);
      seed();
      render(<BackupsView initialTab="backups" />);
      const bootstrap = vi.fn(async () => {});
      act(() => useAppStore.setState({ bootstrap }));

      fireEvent.click(within((await rows())[0]!).getByTestId('quarantined-snapshot-restore'));
      const dialog = await screen.findByTestId('quarantined-snapshot-confirm');
      expect(screen.getByRole('alertdialog', { name: 'Przywrócić ten brulion?' })).toBeTruthy();
      expect(dialog).toHaveTextContent(dateLabel(NEWER_AT));
      expect(bridge.importSnapshot).not.toHaveBeenCalled();
      fireEvent.click(within(dialog).getByTestId('quarantined-snapshot-confirm-ok'));

      await waitFor(() => expect(bootstrap).toHaveBeenCalledTimes(1));
      expect(bridge.importSnapshot).toHaveBeenCalledWith(newer);
      expect(snapshot).toBe(newer);
      // Saved for the next reload, and the copy itself is kept until the user deletes it.
      await waitFor(() => expect(window.localStorage.getItem(ACTIVE_KEY)).toBe(newer));
      expect(quarantineKeys()).toEqual([olderKey, newerKey]);
      await waitFor(() => expect(screen.queryByTestId('quarantined-snapshot-confirm')).toBeNull());
      expect(toastMessages().some((m) => m.includes(dateLabel(NEWER_AT)))).toBe(true);
    });

    it('keeps the current notebook when the shell rejects the copy', async () => {
      // The shell refuses another version before it changes anything.
      installBridge({ ...bridge, persistenceRevision: () => 3 });
      seed();
      render(<BackupsView initialTab="backups" />);
      const bootstrap = vi.fn(async () => {});
      act(() => useAppStore.setState({ bootstrap }));
      const before = snapshot;

      fireEvent.click(within((await rows())[1]!).getByTestId('quarantined-snapshot-restore'));
      fireEvent.click(await screen.findByTestId('quarantined-snapshot-confirm-ok'));

      await waitFor(() => {
        expect(toastMessages().some((m) => m.includes('snapshot has no files'))).toBe(true);
      });
      expect(bridge.importSnapshot).toHaveBeenCalledTimes(1);
      expect(bridge.importSnapshot).toHaveBeenCalledWith(older);
      expect(snapshot).toBe(before);
      expect(bootstrap).not.toHaveBeenCalled();
      expect(window.localStorage.getItem(ACTIVE_KEY)).toBeNull();
      expect(quarantineKeys()).toEqual([olderKey, newerKey]);
      expect((await rows()).map((row) => row.getAttribute('data-key'))).toEqual([
        newerKey,
        olderKey,
      ]);
    });

    it('says so when a copy is gone by the time it is asked for', async () => {
      installBridge(bridge);
      seed();
      render(<BackupsView initialTab="backups" />);
      const list = await rows();
      // Another tab deleted it meanwhile.
      window.localStorage.removeItem(olderKey);

      fireEvent.click(within(list[1]!).getByTestId('quarantined-snapshot-download'));

      await waitFor(() => {
        expect(
          toastMessages().some((m) => m.includes('nie ma już w pamięci przeglądarki')),
        ).toBe(true);
      });
      expect(downloads).toHaveLength(0);
      // The list is read again and no longer offers it.
      await waitFor(async () =>
        expect((await rows()).map((row) => row.getAttribute('data-key'))).toEqual([newerKey]),
      );
    });

    it('warns that the list may be incomplete when the storage cannot be listed', async () => {
      installBridge(bridge);
      seed();
      vi.spyOn(Storage.prototype, 'key').mockImplementation(() => {
        throw new Error('Odmowa dostępu do pamięci');
      });
      render(<BackupsView initialTab="backups" />);

      const notice = await screen.findByTestId('quarantined-snapshots-error');
      expect(notice).toHaveTextContent('Odmowa dostępu do pamięci');
      expect(within(screen.getByTestId('quarantined-snapshots')).queryAllByTestId(
        'quarantined-snapshot-row',
      )).toHaveLength(0);
    });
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
