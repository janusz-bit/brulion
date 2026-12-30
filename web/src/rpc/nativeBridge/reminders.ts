import type {
  AppSettingsSnapshot,
  CalendarItem,
  ReminderSoundConfig,
  ReminderSoundMode,
} from '../protocol';
import { getWebNotificationPermission, requestWebNotificationPermission } from '../pwaRuntime';
import { isTauriRuntime } from '../transports/tauri';
import {
  ANDROID_PLUGIN_NAME,
  extractNativeErrorMessage,
  invoke,
  parseLocalDateTimeMs,
} from './internal';
import { pickImportFile } from './runtime';

// =================================================================================================
// Native Reminder Scheduler, Sound Preview, Test Notifications & Android Channel Shortcuts
// =================================================================================================

export type AndroidNotificationChannelId = 'reminders' | 'alarms' | 'missed-alarms';

export type ReminderSoundKind = 'reminder' | 'alarm';

export interface MissedReminderDto {
  id: string;
  title: string;
  body: string;
  at: string;
  date: string;
  time: string;
  alarm: boolean;
  path: string;
  line: number;
}

export interface UpcomingReminderItemDto {
  id: string;
  title: string;
  body: string;
  date: string;
  time: string;
  alarm: boolean;
  path: string;
  line: number;
}

export interface RemindersStatusDto {
  backend: string;
  canShow: boolean;
  remindersEnabled: boolean;
  snoozeMinutes: number;
  alarmRingMinutes: number;
  notifyMissed: boolean;
  backgroundCheckMinutes: number;
  reminderSound: ReminderSoundConfig;
  alarmSound: ReminderSoundConfig;
  offeredSoundModes: ReminderSoundMode[];
  supportsSoundFiles: boolean;
  themeSounds: string[];
  hasSystemSoundPicker: boolean;
  hasSystemSoundSettings: boolean;
  upcomingCount: number;
  ringingCount: number;
  nextFireAt?: string | null;
  upcoming: UpcomingReminderItemDto[];
  missed: MissedReminderDto[];
}

export interface ReminderPreviewResultDto {
  ok: boolean;
  message: string;
}

export interface ReminderTestResultDto {
  ok: boolean;
  backend: string;
  message: string;
}

function normalizeSoundConfig(raw: Partial<ReminderSoundConfig> | null | undefined): ReminderSoundConfig {
  const mode: ReminderSoundMode =
    raw?.mode === 'custom' || raw?.mode === 'vibrate' || raw?.mode === 'silent'
      ? raw.mode
      : 'default';
  const uri = typeof raw?.uri === 'string' ? raw.uri.trim() : '';
  const title = typeof raw?.title === 'string' ? raw.title.trim() : '';
  return {
    mode: mode === 'custom' && !uri ? 'default' : mode,
    uri,
    title,
  };
}

function getBrowserNotificationPermission(): NotificationPermission | 'unsupported' {
  if (typeof window === 'undefined' || typeof Notification === 'undefined') {
    return 'unsupported';
  }
  return Notification.permission;
}

export function getBrowserNotificationState(): NotificationPermission | 'unsupported' {
  return getWebNotificationPermission();
}

export async function requestBrowserNotificationPermission(): Promise<
  NotificationPermission | 'unsupported'
> {
  return requestWebNotificationPermission();
}

let activeWebAudioCtx: AudioContext | null = null;

function playBrowserTone(alarm: boolean): boolean {
  if (typeof window === 'undefined') return false;
  const Ctor =
    window.AudioContext ??
    (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Ctor) return false;
  try {
    if (activeWebAudioCtx) {
      void activeWebAudioCtx.close().catch(() => {});
      activeWebAudioCtx = null;
    }
    const ctx = new Ctor();
    activeWebAudioCtx = ctx;
    const now = ctx.currentTime;
    const notes = alarm ? [880, 1174.66, 880, 1174.66] : [659.25, 880];
    const step = alarm ? 0.16 : 0.14;
    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = alarm ? 'triangle' : 'sine';
      osc.frequency.value = freq;
      gain.gain.setValueAtTime(0.001, now + idx * step);
      gain.gain.exponentialRampToValueAtTime(0.14, now + idx * step + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.001, now + (idx + 1) * step - 0.01);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + idx * step);
      osc.stop(now + (idx + 1) * step);
    });
    return true;
  } catch {
    return false;
  }
}

