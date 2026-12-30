import { addPluginListener, type PluginListener } from '@tauri-apps/api/core';
import type {
  AppSettingsSnapshot,
  CalendarItem,
  PlatformKind,
  ReminderSoundMode,
  WidgetDoneItem,
} from '../protocol';
import { isTauriRuntime } from '../transports/tauri';
import { invokeTyped, ANDROID_PLUGIN_NAME, parseLocalDateTimeMs, safeUnregister } from './internal';

export const ANDROID_ACTIVATION_EVENT = 'notification-activated';

export const ANDROID_SHARE_RECEIVED_EVENT = 'share-received';

export const ANDROID_AUTOMATION_URI_EVENT = 'automation-uri';

export const ANDROID_WIDGET_INBOX_EVENT = 'widget-inbox-updated';

export const ANDROID_AGENT_STOP_EVENT = 'agent-stop-requested';

export const ANDROID_SHARED_VAULT_PATH = '/storage/emulated/0/Brulion';

export type AndroidPermissionKind =
  | 'allFiles'
  | 'notifications'
  | 'exactAlarms'
  | 'fullScreenIntent';

export interface AndroidPermissionsState {
  allFiles: boolean;
  notifications: boolean;
  exactAlarms: boolean;
  fullScreenIntent: boolean;
}

export interface AndroidReminderInput {
  id: number;
  title: string;
  body: string;
  at: number;
  alarm: boolean;
  path: string;
  line: number;
  ringMinutes?: number;
}

/**
 * The reminder settings the Android side applies itself (`AndroidReminderSettings` of the
 * `brulion-android` contract): a notification's "Snooze" button, the alarm screen and a reboot work
 * while the page is closed. A field left out keeps what the phone has.
 */
export interface AndroidReminderSettingsInput {
  /** Minutes "Snooze" sleeps (1–120), also on the button's label. */
  snoozeMinutes?: number;
  /** Whether reminders that came due while the phone was off are still shown. */
  notifyMissed?: boolean;
  /** Sound mode of reminders; Silent and Vibrate take the sound off the notification channel. */
  reminderSound?: ReminderSoundMode;
  /** Sound mode of alarms. */
  alarmSound?: ReminderSoundMode;
}

export interface AndroidScheduleResult {
  scheduled: number;
  exact: boolean;
}

export interface AndroidActivation {
  path?: string;
  line?: number;
}

const DEFAULT_ANDROID_PERMISSIONS: AndroidPermissionsState = {
  allFiles: true,
  notifications: true,
  exactAlarms: true,
  fullScreenIntent: true,
};

type AndroidPermissionCommand =
  | 'has_all_files_access'
  | 'notification_permission'
  | 'can_schedule_exact'
  | 'can_use_full_screen_intent'
  | 'is_ignoring_battery_optimizations';

async function checkAndroidPermissionCommand(command: AndroidPermissionCommand): Promise<boolean> {
  try {
    const res = await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|${command}`);
    return Boolean(res?.granted);
  } catch {
    return false;
  }
}

/**
 * Queries all 4 Android native permissions via `brulion-android`.
 */
export async function getAndroidPermissions(): Promise<AndroidPermissionsState> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_ANDROID_PERMISSIONS };
  }

  const [allFiles, notifications, exactAlarms, fullScreenIntent] = await Promise.all([
    checkAndroidPermissionCommand('has_all_files_access'),
    checkAndroidPermissionCommand('notification_permission'),
    checkAndroidPermissionCommand('can_schedule_exact'),
    checkAndroidPermissionCommand('can_use_full_screen_intent'),
  ]);

  return {
    allFiles,
    notifications,
    exactAlarms,
    fullScreenIntent,
  };
}

/**
 * Requests one Android permission via `brulion-android`.
 * Returns `boolean` for `notifications` (when Android returns an immediate result),
 * or `null` for settings-intent permissions (`allFiles`, `exactAlarms`, `fullScreenIntent`)
 * and outside Tauri.
 */
export async function requestAndroidPermission(
  kind: AndroidPermissionKind,
): Promise<boolean | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  try {
    switch (kind) {
      case 'allFiles': {
        await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|request_all_files_access`);
        return null;
      }
      case 'notifications': {
        const res = await invokeTyped(
          `plugin:${ANDROID_PLUGIN_NAME}|request_notification_permission`,
        );
        return typeof res?.granted === 'boolean' ? res.granted : null;
      }
      case 'exactAlarms': {
        await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|request_exact_alarms`);
        return null;
      }
      case 'fullScreenIntent': {
        await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|request_full_screen_intent`);
        return null;
      }
    }
  } catch {
    return null;
  }
}

