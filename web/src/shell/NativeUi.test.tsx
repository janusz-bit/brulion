import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  ANDROID_PLUGIN_NAME,
  ANDROID_SHARED_VAULT_PATH,
  BrulionClient,
  CLOSE_TO_TRAY_STORAGE_KEY,
  createMockTransport,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createPlatformTransport(platform: PlatformKind): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function installMockTauriInvoke(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      return cbId++;
    }
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
  return invoke;
}

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Native Tauri UI integration (VaultSwitcherModal & SettingsView)', () => {
  it('shows desktop folder picker and browse buttons in VaultSwitcherModal and opens picked directory', async () => {
    setViewportWidth(1280);
    let pickStep = 0;
    const invoke = installMockTauriInvoke((cmd) => {
      if (cmd === 'plugin:dialog|open') {
        pickStep += 1;
        return pickStep === 1 ? '/home/jan/PickedCreate' : '/home/jan/ExistingVault';
      }
      return undefined;
    });

    const client = new BrulionClient(createPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
    const modal = await screen.findByTestId('vault-switcher-modal');

    // Browse button fills the create-vault path input
    const browseBtn = within(modal).getByTestId('vault-browse-path-btn');
    fireEvent.click(browseBtn);
    await waitFor(() => {
      expect(within(modal).getByLabelText('Ścieżka folderu')).toHaveValue('/home/jan/PickedCreate');
    });

    // Open folder button directly opens the chosen vault
    const openFolderBtn = within(modal).getByTestId('vault-open-folder-btn');
    fireEvent.click(openFolderBtn);

    await waitFor(() => {
      expect(screen.queryByTestId('vault-switcher-modal')).not.toBeInTheDocument();
      expect(useAppStore.getState().vaultPath).toBe('/home/jan/ExistingVault');
    });

    expect(invoke).toHaveBeenCalledWith(
      'plugin:dialog|open',
      {
        options: expect.objectContaining({
          directory: true,
          multiple: false,
        }),
      },
      undefined,
    );
  });

  it('toggles desktop Close to system tray in SettingsView and invokes set_close_to_tray', async () => {
    setViewportWidth(1280);
    const invoke = installMockTauriInvoke(() => undefined);

    const client = new BrulionClient(createPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
    );
    const settings = await screen.findByTestId('settings-view');
    fireEvent.click(within(settings).getByRole('button', { name: 'Brulion' }));

    const toggle = await within(settings).findByTestId('settings-close-to-tray-toggle');
    // A switch as the settings' other toggles are, named by its row.
    expect(toggle).toHaveAttribute('role', 'switch');
    expect(toggle).toHaveAccessibleName('Zamykaj do zasobnika systemowego');
    expect(toggle).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(toggle);

    await waitFor(() => {
      expect(toggle).toHaveAttribute('aria-checked', 'false');
    });
    expect(window.localStorage.getItem(CLOSE_TO_TRAY_STORAGE_KEY)).toBe('false');
    expect(invoke).toHaveBeenCalledWith('set_close_to_tray', { enabled: false }, undefined);
  });

  it('shows Android shared storage quick action in VaultSwitcherModal and Android permissions card in SettingsView', async () => {
    setViewportWidth(390);
    let allFilesGranted = false;
    let notificationsGranted = false;
    let exactAlarmsGranted = false;

    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case `plugin:${ANDROID_PLUGIN_NAME}|has_all_files_access`:
          return { granted: allFilesGranted };
        case `plugin:${ANDROID_PLUGIN_NAME}|notification_permission`:
          return { granted: notificationsGranted };
        case `plugin:${ANDROID_PLUGIN_NAME}|can_schedule_exact`:
          return { granted: exactAlarmsGranted };
        case `plugin:${ANDROID_PLUGIN_NAME}|can_use_full_screen_intent`:
          return { granted: true };
        case `plugin:${ANDROID_PLUGIN_NAME}|request_notification_permission`:
          notificationsGranted = true;
          return { granted: true };
        case `plugin:${ANDROID_PLUGIN_NAME}|request_all_files_access`:
          allFilesGranted = true;
          return null;
        case `plugin:${ANDROID_PLUGIN_NAME}|request_exact_alarms`:
          exactAlarmsGranted = true;
          return null;
        case `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`:
          return { scheduled: 0, exact: false };
        case `plugin:${ANDROID_PLUGIN_NAME}|take_activation`:
          return {};
        default:
          return null;
      }
    });

    const client = new BrulionClient(createPlatformTransport('android'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open VaultSwitcherModal from mobile drawer
    fireEvent.click(screen.getByRole('button', { name: 'Otwórz menu nawigacji' }));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByTestId('mobile-vault-btn'));

    const modal = await screen.findByTestId('vault-switcher-modal');
    expect(within(modal).queryByTestId('vault-open-folder-btn')).not.toBeInTheDocument();
    expect(within(modal).queryByTestId('vault-browse-path-btn')).not.toBeInTheDocument();

    const sharedBlock = within(modal).getByTestId('vault-android-shared');
    expect(sharedBlock).toHaveTextContent(ANDROID_SHARED_VAULT_PATH);
    fireEvent.click(within(sharedBlock).getByTestId('vault-android-shared-btn'));

    await waitFor(() => {
      expect(screen.queryByTestId('vault-switcher-modal')).not.toBeInTheDocument();
      expect(useAppStore.getState().vaultPath).toBe(ANDROID_SHARED_VAULT_PATH);
    });

    // Navigate to Settings -> Vault
    fireEvent.click(screen.getByRole('button', { name: 'Otwórz menu nawigacji' }));
    const drawer2 = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer2).getByRole('button', { name: 'Ustawienia' }));
    const settings = await screen.findByTestId('settings-view');
    fireEvent.click(within(settings).getByRole('button', { name: 'Brulion' }));

    const permBlock = await within(settings).findByTestId('settings-android-permissions');
    expect(within(settings).queryByTestId('settings-close-to-tray-row')).not.toBeInTheDocument();

    // Verify initial states across all 4 rows
    await waitFor(() => {
      expect(within(permBlock).getByTestId('settings-android-perm-btn-allFiles')).toBeInTheDocument();
      expect(
        within(permBlock).getByTestId('settings-android-perm-btn-notifications'),
      ).toBeInTheDocument();
      expect(
        within(permBlock).getByTestId('settings-android-perm-btn-exactAlarms'),
      ).toBeInTheDocument();
      expect(
        within(permBlock).queryByTestId('settings-android-perm-btn-fullScreenIntent'),
      ).not.toBeInTheDocument();
    });

    // Request notifications -> immediate granted update
    fireEvent.click(within(permBlock).getByTestId('settings-android-perm-btn-notifications'));
    await waitFor(() => {
      expect(
        within(permBlock).queryByTestId('settings-android-perm-btn-notifications'),
      ).not.toBeInTheDocument();
    });
    expect(invoke).toHaveBeenCalledWith(
      `plugin:${ANDROID_PLUGIN_NAME}|request_notification_permission`,
      {},
      undefined,
    );

    // Request allFiles -> returns null, then window focus triggers re-check showing Granted
    fireEvent.click(within(permBlock).getByTestId('settings-android-perm-btn-allFiles'));
    window.dispatchEvent(new Event('focus'));
    await waitFor(() => {
      expect(
        within(permBlock).queryByTestId('settings-android-perm-btn-allFiles'),
      ).not.toBeInTheDocument();
    });
    expect(invoke).toHaveBeenCalledWith(
      `plugin:${ANDROID_PLUGIN_NAME}|request_all_files_access`,
      {},
      undefined,
    );

    // Request exactAlarms -> returns null, then visibilitychange triggers re-check showing Granted
    fireEvent.click(within(permBlock).getByTestId('settings-android-perm-btn-exactAlarms'));
    document.dispatchEvent(new Event('visibilitychange'));
    await waitFor(() => {
      expect(
        within(permBlock).queryByTestId('settings-android-perm-btn-exactAlarms'),
      ).not.toBeInTheDocument();
    });
    expect(invoke).toHaveBeenCalledWith(
      `plugin:${ANDROID_PLUGIN_NAME}|request_exact_alarms`,
      {},
      undefined,
    );
  });

  it('configures Nextcloud sync, tests connection, and saves settings in SettingsView on Tauri', async () => {
    setViewportWidth(1280);
    let storedConfig = {
      provider: 'local',
      serverUrl: '',
      remoteFolder: 'Brulion',
      username: '',
      hasPassword: false,
      localFolder: '',
      e2eEnabled: false,
      hasE2ePassphrase: false,
    };

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'sync_get_config':
          return storedConfig;
        case 'sync_test_connection':
          return {
            ok: true,
            message: 'Connection successful',
            resolvedUrl: 'https://cloud.example.com/remote.php/dav/files/jan/Brulion',
          };
        case 'sync_save_config': {
          const next = args.config as {
            provider: string;
            serverUrl: string;
            remoteFolder: string;
            username: string;
            password?: string | null;
            clearPassword?: boolean;
            localFolder: string;
            e2eEnabled?: boolean;
            e2ePassphrase?: string | null;
            clearE2ePassphrase?: boolean;
          };
          storedConfig = {
            provider: next.provider,
            serverUrl: next.serverUrl,
            remoteFolder: next.remoteFolder,
            username: next.username,
            hasPassword: next.clearPassword
              ? false
              : Boolean(next.password) || storedConfig.hasPassword,
            localFolder: next.localFolder,
            e2eEnabled: Boolean(next.e2eEnabled),
            hasE2ePassphrase: next.clearE2ePassphrase
              ? false
              : Boolean(next.e2ePassphrase) || storedConfig.hasE2ePassphrase,
          };
          return storedConfig;
        }
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
    );
    const settings = await screen.findByTestId('settings-view');
    fireEvent.click(within(settings).getByRole('button', { name: 'Synchronizacja' }));

    const syncConfigCard = await within(settings).findByTestId('settings-sync-config');
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('sync_get_config', {}, undefined);
    });

    // Switch provider to Nextcloud
    fireEvent.click(within(syncConfigCard).getByRole('tab', { name: 'Nextcloud' }));

    const urlInput = await within(syncConfigCard).findByTestId('sync-server-url-input');
    const folderInput = within(syncConfigCard).getByTestId('sync-remote-folder-input');
    const userInput = within(syncConfigCard).getByTestId('sync-username-input');
    const passInput = within(syncConfigCard).getByTestId('sync-password-input');

    fireEvent.change(urlInput, { target: { value: 'https://cloud.example.com' } });
    fireEvent.change(folderInput, { target: { value: 'Brulion' } });
    fireEvent.change(userInput, { target: { value: 'jan' } });
    fireEvent.change(passInput, { target: { value: 'nc-app-token-123' } });

    // Click "Sprawdź połączenie" (Test connection)
    fireEvent.click(within(syncConfigCard).getByTestId('sync-test-btn'));

    const testResult = await within(syncConfigCard).findByTestId('sync-test-result');
    expect(testResult).toHaveTextContent('Connection successful');
    expect(testResult).toHaveTextContent(
      'https://cloud.example.com/remote.php/dav/files/jan/Brulion',
    );
    expect(invoke).toHaveBeenCalledWith(
      'sync_test_connection',
      {
        config: {
          provider: 'nextcloud',
          serverUrl: 'https://cloud.example.com',
          remoteFolder: 'Brulion',
          username: 'jan',
          password: 'nc-app-token-123',
          clearPassword: false,
          localFolder: '',
          e2eEnabled: false,
          e2ePassphrase: null,
          clearE2ePassphrase: false,
          syncIntervalMinutes: 0,
        },
      },
      undefined,
    );

    // Click "Zapisz konfigurację" (Save configuration)
    fireEvent.click(within(syncConfigCard).getByTestId('sync-save-btn'));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'sync_save_config',
        {
          config: {
            provider: 'nextcloud',
            serverUrl: 'https://cloud.example.com',
            remoteFolder: 'Brulion',
            username: 'jan',
            password: 'nc-app-token-123',
            clearPassword: false,
            localFolder: '',
            e2eEnabled: false,
            e2ePassphrase: null,
            clearE2ePassphrase: false,
            syncIntervalMinutes: 0,
          },
        },
        undefined,
      );
      expect(within(syncConfigCard).getByTestId('sync-password-input')).toHaveValue('');
      expect(within(syncConfigCard).getByTestId('sync-clear-password-btn')).toBeInTheDocument();
    });
  });

  it('toggles E2E sync encryption, preserves and clears passphrase, and shows dismissible recovery key callout', async () => {
    setViewportWidth(1280);
    let storedConfig = {
      provider: 'folder',
      serverUrl: '',
      remoteFolder: 'Brulion',
      username: '',
      hasPassword: false,
      localFolder: '/mnt/sync/Encrypted',
      e2eEnabled: false,
      hasE2ePassphrase: false,
    };

    const recoveryKey = 'abcd-efgh-ijkl-mnop-qrst-uvwx-yz23-4567-abcd-efgh-ijkl-mnop-qrst';
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'sync_get_config':
          return storedConfig;
        case 'sync_save_config': {
          const next = args.config as {
            provider: string;
            serverUrl: string;
            remoteFolder: string;
            username: string;
            password?: string | null;
            clearPassword?: boolean;
            localFolder: string;
            e2eEnabled?: boolean;
            e2ePassphrase?: string | null;
            clearE2ePassphrase?: boolean;
          };
          storedConfig = {
            provider: next.provider,
            serverUrl: next.serverUrl,
            remoteFolder: next.remoteFolder,
            username: next.username,
            hasPassword: next.clearPassword
              ? false
              : Boolean(next.password) || storedConfig.hasPassword,
            localFolder: next.localFolder,
            e2eEnabled: Boolean(next.e2eEnabled),
            hasE2ePassphrase: next.clearE2ePassphrase
              ? false
              : Boolean(next.e2ePassphrase) || storedConfig.hasE2ePassphrase,
          };
          return storedConfig;
        }
        case 'sync_run_now':
          return {
            ok: true,
            state: 'synced',
            provider: 'Folder',
            lastSyncedAt: '23:15',
            uploaded: 1,
            downloaded: 0,
            deleted: 0,
            merged: 0,
            conflicts: 0,
            message: 'Synced (↑1 ↓0 ⇄0 −0)',
            encrypted: true,
            recoveryKey,
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
    );
    const settings = await screen.findByTestId('settings-view');
    fireEvent.click(within(settings).getByRole('button', { name: 'Synchronizacja' }));

    const syncConfigCard = await within(settings).findByTestId('settings-sync-config');
    const e2eSection = await within(syncConfigCard).findByTestId('settings-sync-e2e');
    const e2eToggle = within(e2eSection).getByTestId('sync-e2e-toggle');

    expect(e2eToggle).toHaveAttribute('role', 'switch');
    expect(e2eToggle).toHaveAttribute('aria-checked', 'false');
    expect(within(e2eSection).queryByTestId('sync-e2e-passphrase-input')).not.toBeInTheDocument();

    // Enable E2E encryption, type passphrase, and save
    fireEvent.click(e2eToggle);
    expect(e2eToggle).toHaveAttribute('aria-checked', 'true');

    const passphraseInput = within(e2eSection).getByTestId('sync-e2e-passphrase-input');
    fireEvent.change(passphraseInput, {
      target: { value: 'correct-horse-battery-staple' },
    });
    fireEvent.click(within(syncConfigCard).getByTestId('sync-save-btn'));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'sync_save_config',
        {
          config: {
            provider: 'folder',
            serverUrl: '',
            remoteFolder: 'Brulion',
            username: '',
            password: null,
            clearPassword: false,
            localFolder: '/mnt/sync/Encrypted',
            e2eEnabled: true,
            e2ePassphrase: 'correct-horse-battery-staple',
            clearE2ePassphrase: false,
            syncIntervalMinutes: 0,
          },
        },
        undefined,
      );
      expect(within(e2eSection).getByTestId('sync-e2e-passphrase-input')).toHaveValue('');
      expect(within(e2eSection).getByTestId('sync-clear-e2e-passphrase-btn')).toBeInTheDocument();
    });

    // Re-saving without entering a new passphrase preserves the saved passphrase (null + clear=false)
    fireEvent.click(within(syncConfigCard).getByTestId('sync-save-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'sync_save_config',
        {
          config: {
            provider: 'folder',
            serverUrl: '',
            remoteFolder: 'Brulion',
            username: '',
            password: null,
            clearPassword: false,
            localFolder: '/mnt/sync/Encrypted',
            e2eEnabled: true,
            e2ePassphrase: null,
            clearE2ePassphrase: false,
            syncIntervalMinutes: 0,
          },
        },
        undefined,
      );
    });

    // Trigger sync -> first encrypted run surfaces one-time recovery key callout
    fireEvent.click(within(settings).getByRole('button', { name: 'Synchronizuj teraz' }));

    const callout = await within(syncConfigCard).findByTestId('sync-recovery-key-callout');
    expect(within(callout).getByTestId('sync-recovery-key-value')).toHaveTextContent(recoveryKey);

    // The key is copied as a secret (kept out of clipboard histories), not as ordinary text.
    fireEvent.click(within(callout).getByTestId('sync-recovery-key-copy-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('clipboard_copy_secret', { text: recoveryKey }, undefined);
    });
    expect(writeText).not.toHaveBeenCalled();

    fireEvent.click(within(callout).getByTestId('sync-recovery-key-dismiss-btn'));
    await waitFor(() => {
      expect(
        within(syncConfigCard).queryByTestId('sync-recovery-key-callout'),
      ).not.toBeInTheDocument();
    });

    // Clear saved E2E passphrase, disable E2E, and save
    fireEvent.click(within(e2eSection).getByTestId('sync-clear-e2e-passphrase-btn'));
    fireEvent.click(within(e2eSection).getByTestId('sync-e2e-toggle'));
    fireEvent.click(within(syncConfigCard).getByTestId('sync-save-btn'));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'sync_save_config',
        {
          config: {
            provider: 'folder',
            serverUrl: '',
            remoteFolder: 'Brulion',
            username: '',
            password: null,
            clearPassword: false,
            localFolder: '/mnt/sync/Encrypted',
            e2eEnabled: false,
            e2ePassphrase: null,
            clearE2ePassphrase: true,
            syncIntervalMinutes: 0,
          },
        },
        undefined,
      );
      expect(storedConfig.hasE2ePassphrase).toBe(false);
    });
  });

  it('configures Anthropic and OpenAI-compatible AI providers in SettingsView, tests connection, saves, and shows badge in AgentsView', async () => {
    setViewportWidth(1280);
    let storedAiConfig = {
      provider: 'none',
      baseUrl: '',
      model: '',
      hasApiKey: false,
      systemPrompt: '',
      effectiveModel: '',
    };

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'ai_get_config':
          return storedAiConfig;
        case 'ai_test_connection': {
          const cfg = args.config as { model?: string; provider?: string };
          return {
            ok: true,
            message: `Connected (${cfg.model || 'claude-sonnet-4-5'}): OK`,
            model: cfg.model || 'claude-sonnet-4-5',
          };
        }
        case 'ai_save_config': {
          const next = args.config as {
            provider: string;
            baseUrl: string;
            model: string;
            apiKey?: string | null;
            clearApiKey?: boolean;
            systemPrompt: string;
          };
          storedAiConfig = {
            provider: next.provider,
            baseUrl: next.baseUrl,
            model: next.model,
            hasApiKey: next.clearApiKey
              ? false
              : Boolean(next.apiKey) || storedAiConfig.hasApiKey,
            systemPrompt: next.systemPrompt,
            effectiveModel:
              next.provider === 'none' ? '' : next.model || 'claude-opus-5-5',
          };
          return storedAiConfig;
        }
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open Agents view first -> unconfigured state shows 1-click "Skonfiguruj AI" button
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agenci' }),
    );
    const agentsView = await screen.findByTestId('agents-view');
    const configureBtn = await within(agentsView).findByTestId('agents-configure-ai-btn');
    fireEvent.click(configureBtn);

    // Clicking "Skonfiguruj AI" opens Settings directly on the AI section
    const settings = await screen.findByTestId('settings-view');
    const aiSection = await within(settings).findByTestId('settings-ai-section');
    const aiCard = await within(aiSection).findByTestId('settings-ai-config');

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('ai_get_config', {}, undefined);
    });

    // Switch provider to Anthropic (Claude)
    fireEvent.click(within(aiCard).getByTestId('settings-ai-provider-anthropic'));

    const modelInput = await within(aiCard).findByTestId('ai-model-input');
    const baseUrlInput = within(aiCard).getByTestId('ai-base-url-input');
    const apiKeyInput = within(aiCard).getByTestId('ai-api-key-input');
    const promptInput = within(aiCard).getByTestId('ai-system-prompt-input');

    fireEvent.change(modelInput, { target: { value: 'claude-sonnet-4-5' } });
    fireEvent.change(apiKeyInput, { target: { value: 'sk-ant-live-key' } });
    fireEvent.change(promptInput, { target: { value: 'Odpowiadaj zwięźle.' } });

    // Test connection
    fireEvent.click(within(aiCard).getByTestId('ai-test-btn'));
    const testResult = await within(aiCard).findByTestId('ai-test-result');
    expect(testResult).toHaveTextContent('Connected (claude-sonnet-4-5): OK');
    expect(invoke).toHaveBeenCalledWith(
      'ai_test_connection',
      {
        config: {
          provider: 'anthropic',
          baseUrl: '',
          model: 'claude-sonnet-4-5',
          apiKey: 'sk-ant-live-key',
          clearApiKey: false,
          systemPrompt: 'Odpowiadaj zwięźle.',
        },
      },
      undefined,
    );

    // Save configuration
    fireEvent.click(within(aiCard).getByTestId('ai-save-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'ai_save_config',
        {
          config: {
            provider: 'anthropic',
            baseUrl: '',
            model: 'claude-sonnet-4-5',
            apiKey: 'sk-ant-live-key',
            clearApiKey: false,
            systemPrompt: 'Odpowiadaj zwięźle.',
          },
        },
        undefined,
      );
      expect(within(aiCard).getByTestId('ai-api-key-input')).toHaveValue('');
      expect(within(aiCard).getByTestId('ai-clear-api-key-btn')).toBeInTheDocument();
    });

    // Also verify switching to OpenAI-compatible (Ollama) updates base URL and model cleanly
    fireEvent.click(within(aiCard).getByTestId('settings-ai-provider-openai'));
    fireEvent.change(baseUrlInput, { target: { value: 'http://localhost:11434/v1' } });
    fireEvent.change(modelInput, { target: { value: 'llama3.2' } });
    fireEvent.click(within(aiCard).getByTestId('ai-save-btn'));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'ai_save_config',
        {
          config: {
            provider: 'openai',
            baseUrl: 'http://localhost:11434/v1',
            model: 'llama3.2',
            apiKey: null,
            clearApiKey: false,
            systemPrompt: 'Odpowiadaj zwięźle.',
          },
        },
        undefined,
      );
    });

    // Return to Agents view -> header badge shows configured provider & model
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agenci' }),
    );
    const agentsAfter = await screen.findByTestId('agents-view');
    const badge = await within(agentsAfter).findByTestId('agents-ai-provider-badge');
    expect(badge).toHaveTextContent('OpenAI · llama3.2');
  });
});