function buildBrowserRemindersStatus(
  settings?: Partial<AppSettingsSnapshot> | null,
  calendarItems?: CalendarItem[],
): RemindersStatusDto {
  const perm = getBrowserNotificationPermission();
  const nowMs = Date.now();
  const upcoming: UpcomingReminderItemDto[] = [];
  if (Array.isArray(calendarItems)) {
    for (const item of calendarItems) {
      if ((item.kind !== 'reminder' && item.kind !== 'alarm') || item.done || !item.time) {
        continue;
      }
      const at = parseLocalDateTimeMs(item.date, item.time);
      if (at === null || at <= nowMs) continue;
      upcoming.push({
        id: item.id,
        title: item.title,
        body: '',
        date: item.date,
        time: item.time,
        alarm: item.kind === 'alarm',
        path: item.pageId ?? '',
        line: 0,
      });
    }
    upcoming.sort((a, b) => `${a.date} ${a.time}`.localeCompare(`${b.date} ${b.time}`));
  }

  return {
    backend: perm === 'unsupported' ? 'none' : 'browser',
    canShow: perm === 'granted',
    remindersEnabled: settings?.remindersEnabled ?? true,
    snoozeMinutes: settings?.snoozeMinutes ?? 10,
    alarmRingMinutes: settings?.alarmRingMinutes ?? 10,
    notifyMissed: settings?.notifyMissed ?? true,
    backgroundCheckMinutes: settings?.backgroundCheckMinutes ?? 30,
    reminderSound: normalizeSoundConfig(settings?.reminderSound),
    alarmSound: normalizeSoundConfig(settings?.alarmSound),
    offeredSoundModes: ['default', 'silent'],
    supportsSoundFiles: false,
    themeSounds: [],
    hasSystemSoundPicker: false,
    hasSystemSoundSettings: false,
    upcomingCount: upcoming.length,
    ringingCount: 0,
    nextFireAt: upcoming[0] ? `${upcoming[0].date} ${upcoming[0].time}` : null,
    upcoming: upcoming.slice(0, 12),
    missed: [],
  };
}

function normalizeRemindersStatus(raw: Partial<RemindersStatusDto> | null | undefined): RemindersStatusDto {
  const validModes: ReminderSoundMode[] = Array.isArray(raw?.offeredSoundModes)
    ? raw.offeredSoundModes.filter(
        (m): m is ReminderSoundMode =>
          m === 'default' || m === 'custom' || m === 'vibrate' || m === 'silent',
      )
    : ['default', 'silent'];
  return {
    backend: typeof raw?.backend === 'string' ? raw.backend : 'none',
    canShow: Boolean(raw?.canShow),
    remindersEnabled: raw?.remindersEnabled ?? true,
    snoozeMinutes: typeof raw?.snoozeMinutes === 'number' ? raw.snoozeMinutes : 10,
    alarmRingMinutes: typeof raw?.alarmRingMinutes === 'number' ? raw.alarmRingMinutes : 10,
    notifyMissed: raw?.notifyMissed ?? true,
    backgroundCheckMinutes:
      typeof raw?.backgroundCheckMinutes === 'number' ? raw.backgroundCheckMinutes : 30,
    reminderSound: normalizeSoundConfig(raw?.reminderSound),
    alarmSound: normalizeSoundConfig(raw?.alarmSound),
    offeredSoundModes: validModes.length > 0 ? validModes : ['default', 'silent'],
    supportsSoundFiles: Boolean(raw?.supportsSoundFiles),
    themeSounds: Array.isArray(raw?.themeSounds)
      ? raw.themeSounds.filter((s): s is string => typeof s === 'string')
      : [],
    hasSystemSoundPicker: Boolean(raw?.hasSystemSoundPicker),
    hasSystemSoundSettings: Boolean(raw?.hasSystemSoundSettings),
    upcomingCount: typeof raw?.upcomingCount === 'number' ? raw.upcomingCount : 0,
    ringingCount: typeof raw?.ringingCount === 'number' ? raw.ringingCount : 0,
    nextFireAt: typeof raw?.nextFireAt === 'string' ? raw.nextFireAt : null,
    upcoming: Array.isArray(raw?.upcoming) ? raw.upcoming : [],
    missed: Array.isArray(raw?.missed) ? raw.missed : [],
  };
}

/**
 * Fetches live reminder scheduler status and platform sound capabilities (`reminders_status`).
 */