/**
 * Queries Android's `PowerManager.isIgnoringBatteryOptimizations` via `brulion-android`.
 * Returns `true` outside Tauri (neutral default on desktop/browser).
 */
export async function isAndroidIgnoringBatteryOptimizations(): Promise<boolean> {
  if (!isTauriRuntime()) {
    return true;
  }
  return checkAndroidPermissionCommand('is_ignoring_battery_optimizations');
}

/**
 * Opens Android's system battery-optimisation list (`ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS`,
 * with fallback to app details) via `brulion-android`. Requires no extra Android manifest permission.
 */
export async function openAndroidBatteryOptimizationSettings(): Promise<boolean> {
  if (!isTauriRuntime()) {
    return false;
  }
  try {
    await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|open_battery_optimization_settings`);
    return true;
  } catch {
    return false;
  }
}

const ANDROID_SOUND_MODES: readonly ReminderSoundMode[] = ['default', 'custom', 'vibrate', 'silent'];

/**
 * The app's reminder settings as the Android side takes them: the snooze length rounded and
 * clamped to 1–120 minutes, the missed toggle, and the two sound modes. A value that is not what
 * it should be is left out, so the phone keeps what it has.
 */
export function androidReminderSettingsFrom(
  settings: Pick<
    AppSettingsSnapshot,
    'snoozeMinutes' | 'notifyMissed' | 'reminderSound' | 'alarmSound'
  >,
): AndroidReminderSettingsInput {
  const out: AndroidReminderSettingsInput = {};
  if (typeof settings.snoozeMinutes === 'number' && Number.isFinite(settings.snoozeMinutes)) {
    out.snoozeMinutes = Math.min(120, Math.max(1, Math.round(settings.snoozeMinutes)));
  }
  if (typeof settings.notifyMissed === 'boolean') {
    out.notifyMissed = settings.notifyMissed;
  }
  const reminderMode = settings.reminderSound?.mode;
  if (ANDROID_SOUND_MODES.includes(reminderMode)) {
    out.reminderSound = reminderMode;
  }
  const alarmMode = settings.alarmSound?.mode;
  if (ANDROID_SOUND_MODES.includes(alarmMode)) {
    out.alarmSound = alarmMode;
  }
  return out;
}

/**
 * Replaces the natively scheduled Android reminders/alarms via `brulion-android`. `settings` (the
 * app's reminder settings, `androidReminderSettingsFrom`) go along, so the phone has them before
 * it arms the set.
 */
export async function scheduleAndroidReminders(
  items: AndroidReminderInput[],
  settings?: AndroidReminderSettingsInput,
): Promise<AndroidScheduleResult> {
  if (!isTauriRuntime()) {
    return { scheduled: 0, exact: false };
  }

  try {
    const res = await invokeTyped(
      `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`,
      settings ? { items, settings } : { items },
    );
    return {
      scheduled: typeof res?.scheduled === 'number' ? res.scheduled : 0,
      exact: Boolean(res?.exact),
    };
  } catch {
    return { scheduled: 0, exact: false };
  }
}

/**
 * Reads and clears any pending Android notification activation that launched the app.
 */
export async function takeAndroidActivation(): Promise<AndroidActivation | null> {
  if (!isTauriRuntime()) {
    return null;
  }

  try {
    const res = await invokeTyped(
      `plugin:${ANDROID_PLUGIN_NAME}|take_activation`,
    );
    const path = typeof res?.path === 'string' ? res.path.trim() : '';
    if (!path) {
      return null;
    }
    return {
      path,
      line: typeof res?.line === 'number' && Number.isFinite(res.line) ? res.line : undefined,
    };
  } catch {
    return null;
  }
}

/**
 * Synchronizes Android edge-to-edge status/navigation bar icon contrast and WebView background
 * with Brulion's active dark (`Nocny 2`) or light (`Papier 2`) theme. No-op outside Tauri.
 */
export async function setAndroidSystemBars(light: boolean, background?: string): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  try {
    await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|set_system_bars`, {
      light,
      ...(background ? { background } : {}),
    });
  } catch {
    // Desktop / test mocks without the Android plugin ignore safely.
  }
}

