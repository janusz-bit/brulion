import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { en } from '@/i18n/en';
import {
  BrulionClient,
  createMockTransport,
  type AndroidPermissionsState,
  type AppSettingsSnapshot,
  type CalDavConfigDto,
  type CalDavTestResult,
  type FlashcardsSaveSettingsParams,
  type FlashcardsSettingsDto,
  type McpSupervisorStatusDto,
  type PublishTargetDto,
  type PublishTargetRunResult,
  type RemindersStatusDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type UiLayoutPatch,
  type UiLayoutSnapshot,
  type VaultAutomationRuleListDto,
  type VaultConfigDto,
  type VaultConfigPatch,
} from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';

const tauriMocks = vi.hoisted(() => ({
  isTauriRuntime: vi.fn(() => false),
}));

const bridgeMocks = vi.hoisted(() => ({
  mcpSupervisorStatus: vi.fn(),
  subscribeMcpStatus: vi.fn(() => () => {}),
  automationRulesList: vi.fn(),
  automationRulesTestFire: vi.fn(),
  subscribeAutomationRuleFired: vi.fn(() => () => {}),
  automationUriStatus: vi.fn(),
  automationUriBuild: vi.fn(),
  hookServerStatus: vi.fn(),
  subscribeHookServerStatus: vi.fn(() => () => {}),
  caldavGetConfig: vi.fn(),
  caldavTestConnection: vi.fn(),
  getRemindersStatus: vi.fn(),
  getBrowserNotificationState: vi.fn(() => 'granted' as NotificationPermission),
  subscribePwaState: vi.fn(() => () => {}),
  publishListTargets: vi.fn(),
  publishRunTarget: vi.fn(),
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    isTauriRuntime: tauriMocks.isTauriRuntime,
    mcpSupervisorStatus: bridgeMocks.mcpSupervisorStatus,
    subscribeMcpStatus: bridgeMocks.subscribeMcpStatus,
    automationRulesList: bridgeMocks.automationRulesList,
    automationRulesTestFire: bridgeMocks.automationRulesTestFire,
    subscribeAutomationRuleFired: bridgeMocks.subscribeAutomationRuleFired,
    automationUriStatus: bridgeMocks.automationUriStatus,
    automationUriBuild: bridgeMocks.automationUriBuild,
    hookServerStatus: bridgeMocks.hookServerStatus,
    subscribeHookServerStatus: bridgeMocks.subscribeHookServerStatus,
    caldavGetConfig: bridgeMocks.caldavGetConfig,
    caldavTestConnection: bridgeMocks.caldavTestConnection,
    getRemindersStatus: bridgeMocks.getRemindersStatus,
    getBrowserNotificationState: bridgeMocks.getBrowserNotificationState,
    subscribePwaState: bridgeMocks.subscribePwaState,
    publishListTargets: bridgeMocks.publishListTargets,
    publishRunTarget: bridgeMocks.publishRunTarget,
  };
});

vi.mock('@/rpc/nativeBridge', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc/nativeBridge')>();
  return {
    ...actual,
    mcpSupervisorStatus: bridgeMocks.mcpSupervisorStatus,
    subscribeMcpStatus: bridgeMocks.subscribeMcpStatus,
    automationRulesList: bridgeMocks.automationRulesList,
    automationRulesTestFire: bridgeMocks.automationRulesTestFire,
    subscribeAutomationRuleFired: bridgeMocks.subscribeAutomationRuleFired,
    automationUriStatus: bridgeMocks.automationUriStatus,
    automationUriBuild: bridgeMocks.automationUriBuild,
    hookServerStatus: bridgeMocks.hookServerStatus,
    subscribeHookServerStatus: bridgeMocks.subscribeHookServerStatus,
    caldavGetConfig: bridgeMocks.caldavGetConfig,
    caldavTestConnection: bridgeMocks.caldavTestConnection,
    getRemindersStatus: bridgeMocks.getRemindersStatus,
    getBrowserNotificationState: bridgeMocks.getBrowserNotificationState,
    publishListTargets: bridgeMocks.publishListTargets,
    publishRunTarget: bridgeMocks.publishRunTarget,
  };
});

