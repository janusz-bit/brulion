import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { en } from '@/i18n/en';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type GitHubConfigDto,
  type GitHubLocalChangesDto,
  type SyncConfigDto,
  type SyncthingConfigDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

const rpcMocks = vi.hoisted(() => ({
  isTauriRuntime: vi.fn(() => true),
  getSyncConfig: vi.fn(),
  saveSyncConfig: vi.fn(),
  githubGetConfig: vi.fn(),
  githubLocalChanges: vi.fn(),
  githubSaveConfig: vi.fn(),
  githubSyncNow: vi.fn(),
  syncthingGetConfig: vi.fn(),
  syncthingSaveConfig: vi.fn(),
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return { ...actual, ...rpcMocks };
});

import { SettingsView } from './SettingsView';

const POLISH_DETAIL = 'Błąd pęku kluczy: żółć ąćęłńóśźż';

function syncConfig(): SyncConfigDto {
  return {
    provider: 'nextcloud',
    serverUrl: 'https://chmura.example.test/zażółć',
    remoteFolder: 'Notatki',
    username: 'łucja',
    hasPassword: true,
    localFolder: '',
    e2eEnabled: false,
    hasE2ePassphrase: false,
    syncIntervalMinutes: 15,
  };
}

function githubConfig(): GitHubConfigDto {
  return {
    hostKind: 'github',
    apiBaseUrl: '',
    owner: 'gęś',
    repo: 'notatki',
    branch: 'gałąź',
    subdir: '',
    hasToken: true,
    autoPullOnOpen: false,
    commitAuthorName: '',
    commitAuthorEmail: '',
    lastSyncedAt: '',
    lastCommitSha: '',
  };
}

function localChanges(): GitHubLocalChangesDto {
  return { hasPulled: true, headCommit: 'abc', changes: [] };
}

function syncthingConfig(): SyncthingConfigDto {
  return {
    apiUrl: 'http://192.168.1.5:8384',
    folderId: 'źdźbło',
    hasApiKey: true,
    hasStignore: false,
  };
}

function loadError() {
  return new RpcCallError(POLISH_DETAIL, 'internal_error');
}

async function settle() {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
}

async function openSyncSection() {
  render(<SettingsView />);
  await act(settle);
  fireEvent.click(screen.getByTestId('settings-nav-sync'));
  await act(settle);
}

describe('SettingsView config loads (sync, GitHub, Syncthing)', () => {
  const unhandled: unknown[] = [];
  const onUnhandled = (reason: unknown) => {
    unhandled.push(reason);
  };

  beforeEach(async () => {
    unhandled.length = 0;
    process.on('unhandledRejection', onUnhandled);
    localStorage.clear();
    Object.defineProperty(window, 'innerWidth', {
      writable: true,
      configurable: true,
      value: 1280,
    });
    rpcMocks.isTauriRuntime.mockReturnValue(true);
    rpcMocks.getSyncConfig.mockResolvedValue(syncConfig());
    rpcMocks.saveSyncConfig.mockImplementation(async () => syncConfig());
    rpcMocks.githubGetConfig.mockResolvedValue(githubConfig());
    rpcMocks.githubLocalChanges.mockResolvedValue(localChanges());
    rpcMocks.githubSaveConfig.mockImplementation(async () => githubConfig());
    rpcMocks.syncthingGetConfig.mockResolvedValue(syncthingConfig());
    rpcMocks.syncthingSaveConfig.mockImplementation(async () => syncthingConfig());
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ toasts: [] });
  });

  afterEach(async () => {
    cleanup();
    // Let any stray rejection surface before checking.
    await new Promise((r) => setTimeout(r, 0));
    process.off('unhandledRejection', onUnhandled);
    useAppStore.getState().dispose();
    vi.clearAllMocks();
  });

  it('shows an inline error and blocks saving when the sync config fails to load; a retry clears it', async () => {
    rpcMocks.getSyncConfig.mockRejectedValueOnce(loadError());
    await openSyncSection();

    const syncCard = screen.getByTestId('settings-sync-config');
    const alert = within(syncCard).getByTestId('sync-config-load-error');
    expect(alert).toHaveAttribute('role', 'alert');
    expect(alert).toHaveTextContent(POLISH_DETAIL);

    const save = within(syncCard).getByTestId('sync-save-btn');
    expect(save).toBeDisabled();
    expect(save).toHaveAttribute('title', en.settingsConfigLoadSaveBlocked);
    fireEvent.click(save);
    await act(settle);
    expect(rpcMocks.saveSyncConfig).not.toHaveBeenCalled();

    // The GitHub and Syncthing sections loaded fine and keep working.
    expect(screen.queryByTestId('github-config-load-error')).not.toBeInTheDocument();
    expect(screen.queryByTestId('syncthing-config-load-error')).not.toBeInTheDocument();
    expect(screen.getByTestId('github-owner-input')).toHaveValue('gęś');
    fireEvent.click(screen.getByTestId('github-save-btn'));
    await act(settle);
    expect(rpcMocks.githubSaveConfig).toHaveBeenCalledTimes(1);
    expect(rpcMocks.githubSaveConfig.mock.calls[0]?.[0]).toMatchObject({
      owner: 'gęś',
      branch: 'gałąź',
    });

    // Retry succeeds: the real config shows, the error is gone, saving works again.
    fireEvent.click(within(alert).getByRole('button', { name: en.commonRetry }));
    await act(settle);
    expect(within(syncCard).queryByTestId('sync-config-load-error')).not.toBeInTheDocument();
    expect(within(syncCard).getByTestId('sync-server-url-input')).toHaveValue(
      'https://chmura.example.test/zażółć',
    );
    expect(save).not.toBeDisabled();
    fireEvent.click(save);
    await act(settle);
    expect(rpcMocks.saveSyncConfig).toHaveBeenCalledTimes(1);
    expect(rpcMocks.saveSyncConfig.mock.calls[0]?.[0]).toMatchObject({
      serverUrl: 'https://chmura.example.test/zażółć',
      username: 'łucja',
    });
    expect(unhandled).toEqual([]);
  });

  it('shows an inline error and blocks saving and syncing when the GitHub config fails to load', async () => {
    rpcMocks.githubGetConfig.mockRejectedValueOnce(loadError());
    await openSyncSection();

    const card = screen.getByTestId('settings-github-card');
    const alert = within(card).getByTestId('github-config-load-error');
    expect(alert).toHaveAttribute('role', 'alert');
    expect(alert).toHaveTextContent(POLISH_DETAIL);

    for (const id of ['github-save-btn', 'github-sync-btn', 'github-pull-btn']) {
      const btn = within(card).getByTestId(id);
      expect(btn).toBeDisabled();
      fireEvent.click(btn);
    }
    await act(settle);
    expect(rpcMocks.githubSaveConfig).not.toHaveBeenCalled();
    expect(rpcMocks.githubSyncNow).not.toHaveBeenCalled();

    // The sync section loaded fine and still saves.
    expect(screen.queryByTestId('sync-config-load-error')).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId('sync-save-btn'));
    await act(settle);
    expect(rpcMocks.saveSyncConfig).toHaveBeenCalledTimes(1);

    fireEvent.click(within(alert).getByRole('button', { name: en.commonRetry }));
    await act(settle);
    expect(within(card).queryByTestId('github-config-load-error')).not.toBeInTheDocument();
    expect(within(card).getByTestId('github-owner-input')).toHaveValue('gęś');
    const save = within(card).getByTestId('github-save-btn');
    expect(save).not.toBeDisabled();
    fireEvent.click(save);
    await act(settle);
    expect(rpcMocks.githubSaveConfig).toHaveBeenCalledTimes(1);
    expect(unhandled).toEqual([]);
  });

  it('shows an inline error when counting GitHub local changes fails, without an unhandled rejection', async () => {
    rpcMocks.githubLocalChanges.mockRejectedValueOnce(loadError());
    await openSyncSection();

    const card = screen.getByTestId('settings-github-card');
    const alert = within(card).getByTestId('github-local-changes-error');
    expect(alert).toHaveAttribute('role', 'alert');
    expect(alert).toHaveTextContent(POLISH_DETAIL);
    // The configuration itself loaded, so saving it stays possible.
    expect(within(card).queryByTestId('github-config-load-error')).not.toBeInTheDocument();
    expect(within(card).getByTestId('github-save-btn')).not.toBeDisabled();

    rpcMocks.githubLocalChanges.mockResolvedValueOnce({
      ...localChanges(),
      changes: [
        { path: 'Dziennik/żółw.md', kind: 'modified', proposed: false, diffPreview: '' },
      ],
    });
    fireEvent.click(within(alert).getByRole('button', { name: en.commonRetry }));
    await act(settle);
    expect(within(card).queryByTestId('github-local-changes-error')).not.toBeInTheDocument();
    expect(within(card).getByTestId('github-local-changes-count')).toHaveTextContent('1');
    expect(unhandled).toEqual([]);
  });

  it('shows an inline error and blocks saving when the Syncthing config fails to load', async () => {
    rpcMocks.syncthingGetConfig.mockRejectedValueOnce(loadError());
    await openSyncSection();

    const card = screen.getByTestId('settings-syncthing-card');
    const alert = within(card).getByTestId('syncthing-config-load-error');
    expect(alert).toHaveAttribute('role', 'alert');
    expect(alert).toHaveTextContent(POLISH_DETAIL);
    const save = within(card).getByTestId('syncthing-save-btn');
    expect(save).toBeDisabled();
    fireEvent.click(save);
    await act(settle);
    expect(rpcMocks.syncthingSaveConfig).not.toHaveBeenCalled();

    fireEvent.click(within(alert).getByRole('button', { name: en.commonRetry }));
    await act(settle);
    expect(within(card).queryByTestId('syncthing-config-load-error')).not.toBeInTheDocument();
    expect(within(card).getByTestId('syncthing-api-url-input')).toHaveValue(
      'http://192.168.1.5:8384',
    );
    expect(save).not.toBeDisabled();
    fireEvent.click(save);
    await act(settle);
    expect(rpcMocks.syncthingSaveConfig).toHaveBeenCalledTimes(1);
    expect(rpcMocks.syncthingSaveConfig.mock.calls[0]?.[0]).toMatchObject({
      apiUrl: 'http://192.168.1.5:8384',
      folderId: 'źdźbło',
    });
    expect(unhandled).toEqual([]);
  });

  it('ignores a config load that resolves after the view unmounted', async () => {
    let resolveSync!: (cfg: SyncConfigDto) => void;
    rpcMocks.getSyncConfig.mockReturnValueOnce(
      new Promise<SyncConfigDto>((r) => {
        resolveSync = r;
      }),
    );
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    await openSyncSection();
    cleanup();
    await act(async () => {
      resolveSync(syncConfig());
      await settle();
    });
    await waitFor(() => expect(unhandled).toEqual([]));
    expect(consoleError).not.toHaveBeenCalled();
    consoleError.mockRestore();
  });
});