/**
 * Enables or disables native Android `OnBackPressedCallback` interception so system Back
 * closes in-app overlays/history when `enabled` is true and falls through to native
 * predictive-back exit on the root screen when `enabled` is false. No-op outside Tauri.
 */
export async function setAndroidBackHandlerEnabled(enabled: boolean): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  try {
    await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|set_back_handler_enabled`, {
      enabled,
    });
  } catch {
    // Desktop / test mocks without the Android plugin ignore safely.
  }
}

/**
 * Subscribes to live Android `notification-activated` plugin events with race-safe cleanup.
 */
export function subscribeAndroidActivation(
  onActivate: (activation: AndroidActivation) => void,
): () => void {
  if (!isTauriRuntime()) {
    return () => {};
  }

  let disposed = false;
  let listener: PluginListener | null = null;

  void addPluginListener<{ path?: string; line?: number }>(
    ANDROID_PLUGIN_NAME,
    ANDROID_ACTIVATION_EVENT,
    (payload) => {
      if (disposed) {
        return;
      }
      const path = typeof payload?.path === 'string' ? payload.path.trim() : '';
      if (!path) {
        return;
      }
      onActivate({
        path,
        line:
          typeof payload?.line === 'number' && Number.isFinite(payload.line)
            ? payload.line
            : undefined,
      });
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
        return;
      }
      listener = handle;
    })
    .catch(() => {
      // Ignore listener setup errors outside a Tauri runtime.
    });

  return () => {
    disposed = true;
    const current = listener;
    listener = null;
    safeUnregister(current);
  };
}

function hashStringToInt32(value: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < value.length; i += 1) {
    hash ^= value.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash | 0;
}

/**
 * Pure helper converting upcoming calendar reminders/alarms into `brulion-android`
 * `AndroidReminder` payloads with deterministic signed 32-bit IDs.
 */
export function buildAndroidRemindersFromCalendar(
  items: CalendarItem[],
  nowMs: number = Date.now(),
  ringMinutes?: number,
): AndroidReminderInput[] {
  const result: AndroidReminderInput[] = [];
  const clampedRing =
    typeof ringMinutes === 'number' && Number.isFinite(ringMinutes)
      ? Math.min(60, Math.max(1, Math.round(ringMinutes)))
      : undefined;

  for (const item of items) {
    const isReminder =
      item.kind === 'reminder' || item.kind === 'alarm' || Boolean(item.hasReminder);
    if (!isReminder || item.done || !item.time) {
      continue;
    }
    const at = parseLocalDateTimeMs(item.date, item.time);
    if (at === null || at <= nowMs) {
      continue;
    }
    const isAlarm = item.kind === 'alarm' || Boolean(item.isAlarm);
    const stableKey = `${item.pageId ?? ''}|${item.date}|${item.time}|${item.title}`;
    const lineZeroBased =
      typeof item.line === 'number' && Number.isFinite(item.line) && item.line > 0
        ? Math.floor(item.line) - 1
        : 0;
    result.push({
      id: hashStringToInt32(stableKey),
      title: item.title,
      body: '',
      at,
      alarm: isAlarm,
      path: item.pageId ?? '',
      line: lineZeroBased,
      ...(isAlarm && clampedRing !== undefined ? { ringMinutes: clampedRing } : {}),
    });
  }

  return result;
}

function isAndroidReminderInput(value: unknown): value is AndroidReminderInput {
  if (!value || typeof value !== 'object') {
    return false;
  }
  const r = value as Partial<AndroidReminderInput>;
  return (
    typeof r.id === 'number' &&
    Number.isInteger(r.id) &&
    typeof r.at === 'number' &&
    Number.isFinite(r.at) &&
    typeof r.title === 'string' &&
    typeof r.body === 'string' &&
    typeof r.alarm === 'boolean' &&
    typeof r.path === 'string' &&
    typeof r.line === 'number' &&
    (r.ringMinutes === undefined || typeof r.ringMinutes === 'number')
  );
}

/**
 * The alarms (`VALARM`) of the open notebook's cached CalDAV calendars and subscriptions, as the
 * native shell reads them for the Android scheduler (`reminders_android_caldav_alarms`): the next
 * 90 days, none while reminders are off or a calendar's own alarms are. Empty outside Tauri and
 * when the shell cannot answer — the notes' reminders are scheduled either way.
 */
export async function fetchAndroidCaldavAlarms(): Promise<AndroidReminderInput[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  try {
    const raw = await invokeTyped('reminders_android_caldav_alarms');
    return Array.isArray(raw) ? raw.filter(isAndroidReminderInput) : [];
  } catch {
    return [];
  }
}

/**
 * `base` (the notes' reminders) followed by `extra` (the calendars' alarms). The native scheduler
 * keeps one reminder per id, so an `extra` whose id is taken gets the next free int32 instead of
 * replacing a reminder.
 */
export function mergeAndroidReminders(
  base: AndroidReminderInput[],
  extra: AndroidReminderInput[],
): AndroidReminderInput[] {
  if (extra.length === 0) {
    return base;
  }
  const used = new Set(base.map((r) => r.id));
  const out = [...base];
  for (const item of extra) {
    let id = item.id | 0;
    while (used.has(id)) {
      id = (id + 1) | 0;
    }
    used.add(id);
    out.push(id === item.id ? item : { ...item, id });
  }
  return out;
}

// ============================================================================
// Milestone 8: Android Platform Parity (`plugin:brulion-android|*`)
// ============================================================================

export interface AndroidPublishWidgetSnapshotResult {
  updated: boolean;
  tasksWidgets: number;
  calendarWidgets: number;
  notesWidgets: number;
}

/** What the widgets queued for one notebook; entries stay on the device until acknowledged. */
export interface AndroidWidgetInboxPayload {
  /** JSON array of quick-add entries (`WidgetInbox.kt`). */
  actionsJson: string;
  /** Tasks checked off in the Tasks widget (`DoneQueue.kt`). */
  doneItems: WidgetDoneItem[];
  pendingCount: number;
}

export interface AndroidWidgetStatus {
  tasksCount: number;
  calendarCount: number;
  notesCount: number;
  pendingInbox: number;
  lastPublishedAt?: string;
}

export interface AndroidSharedFileDto {
  path?: string;
  name?: string;
  mime?: string;
  size: number;
  error?: string;
}

export interface AndroidSharePayload {
  subject?: string;
  text?: string;
  dir?: string;
  sourceApp?: string;
  files?: AndroidSharedFileDto[];
}

export interface AndroidRefreshShortcutsArgs {
  todayLabel?: string;
  noteLabel?: string;
  taskLabel?: string;
  searchLabel?: string;
  /**
   * The in-app language (`en`, `pl`, `de`). The plugin keeps it for the native texts it shows
   * while the page is not running: notifications, alarms, toasts (`AppLanguage.kt`).
   */
  language?: string;
}

export type AndroidBiometricCode =
  | 'cancelled'
  | 'failed'
  | 'lockout'
  | 'lockout_permanent'
  | 'unavailable';

export interface AndroidBiometricAuthResult {
  ok: boolean;
  error?: string;
  code?: AndroidBiometricCode;
}

export interface AndroidBackgroundCheckStatus {
  scheduled: boolean;
  lastRunAt?: string;
  lastResult?: string;
}

export interface AndroidBackgroundCheckRunResult {
  ok: boolean;
  ranAt: string;
  summary: string;
}

export interface AndroidSafTreeResult {
  uri?: string;
  displayName?: string;
  cancelled: boolean;
}

export interface AndroidSafSyncFolderResult {
  copiedToLocal: number;
  copiedToTree: number;
  deleted: number;
  syncedAt: string;
  error?: string;
}

export interface AndroidPickRingtoneResult {
  mode: 'default' | 'custom' | 'vibrate' | 'silent';
  uri: string;
  title: string;
  cancelled: boolean;
}

export interface AndroidOpenWithResult {
  status: 'started' | 'copying' | 'no_app' | 'failed';
}

export interface AndroidCaptureCameraResult {
  path?: string;
  cancelled: boolean;
}

export interface AndroidEncodeAudioResult {
  ok: boolean;
  error?: string;
}

export function parseAndroidSharePayload(rawJson: string | null | undefined): AndroidSharePayload | null {
  if (!rawJson || !rawJson.trim()) return null;
  try {
    const parsed = JSON.parse(rawJson) as Record<string, unknown>;
    if (!parsed || typeof parsed !== 'object') return null;
    const filesRaw = Array.isArray(parsed.files) ? parsed.files : [];
    const files: AndroidSharedFileDto[] = filesRaw
      .filter((item): item is Record<string, unknown> => Boolean(item && typeof item === 'object'))
      .map((item) => ({
        path: typeof item.path === 'string' ? item.path : undefined,
        name: typeof item.name === 'string' ? item.name : undefined,
        mime: typeof item.mime === 'string' ? item.mime : undefined,
        size: typeof item.size === 'number' ? item.size : -1,
        error: typeof item.error === 'string' ? item.error : undefined,
      }));
    return {
      subject: typeof parsed.subject === 'string' ? parsed.subject : undefined,
      text: typeof parsed.text === 'string' ? parsed.text : undefined,
      dir: typeof parsed.dir === 'string' ? parsed.dir : undefined,
      sourceApp: typeof parsed.sourceApp === 'string' ? parsed.sourceApp : undefined,
      files: files.length > 0 ? files : undefined,
    };
  } catch {
    return null;
  }
}

export async function publishAndroidWidgetSnapshot(
  json: string,
): Promise<AndroidPublishWidgetSnapshotResult> {
  if (!isTauriRuntime()) {
    return { updated: false, tasksWidgets: 0, calendarWidgets: 0, notesWidgets: 0 };
  }
  return invokeTyped(
    `plugin:${ANDROID_PLUGIN_NAME}|publish_widget_snapshot`,
    { json },
  );
}

/**
 * Reads the widget entries queued for the notebook `vault` (its path, the widget snapshot's
 * `vault.id`) without removing them: {@link ackAndroidWidgetInbox} does that once they are saved.
 */
export async function takeAndroidWidgetInbox(vault: string): Promise<AndroidWidgetInboxPayload> {
  if (!isTauriRuntime()) {
    return { actionsJson: '[]', doneItems: [], pendingCount: 0 };
  }
  return invokeTyped(
    `plugin:${ANDROID_PLUGIN_NAME}|take_widget_inbox`,
    { vault },
  );
}

/** Removes the widget entries `ids` (saved, or discarded by the user) from the device's queue. */
export async function ackAndroidWidgetInbox(ids: string[]): Promise<number> {
  if (!isTauriRuntime() || ids.length === 0) return 0;
  const res = await invokeTyped(
    `plugin:${ANDROID_PLUGIN_NAME}|ack_widget_inbox`,
    { ids },
  );
  return res.removed;
}

/** The placed widgets, and how many entries wait for the notebook `vault`. */
export async function getAndroidWidgetStatus(vault: string): Promise<AndroidWidgetStatus> {
  if (!isTauriRuntime()) {
    return { tasksCount: 0, calendarCount: 0, notesCount: 0, pendingInbox: 0 };
  }
  try {
    return await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|widget_status`, {
      vault,
    });
  } catch {
    return { tasksCount: 0, calendarCount: 0, notesCount: 0, pendingInbox: 0 };
  }
}