import { SecretPill, SettingsAutomationM9b } from './SettingsAutomationM9b';
import { SettingsCalDavCard } from './SettingsCalDavCard';
import { SettingsFlashcardsCard } from './SettingsFlashcardsCard';
import { SettingsLayoutSection } from './SettingsLayoutSection';
import { SettingsMcpSupervisorCard } from './SettingsMcpSupervisorCard';
import { SettingsMediaSection } from './SettingsMediaSection';
import { SettingsRemindersSection } from './SettingsRemindersSection';
import { SettingsVaultStructure } from './SettingsVaultStructure';
import { SettingsView } from './SettingsView';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function settle() {
  for (let i = 0; i < 12; i += 1) await Promise.resolve();
}

function readSaveStatus(testId: string): 'idle' | 'saving' | 'saved' | 'error' {
  const el = screen.getByTestId(testId);
  if (el.classList.contains('sp-save-status--saved')) return 'saved';
  if (el.classList.contains('sp-save-status--error')) return 'error';
  return el.textContent === en.settingsSaving ? 'saving' : 'idle';
}

function makeLayoutDto(): UiLayoutSnapshot {
  return {
    sidebarHidden: false,
    railExpands: true,
    tabBar: true,
    layoutFollowsNotebook: false,
    railItems: [
      { id: 'journals', visible: true, separatorAfter: false },
      { id: 'tasks', visible: true, separatorAfter: false },
    ],
    sidebarSections: [
      { id: 'pages', visible: true, separatorAfter: false },
      { id: 'favorites', visible: true, separatorAfter: false },
    ],
    bottomNavTabs: ['journals', 'tasks'],
    maxBottomTabs: 5,
    availableMoreIds: ['favorite', 'rename'],
    moreHidden: [],
    dslText: 'layout v1',
    warnings: [],
  };
}

function makeMcpStatus(): McpSupervisorStatusDto {
  return {
    available: true,
    state: 'running',
    enabled: true,
    port: 8780,
    endpoint: 'http://127.0.0.1:8780/mcp',
    publicUrl: '',
    readOnly: false,
    hasPassword: false,
    vaultPath: '/vault',
    failures: 0,
    maxFailures: 5,
    nextRestartDelayMs: 0,
    cliCommandPreview: 'brulion-cli mcp',
    error: '',
    log: [],
  };
}

function makeAutomationRulesList(): VaultAutomationRuleListDto {
  return {
    backgroundLoopActive: true,
    lastScheduleCheckAt: '12:00',
    rules: [
      {
        id: 'rule-zażółć',
        name: 'Zażółć gęślą jaźń',
        enabled: true,
        trigger: 'task_completed',
        filterFolder: '',
        filterTag: '',
        filterContains: '',
        action: 'append_daily',
        actionTarget: '',
        actionPayload: '- {{task}}',
        cooldownSeconds: 10,
        runCount: 1,
        lastStatus: 'ok',
        lastError: '',
        lastTriggeredAt: '',
      },
    ],
  };
}

function makeCalDavConfig(): CalDavConfigDto {
  return {
    enabled: true,
    serverUrl: 'https://caldav.example.test/dav',
    username: 'janusz@example.test',
    hasPassword: true,
    emailAddresses: ['janusz@example.test'],
    calendarUrl: 'https://caldav.example.test/dav/kalendarz-łódź',
    taskListUrl: '',
    icsFeedUrls: [],
    syncTasksBidirectional: false,
    alarmsEnabled: true,
    lastSyncedAt: '',
    extraAccounts: [],
  };
}

function makeRemindersStatus(): RemindersStatusDto {
  return {
    backend: 'dbus',
    canShow: true,
    remindersEnabled: true,
    snoozeMinutes: 10,
    alarmRingMinutes: 10,
    notifyMissed: true,
    backgroundCheckMinutes: 30,
    reminderSound: { mode: 'default', uri: '', title: '' },
    alarmSound: { mode: 'default', uri: '', title: '' },
    offeredSoundModes: ['default', 'custom', 'silent'],
    supportsSoundFiles: true,
    themeSounds: ['bell'],
    hasSystemSoundPicker: false,
    hasSystemSoundSettings: false,
    upcomingCount: 0,
    ringingCount: 0,
    nextFireAt: '',
    upcoming: [],
    missed: [],
  };
}

const ALL_ANDROID_PERMS: AndroidPermissionsState = {
  allFiles: true,
  notifications: true,
  exactAlarms: true,
  fullScreenIntent: true,
};

