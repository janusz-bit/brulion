import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  type AndroidPermissionsState,
  type AppSettingsSnapshot,
  type RemindersStatusDto,
} from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';

const bridgeMocks = vi.hoisted(() => ({
  getRemindersStatus: vi.fn(),
  previewReminderSound: vi.fn(),
  sendTestReminderNotification: vi.fn(),
  dismissMissedReminder: vi.fn(),
  pickReminderSoundFile: vi.fn(),
  openAndroidNotificationChannel: vi.fn(),
  isAndroidIgnoringBatteryOptimizations: vi.fn(),
  openAndroidBatteryOptimizationSettings: vi.fn(),
  getBrowserNotificationState: vi.fn(),
  requestBrowserNotificationPermission: vi.fn(),
  isTauriRuntime: vi.fn(),
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    getRemindersStatus: bridgeMocks.getRemindersStatus,
    previewReminderSound: bridgeMocks.previewReminderSound,
    sendTestReminderNotification: bridgeMocks.sendTestReminderNotification,
    dismissMissedReminder: bridgeMocks.dismissMissedReminder,
    pickReminderSoundFile: bridgeMocks.pickReminderSoundFile,
    openAndroidNotificationChannel: bridgeMocks.openAndroidNotificationChannel,
    isAndroidIgnoringBatteryOptimizations: bridgeMocks.isAndroidIgnoringBatteryOptimizations,
    openAndroidBatteryOptimizationSettings: bridgeMocks.openAndroidBatteryOptimizationSettings,
    getBrowserNotificationState: bridgeMocks.getBrowserNotificationState,
    requestBrowserNotificationPermission: bridgeMocks.requestBrowserNotificationPermission,
    isTauriRuntime: bridgeMocks.isTauriRuntime,
  };
});

import { SettingsRemindersSection } from './SettingsRemindersSection';

const DEFAULT_SETTINGS: AppSettingsSnapshot = mockAppSettings({
  language: 'en',
  dark: true,
  newLook: true,
  accent: 'coral',
  outlineStyle: 'dots',
  reduceMotion: false,
  defaultNoteMode: 'outline',
  remindersEnabled: true,
  snoozeMinutes: 10,
  alarmRingMinutes: 10,
  notifyMissed: true,
  backgroundCheckMinutes: 30,
  reminderSound: { mode: 'default', uri: '', title: '' },
  alarmSound: { mode: 'default', uri: '', title: '' },
});

const ALL_ANDROID_PERMS: AndroidPermissionsState = {
  allFiles: true,
  notifications: true,
  exactAlarms: true,
  fullScreenIntent: true,
};

function makeLinuxStatus(overrides: Partial<RemindersStatusDto> = {}): RemindersStatusDto {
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
    themeSounds: [
      'message-new-instant',
      'bell',
      'complete',
      'alarm-clock-elapsed',
      'phone-incoming-call',
    ],
    hasSystemSoundPicker: false,
    hasSystemSoundSettings: false,
    upcomingCount: 1,
    ringingCount: 0,
    nextFireAt: '2026-12-09 17:30',
    upcoming: [
      {
        id: 'up-1',
        title: 'Zażółć gęślą jaźń — spotkanie',
        body: 'Dziennik',
        date: '2026-12-09',
        time: '17:30',
        alarm: true,
        path: 'journals/2026-12-09.md',
        line: 3,
      },
    ],
    missed: [
      {
        id: 'missed-1',
        title: 'Przegapiony telefon do Łódź',
        body: 'Zadania',
        at: '2026-12-09 08:00',
        date: '2026-12-09',
        time: '08:00',
        alarm: false,
        path: 'Zadania.md',
        line: 1,
      },
    ],
    ...overrides,
  };
}