export async function takeAndroidSharePayload(): Promise<AndroidSharePayload | null> {
  if (!isTauriRuntime()) return null;
  try {
    const res = await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|take_share_payload`);
    return parseAndroidSharePayload(res?.json);
  } catch {
    return null;
  }
}

export async function takeAndroidAutomationUri(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  try {
    const res = await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|take_automation_uri`);
    const uri = typeof res?.uri === 'string' ? res.uri.trim() : '';
    return uri.length > 0 ? uri : null;
  } catch {
    return null;
  }
}

export async function refreshAndroidShortcuts(
  args: AndroidRefreshShortcutsArgs,
): Promise<{ count: number }> {
  if (!isTauriRuntime()) return { count: 0 };
  try {
    return await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|refresh_shortcuts`, {
      ...args,
    });
  } catch {
    return { count: 0 };
  }
}

export async function setAndroidSecureWindow(
  secure: boolean,
  hideRecents: boolean,
): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|set_secure_window`, {
      secure,
      hideRecents,
    });
  } catch {
    // Non-Android runtimes ignore safely.
  }
}

export async function isAndroidDeviceSecure(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    const res = await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|is_device_secure`);
    return Boolean(res?.granted);
  } catch {
    return false;
  }
}

export async function authenticateAndroidBiometric(args: {
  title: string;
  subtitle?: string;
  cancelLabel?: string;
}): Promise<AndroidBiometricAuthResult> {
  if (!isTauriRuntime()) {
    return { ok: false, code: 'unavailable', error: 'Biometrics unavailable' };
  }
  try {
    const raw = await invokeTyped(
      `plugin:${ANDROID_PLUGIN_NAME}|authenticate_biometric`,
      args,
    );
    const code: AndroidBiometricCode | undefined =
      raw.code === 'cancelled' ||
      raw.code === 'failed' ||
      raw.code === 'lockout' ||
      raw.code === 'lockout_permanent' ||
      raw.code === 'unavailable'
        ? raw.code
        : undefined;
    return {
      ok: raw.ok,
      ...(raw.error !== undefined ? { error: raw.error } : {}),
      ...(code !== undefined ? { code } : {}),
    };
  } catch (err) {
    return {
      ok: false,
      code: 'failed',
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

/**
 * Copies a secret — a recovery key, a token, a link that carries one — with the platform's word
 * that it is one, so that it is not kept where copies are kept. Android shows no preview of its
 * text (the plugin's `copy_sensitive_clipboard`); the desktop app marks it for clipboard managers
 * (`clipboard_copy_secret`, `src-tauri/src/secret_clipboard.rs`: KDE's hint on Linux, the
 * concealed type on macOS, out of the history and the cloud clipboard on Windows).
 *
 * In a browser, and wherever the app cannot do it, it is an ordinary copy: better than none.
 * Rejects only when nothing could be copied at all.
 */
export async function copySecretText(text: string, platform: PlatformKind): Promise<void> {
  if (isTauriRuntime() && platform !== 'web' && platform !== 'ios') {
    try {
      if (platform === 'android') {
        await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|copy_sensitive_clipboard`, { text });
      } else {
        await invokeTyped('clipboard_copy_secret', { text });
      }
      return;
    } catch {
      // The ordinary copy below.
    }
  }
  if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
    throw new Error('Clipboard API unavailable');
  }
  await navigator.clipboard.writeText(text);
}

