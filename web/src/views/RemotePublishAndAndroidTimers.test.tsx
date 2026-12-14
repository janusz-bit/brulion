import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { en } from '@/i18n/en';
import {
  BrulionClient,
  createMockTransport,
  type AndroidPermissionsState,
  type AppSettingsSnapshot,
  type PublishTargetDto,
} from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';

const bridgeMocks = vi.hoisted(() => ({
  publishListTargets: vi.fn(),
  isAndroidPlayBuild: vi.fn(),
  getAndroidWidgetStatus: vi.fn(),
  pickAndroidRingtone: vi.fn(),
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    isAndroidPlayBuild: bridgeMocks.isAndroidPlayBuild,
    getAndroidWidgetStatus: bridgeMocks.getAndroidWidgetStatus,
    pickAndroidRingtone: bridgeMocks.pickAndroidRingtone,
  };
});

vi.mock('@/rpc/nativeBridge', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc/nativeBridge')>();
  return {
    ...actual,
    publishListTargets: bridgeMocks.publishListTargets,
  };
});

import { RemotePublishPanel } from './RemotePublishPanel';
import { SettingsAndroidSection } from './SettingsAndroidSection';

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

function stubClipboard(writeText: (text: string) => Promise<void>) {
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText: vi.fn(writeText) },
  });
}

function publishTarget(id: string, name: string, url: string): PublishTargetDto {
  return {
    id,
    name,
    kind: 'git',
    hostKind: 'github',
    apiBase: 'https://api.github.com',
    owner: 'janusz',
    repo: 'notatki',
    branch: 'gh-pages',
    subpath: '',
    hasToken: true,
    customUrl: '',
    davUrl: '',
    remotePath: '',
    username: '',
    hasPassword: false,
    nextcloudShare: false,
    hasSharePassword: false,
    shareExpiry: '',
    localPath: '',
    lastStatus: 'published',
    lastPublishedAt: '2026-12-14T09:30:00Z',
    lastUrl: url,
    lastShareUrl: '',
    lastError: '',
  };
}

const TARGETS = [
  publishTarget('pub-łódź', 'Strona Łódź', 'https://notatki.example.test/łódź'),
  publishTarget('pub-gdańsk', 'Strona Gdańsk', 'https://notatki.example.test/gdańsk'),
];

// Rendered under StrictMode: its trial unmount must not leave the mounted guards false.
function renderPublishPanel() {
  return render(
    <StrictMode>
      <RemotePublishPanel
      nativeTauri
      desktopNative
      keychain={{ backend: 'secret-service', available: true, storedKeys: 1 }}
      targetKind="git"
      onTargetKindChange={() => {}}
      localDestDir=""
      onLocalDestDirChange={() => {}}
      onBrowseLocalFolder={() => {}}
      selectedTargetId={null}
      onSelectTargetId={() => {}}
      publishingTargetId={null}
      onPublishSavedTarget={async () => {}}
      />
    </StrictMode>,
  );
}

function urlCopied(id: string): boolean {
  return screen.getByTestId(`io-publish-url-copy-${id}`).querySelector('.lucide-check') !== null;
}