describe('Settings save-status sections: unmount safety, overlapping saves, and retry', () => {
  const storeUpdateSettings = useAppStore.getState().updateSettings;
  const storeUpdateUiLayout = useAppStore.getState().updateUiLayout;
  let consoleError: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    vi.useFakeTimers();
    tauriMocks.isTauriRuntime.mockReturnValue(false);
    consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    consoleError.mockRestore();
    useAppStore.setState({
      updateSettings: storeUpdateSettings,
      updateUiLayout: storeUpdateUiLayout,
    });
  });

  describe('SettingsMediaSection', () => {
    let saves: { patch: Partial<AppSettingsSnapshot>; save: ReturnType<typeof deferred<void>> }[];

    beforeEach(() => {
      saves = [];
      const mockTransport = createMockTransport({ language: 'en' });
      const client = new BrulionClient(mockTransport);
      useAppStore.setState({
        client,
        platform: 'linux',
        language: 'en',
        settings: mockAppSettings({ language: 'en', ocrEnabled: false, semanticAutoIndex: true }),
        updateSettings: (patch) => {
          const save = deferred<void>();
          saves.push({ patch, save });
          return save.promise;
        },
      });
    });

    it('leaves no timer behind when unmounted mid-flight and the save resolves', async () => {
      const view = render(<SettingsMediaSection />);
      await act(settle);

      fireEvent.click(screen.getByTestId('settings-ocr-toggle'));
      expect(readSaveStatus('settings-media-status')).toBe('saving');
      expect(vi.getTimerCount()).toBe(0);

      view.unmount();
      await act(async () => {
        saves[0]!.save.resolve(undefined);
        await settle();
      });

      expect(vi.getTimerCount()).toBe(0);
      vi.advanceTimersByTime(5000);
      expect(consoleError).not.toHaveBeenCalled();
    });

    it('handles overlapping saves, keeps "error" when an earlier save fails, retries the failed patch, and clears active timer on unmount', async () => {
      const view = render(<SettingsMediaSection />);
      await act(settle);

      fireEvent.click(screen.getByTestId('settings-ocr-toggle'));
      fireEvent.click(screen.getByTestId('settings-semantic-auto-reindex'));
      expect(saves.map((s) => s.patch)).toEqual([
        { ocrEnabled: true },
        { semanticAutoIndex: false },
      ]);

      await act(async () => {
        saves[0]!.save.reject(new Error('zapis OCR nie powiódł się'));
        await settle();
      });
      expect(readSaveStatus('settings-media-status')).toBe('saving');
      expect(vi.getTimerCount()).toBe(0);

      await act(async () => {
        saves[1]!.save.resolve(undefined);
        await settle();
      });
      expect(readSaveStatus('settings-media-status')).toBe('error');
      expect(vi.getTimerCount()).toBe(0);

      fireEvent.click(
        within(screen.getByTestId('settings-media-status')).getByRole('button', {
          name: en.commonRetry,
        }),
      );
      expect(saves).toHaveLength(3);
      expect(saves[2]!.patch).toEqual({ ocrEnabled: true });

      await act(async () => {
        saves[2]!.save.resolve(undefined);
        await settle();
      });
      expect(readSaveStatus('settings-media-status')).toBe('saved');
      expect(vi.getTimerCount()).toBe(1);

      view.unmount();
      expect(vi.getTimerCount()).toBe(0);
      expect(consoleError).not.toHaveBeenCalled();
    });
  });

  describe('SettingsLayoutSection', () => {
    let saves: {
      patch: UiLayoutPatch;
      save: ReturnType<typeof deferred<UiLayoutSnapshot | null>>;
    }[];

    beforeEach(() => {
      saves = [];
      useAppStore.setState({
        language: 'en',
        platform: 'linux',
        extensions: [],
        uiLayout: makeLayoutDto(),
        updateUiLayout: (patch) => {
          const save = deferred<UiLayoutSnapshot | null>();
          saves.push({ patch, save });
          return save.promise;
        },
      });
    });

    it('leaves no timer behind when unmounted mid-flight and the save resolves', async () => {
      const view = render(<SettingsLayoutSection />);
      fireEvent.click(screen.getByTestId('settings-layout-toggle-sidebarHidden'));
      expect(readSaveStatus('settings-layout-status')).toBe('saving');
      expect(vi.getTimerCount()).toBe(0);

      view.unmount();
      await act(async () => {
        saves[0]!.save.resolve(null);
        await settle();
      });

      expect(vi.getTimerCount()).toBe(0);
      vi.advanceTimersByTime(5000);
      expect(consoleError).not.toHaveBeenCalled();
    });

    it('keeps "saving" until overlapping saves settle, surfaces earlier failure, retries failed patch, and cleans up on unmount', async () => {
      const view = render(<SettingsLayoutSection />);
      fireEvent.click(screen.getByTestId('settings-layout-toggle-sidebarHidden'));
      fireEvent.click(screen.getByTestId('settings-layout-toggle-tabBar'));
      expect(saves.map((s) => s.patch)).toEqual([{ sidebarHidden: true }, { tabBar: false }]);

      await act(async () => {
        saves[0]!.save.reject(new Error('błąd układu'));
        await settle();
      });
      expect(readSaveStatus('settings-layout-status')).toBe('saving');

      await act(async () => {
        saves[1]!.save.resolve(null);
        await settle();
      });
      expect(readSaveStatus('settings-layout-status')).toBe('error');

      fireEvent.click(
        within(screen.getByTestId('settings-layout-status')).getByRole('button', {
          name: en.commonRetry,
        }),
      );
      expect(saves).toHaveLength(3);
      expect(saves[2]!.patch).toEqual({ sidebarHidden: true });

      await act(async () => {
        saves[2]!.save.resolve(null);
        await settle();
      });
      expect(readSaveStatus('settings-layout-status')).toBe('saved');
      expect(vi.getTimerCount()).toBe(1);

      view.unmount();
      expect(vi.getTimerCount()).toBe(0);
      expect(consoleError).not.toHaveBeenCalled();
    });
  });

  describe('SettingsFlashcardsCard', () => {
    let saves: {
      patch: FlashcardsSaveSettingsParams;
      save: ReturnType<typeof deferred<FlashcardsSettingsDto>>;
    }[];
    let baseSettings: FlashcardsSettingsDto;

    beforeEach(async () => {
      saves = [];
      const mockTransport = createMockTransport({ language: 'en' });
      baseSettings = await mockTransport.call('flashcards.getSettings', {});
      const client = new BrulionClient({
        kind: 'mock',
        async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
          if (method === 'flashcards.saveSettings') {
            const patch = params as FlashcardsSaveSettingsParams;
            const save = deferred<FlashcardsSettingsDto>();
            saves.push({ patch, save });
            return save.promise as Promise<RpcResult<M>>;
          }
          return mockTransport.call(method, params);
        },
        subscribe: (l) => mockTransport.subscribe(l),
      });
      useAppStore.setState({
        client,
        vaultPath: '/vault/fiszki',
        language: 'en',
      });
    });

    it('leaves no timer behind when unmounted mid-flight and the save resolves', async () => {
      const view = render(<SettingsFlashcardsCard />);
      await act(settle);
      await act(async () => {
        vi.advanceTimersByTime(0);
      });

      fireEvent.click(screen.getByTestId('settings-flashcards-typeAnswer'));
      expect(readSaveStatus('settings-flashcards-status')).toBe('saving');
      expect(vi.getTimerCount()).toBe(0);

      view.unmount();
      await act(async () => {
        saves[0]!.save.resolve({ ...baseSettings, typeAnswer: !baseSettings.typeAnswer });
        await settle();
      });

      expect(vi.getTimerCount()).toBe(0);
      vi.advanceTimersByTime(5000);
      expect(consoleError).not.toHaveBeenCalled();
    });

    it('handles overlapping saves, retries only the failed patch, and clears timer on unmount', async () => {
      const view = render(<SettingsFlashcardsCard />);
      await act(settle);
      await act(async () => {
        vi.advanceTimersByTime(0);
      });

      fireEvent.click(screen.getByTestId('settings-flashcards-typeAnswer'));
      fireEvent.click(screen.getByTestId('settings-flashcards-openRandomNote'));
      expect(saves).toHaveLength(2);
      const firstPatch = saves[0]!.patch;

      await act(async () => {
        saves[0]!.save.reject(new Error('błąd zapisu fiszek'));
        await settle();
      });
      expect(readSaveStatus('settings-flashcards-status')).toBe('saving');

      await act(async () => {
        saves[1]!.save.resolve({ ...baseSettings, openRandomNote: !baseSettings.openRandomNote });
        await settle();
      });
      expect(readSaveStatus('settings-flashcards-status')).toBe('error');

      fireEvent.click(
        within(screen.getByTestId('settings-flashcards-status')).getByRole('button', {
          name: en.commonRetry,
        }),
      );
      expect(saves).toHaveLength(3);
      expect(saves[2]!.patch).toEqual(firstPatch);

      await act(async () => {
        saves[2]!.save.resolve({ ...baseSettings, ...firstPatch });
        await settle();
      });
      expect(readSaveStatus('settings-flashcards-status')).toBe('saved');
      expect(vi.getTimerCount()).toBe(1);

      view.unmount();
      expect(vi.getTimerCount()).toBe(0);
      expect(consoleError).not.toHaveBeenCalled();
    });
  });

  describe('SettingsVaultStructure', () => {
    let saves: {
      patch: VaultConfigPatch;
      save: ReturnType<typeof deferred<VaultConfigDto>>;
    }[];
    let baseVaultConfig: VaultConfigDto;

    beforeEach(async () => {
      saves = [];
      const mockTransport = createMockTransport({ language: 'en' });
      baseVaultConfig = await mockTransport.call('vault.getConfig', {});
      const client = new BrulionClient({
        kind: 'mock',
        async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
          if (method === 'vault.setConfig') {
            const patch = params as VaultConfigPatch;
            const save = deferred<VaultConfigDto>();
            saves.push({ patch, save });
            return save.promise as Promise<RpcResult<M>>;
          }
          return mockTransport.call(method, params);
        },
        subscribe: (l) => mockTransport.subscribe(l),
      });
      useAppStore.setState({
        client,
        vaultPath: '/vault/notatki-łódź',
        language: 'en',
      });
    });

    it('leaves no timer behind when unmounted mid-flight and the save resolves', async () => {
      const view = render(<SettingsVaultStructure />);
      await act(settle);

      fireEvent.click(screen.getByTestId('settings-vault-field-saveObsidianSettings'));
      expect(readSaveStatus('settings-vault-config-status')).toBe('saving');
      expect(vi.getTimerCount()).toBe(0);

      view.unmount();
      await act(async () => {
        saves[0]!.save.resolve({
          ...baseVaultConfig,
          saveObsidianSettings: !baseVaultConfig.saveObsidianSettings,
        });
        await settle();
      });

      expect(vi.getTimerCount()).toBe(0);
      vi.advanceTimersByTime(5000);
      expect(consoleError).not.toHaveBeenCalled();
    });

    it('handles overlapping saves, retries only the failed patch, and clears timer on unmount', async () => {
      const view = render(<SettingsVaultStructure />);
      await act(settle);

      fireEvent.click(screen.getByTestId('settings-vault-field-saveObsidianSettings'));
      fireEvent.click(screen.getByTestId('settings-vault-field-followsOutsideLinks'));
      expect(saves).toHaveLength(2);
      const firstPatch = saves[0]!.patch;

      await act(async () => {
        saves[0]!.save.reject(new Error('błąd konfiguracji notatnika'));
        await settle();
      });
      expect(readSaveStatus('settings-vault-config-status')).toBe('saving');

      await act(async () => {
        saves[1]!.save.resolve({
          ...baseVaultConfig,
          followsOutsideLinks: !baseVaultConfig.followsOutsideLinks,
        });
        await settle();
      });
      expect(readSaveStatus('settings-vault-config-status')).toBe('error');

      fireEvent.click(
        within(screen.getByTestId('settings-vault-config-status')).getByRole('button', {
          name: en.commonRetry,
        }),
      );
      expect(saves).toHaveLength(3);
      expect(saves[2]!.patch).toEqual(firstPatch);

      await act(async () => {
        saves[2]!.save.resolve({ ...baseVaultConfig, ...firstPatch });
        await settle();
      });
      expect(readSaveStatus('settings-vault-config-status')).toBe('saved');
      expect(vi.getTimerCount()).toBe(1);

      view.unmount();
      expect(vi.getTimerCount()).toBe(0);
      expect(consoleError).not.toHaveBeenCalled();
    });
  });
});