export async function scheduleAndroidBackgroundCheck(
  enabled: boolean,
  intervalMinutes?: number,
): Promise<AndroidBackgroundCheckStatus> {
  if (!isTauriRuntime()) {
    return { scheduled: enabled };
  }
  return invokeTyped(
    `plugin:${ANDROID_PLUGIN_NAME}|schedule_background_check`,
    {
      enabled,
      ...(intervalMinutes !== undefined ? { intervalMinutes } : {}),
    },
  );
}

export async function runAndroidBackgroundCheckNow(): Promise<AndroidBackgroundCheckRunResult> {
  if (!isTauriRuntime()) {
    return { ok: true, ranAt: new Date().toISOString(), summary: 'ok' };
  }
  return invokeTyped(
    `plugin:${ANDROID_PLUGIN_NAME}|run_background_check_now`,
  );
}

export async function setAndroidAgentService(args: {
  active: boolean;
  title?: string;
  body?: string;
  /** The label of the notification's Stop button; the plugin has its own when it is left out. */
  stop?: string;
  kind?: string;
  count?: number;
}): Promise<{ running: boolean }> {
  if (!isTauriRuntime()) {
    return { running: args.active };
  }
  return invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|set_agent_service`, args);
}

export async function pickAndroidSafTree(): Promise<AndroidSafTreeResult> {
  if (!isTauriRuntime()) {
    return { cancelled: true };
  }
  return invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|pick_saf_tree`);
}