describe('RemotePublishPanel copyUrl timer', () => {
  let consoleError: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.clearAllMocks();
    bridgeMocks.publishListTargets.mockResolvedValue(TARGETS);
    useAppStore.setState({ language: 'en' });
    consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    consoleError.mockRestore();
  });

  it('schedules nothing when unmounted while the clipboard write is in flight', async () => {
    const copy = deferred<void>();
    stubClipboard(() => copy.promise);
    const view = renderPublishPanel();
    await act(settle);

    fireEvent.click(screen.getByTestId('io-publish-url-copy-pub-łódź'));
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
      'https://notatki.example.test/łódź',
    );
    view.unmount();
    await act(async () => {
      copy.resolve(undefined);
      await settle();
    });

    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(5000);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('clears the pending highlight timer on unmount', async () => {
    stubClipboard(async () => {});
    const view = renderPublishPanel();
    await act(settle);

    fireEvent.click(screen.getByTestId('io-publish-url-copy-pub-łódź'));
    await act(settle);
    expect(urlCopied('pub-łódź')).toBe(true);
    expect(vi.getTimerCount()).toBe(1);

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('cancels the earlier timer on a repeat click so the new highlight lasts the full 2000 ms', async () => {
    stubClipboard(async () => {});
    const view = renderPublishPanel();
    await act(settle);

    fireEvent.click(screen.getByTestId('io-publish-url-copy-pub-łódź'));
    await act(settle);
    expect(urlCopied('pub-łódź')).toBe(true);

    await act(async () => {
      vi.advanceTimersByTime(1500);
    });
    fireEvent.click(screen.getByTestId('io-publish-url-copy-pub-gdańsk'));
    await act(settle);
    expect(urlCopied('pub-gdańsk')).toBe(true);
    expect(urlCopied('pub-łódź')).toBe(false);
    expect(vi.getTimerCount()).toBe(1);

    // The same link again 1000 ms later: its highlight must still last 2000 ms from now.
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    fireEvent.click(screen.getByTestId('io-publish-url-copy-pub-gdańsk'));
    await act(settle);
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1500);
    });
    expect(urlCopied('pub-gdańsk')).toBe(true);

    await act(async () => {
      vi.advanceTimersByTime(500);
    });
    expect(urlCopied('pub-gdańsk')).toBe(false);
    expect(vi.getTimerCount()).toBe(0);

    view.unmount();
    expect(consoleError).not.toHaveBeenCalled();
  });
});

const ALL_GRANTED: AndroidPermissionsState = {
  allFiles: true,
  notifications: true,
  exactAlarms: true,
  fullScreenIntent: true,
};

function renderAndroid() {
  return render(
    <StrictMode>
      <SettingsAndroidSection
        isAndroid
        permissions={ALL_GRANTED}
        requestingPermission={null}
        onRequestPermission={() => {}}
      />
    </StrictMode>,
  );
}

function readSaveStatus(): 'idle' | 'saving' | 'saved' | 'error' {
  const el = screen.getByTestId('settings-android-save-status');
  if (el.classList.contains('sp-save-status--saved')) return 'saved';
  if (el.classList.contains('sp-save-status--error')) return 'error';
  return el.textContent === en.settingsSaving ? 'saving' : 'idle';
}