describe('SettingsRemindersSection', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useAppStore.setState({ language: 'en' });
    bridgeMocks.isTauriRuntime.mockReturnValue(true);
    bridgeMocks.getBrowserNotificationState.mockReturnValue('granted');
    bridgeMocks.previewReminderSound.mockResolvedValue({
      ok: true,
      message: 'Preview played.',
    });
    bridgeMocks.sendTestReminderNotification.mockResolvedValue({
      ok: true,
      backend: 'dbus',
      message: 'Test reminder sent (dbus).',
    });
    bridgeMocks.pickReminderSoundFile.mockResolvedValue('/usr/share/sounds/dzwonek-łagodny.oga');
    bridgeMocks.openAndroidNotificationChannel.mockResolvedValue(true);
    bridgeMocks.isAndroidIgnoringBatteryOptimizations.mockResolvedValue(false);
    bridgeMocks.openAndroidBatteryOptimizationSettings.mockResolvedValue(true);
  });

  it('renders desktop D-Bus controls, toggles settings, handles sound file picker, test notification, and missed clear-all', async () => {
    const status = makeLinuxStatus();
    bridgeMocks.getRemindersStatus.mockResolvedValue(status);
    bridgeMocks.dismissMissedReminder.mockResolvedValue({ ...status, missed: [] });

    const onUpdateSettings = vi.fn().mockResolvedValue(undefined);
    const onOpenNote = vi.fn();
    const onStatusChange = vi.fn();

    render(
      <SettingsRemindersSection
        settings={DEFAULT_SETTINGS}
        upcomingReminder={null}
        calendarItems={[]}
        compact={false}
        isAndroid={false}
        androidPermissions={ALL_ANDROID_PERMS}
        requestingPermission={null}
        onRequestAndroidPermission={vi.fn().mockResolvedValue(undefined)}
        onUpdateSettings={onUpdateSettings}
        onOpenNote={onOpenNote}
        onOpenCalendar={vi.fn()}
        onOpenTasks={vi.fn()}
        onShowToast={vi.fn()}
        shouldShowRow={() => true}
        isRowHighlighted={() => false}
        status={status}
        onStatusChange={onStatusChange}
      />,
    );

    // Delivery shows D-Bus Ready badge, hides Android-only battery row, and uses no coral primary button.
    const section = screen.getByTestId('settings-reminders-section');
    expect(within(screen.getByTestId('settings-reminders-delivery')).getByText('Ready')).toBeTruthy();
    expect(screen.queryByTestId('settings-reminders-battery')).toBeNull();
    expect(bridgeMocks.isAndroidIgnoringBatteryOptimizations).not.toHaveBeenCalled();
    expect(section.querySelector('.b-btn--primary')).toBeNull();

    // Master switch toggles remindersEnabled.
    fireEvent.click(screen.getByTestId('settings-reminders-enabled-switch'));
    await waitFor(() => {
      expect(onUpdateSettings).toHaveBeenCalledWith({ remindersEnabled: false });
    });

    // Snooze preset updates snoozeMinutes.
    const snoozeRow = screen.getByTestId('settings-reminders-snooze');
    fireEvent.click(within(snoozeRow).getByRole('tab', { name: '15' }));
    await waitFor(() => {
      expect(onUpdateSettings).toHaveBeenCalledWith({ snoozeMinutes: 15 });
    });

    // Custom stepper clamps out-of-range input (e.g. 999 -> 120).
    fireEvent.click(within(snoozeRow).getByRole('tab', { name: 'Custom' }));
    const snoozeInput = within(snoozeRow).getByRole('spinbutton');
    fireEvent.change(snoozeInput, { target: { value: '999' } });
    fireEvent.blur(snoozeInput);
    await waitFor(() => {
      expect(onUpdateSettings).toHaveBeenCalledWith({ snoozeMinutes: 120 });
    });

    // Background check interval segmented control updates backgroundCheckMinutes.
    const bgRow = screen.getByTestId('settings-reminders-background-check');
    fireEvent.click(within(bgRow).getByRole('tab', { name: 'Off' }));
    await waitFor(() => {
      expect(onUpdateSettings).toHaveBeenCalledWith({ backgroundCheckMinutes: 0 });
    });

    // Preview sound invokes native preview bridge.
    fireEvent.click(screen.getByTestId('settings-reminders-sound-preview-reminder'));
    await waitFor(() => {
      expect(bridgeMocks.previewReminderSound).toHaveBeenCalledWith('reminder', {
        mode: 'default',
        uri: '',
        title: '',
      });
    });

    // Send test notification shows inline result with backend badge.
    fireEvent.click(screen.getByTestId('settings-reminders-test-reminder'));
    await waitFor(() => {
      const result = screen.getByTestId('settings-reminders-test-result');
      expect(result.textContent).toContain('Test reminder sent (dbus).');
      expect(result.textContent).toContain('D-Bus');
    });

    // Missed reminder: 2-step inline Clear all confirmation (no modal).
    expect(screen.getByTestId('settings-reminders-missed-item-missed-1')).toBeTruthy();
    const clearBtn = screen.getByTestId('settings-reminders-missed-clear');
    fireEvent.click(clearBtn);
    expect(screen.getByTestId('settings-reminders-missed-clear').textContent).toContain('Clear 1?');
    fireEvent.click(screen.getByTestId('settings-reminders-missed-clear'));
    await waitFor(() => {
      expect(bridgeMocks.dismissMissedReminder).toHaveBeenCalledWith();
    });
  });

  it('dims timing, sounds, and test groups when reminders are turned off', () => {
    const offSettings: AppSettingsSnapshot = { ...DEFAULT_SETTINGS, remindersEnabled: false };
    const status = makeLinuxStatus({ remindersEnabled: false });
    bridgeMocks.getRemindersStatus.mockResolvedValue(status);

    render(
      <SettingsRemindersSection
        settings={offSettings}
        upcomingReminder={null}
        calendarItems={[]}
        compact={false}
        isAndroid={false}
        androidPermissions={ALL_ANDROID_PERMS}
        requestingPermission={null}
        onRequestAndroidPermission={vi.fn().mockResolvedValue(undefined)}
        onUpdateSettings={vi.fn().mockResolvedValue(undefined)}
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

    expect(
      screen.getByTestId('reminders-group-timing').classList.contains('settings-reminders-group--disabled'),
    ).toBe(true);
    expect(
      screen.getByTestId('reminders-group-sounds').classList.contains('settings-reminders-group--disabled'),
    ).toBe(true);
    expect(
      screen.getByTestId('reminders-group-test').classList.contains('settings-reminders-group--disabled'),
    ).toBe(true);
    // Missed reminders card stays visible and interactive even when disabled.
    expect(screen.getByTestId('settings-reminders-missed')).toBeTruthy();
  });

  it('renders Android missing-permission banner and channel shortcuts', async () => {
    const androidStatus = makeLinuxStatus({
      backend: 'android',
      canShow: true,
      offeredSoundModes: ['default', 'custom', 'vibrate', 'silent'],
      supportsSoundFiles: false,
      themeSounds: [],
      hasSystemSoundSettings: true,
      missed: [],
    });
    bridgeMocks.getRemindersStatus.mockResolvedValue(androidStatus);
    const onRequestAndroidPermission = vi.fn().mockResolvedValue(undefined);

    render(
      <SettingsRemindersSection
        settings={DEFAULT_SETTINGS}
        upcomingReminder={null}
        calendarItems={[]}
        compact={true}
        isAndroid={true}
        androidPermissions={{
          allFiles: true,
          notifications: true,
          exactAlarms: false,
          fullScreenIntent: false,
        }}
        requestingPermission={null}
        onRequestAndroidPermission={onRequestAndroidPermission}
        onUpdateSettings={vi.fn().mockResolvedValue(undefined)}
        onOpenNote={vi.fn()}
        onOpenCalendar={vi.fn()}
        onOpenTasks={vi.fn()}
        onShowToast={vi.fn()}
        shouldShowRow={() => true}
        isRowHighlighted={() => false}
        status={androidStatus}
        onStatusChange={vi.fn()}
      />,
    );

    const banner = screen.getByTestId('settings-reminders-banner');
    expect(banner.textContent).toContain('exact alarms');
    fireEvent.click(within(banner).getByRole('button', { name: 'Allow' }));
    await waitFor(() => {
      expect(onRequestAndroidPermission).toHaveBeenCalledWith('exactAlarms');
    });

    fireEvent.click(screen.getByTestId('settings-reminders-channel-alarms'));
    await waitFor(() => {
      expect(bridgeMocks.openAndroidNotificationChannel).toHaveBeenCalledWith('alarms');
    });
  });

  it('shows Android battery optimisation status in both states, opens system settings, and refreshes on focus', async () => {
    const androidStatus = makeLinuxStatus({
      backend: 'android',
      canShow: true,
      offeredSoundModes: ['default', 'custom', 'vibrate', 'silent'],
      supportsSoundFiles: false,
      themeSounds: [],
      hasSystemSoundSettings: true,
      missed: [],
    });
    bridgeMocks.getRemindersStatus.mockResolvedValue(androidStatus);
    bridgeMocks.isAndroidIgnoringBatteryOptimizations
      .mockResolvedValueOnce(false)
      .mockResolvedValueOnce(true);

    render(
      <SettingsRemindersSection
        settings={DEFAULT_SETTINGS}
        upcomingReminder={null}
        calendarItems={[]}
        compact={true}
        isAndroid={true}
        androidPermissions={ALL_ANDROID_PERMS}
        requestingPermission={null}
        onRequestAndroidPermission={vi.fn().mockResolvedValue(undefined)}
        onUpdateSettings={vi.fn().mockResolvedValue(undefined)}
        onOpenNote={vi.fn()}
        onOpenCalendar={vi.fn()}
        onOpenTasks={vi.fn()}
        onShowToast={vi.fn()}
        shouldShowRow={() => true}
        isRowHighlighted={() => false}
        status={androidStatus}
        onStatusChange={vi.fn()}
      />,
    );

    const row = screen.getByTestId('settings-reminders-battery');
    await waitFor(() => {
      expect(row.getAttribute('data-battery-state')).toBe('optimized');
      expect(screen.getByTestId('settings-reminders-battery-status').textContent).toBe('Optimised');
    });
    expect(row.textContent).toContain('may delay reminders');

    fireEvent.click(screen.getByTestId('settings-reminders-battery-btn'));
    await waitFor(() => {
      expect(bridgeMocks.openAndroidBatteryOptimizationSettings).toHaveBeenCalledTimes(1);
    });

    // Returning from Android battery settings triggers window focus and refreshes live status.
    fireEvent(window, new Event('focus'));
    await waitFor(() => {
      expect(row.getAttribute('data-battery-state')).toBe('exempt');
      expect(screen.getByTestId('settings-reminders-battery-status').textContent).toBe(
        'Unrestricted',
      );
    });
    expect(row.textContent).toContain('will not delay reminders');
    expect(screen.getByTestId('settings-reminders-section').querySelector('.b-btn--primary')).toBeNull();
  });

  it('renders Polish battery optimisation copy with diacritics in both states', async () => {
    useAppStore.setState({ language: 'pl' });
    const androidStatus = makeLinuxStatus({
      backend: 'android',
      canShow: true,
      hasSystemSoundSettings: true,
      missed: [],
    });
    bridgeMocks.getRemindersStatus.mockResolvedValue(androidStatus);
    bridgeMocks.isAndroidIgnoringBatteryOptimizations
      .mockResolvedValueOnce(false)
      .mockResolvedValueOnce(true);

    render(
      <SettingsRemindersSection
        settings={{ ...DEFAULT_SETTINGS, language: 'pl' }}
        upcomingReminder={null}
        calendarItems={[]}
        compact={true}
        isAndroid={true}
        androidPermissions={ALL_ANDROID_PERMS}
        requestingPermission={null}
        onRequestAndroidPermission={vi.fn().mockResolvedValue(undefined)}
        onUpdateSettings={vi.fn().mockResolvedValue(undefined)}
        onOpenNote={vi.fn()}
        onOpenCalendar={vi.fn()}
        onOpenTasks={vi.fn()}
        onShowToast={vi.fn()}
        shouldShowRow={() => true}
        isRowHighlighted={() => false}
        status={androidStatus}
        onStatusChange={vi.fn()}
      />,
    );

    const row = screen.getByTestId('settings-reminders-battery');
    await waitFor(() => {
      expect(screen.getByTestId('settings-reminders-battery-status').textContent).toBe(
        'Optymalizowana',
      );
    });
    expect(row.className).toContain('settings-row--stack-mobile');
    expect(row.textContent).toContain('Optymalizacja baterii');
    expect(row.textContent).toContain('może opóźniać przypomnienia');
    const batteryBtn = screen.getByTestId('settings-reminders-battery-btn');
    expect(batteryBtn.textContent).toContain('Ustawienia baterii');
    expect(batteryBtn.className).toContain('sa-battery-btn');

    const origVisibilityDescriptor = Object.getOwnPropertyDescriptor(document, 'visibilityState');
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      value: 'visible',
    });
    try {
      fireEvent(document, new Event('visibilitychange'));
      await waitFor(() => {
        expect(screen.getByTestId('settings-reminders-battery-status').textContent).toBe(
          'Bez ograniczeń',
        );
      });
      expect(row.textContent).toContain('nie będzie opóźniać przypomnień');
    } finally {
      if (origVisibilityDescriptor) {
        Object.defineProperty(document, 'visibilityState', origVisibilityDescriptor);
      } else {
        delete (document as unknown as Record<string, unknown>).visibilityState;
      }
    }
  });
});