export async function listAndroidSafTree(treeUri: string): Promise<string> {
  if (!isTauriRuntime()) return '{"documents":[]}';
  const res = await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|saf_list_tree`, {
    treeUri,
  });
  return res.json;
}

export async function syncAndroidSafFolder(args: {
  treeUri: string;
  localDir: string;
  direction?: 'both' | 'pull' | 'push';
}): Promise<AndroidSafSyncFolderResult> {
  if (!isTauriRuntime()) {
    return {
      copiedToLocal: 0,
      copiedToTree: 0,
      deleted: 0,
      syncedAt: new Date().toISOString(),
    };
  }
  return invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|saf_sync_folder`, args);
}

export async function pickAndroidRingtone(
  kind: 'reminder' | 'alarm',
  currentUri?: string,
  options?: { reset?: boolean },
): Promise<AndroidPickRingtoneResult> {
  const reset = Boolean(options?.reset);
  if (!isTauriRuntime()) {
    return { mode: 'default', uri: '', title: '', cancelled: !reset };
  }
  const raw = await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|pick_ringtone`, {
    kind,
    ...(currentUri ? { currentUri } : {}),
    reset,
  });
  const mode: AndroidPickRingtoneResult['mode'] =
    raw.mode === 'custom' || raw.mode === 'vibrate' || raw.mode === 'silent'
      ? raw.mode
      : 'default';
  return { ...raw, mode };
}

export async function openAndroidFileWith(
  path: string,
  mime?: string,
): Promise<AndroidOpenWithResult> {
  if (!isTauriRuntime()) return { status: 'failed' };
  const raw = await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|open_with_file`, {
    path,
    ...(mime ? { mime } : {}),
  });
  const status: AndroidOpenWithResult['status'] =
    raw.status === 'started' || raw.status === 'copying' || raw.status === 'no_app'
      ? raw.status
      : 'failed';
  return { status };
}