describe('Settings one-shot timers: replacement cancellation and unmount cleanup', () => {
  const storePushToast = useAppStore.getState().pushToast;
  let consoleError: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.clearAllMocks();
    tauriMocks.isTauriRuntime.mockReturnValue(false);
    bridgeMocks.subscribeMcpStatus.mockReturnValue(() => {});
    bridgeMocks.subscribeAutomationRuleFired.mockReturnValue(() => {});
    bridgeMocks.subscribeHookServerStatus.mockReturnValue(() => {});
    bridgeMocks.subscribePwaState.mockReturnValue(() => {});
    bridgeMocks.getBrowserNotificationState.mockReturnValue('granted');
    consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    useAppStore.setState({ language: 'en', toasts: [], pushToast: vi.fn() });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    consoleError.mockRestore();
    useAppStore.setState({ pushToast: storePushToast });
  });

  it('SettingsMcpSupervisorCard cancels prior copy timer and clears it on unmount', async () => {
    bridgeMocks.mcpSupervisorStatus.mockResolvedValue(makeMcpStatus());
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    const view = render(<SettingsMcpSupervisorCard nativeTauri />);
    await act(settle);

    const copyBtn = screen.getByTestId('mcp-remote-endpoint-copy');
    fireEvent.click(copyBtn);
    expect(copyBtn).toHaveTextContent(en.commonCopied);
    expect(vi.getTimerCount()).toBe(1);

    // Click again after 1000ms: previous timer must be cancelled so state stays "Copied" at +1000ms.
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    fireEvent.click(copyBtn);
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(copyBtn).toHaveTextContent(en.commonCopied);

    // Unmount before the remaining 500ms expire: no timer may remain.
    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(5000);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('SettingsAutomationM9b SecretPill cancels prior copy timer and clears it on unmount', async () => {
    const onCopy = vi.fn();
    const view = render(
      <SecretPill
        value="sekret-żółć-123"
        copyLabel="Copy key"
        ariaLabel="Key"
        onCopy={onCopy}
        testId="secret-pill"
      />,
    );

    const copyBtn = screen.getByTestId('secret-pill-copy');
    fireEvent.click(copyBtn);
    expect(copyBtn).toHaveTextContent(en.commonCopied);
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    fireEvent.click(copyBtn);
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(copyBtn).toHaveTextContent(en.commonCopied);

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(5000);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('SettingsAutomationM9b VaultRulesCard clears form-focus and test-fire timers on unmount and replacement', async () => {
    bridgeMocks.automationRulesList.mockResolvedValue(makeAutomationRulesList());
    bridgeMocks.automationUriStatus.mockResolvedValue({
      policy: 'ask',
      hasKey: false,
      key: '',
      vaultPath: '',
    });
    bridgeMocks.automationUriBuild.mockResolvedValue({
      uri: 'brulion://capture',
      redactedUri: 'brulion://capture',
    });
    bridgeMocks.hookServerStatus.mockResolvedValue({
      state: 'off',
      enabled: false,
      address: 'local',
      port: 8791,
      baseUrl: 'http://127.0.0.1:8791',
      publicUrl: '',
      tailnetName: '',
      tokenEnvVar: 'BRULION_APP_HOOK_TOKEN',
      maskedToken: '',
      error: '',
      log: [],
    });

    // 1. Opening the new-rule form schedules a 20ms focus timer; unmounting before it fires clears it.
    const viewFocus = render(<SettingsAutomationM9b nativeTauri />);
    await act(settle);
    fireEvent.click(screen.getByTestId('vault-rules-new-btn'));
    expect(vi.getTimerCount()).toBe(1);
    viewFocus.unmount();
    expect(vi.getTimerCount()).toBe(0);

    // 2. Unmounting while test-fire is in flight leaves no timer after the RPC resolves.
    const inflightTest = deferred<{ ok: boolean; summary: string }>();
    bridgeMocks.automationRulesTestFire.mockReturnValueOnce(inflightTest.promise);
    const viewInflight = render(<SettingsAutomationM9b nativeTauri />);
    await act(settle);
    fireEvent.click(screen.getByTestId('vault-rule-test-rule-zażółć'));
    viewInflight.unmount();
    await act(async () => {
      inflightTest.resolve({ ok: true, summary: 'Wykonano test' });
      await settle();
    });
    expect(vi.getTimerCount()).toBe(0);

    // 3. Re-running test-fire within 6000ms replaces the old timer and unmount clears it.
    bridgeMocks.automationRulesTestFire.mockResolvedValue({ ok: true, summary: 'Gotowe' });
    const viewReplace = render(<SettingsAutomationM9b nativeTauri />);
    await act(settle);
    fireEvent.click(screen.getByTestId('vault-rule-test-rule-zażółć'));
    await act(settle);
    expect(screen.getByTestId('vault-rule-result-rule-zażółć')).toBeInTheDocument();
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(4000);
    });
    fireEvent.click(screen.getByTestId('vault-rule-test-rule-zażółć'));
    await act(settle);
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(3000);
    });
    // Still visible because the earlier 6000ms timer was cancelled.
    expect(screen.getByTestId('vault-rule-result-rule-zażółć')).toBeInTheDocument();

    viewReplace.unmount();
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(10_000);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('SettingsRemindersSection cancels prior snooze/alarm range-hint timers and clears both on unmount', async () => {
    const status = makeRemindersStatus();
    bridgeMocks.getRemindersStatus.mockResolvedValue(status);
    const onUpdateSettings = vi.fn().mockResolvedValue(undefined);

    const view = render(
      <SettingsRemindersSection
        settings={mockAppSettings({ language: 'en', snoozeMinutes: 10, alarmRingMinutes: 10 })}
        upcomingReminder={null}
        calendarItems={[]}
        compact={false}
        isAndroid={false}
        androidPermissions={ALL_ANDROID_PERMS}
        requestingPermission={null}
        onRequestAndroidPermission={vi.fn().mockResolvedValue(undefined)}
        onUpdateSettings={onUpdateSettings}
        onOpenNote={vi.fn()}
        onOpenCalendar={vi.fn()}
        onOpenTasks={vi.fn()}
        onShowToast={vi.fn()}
        shouldShowRow={() => true}
        isRowHighlighted={() => false}
        status={status}
        onStatusChange={vi.fn()}
      />,
    );
    await act(settle);
    // 1 active timer: the 30s live-countdown setInterval.
    const baselineTimers = vi.getTimerCount();
    expect(baselineTimers).toBe(1);

    const snoozeRow = screen.getByTestId('settings-reminders-snooze');
    fireEvent.click(within(snoozeRow).getByRole('tab', { name: en.settingsRemindersCustomLabel }));
    const snoozeInput = within(snoozeRow).getByRole('spinbutton');
    fireEvent.change(snoozeInput, { target: { value: '999' } });
    fireEvent.blur(snoozeInput);
    await act(settle);
    expect(vi.getTimerCount()).toBe(baselineTimers + 1);
    expect(within(snoozeRow).getByText('1–120 min')).toBeInTheDocument();

    // Trigger snooze range clamp again after 2000ms: prior timer must be replaced.
    await act(async () => {
      vi.advanceTimersByTime(2000);
    });
    fireEvent.change(snoozeInput, { target: { value: '0' } });
    fireEvent.blur(snoozeInput);
    await act(settle);
    expect(vi.getTimerCount()).toBe(baselineTimers + 1);

    // Trigger alarm range clamp as well: independent timer.
    const alarmRow = screen.getByTestId('settings-reminders-alarm-ring');
    fireEvent.click(within(alarmRow).getByRole('tab', { name: en.settingsRemindersCustomLabel }));
    const alarmInput = within(alarmRow).getByRole('spinbutton');
    fireEvent.change(alarmInput, { target: { value: '999' } });
    fireEvent.blur(alarmInput);
    await act(settle);
    expect(vi.getTimerCount()).toBe(baselineTimers + 2);
    expect(within(alarmRow).getByText('1–60 min')).toBeInTheDocument();

    // Advance 1500ms: the earlier snooze timer would have fired at 3000ms if not cancelled.
    await act(async () => {
      vi.advanceTimersByTime(1500);
    });
    expect(within(snoozeRow).getByText('1–120 min')).toBeInTheDocument();

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(10_000);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('SettingsCalDavCard clears row-test timer on unmount (in-flight and active) and cancels replacement', async () => {
    bridgeMocks.caldavGetConfig.mockResolvedValue(makeCalDavConfig());

    // 1. Unmount while row test is in flight -> resolving afterwards must not schedule a timer.
    const inflightTest = deferred<CalDavTestResult>();
    bridgeMocks.caldavTestConnection.mockReturnValueOnce(inflightTest.promise);
    const viewInflight = render(<SettingsCalDavCard />);
    await act(settle);

    fireEvent.click(screen.getByTestId('caldav-account-test-btn'));
    viewInflight.unmount();
    await act(async () => {
      inflightTest.resolve({ ok: true, message: 'Połączono z CalDAV', calendars: [] });
      await settle();
    });
    expect(vi.getTimerCount()).toBe(0);

    // 2. Second test within 6000ms cancels the prior timer, and unmount clears the remaining timer.
    bridgeMocks.caldavTestConnection.mockResolvedValue({
      ok: true,
      message: 'Połączono',
      calendars: [],
    });
    const viewReplace = render(<SettingsCalDavCard />);
    await act(settle);

    fireEvent.click(screen.getByTestId('caldav-account-test-btn'));
    await act(settle);
    expect(screen.getByText(en.settingsSyncTestOk)).toBeInTheDocument();
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(4000);
    });
    fireEvent.click(screen.getByTestId('caldav-account-test-btn'));
    await act(settle);
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(3000);
    });
    expect(screen.getByText(en.settingsSyncTestOk)).toBeInTheDocument();

    viewReplace.unmount();
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(10_000);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('SettingsView cancels prior publish-URL copy timer and clears it on unmount (both mid-flight and active)', async () => {
    tauriMocks.isTauriRuntime.mockReturnValue(true);
    const target: PublishTargetDto = {
      id: 'pub-łódź',
      name: 'Strona Łódź',
      kind: 'git',
      hostKind: 'github',
      apiBase: 'https://api.github.com',
      owner: 'janusz',
      repo: 'notatki',
      branch: 'gh-pages',
      subpath: '',
      hasToken: true,
      customUrl: 'https://notatki.example.test',
      davUrl: '',
      remotePath: '',
      username: '',
      hasPassword: false,
      nextcloudShare: false,
      hasSharePassword: false,
      shareExpiry: '',
      localPath: '',
      lastStatus: 'never',
      lastPublishedAt: '',
      lastUrl: '',
      lastShareUrl: '',
      lastError: '',
    };
    const runResult: PublishTargetRunResult = {
      ok: true,
      targetId: target.id,
      filesWritten: 3,
      uploaded: 3,
      updated: 0,
      deleted: 0,
      unchanged: 0,
      conflicts: 0,
      excludedCount: 0,
      protected: false,
      warnings: [],
      url: 'https://notatki.example.test',
      shareUrl: '',
      error: '',
    };
    bridgeMocks.publishListTargets.mockResolvedValue([target]);
    bridgeMocks.publishRunTarget.mockResolvedValue(runResult);

    // Bootstrap store with real mock transport before mounting SettingsView.
    vi.useRealTimers();
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await useAppStore.getState().bootstrap(client);
    vi.useFakeTimers();

    // 1. Unmount while clipboard.writeText is pending -> resolving must not schedule a timer.
    const inflightCopy = deferred<void>();
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: vi.fn(() => inflightCopy.promise) },
    });

    const viewInflight = render(<SettingsView />);
    await act(settle);
    fireEvent.click(screen.getByTestId('settings-nav-publish'));
    await act(settle);
    fireEvent.click(screen.getByTestId(`io-publish-target-publish-${target.id}`));
    await act(settle);

    const copyBtn1 = screen.getByTestId('io-publish-copy-url-btn');
    fireEvent.click(copyBtn1);
    viewInflight.unmount();
    await act(async () => {
      inflightCopy.resolve(undefined);
      await settle();
    });
    expect(vi.getTimerCount()).toBe(0);

    // 2. Repeated click within 1800ms cancels the prior timer, and unmount clears the remaining timer.
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: vi.fn().mockResolvedValue(undefined) },
    });
    const viewReplace = render(<SettingsView />);
    await act(settle);
    fireEvent.click(screen.getByTestId('settings-nav-publish'));
    await act(settle);
    fireEvent.click(screen.getByTestId(`io-publish-target-publish-${target.id}`));
    await act(settle);

    const copyBtn2 = screen.getByTestId('io-publish-copy-url-btn');
    fireEvent.click(copyBtn2);
    await act(settle);
    expect(copyBtn2).toHaveTextContent(en.settingsIoOauthCopied);
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    fireEvent.click(copyBtn2);
    await act(settle);
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    // Still shows "Copied" because the first 1800ms timer was cancelled.
    expect(copyBtn2).toHaveTextContent(en.settingsIoOauthCopied);

    viewReplace.unmount();
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(5000);
    expect(consoleError).not.toHaveBeenCalled();
  });
});