describe('SettingsAndroidSection copy timer and save status', () => {
  const storeUpdateSettings = useAppStore.getState().updateSettings;
  let consoleError: ReturnType<typeof vi.spyOn>;
  let saves: { patch: Partial<AppSettingsSnapshot>; save: ReturnType<typeof deferred<void>> }[];

  beforeEach(() => {
    vi.useFakeTimers();
    vi.clearAllMocks();
    bridgeMocks.isAndroidPlayBuild.mockResolvedValue(false);
    bridgeMocks.getAndroidWidgetStatus.mockResolvedValue({
      tasksCount: 0,
      calendarCount: 0,
      notesCount: 0,
      pendingInbox: 0,
    });
    consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    saves = [];
    useAppStore.setState({
      client: new BrulionClient(createMockTransport({ language: 'en' })),
      language: 'en',
      settings: mockAppSettings({ language: 'en', androidNativeSpellcheck: true }),
      updateSettings: (patch) => {
        const save = deferred<void>();
        saves.push({ patch, save });
        return save.promise;
      },
    });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    consoleError.mockRestore();
    useAppStore.setState({ updateSettings: storeUpdateSettings });
  });

  it('schedules nothing when unmounted while the clipboard write is in flight', async () => {
    const copy = deferred<void>();
    stubClipboard(() => copy.promise);
    const view = renderAndroid();
    await act(settle);

    fireEvent.click(screen.getByTestId('settings-android-copy-capture'));
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
      'brulion://capture?text=Kup%20mleko',
    );
    view.unmount();
    await act(async () => {
      copy.resolve(undefined);
      await settle();
    });

    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(5000);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('cancels the earlier copy timer on a repeat click and clears the active one on unmount', async () => {
    stubClipboard(async () => {});
    const view = renderAndroid();
    await act(settle);

    const copyToday = screen.getByTestId('settings-android-copy-today');
    fireEvent.click(copyToday);
    await act(settle);
    expect(copyToday).toHaveAttribute('data-copied', 'true');
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    fireEvent.click(copyToday);
    await act(settle);
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    // The first 1600 ms timer was cancelled: the second click's highlight is still on.
    expect(copyToday).toHaveAttribute('data-copied', 'true');

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(5000);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('hides "saved" after a while and leaves no timer behind when unmounted mid-save', async () => {
    const view = renderAndroid();
    await act(settle);

    fireEvent.click(screen.getByTestId('settings-android-spellcheck-switch'));
    expect(saves.map((s) => s.patch)).toEqual([{ androidNativeSpellcheck: false }]);
    expect(readSaveStatus()).toBe('saving');

    await act(async () => {
      saves[0]!.save.resolve(undefined);
      await settle();
    });
    expect(readSaveStatus()).toBe('saved');
    expect(vi.getTimerCount()).toBe(1);
    await act(async () => {
      vi.advanceTimersByTime(2000);
    });
    expect(readSaveStatus()).toBe('idle');

    fireEvent.click(screen.getByTestId('settings-android-share-immediate'));
    expect(readSaveStatus()).toBe('saving');
    view.unmount();
    await act(async () => {
      saves[1]!.save.resolve(undefined);
      await settle();
    });
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(5000);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('keeps "saving" until overlapping saves settle, shows the earlier failure and retries only it', async () => {
    const view = renderAndroid();
    await act(settle);

    fireEvent.click(screen.getByTestId('settings-android-spellcheck-switch'));
    fireEvent.click(screen.getByTestId('settings-android-share-immediate'));
    expect(saves.map((s) => s.patch)).toEqual([
      { androidNativeSpellcheck: false },
      { androidShareImmediate: true },
    ]);

    await act(async () => {
      saves[0]!.save.reject(new Error('zapis sprawdzania pisowni nie powiódł się'));
      await settle();
    });
    expect(readSaveStatus()).toBe('saving');

    await act(async () => {
      saves[1]!.save.resolve(undefined);
      await settle();
    });
    expect(readSaveStatus()).toBe('error');
    expect(vi.getTimerCount()).toBe(0);

    fireEvent.click(
      within(screen.getByTestId('settings-android-save-status')).getByRole('button', {
        name: en.commonRetry,
      }),
    );
    expect(saves).toHaveLength(3);
    expect(saves[2]!.patch).toEqual({ androidNativeSpellcheck: false });

    await act(async () => {
      saves[2]!.save.resolve(undefined);
      await settle();
    });
    expect(readSaveStatus()).toBe('saved');
    expect(vi.getTimerCount()).toBe(1);

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('retries a failed ringtone reset as one save: the native reset and the cleared setting', async () => {
    useAppStore.setState({
      settings: mockAppSettings({
        language: 'en',
        androidReminderRingtoneUri: 'content://media/ring/7',
        androidReminderRingtoneTitle: 'Dzwonek żółwia',
      }),
    });
    bridgeMocks.pickAndroidRingtone
      .mockRejectedValueOnce(new Error('reset dzwonka nie powiódł się'))
      .mockResolvedValue({ cancelled: false, mode: 'default', uri: '', title: '' });
    const view = renderAndroid();
    await act(settle);

    fireEvent.click(screen.getByTestId('settings-android-ringtone-reminder-reset-btn'));
    await act(settle);
    expect(readSaveStatus()).toBe('error');
    expect(saves).toHaveLength(0);

    fireEvent.click(
      within(screen.getByTestId('settings-android-save-status')).getByRole('button', {
        name: en.commonRetry,
      }),
    );
    await act(settle);
    expect(bridgeMocks.pickAndroidRingtone).toHaveBeenLastCalledWith('reminder', undefined, {
      reset: true,
    });
    expect(saves.map((s) => s.patch)).toEqual([
      { androidReminderRingtoneUri: '', androidReminderRingtoneTitle: '' },
    ]);
    expect(readSaveStatus()).toBe('saving');

    await act(async () => {
      saves[0]!.save.resolve(undefined);
      await settle();
    });
    expect(readSaveStatus()).toBe('saved');

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('shows "error" when the ringtone picker fails', async () => {
    bridgeMocks.pickAndroidRingtone.mockRejectedValue(new Error('brak wyboru dzwonka'));
    renderAndroid();
    await act(settle);

    fireEvent.click(screen.getByTestId('settings-android-ringtone-reminder-choose-btn'));
    await act(settle);
    expect(readSaveStatus()).toBe('error');
    expect(saves).toHaveLength(0);
  });
});