export async function getRemindersStatus(
  fallbackSettings?: Partial<AppSettingsSnapshot> | null,
  fallbackCalendarItems?: CalendarItem[],
): Promise<RemindersStatusDto> {
  if (!isTauriRuntime()) {
    return buildBrowserRemindersStatus(fallbackSettings, fallbackCalendarItems);
  }
  try {
    const raw = await invoke<Partial<RemindersStatusDto>>('reminders_status');
    return normalizeRemindersStatus(raw);
  } catch {
    return buildBrowserRemindersStatus(fallbackSettings, fallbackCalendarItems);
  }
}

/**
 * Plays a short sound preview for reminders or alarms (`reminders_preview_sound`).
 */
export async function previewReminderSound(
  kind: ReminderSoundKind,
  sound?: ReminderSoundConfig,
): Promise<ReminderPreviewResultDto> {
  if (!isTauriRuntime()) {
    if (sound?.mode === 'silent') {
      return { ok: true, message: 'Silent mode selected.' };
    }
    const played = playBrowserTone(kind === 'alarm');
    return {
      ok: played,
      message: played ? 'Preview played.' : 'Browser audio preview unavailable.',
    };
  }
  try {
    const res = await invoke<Partial<ReminderPreviewResultDto>>('reminders_preview_sound', {
      kind,
      sound: sound ?? null,
    });
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      message: extractNativeErrorMessage(err),
    };
  }
}

/**
 * Sends an immediate test reminder or test alarm notification (`reminders_send_test`).
 */
export async function sendTestReminderNotification(
  alarm = false,
): Promise<ReminderTestResultDto> {
  if (!isTauriRuntime()) {
    const perm = getBrowserNotificationPermission();
    if (perm === 'unsupported') {
      return {
        ok: false,
        backend: 'none',
        message: 'Browser notifications are not supported here.',
      };
    }
    const effective = perm === 'default' ? await requestBrowserNotificationPermission() : perm;
    if (effective !== 'granted') {
      return {
        ok: false,
        backend: 'browser',
        message: 'Browser notifications are not allowed for Brulion.',
      };
    }
    try {
      if (alarm) {
        playBrowserTone(true);
      }
      new Notification(alarm ? 'Brulion — Test alarm' : 'Brulion — Test reminder', {
        body: alarm
          ? 'This is how a Brulion alarm alerts in the browser.'
          : 'Browser notifications are working.',
      });
      return {
        ok: true,
        backend: 'browser',
        message: alarm ? 'Test alarm sent (browser).' : 'Test reminder sent (browser).',
      };
    } catch (err) {
      return {
        ok: false,
        backend: 'browser',
        message: extractNativeErrorMessage(err),
      };
    }
  }
  try {
    const res = await invoke<Partial<ReminderTestResultDto>>('reminders_send_test', {
      alarm,
    });
    return {
      ok: Boolean(res?.ok),
      backend: typeof res?.backend === 'string' ? res.backend : 'none',
      message: typeof res?.message === 'string' ? res.message : '',
    };
  } catch (err) {
    return {
      ok: false,
      backend: 'none',
      message: extractNativeErrorMessage(err),
    };
  }
}

/**
 * Dismisses one missed reminder by `id`, or clears all missed reminders when omitted
 * (`reminders_dismiss_missed`).
 */
export async function dismissMissedReminder(id?: string): Promise<RemindersStatusDto | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  const raw = await invoke<Partial<RemindersStatusDto>>('reminders_dismiss_missed', {
    id: id ?? null,
  });
  return normalizeRemindersStatus(raw);
}

/**
 * Opens a native file dialog filtered to audio files for custom desktop reminder sounds.
 */
export async function pickReminderSoundFile(title?: string): Promise<string | null> {
  return pickImportFile({
    title: title ?? 'Choose sound file',
    filterName: 'Audio files',
    extensions: ['oga', 'ogg', 'wav', 'mp3', 'flac', 'm4a', 'opus'],
  });
}

/**
 * Opens Android 8+ system notification channel settings for `reminders`, `alarms`, or
 * `missed-alarms` (`plugin:brulion-android|open_notification_channel`).
 */
export async function openAndroidNotificationChannel(
  channel: AndroidNotificationChannelId,
): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  try {
    await invoke<void>(`plugin:${ANDROID_PLUGIN_NAME}|open_notification_channel`, { channel });
    return true;
  } catch {
    return false;
  }
}