export async function printAndroidPdf(
  path: string,
  jobName?: string,
): Promise<{ started: boolean }> {
  if (!isTauriRuntime()) return { started: false };
  return invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|print_pdf`, {
    path,
    ...(jobName ? { jobName } : {}),
  });
}

export async function captureAndroidCameraPhoto(
  destDir: string,
): Promise<AndroidCaptureCameraResult> {
  if (!isTauriRuntime()) return { cancelled: true };
  return invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|capture_camera_photo`, {
    destDir,
  });
}

export async function encodeAndroidWavToM4a(
  wavPath: string,
  m4aPath: string,
): Promise<AndroidEncodeAudioResult> {
  if (!isTauriRuntime()) return { ok: false, error: 'Android encoder unavailable' };
  return invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|encode_wav_to_m4a`, {
    wavPath,
    m4aPath,
  });
}

export async function runAndroidNativeSpellCheck(
  language: string,
  text: string,
): Promise<string> {
  if (!isTauriRuntime()) return '[]';
  const res = await invokeTyped(
    `plugin:${ANDROID_PLUGIN_NAME}|native_spell_check`,
    { language, text },
  );
  return res.suggestionsJson;
}

export async function isAndroidPlayBuild(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  try {
    const res = await invokeTyped(`plugin:${ANDROID_PLUGIN_NAME}|is_play_build`);
    return Boolean(res?.granted);
  } catch {
    return false;
  }
}

export function subscribeAndroidShare(
  onShare: (payload: AndroidSharePayload) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let listener: PluginListener | null = null;
  void addPluginListener<{ json?: string }>(
    ANDROID_PLUGIN_NAME,
    ANDROID_SHARE_RECEIVED_EVENT,
    (event) => {
      if (disposed) return;
      const parsed = parseAndroidSharePayload(event?.json);
      if (parsed) onShare(parsed);
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
      } else {
        listener = handle;
      }
    })
    .catch(() => {});
  return () => {
    disposed = true;
    const active = listener;
    listener = null;
    safeUnregister(active);
  };
}

export function subscribeAndroidAutomationUri(onUri: (uri: string) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let listener: PluginListener | null = null;
  void addPluginListener<{ uri?: string }>(
    ANDROID_PLUGIN_NAME,
    ANDROID_AUTOMATION_URI_EVENT,
    (event) => {
      if (disposed) return;
      const uri = typeof event?.uri === 'string' ? event.uri.trim() : '';
      if (uri) onUri(uri);
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
      } else {
        listener = handle;
      }
    })
    .catch(() => {});
  return () => {
    disposed = true;
    const active = listener;
    listener = null;
    safeUnregister(active);
  };
}

export function subscribeAndroidWidgetInbox(onUpdated: () => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let listener: PluginListener | null = null;
  void addPluginListener<Record<string, unknown>>(
    ANDROID_PLUGIN_NAME,
    ANDROID_WIDGET_INBOX_EVENT,
    () => {
      if (!disposed) onUpdated();
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
      } else {
        listener = handle;
      }
    })
    .catch(() => {});
  return () => {
    disposed = true;
    const active = listener;
    listener = null;
    safeUnregister(active);
  };
}

/** Calls `onStop` when Stop is tapped in the notification of Android's `AgentService`. */
export function subscribeAndroidAgentStop(onStop: () => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let disposed = false;
  let listener: PluginListener | null = null;
  void addPluginListener<Record<string, unknown>>(
    ANDROID_PLUGIN_NAME,
    ANDROID_AGENT_STOP_EVENT,
    () => {
      if (!disposed) onStop();
    },
  )
    .then((handle) => {
      if (disposed) {
        safeUnregister(handle);
      } else {
        listener = handle;
      }
    })
    .catch(() => {});
  return () => {
    disposed = true;
    const active = listener;
    listener = null;
    safeUnregister(active);
  };
}
