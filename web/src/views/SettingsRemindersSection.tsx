import {
  AlarmClock,
  Bell,
  BellOff,
  BellRing,
  Calendar,
  Check,
  CircleAlert,
  ExternalLink,
  FolderOpen,
  ListChecks,
  Minus,
  Play,
  Plus,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { Badge, Button, Chip, SegmentedControl } from '@/components';
import { normalizePolishCountdown } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import { AndroidBatteryOptimizationRow } from './AndroidBatteryOptimizationRow';
import {
  dismissMissedReminder,
  getBrowserNotificationState,
  getRemindersStatus,
  isTauriRuntime,
  openAndroidNotificationChannel,
  pickReminderSoundFile,
  previewReminderSound,
  requestBrowserNotificationPermission,
  sendTestReminderNotification,
  subscribePwaState,
  type AndroidNotificationChannelId,
  type AndroidPermissionKind,
  type AndroidPermissionsState,
  type AppSettingsSnapshot,
  type CalendarItem,
  type MissedReminderDto,
  type ReminderSoundConfig,
  type ReminderSoundKind,
  type ReminderSoundMode,
  type RemindersStatusDto,
  type ReminderTestResultDto,
  type UpcomingReminder,
} from '@/rpc';

const SNOOZE_PRESETS = [5, 10, 15, 30] as const;
const ALARM_RING_PRESETS = [1, 5, 10, 30] as const;
const BG_CHECK_CHOICES = [0, 15, 30, 60] as const;
const MAX_VISIBLE_ITEMS = 5;

function todayIsoLocal(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, '0');
  const d = String(now.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
}

function isFileUri(uri: string): boolean {
  const trimmed = uri.trim();
  return (
    trimmed.startsWith('/') ||
    trimmed.startsWith('\\\\') ||
    trimmed.toLowerCase().startsWith('file:') ||
    /^[a-zA-Z]:[\\/]/.test(trimmed)
  );
}

function basenameOfPath(uri: string): string {
  const clean = uri.replace(/^file:\/\//i, '');
  const parts = clean.split(/[/\\]/);
  return parts[parts.length - 1] || clean;
}

function formatMiddleEllipsis(path: string, maxLen = 48): string {
  if (path.length <= maxLen) return path;
  const keep = Math.max(8, Math.floor((maxLen - 1) / 2));
  return `${path.slice(0, keep)}…${path.slice(-keep)}`;
}

function formatBackendBadge(backend: string): string {
  switch (backend) {
    case 'dbus':
      return 'D-Bus';
    case 'toast':
      return 'Windows Toast';
    case 'macos':
      return 'macOS';
    case 'android':
      return 'Android';
    case 'tray':
      return 'Tray';
    case 'browser':
      return 'Browser';
    default:
      return backend || 'In-app';
  }
}

export interface SettingsRemindersSectionProps {
  settings: AppSettingsSnapshot | null;
  upcomingReminder: UpcomingReminder | null;
  calendarItems: CalendarItem[];
  compact: boolean;
  isAndroid: boolean;
  androidPermissions: AndroidPermissionsState;
  requestingPermission: AndroidPermissionKind | null;
  onRequestAndroidPermission: (kind: AndroidPermissionKind) => Promise<void>;
  onUpdateSettings: (patch: Partial<AppSettingsSnapshot>) => Promise<void>;
  onOpenNote: (path: string) => void;
  onOpenCalendar: () => void;
  onOpenTasks: () => void;
  onShowToast: (message: string, tone?: 'neutral' | 'success' | 'warning' | 'danger') => void;
  shouldShowRow: (id: string) => boolean;
  isRowHighlighted: (id: string) => boolean;
  status: RemindersStatusDto | null;
  onStatusChange: (next: RemindersStatusDto) => void;
}

export function SettingsRemindersSection({
  settings,
  upcomingReminder,
  calendarItems,
  compact,
  isAndroid,
  androidPermissions,
  requestingPermission,
  onRequestAndroidPermission,
  onUpdateSettings,
  onOpenNote,
  onOpenCalendar,
  onOpenTasks,
  onShowToast,
  shouldShowRow,
  isRowHighlighted,
  status,
  onStatusChange,
}: SettingsRemindersSectionProps) {
  const { t } = useI18n();
  const nativeTauri = isTauriRuntime();

  const [browserPerm, setBrowserPerm] = useState<NotificationPermission | 'unsupported'>(() =>
    getBrowserNotificationState(),
  );
  const [requestingBrowserPerm, setRequestingBrowserPerm] = useState(false);

  // Local missed list supports optimistic single-item dismissal and rollback.
  const [missedItems, setMissedItems] = useState<MissedReminderDto[]>(status?.missed ?? []);
  const [showAllMissed, setShowAllMissed] = useState(false);
  const [confirmClearAll, setConfirmClearAll] = useState(false);
  const clearTimerRef = useRef<number | null>(null);
  const snoozeHintTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const alarmHintTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const nextRowRef = useRef<HTMLButtonElement | HTMLDivElement | null>(null);

  // Custom numeric stepper states for snooze & alarm ring minutes.
  const snoozeMinutes = settings?.snoozeMinutes ?? status?.snoozeMinutes ?? 10;
  const alarmRingMinutes = settings?.alarmRingMinutes ?? status?.alarmRingMinutes ?? 10;
  const remindersEnabled = settings?.remindersEnabled ?? status?.remindersEnabled ?? true;
  const notifyMissed = settings?.notifyMissed ?? status?.notifyMissed ?? true;
  const backgroundCheckMinutes =
    settings?.backgroundCheckMinutes ?? status?.backgroundCheckMinutes ?? 30;
  const reminderSound: ReminderSoundConfig = settings?.reminderSound ??
    status?.reminderSound ?? { mode: 'default', uri: '', title: '' };
  const alarmSound: ReminderSoundConfig = settings?.alarmSound ??
    status?.alarmSound ?? { mode: 'default', uri: '', title: '' };

  const [snoozeCustomOpen, setSnoozeCustomOpen] = useState(
    () => !SNOOZE_PRESETS.includes(snoozeMinutes as (typeof SNOOZE_PRESETS)[number]),
  );
  const [snoozeDraft, setSnoozeDraft] = useState(String(snoozeMinutes));
  const [snoozeRangeHint, setSnoozeRangeHint] = useState(false);

  const [alarmCustomOpen, setAlarmCustomOpen] = useState(
    () => !ALARM_RING_PRESETS.includes(alarmRingMinutes as (typeof ALARM_RING_PRESETS)[number]),
  );
  const [alarmDraft, setAlarmDraft] = useState(String(alarmRingMinutes));
  const [alarmRangeHint, setAlarmRangeHint] = useState(false);

  // Sound preview state (one plays at a time).
  const [previewingKind, setPreviewingKind] = useState<ReminderSoundKind | null>(null);
  const [previewError, setPreviewError] = useState<Record<ReminderSoundKind, string | null>>({
    reminder: null,
    alarm: null,
  });

  // Test notification state.
  const [testingKind, setTestingKind] = useState<'reminder' | 'alarm' | null>(null);
  const [testResult, setTestResult] = useState<{
    kind: 'reminder' | 'alarm';
    result: ReminderTestResultDto;
  } | null>(null);

  // 30s tick for refreshing live countdowns.
  const [, setNowTick] = useState(0);

  useEffect(() => {
    setMissedItems(status?.missed ?? []);
  }, [status?.missed]);

  useEffect(() => {
    setSnoozeDraft(String(snoozeMinutes));
    if (!SNOOZE_PRESETS.includes(snoozeMinutes as (typeof SNOOZE_PRESETS)[number])) {
      setSnoozeCustomOpen(true);
    }
  }, [snoozeMinutes]);

  useEffect(() => {
    setAlarmDraft(String(alarmRingMinutes));
    if (!ALARM_RING_PRESETS.includes(alarmRingMinutes as (typeof ALARM_RING_PRESETS)[number])) {
      setAlarmCustomOpen(true);
    }
  }, [alarmRingMinutes]);

  const refreshStatus = useCallback(async () => {
    setBrowserPerm(getBrowserNotificationState());
    const next = await getRemindersStatus(settings, calendarItems);
    onStatusChange(next);
  }, [settings, calendarItems, onStatusChange]);

  useEffect(() => {
    void refreshStatus();
  }, [refreshStatus]);

  useEffect(() => {
    return subscribePwaState((pwa) => {
      setBrowserPerm(pwa.notificationPermission);
    });
  }, []);

  useEffect(() => {
    if (typeof window === 'undefined') return;
    const onFocus = () => {
      void refreshStatus();
    };
    const onVisibility = () => {
      if (document.visibilityState === 'visible') {
        void refreshStatus();
      }
    };
    window.addEventListener('focus', onFocus);
    document.addEventListener('visibilitychange', onVisibility);
    const interval = window.setInterval(() => setNowTick((n) => n + 1), 30_000);
    return () => {
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('visibilitychange', onVisibility);
      window.clearInterval(interval);
    };
  }, [refreshStatus]);

  useEffect(() => {
    return () => {
      if (clearTimerRef.current !== null && typeof window !== 'undefined') {
        window.clearTimeout(clearTimerRef.current);
        clearTimerRef.current = null;
      }
      if (snoozeHintTimerRef.current !== null) {
        clearTimeout(snoozeHintTimerRef.current);
        snoozeHintTimerRef.current = null;
      }
      if (alarmHintTimerRef.current !== null) {
        clearTimeout(alarmHintTimerRef.current);
        alarmHintTimerRef.current = null;
      }
    };
  }, []);

  const backend = status?.backend ?? (isAndroid ? 'android' : nativeTauri ? 'dbus' : 'browser');
  const canShow = status ? status.canShow : isAndroid ? androidPermissions.notifications : browserPerm === 'granted';
  const offeredSoundModes: ReminderSoundMode[] = status?.offeredSoundModes ??
    (isAndroid ? ['default', 'custom', 'vibrate', 'silent'] : nativeTauri ? ['default', 'custom', 'silent'] : ['default', 'silent']);
  const supportsSoundFiles = status?.supportsSoundFiles ?? false;
  const themeSounds = status?.themeSounds ?? [];
  const hasSystemSoundSettings = status?.hasSystemSoundSettings ?? isAndroid;
  const upcomingItems = status?.upcoming ?? [];
  const ringingCount = status?.ringingCount ?? 0;

  // Missing Android permissions (excluding allFiles which is for storage sync, not reminders).
  const missingAndroidPerms = useMemo(() => {
    if (!isAndroid) return [] as Array<{ kind: AndroidPermissionKind; label: string }>;
    const list: Array<{ kind: AndroidPermissionKind; label: string }> = [];
    if (!androidPermissions.notifications) {
      list.push({ kind: 'notifications', label: t('settingsRemindersPermNotifications') });
    }
    if (!androidPermissions.exactAlarms) {
      list.push({ kind: 'exactAlarms', label: t('settingsRemindersPermExactAlarms') });
    }
    if (!androidPermissions.fullScreenIntent) {
      list.push({ kind: 'fullScreenIntent', label: t('settingsRemindersPermFullScreen') });
    }
    return list;
  }, [isAndroid, androidPermissions, t]);

  const effectiveCanShow = isAndroid ? canShow && missingAndroidPerms.length === 0 : canShow;

  // Banner A priority: Android permissions -> Browser default -> Browser denied -> No service / !canShow.
  const banner = useMemo(() => {
    const firstMissing = missingAndroidPerms[0];
    if (firstMissing) {
      return {
        title: t('settingsRemindersBannerAndroidTitle'),
        desc: t('settingsRemindersBannerAndroidDesc', {
          missing: missingAndroidPerms.map((p) => p.label).join(', '),
        }),
        actionLabel: t('settingsRemindersBannerAndroidAllowBtn'),
        loading: requestingPermission === firstMissing.kind,
        onAction: () => {
          void onRequestAndroidPermission(firstMissing.kind).then(() => refreshStatus());
        },
      };
    }
    if (!nativeTauri && browserPerm === 'default') {
      return {
        title: t('settingsRemindersBannerBrowserDefaultTitle'),
        desc: t('settingsRemindersBannerBrowserDefaultDesc'),
        actionLabel: t('settingsRemindersBannerBrowserAllowBtn'),
        loading: requestingBrowserPerm,
        onAction: () => {
          setRequestingBrowserPerm(true);
          void requestBrowserNotificationPermission()
            .then((perm) => {
              setBrowserPerm(perm);
              return refreshStatus();
            })
            .finally(() => setRequestingBrowserPerm(false));
        },
      };
    }
    if (!nativeTauri && browserPerm === 'denied') {
      return {
        title: t('settingsRemindersBannerBrowserDeniedTitle'),
        desc: t('settingsRemindersBannerBrowserDeniedDesc'),
        actionLabel: null,
        loading: false,
        onAction: null,
      };
    }
    if (!canShow) {
      return {
        title: t('settingsRemindersBannerNoServiceTitle'),
        desc: t('settingsRemindersBannerNoServiceDesc'),
        actionLabel: null,
        loading: false,
        onAction: null,
      };
    }
    return null;
  }, [
    missingAndroidPerms,
    nativeTauri,
    browserPerm,
    canShow,
    requestingPermission,
    requestingBrowserPerm,
    onRequestAndroidPermission,
    refreshStatus,
    t,
  ]);

  const backendDescription = useMemo(() => {
    switch (backend) {
      case 'dbus':
        return t('settingsRemindersBackendDbus');
      case 'toast':
        return t('settingsRemindersBackendToast');
      case 'macos':
        return t('settingsRemindersBackendMacos');
      case 'android':
        return t('settingsRemindersBackendAndroid');
      case 'tray':
        return t('settingsRemindersBackendTray');
      case 'browser':
        return t('settingsRemindersBackendBrowser');
      default:
        return t('settingsRemindersBackendNone');
    }
  }, [backend, t]);

  const friendlyThemeSoundName = useCallback(
    (name: string): string => {
      switch (name) {
        case 'message-new-instant':
          return t('settingsRemindersSoundNameMessage');
        case 'bell':
          return t('settingsRemindersSoundNameBell');
        case 'complete':
          return t('settingsRemindersSoundNameComplete');
        case 'alarm-clock-elapsed':
          return t('settingsRemindersSoundNameAlarmClock');
        case 'phone-incoming-call':
          return t('settingsRemindersSoundNameIncomingCall');
        default:
          return name;
      }
    },
    [t],
  );

  const commitMinutes = useCallback(
    async (kind: 'snooze' | 'alarmRing', raw: number) => {
      const min = 1;
      const max = kind === 'snooze' ? 120 : 60;
      const rounded = Number.isFinite(raw) ? Math.round(raw) : kind === 'snooze' ? 10 : 10;
      const clamped = Math.min(max, Math.max(min, rounded));
      if (rounded !== clamped) {
        if (kind === 'snooze') {
          setSnoozeRangeHint(true);
          if (snoozeHintTimerRef.current !== null) {
            clearTimeout(snoozeHintTimerRef.current);
          }
          snoozeHintTimerRef.current = setTimeout(() => {
            snoozeHintTimerRef.current = null;
            setSnoozeRangeHint(false);
          }, 3000);
        } else {
          setAlarmRangeHint(true);
          if (alarmHintTimerRef.current !== null) {
            clearTimeout(alarmHintTimerRef.current);
          }
          alarmHintTimerRef.current = setTimeout(() => {
            alarmHintTimerRef.current = null;
            setAlarmRangeHint(false);
          }, 3000);
        }
      }
      if (kind === 'snooze') {
        setSnoozeDraft(String(clamped));
        await onUpdateSettings({ snoozeMinutes: clamped });
      } else {
        setAlarmDraft(String(clamped));
        await onUpdateSettings({ alarmRingMinutes: clamped });
      }
      void refreshStatus();
    },
    [onUpdateSettings, refreshStatus],
  );

  const handleStepperKeyDown = (
    e: KeyboardEvent<HTMLInputElement>,
    kind: 'snooze' | 'alarmRing',
  ) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      const val = Number(kind === 'snooze' ? snoozeDraft : alarmDraft);
      void commitMinutes(kind, val);
    } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      const delta = (e.key === 'ArrowUp' ? 1 : -1) * (e.shiftKey ? 5 : 1);
      const current = Number(kind === 'snooze' ? snoozeDraft : alarmDraft) || 1;
      void commitMinutes(kind, current + delta);
    }
  };

  const handleDismissMissed = async (item: MissedReminderDto) => {
    const prev = missedItems;
    const nextLocal = prev.filter((m) => m.id !== item.id);
    setMissedItems(nextLocal);
    if (nextLocal.length === 0) {
      nextRowRef.current?.focus();
    }
    try {
      const updated = await dismissMissedReminder(item.id);
      if (updated) {
        onStatusChange(updated);
      }
    } catch {
      setMissedItems(prev);
      onShowToast(t('settingsRemindersBannerNoServiceTitle'), 'danger');
    }
  };

  const handleClearAllClick = async () => {
    if (!confirmClearAll) {
      setConfirmClearAll(true);
      if (clearTimerRef.current !== null && typeof window !== 'undefined') {
        window.clearTimeout(clearTimerRef.current);
      }
      clearTimerRef.current = window.setTimeout(() => {
        setConfirmClearAll(false);
        clearTimerRef.current = null;
      }, 4000);
      return;
    }
    if (clearTimerRef.current !== null && typeof window !== 'undefined') {
      window.clearTimeout(clearTimerRef.current);
      clearTimerRef.current = null;
    }
    setConfirmClearAll(false);
    const prev = missedItems;
    setMissedItems([]);
    nextRowRef.current?.focus();
    try {
      const updated = await dismissMissedReminder();
      if (updated) {
        onStatusChange(updated);
      }
    } catch {
      setMissedItems(prev);
      onShowToast(t('settingsRemindersBannerNoServiceTitle'), 'danger');
    }
  };

  const handlePreviewSound = async (kind: ReminderSoundKind, choice: ReminderSoundConfig) => {
    setPreviewingKind(kind);
    setPreviewError((prev) => ({ ...prev, [kind]: null }));
    try {
      const res = await previewReminderSound(kind, choice);
      if (!res.ok && res.message) {
        setPreviewError((prev) => ({ ...prev, [kind]: res.message }));
      }
    } finally {
      setPreviewingKind((cur) => (cur === kind ? null : cur));
    }
  };

  const handleUpdateSound = async (kind: ReminderSoundKind, nextSound: ReminderSoundConfig) => {
    setPreviewError((prev) => ({ ...prev, [kind]: null }));
    if (kind === 'reminder') {
      await onUpdateSettings({ reminderSound: nextSound });
    } else {
      await onUpdateSettings({ alarmSound: nextSound });
    }
    void refreshStatus();
  };

  const handlePickSoundFile = async (kind: ReminderSoundKind) => {
    const picked = await pickReminderSoundFile(t('settingsRemindersSoundChooseFile'));
    if (!picked) return;
    await handleUpdateSound(kind, {
      mode: 'custom',
      uri: picked,
      title: basenameOfPath(picked),
    });
  };

  const handleSendTest = async (alarm: boolean) => {
    const kind = alarm ? 'alarm' : 'reminder';
    setTestingKind(kind);
    try {
      const result = await sendTestReminderNotification(alarm);
      setTestResult({ kind, result });
      void refreshStatus();
    } finally {
      setTestingKind(null);
    }
  };

  const todayStr = todayIsoLocal();
  const nextUpcoming = upcomingItems[0] ?? null;
  const nextDisplay = useMemo(() => {
    if (upcomingReminder) {
      return {
        title: upcomingReminder.title,
        chipText: upcomingReminder.time,
        countdown: normalizePolishCountdown(upcomingReminder.countdown),
        pageId: upcomingReminder.pageId ?? nextUpcoming?.path ?? '',
      };
    }
    if (nextUpcoming) {
      return {
        title: nextUpcoming.title,
        chipText:
          nextUpcoming.date === todayStr
            ? nextUpcoming.time
            : `${nextUpcoming.date} ${nextUpcoming.time}`,
        countdown: '',
        pageId: nextUpcoming.path,
      };
    }
    return null;
  }, [upcomingReminder, nextUpcoming, todayStr]);

  const showStatusCard =
    shouldShowRow('reminders-enabled') ||
    shouldShowRow('reminders-delivery') ||
    (isAndroid && shouldShowRow('reminders-battery-optimization')) ||
    shouldShowRow('reminders-upcoming');
  const showTimingCard =
    shouldShowRow('reminders-snooze') ||
    shouldShowRow('reminders-alarm-ring') ||
    shouldShowRow('reminders-notify-missed') ||
    shouldShowRow('reminders-background-check');
  const showSoundsCard =
    shouldShowRow('reminders-sound') ||
    shouldShowRow('reminders-alarm-sound') ||
    (hasSystemSoundSettings && shouldShowRow('reminders-channels'));
  const showTestCard = shouldShowRow('reminders-test');
  const showUpcomingCard = shouldShowRow('reminders-upcoming');

  const renderSoundRow = (kind: ReminderSoundKind) => {
    const rowId = kind === 'reminder' ? 'reminders-sound' : 'reminders-alarm-sound';
    if (!shouldShowRow(rowId)) return null;
    const choice = kind === 'reminder' ? reminderSound : alarmSound;
    const title =
      kind === 'reminder'
        ? t('settingsRemindersSoundReminderTitle')
        : t('settingsRemindersSoundAlarmTitle');

    const summary = (() => {
      if (choice.mode === 'silent') return t('settingsRemindersSoundSummarySilent');
      if (choice.mode === 'vibrate') return t('settingsRemindersSoundSummaryVibrate');
      if (choice.mode === 'custom' && choice.uri) {
        if (isFileUri(choice.uri)) {
          return t('settingsRemindersSoundSummaryFile', {
            name: choice.title || basenameOfPath(choice.uri),
          });
        }
        return t('settingsRemindersSoundSummaryTheme', {
          name: friendlyThemeSoundName(choice.uri),
        });
      }
      return t('settingsRemindersSoundSummaryDefault');
    })();

    const modeItems = offeredSoundModes.map((m) => ({
      value: m,
      label:
        m === 'default'
          ? t('settingsRemindersSoundModeDefault')
          : m === 'custom'
            ? t('settingsRemindersSoundModeCustom')
            : m === 'vibrate'
              ? t('settingsRemindersSoundModeVibrate')
              : t('settingsRemindersSoundModeSilent'),
    }));

    const showPreviewButton =
      choice.mode !== 'silent' && !(hasSystemSoundSettings && choice.mode === 'default');
    const isPlaying = previewingKind === kind;
    const previewLabel = isPlaying
      ? t('settingsRemindersSoundPlaying')
      : choice.mode === 'vibrate'
        ? t('settingsRemindersSoundTryBtn')
        : t('settingsRemindersSoundPreviewBtn');

    const isWindowsStyle = !supportsSoundFiles && themeSounds.some((s) => s.startsWith('Looping.'));
    const standardWinSounds = isWindowsStyle
      ? themeSounds.filter((s) => !s.startsWith('Looping.'))
      : [];
    const alarmWinSounds = isWindowsStyle
      ? themeSounds.filter((s) => s.startsWith('Looping.Alarm'))
      : [];
    const callWinSounds = isWindowsStyle
      ? themeSounds.filter((s) => s.startsWith('Looping.Call'))
      : [];
    const selectedIsFile = choice.mode === 'custom' && isFileUri(choice.uri);

    return (
      <div
        className={`sheet-row settings-row-col settings-sound-row ${isRowHighlighted(rowId) ? 'settings-row--search-match' : ''}`.trim()}
        data-testid={`settings-reminders-sound-${kind}`}
      >
        <div className="settings-sound-row__head">
          {kind === 'alarm' ? (
            <AlarmClock size={16} className="settings-sound-row__icon" aria-hidden="true" />
          ) : (
            <Bell size={16} className="settings-sound-row__icon" aria-hidden="true" />
          )}
          <div style={{ minWidth: 0 }}>
            <div className="settings-field-title">{title}</div>
            <div className="settings-field-desc">{summary}</div>
          </div>
        </div>

        <div className="settings-sound-row__controls">
          <SegmentedControl
            options={modeItems}
            value={choice.mode}
            block={compact}
            ariaLabel={title}
            onChange={(nextMode: ReminderSoundMode) => {
              if (nextMode === 'custom') {
                if (hasSystemSoundSettings) {
                  void handleUpdateSound(kind, {
                    mode: 'custom',
                    uri: choice.uri || `android-channel:${kind}`,
                    title: choice.title || title,
                  });
                  return;
                }
                const fallbackUri =
                  choice.uri ||
                  (kind === 'alarm'
                    ? themeSounds.find((s) => s === 'alarm-clock-elapsed' || s === 'Looping.Alarm') ??
                      themeSounds[0] ??
                      ''
                    : themeSounds[0] ?? '');
                if (fallbackUri) {
                  void handleUpdateSound(kind, {
                    mode: 'custom',
                    uri: fallbackUri,
                    title: isFileUri(fallbackUri)
                      ? basenameOfPath(fallbackUri)
                      : friendlyThemeSoundName(fallbackUri),
                  });
                } else if (supportsSoundFiles) {
                  void handlePickSoundFile(kind);
                }
              } else {
                void handleUpdateSound(kind, { ...choice, mode: nextMode });
              }
            }}
          />

          {showPreviewButton ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              loading={isPlaying}
              icon={!isPlaying ? <Play size={14} /> : undefined}
              data-testid={`settings-reminders-sound-preview-${kind}`}
              onClick={() => void handlePreviewSound(kind, choice)}
            >
              {previewLabel}
            </Button>
          ) : null}
        </div>

        {choice.mode === 'custom' ? (
          <div className="settings-sound-row__detail">
            {hasSystemSoundSettings ? (
              <>
                <span className="settings-field-desc">{t('settingsRemindersSoundAndroidHint')}</span>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<ExternalLink size={14} />}
                  onClick={() =>
                    void openAndroidNotificationChannel(kind === 'alarm' ? 'alarms' : 'reminders')
                  }
                >
                  {t('settingsRemindersSoundAndroidOpenChannel')}
                </Button>
              </>
            ) : (
              <>
                {themeSounds.length > 0 || selectedIsFile ? (
                  <select
                    className="b-field"
                    aria-label={title}
                    value={choice.uri}
                    onChange={(e) => {
                      const nextUri = e.target.value;
                      void handleUpdateSound(kind, {
                        mode: 'custom',
                        uri: nextUri,
                        title: isFileUri(nextUri)
                          ? basenameOfPath(nextUri)
                          : friendlyThemeSoundName(nextUri),
                      });
                    }}
                  >
                    {selectedIsFile ? (
                      <option value={choice.uri}>
                        {t('settingsRemindersSoundSummaryFile', {
                          name: choice.title || basenameOfPath(choice.uri),
                        })}
                      </option>
                    ) : null}
                    {isWindowsStyle ? (
                      <>
                        <optgroup label={t('settingsRemindersSoundGroupStandard')}>
                          {standardWinSounds.map((name) => (
                            <option key={name} value={name}>
                              {name}
                            </option>
                          ))}
                        </optgroup>
                        <optgroup label={t('settingsRemindersSoundGroupAlarm')}>
                          {alarmWinSounds.map((name) => (
                            <option key={name} value={name}>
                              {name}
                            </option>
                          ))}
                        </optgroup>
                        <optgroup label={t('settingsRemindersSoundGroupCall')}>
                          {callWinSounds.map((name) => (
                            <option key={name} value={name}>
                              {name}
                            </option>
                          ))}
                        </optgroup>
                      </>
                    ) : (
                      themeSounds.map((name) => (
                        <option key={name} value={name}>
                          {friendlyThemeSoundName(name)}
                        </option>
                      ))
                    )}
                  </select>
                ) : null}

                {supportsSoundFiles ? (
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    icon={<FolderOpen size={14} />}
                    data-testid={`settings-reminders-sound-pick-${kind}`}
                    onClick={() => void handlePickSoundFile(kind)}
                  >
                    {t('settingsRemindersSoundChooseFile')}
                  </Button>
                ) : null}

                {selectedIsFile ? (
                  <div className="settings-sound-row__path" title={choice.uri}>
                    {formatMiddleEllipsis(choice.uri)}
                  </div>
                ) : null}
              </>
            )}
          </div>
        ) : null}

        {!nativeTauri && browserPerm !== 'granted' ? (
          <div className="settings-sound-row__hint">{t('settingsRemindersSoundBrowserHint')}</div>
        ) : null}

        {previewError[kind] ? (
          <div className="settings-sound-row__error" role="status">
            {previewError[kind]}
          </div>
        ) : null}
      </div>
    );
  };

  const snoozeSegmentValue = snoozeCustomOpen
    ? 'custom'
    : SNOOZE_PRESETS.includes(snoozeMinutes as (typeof SNOOZE_PRESETS)[number])
      ? String(snoozeMinutes)
      : 'custom';

  const alarmSegmentValue = alarmCustomOpen
    ? 'custom'
    : ALARM_RING_PRESETS.includes(alarmRingMinutes as (typeof ALARM_RING_PRESETS)[number])
      ? String(alarmRingMinutes)
      : 'custom';

  const visibleMissed = showAllMissed ? missedItems : missedItems.slice(0, MAX_VISIBLE_ITEMS);
  const visibleUpcoming = remindersEnabled ? upcomingItems.slice(0, MAX_VISIBLE_ITEMS) : [];

  const androidChannels: Array<{ id: AndroidNotificationChannelId; label: string }> = [
    { id: 'reminders', label: t('settingsRemindersChannelReminders') },
    { id: 'alarms', label: t('settingsRemindersChannelAlarms') },
    { id: 'missed-alarms', label: t('settingsRemindersChannelMissedAlarms') },
  ];

  return (
    <div className="settings-subcard-stack" data-testid="settings-reminders-section">
      <div>
        <h1 className="view-title settings-section-title">{t('settingsSectionReminders')}</h1>
        <p className="settings-intro">{t('settingsRemindersDesc')}</p>
      </div>

      {/* Group A — Delivery / Permission Error Banner (always visible when triggered) */}
      {banner ? (
        <div
          className="settings-reminders-banner"
          role="alert"
          data-testid="settings-reminders-banner"
        >
          <div className="settings-reminders-banner__lead">
            <BellOff size={16} className="settings-reminders-banner__icon" aria-hidden="true" />
            <div className="settings-reminders-banner__text">
              <div className="settings-field-title">{banner.title}</div>
              <div className="settings-field-desc">{banner.desc}</div>
            </div>
          </div>
          {banner.actionLabel && banner.onAction ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              loading={banner.loading}
              onClick={banner.onAction}
            >
              {banner.actionLabel}
            </Button>
          ) : null}
        </div>
      ) : null}

      {/* Group B — Master Switch & Delivery Status */}
      {showStatusCard ? (
        <div className="sheet-list" data-testid="reminders-group-status">
          {shouldShowRow('reminders-enabled') ? (
            <div
              className={`sheet-row settings-reminders-switch-row ${isRowHighlighted('reminders-enabled') ? 'settings-row--search-match' : ''}`.trim()}
            >
              <div style={{ minWidth: 0 }}>
                <div className="settings-field-title">{t('settingsRemindersEnabledTitle')}</div>
                <div className="settings-field-desc">
                  {remindersEnabled
                    ? t('settingsRemindersEnabledDesc')
                    : t('settingsRemindersOffDesc')}
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={remindersEnabled}
                aria-label={t('settingsRemindersEnabledTitle')}
                className={`b-switch ${remindersEnabled ? 'b-switch--on' : ''}`.trim()}
                data-testid="settings-reminders-enabled-switch"
                onClick={() => {
                  void onUpdateSettings({ remindersEnabled: !remindersEnabled }).then(() =>
                    refreshStatus(),
                  );
                }}
              >
                <span className="b-switch__track" aria-hidden="true">
                  <span className="b-switch__thumb" />
                </span>
              </button>
            </div>
          ) : null}

          {shouldShowRow('reminders-delivery') ? (
            <>
              <div className="sheet-divider" />
              <div
                className={`sheet-row ${isRowHighlighted('reminders-delivery') ? 'settings-row--search-match' : ''}`.trim()}
                data-testid="settings-reminders-delivery"
              >
                <div style={{ minWidth: 0 }}>
                  <div className="settings-field-title">{t('settingsRemindersDeliveryTitle')}</div>
                  <div className="settings-field-desc">{backendDescription}</div>
                </div>
                {!remindersEnabled ? (
                  <Badge kind="neutral">{t('settingsRemindersStateOff')}</Badge>
                ) : effectiveCanShow ? (
                  <Badge kind="success">
                    <Check size={12} aria-hidden="true" />
                    {t('settingsRemindersStateReady')}
                  </Badge>
                ) : (
                  <Badge kind="danger">
                    <BellOff size={12} aria-hidden="true" />
                    {t('settingsRemindersStateBlocked')}
                  </Badge>
                )}
              </div>
            </>
          ) : null}

          {isAndroid && shouldShowRow('reminders-battery-optimization') ? (
            <>
              <div className="sheet-divider" />
              <AndroidBatteryOptimizationRow
                isAndroid={isAndroid}
                highlighted={isRowHighlighted('reminders-battery-optimization')}
                testIdPrefix="settings-reminders-battery"
              />
            </>
          ) : null}

          {remindersEnabled ? (
            <>
              <div className="sheet-divider" />
              {nextDisplay && nextDisplay.pageId ? (
                <button
                  ref={(el) => {
                    nextRowRef.current = el;
                  }}
                  type="button"
                  className="sheet-row sheet-row--interactive settings-reminders-next-btn"
                  data-testid="settings-reminders-next"
                  onClick={() => onOpenNote(nextDisplay.pageId)}
                >
                  <div style={{ minWidth: 0 }}>
                    <div className="settings-field-title">{t('settingsRemindersNextTitle')}</div>
                    <div className="settings-field-desc settings-reminder-item__title">
                      {nextDisplay.title}
                    </div>
                  </div>
                  <span className="settings-reminders-next-meta">
                    {nextDisplay.countdown ? (
                      <span className="settings-reminders-next-countdown">
                        {nextDisplay.countdown}
                      </span>
                    ) : null}
                    <Chip kind="reminder">
                      <span className="voice-meta">{nextDisplay.chipText}</span>
                    </Chip>
                  </span>
                </button>
              ) : (
                <div
                  ref={(el) => {
                    nextRowRef.current = el;
                  }}
                  tabIndex={-1}
                  className="sheet-row"
                  data-testid="settings-reminders-next"
                >
                  <div style={{ minWidth: 0 }}>
                    <div className="settings-field-title">{t('settingsRemindersNextTitle')}</div>
                    <div className="settings-field-desc">
                      {nextDisplay ? nextDisplay.title : t('settingsRemindersNone')}
                    </div>
                  </div>
                  {nextDisplay ? (
                    <Chip kind="reminder">
                      <span className="voice-meta">{nextDisplay.chipText}</span>
                    </Chip>
                  ) : null}
                </div>
              )}

              {ringingCount > 0 ? (
                <>
                  <div className="sheet-divider" />
                  <div className="sheet-row settings-reminders-ringing-row">
                    <div className="settings-sound-row__head">
                      <BellRing
                        size={16}
                        className="settings-reminders-ringing-icon"
                        aria-hidden="true"
                      />
                      <div className="settings-field-title">
                        {t('settingsRemindersRingingNowTitle')}
                      </div>
                    </div>
                    <Chip kind="reminder">
                      <span className="voice-meta">{ringingCount}</span>
                    </Chip>
                  </div>
                </>
              ) : null}
            </>
          ) : null}
        </div>
      ) : null}

      {/* Group C — Missed Reminders (always shown when non-empty, even if disabled) */}
      {missedItems.length > 0 ? (
        <div data-testid="settings-reminders-missed">
          <div className="settings-group-label">
            <span className="settings-group-label__left">
              <span>{t('settingsRemindersMissedGroup')}</span>
              <span className="voice-meta settings-group-label__count--danger">
                {missedItems.length}
              </span>
            </span>
            {confirmClearAll ? (
              <span className="settings-reminders-clear-confirm">
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="settings-reminders-clear"
                  data-testid="settings-reminders-missed-clear"
                  onClick={() => void handleClearAllClick()}
                >
                  {t('settingsRemindersMissedClearConfirm', { count: missedItems.length })}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => setConfirmClearAll(false)}
                >
                  {t('settingsRemindersMissedClearCancel')}
                </Button>
              </span>
            ) : (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                icon={<X size={14} />}
                className="settings-reminders-clear"
                data-testid="settings-reminders-missed-clear"
                onClick={() => void handleClearAllClick()}
              >
                {t('settingsRemindersMissedClearAll')}
              </Button>
            )}
          </div>
          <div className="sheet-list">
            {visibleMissed.map((item, idx) => (
              <div key={item.id}>
                {idx > 0 ? <div className="sheet-divider" /> : null}
                <div
                  className="settings-reminder-item settings-reminder-item--missed"
                  data-testid={`settings-reminders-missed-item-${item.id}`}
                >
                  <button
                    type="button"
                    className="settings-reminder-item__main"
                    onClick={() => {
                      if (item.path) onOpenNote(item.path);
                    }}
                  >
                    {item.alarm ? (
                      <AlarmClock
                        size={16}
                        className="settings-reminder-item__icon"
                        aria-hidden="true"
                      />
                    ) : (
                      <Bell size={16} className="settings-reminder-item__icon" aria-hidden="true" />
                    )}
                    <span className="settings-reminder-item__text">
                      <span className="settings-reminder-item__title">{item.title}</span>
                      {item.body ? (
                        <span className="settings-reminder-item__body">{item.body}</span>
                      ) : null}
                    </span>
                    <Chip kind="overdue">
                      <span className="voice-meta">
                        {item.date} {item.time}
                      </span>
                    </Chip>
                  </button>
                  <Button
                    type="button"
                    variant="icon"
                    size="sm"
                    icon={<X size={15} />}
                    aria-label={t('settingsRemindersMissedDismissAria', { title: item.title })}
                    data-testid={`settings-reminders-missed-dismiss-${item.id}`}
                    onClick={() => void handleDismissMissed(item)}
                  />
                </div>
              </div>
            ))}
            {!showAllMissed && missedItems.length > MAX_VISIBLE_ITEMS ? (
              <>
                <div className="sheet-divider" />
                <div className="sheet-row">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    onClick={() => setShowAllMissed(true)}
                  >
                    {t('settingsRemindersMissedShowAll', { count: missedItems.length })}
                  </Button>
                </div>
              </>
            ) : null}
          </div>
        </div>
      ) : null}

      {/* Group D — Timing & Behavior */}
      {showTimingCard ? (
        <div
          className={!remindersEnabled ? 'settings-reminders-group--disabled' : undefined}
          aria-disabled={!remindersEnabled || undefined}
          data-testid="reminders-group-timing"
        >
          <div className="settings-group-label">{t('settingsRemindersTimingGroup')}</div>
          <div className="sheet-list" {...(!remindersEnabled ? { inert: true } : {})}>
            {shouldShowRow('reminders-snooze') ? (
              <div
                className={`sheet-row settings-row--stack-mobile ${isRowHighlighted('reminders-snooze') ? 'settings-row--search-match' : ''}`.trim()}
                data-testid="settings-reminders-snooze"
              >
                <div style={{ minWidth: 0 }}>
                  <div className="settings-field-title">{t('settingsRemindersSnoozeTitle')}</div>
                  <div className="settings-field-desc">{t('settingsRemindersSnoozeDesc')}</div>
                </div>
                <div className="settings-reminders-time-control">
                  <div className="settings-reminders-segmented-row">
                    <SegmentedControl
                      options={[
                        ...SNOOZE_PRESETS.map((v) => ({ value: String(v), label: String(v) })),
                        { value: 'custom', label: t('settingsRemindersCustomLabel') },
                      ]}
                      value={snoozeSegmentValue}
                      block={compact}
                      ariaLabel={t('settingsRemindersSnoozeTitle')}
                      onChange={(val) => {
                        if (val === 'custom') {
                          setSnoozeCustomOpen(true);
                        } else {
                          setSnoozeCustomOpen(false);
                          void commitMinutes('snooze', Number(val));
                        }
                      }}
                    />
                  </div>
                  {snoozeSegmentValue === 'custom' ? (
                    <>
                      <div className="settings-stepper">
                        <Button
                          type="button"
                          variant="icon"
                          size="sm"
                          icon={<Minus size={14} />}
                          aria-label={`${t('settingsRemindersSnoozeTitle')} -1`}
                          onClick={() => void commitMinutes('snooze', snoozeMinutes - 1)}
                        />
                        <input
                          type="number"
                          inputMode="numeric"
                          min={1}
                          max={120}
                          className="b-field settings-stepper__input"
                          aria-label={t('settingsRemindersSnoozeTitle')}
                          value={snoozeDraft}
                          onChange={(e) => setSnoozeDraft(e.target.value)}
                          onBlur={() => void commitMinutes('snooze', Number(snoozeDraft))}
                          onKeyDown={(e) => handleStepperKeyDown(e, 'snooze')}
                        />
                        <Button
                          type="button"
                          variant="icon"
                          size="sm"
                          icon={<Plus size={14} />}
                          aria-label={`${t('settingsRemindersSnoozeTitle')} +1`}
                          onClick={() => void commitMinutes('snooze', snoozeMinutes + 1)}
                        />
                        <span className="settings-stepper__unit">
                          {t('settingsRemindersMinutesUnit')}
                        </span>
                      </div>
                      {snoozeRangeHint ? (
                        <div className="settings-stepper__hint">
                          {t('settingsRemindersRangeHint', { min: 1, max: 120 })}
                        </div>
                      ) : null}
                    </>
                  ) : null}
                </div>
              </div>
            ) : null}

            {shouldShowRow('reminders-alarm-ring') ? (
              <>
                <div className="sheet-divider" />
                <div
                  className={`sheet-row settings-row--stack-mobile ${isRowHighlighted('reminders-alarm-ring') ? 'settings-row--search-match' : ''}`.trim()}
                  data-testid="settings-reminders-alarm-ring"
                >
                  <div style={{ minWidth: 0 }}>
                    <div className="settings-field-title">
                      {t('settingsRemindersAlarmRingTitle')}
                    </div>
                    <div className="settings-field-desc">{t('settingsRemindersAlarmRingDesc')}</div>
                  </div>
                  <div className="settings-reminders-time-control">
                    <div className="settings-reminders-segmented-row">
                      <SegmentedControl
                        options={[
                          ...ALARM_RING_PRESETS.map((v) => ({
                            value: String(v),
                            label: String(v),
                          })),
                          { value: 'custom', label: t('settingsRemindersCustomLabel') },
                        ]}
                        value={alarmSegmentValue}
                        block={compact}
                        ariaLabel={t('settingsRemindersAlarmRingTitle')}
                        onChange={(val) => {
                          if (val === 'custom') {
                            setAlarmCustomOpen(true);
                          } else {
                            setAlarmCustomOpen(false);
                            void commitMinutes('alarmRing', Number(val));
                          }
                        }}
                      />
                    </div>
                    {alarmSegmentValue === 'custom' ? (
                      <>
                        <div className="settings-stepper">
                          <Button
                            type="button"
                            variant="icon"
                            size="sm"
                            icon={<Minus size={14} />}
                            aria-label={`${t('settingsRemindersAlarmRingTitle')} -1`}
                            onClick={() => void commitMinutes('alarmRing', alarmRingMinutes - 1)}
                          />
                          <input
                            type="number"
                            inputMode="numeric"
                            min={1}
                            max={60}
                            className="b-field settings-stepper__input"
                            aria-label={t('settingsRemindersAlarmRingTitle')}
                            value={alarmDraft}
                            onChange={(e) => setAlarmDraft(e.target.value)}
                            onBlur={() => void commitMinutes('alarmRing', Number(alarmDraft))}
                            onKeyDown={(e) => handleStepperKeyDown(e, 'alarmRing')}
                          />
                          <Button
                            type="button"
                            variant="icon"
                            size="sm"
                            icon={<Plus size={14} />}
                            aria-label={`${t('settingsRemindersAlarmRingTitle')} +1`}
                            onClick={() => void commitMinutes('alarmRing', alarmRingMinutes + 1)}
                          />
                          <span className="settings-stepper__unit">
                            {t('settingsRemindersMinutesUnit')}
                          </span>
                        </div>
                        {alarmRangeHint ? (
                          <div className="settings-stepper__hint">
                            {t('settingsRemindersRangeHint', { min: 1, max: 60 })}
                          </div>
                        ) : null}
                      </>
                    ) : null}
                  </div>
                </div>
              </>
            ) : null}

            {shouldShowRow('reminders-notify-missed') ? (
              <>
                <div className="sheet-divider" />
                <div
                  className={`sheet-row settings-reminders-switch-row ${isRowHighlighted('reminders-notify-missed') ? 'settings-row--search-match' : ''}`.trim()}
                >
                  <div style={{ minWidth: 0 }}>
                    <div className="settings-field-title">
                      {t('settingsRemindersNotifyMissedTitle')}
                    </div>
                    <div className="settings-field-desc">
                      {t('settingsRemindersNotifyMissedDesc')}
                    </div>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={notifyMissed}
                    aria-label={t('settingsRemindersNotifyMissedTitle')}
                    className={`b-switch ${notifyMissed ? 'b-switch--on' : ''}`.trim()}
                    data-testid="settings-reminders-notify-missed-switch"
                    onClick={() => {
                      void onUpdateSettings({ notifyMissed: !notifyMissed }).then(() =>
                        refreshStatus(),
                      );
                    }}
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                  </button>
                </div>
              </>
            ) : null}

            {shouldShowRow('reminders-background-check') ? (
              <>
                <div className="sheet-divider" />
                <div
                  className={`sheet-row settings-row--stack-mobile ${isRowHighlighted('reminders-background-check') ? 'settings-row--search-match' : ''}`.trim()}
                  data-testid="settings-reminders-background-check"
                >
                  <div style={{ minWidth: 0 }}>
                    <div className="settings-field-title">{t('settingsRemindersBgCheckTitle')}</div>
                    <div className="settings-field-desc">
                      {backgroundCheckMinutes === 0
                        ? t('settingsRemindersBgCheckOffDesc')
                        : t('settingsRemindersBgCheckDesc')}
                    </div>
                  </div>
                  <SegmentedControl
                    options={BG_CHECK_CHOICES.map((m) => ({
                      value: String(m),
                      label:
                        m === 0
                          ? t('settingsRemindersBgCheckOff')
                          : `${m} ${t('settingsRemindersMinutesUnit')}`,
                    }))}
                    value={String(backgroundCheckMinutes)}
                    block={compact}
                    ariaLabel={t('settingsRemindersBgCheckTitle')}
                    onChange={(val) => {
                      void onUpdateSettings({ backgroundCheckMinutes: Number(val) }).then(() =>
                        refreshStatus(),
                      );
                    }}
                  />
                </div>
              </>
            ) : null}
          </div>
        </div>
      ) : null}

      {/* Group E — Sounds & Android Channel Shortcuts */}
      {showSoundsCard ? (
        <div
          className={!remindersEnabled ? 'settings-reminders-group--disabled' : undefined}
          aria-disabled={!remindersEnabled || undefined}
          data-testid="reminders-group-sounds"
        >
          <div className="settings-group-label">{t('settingsRemindersSoundsGroup')}</div>
          <div className="sheet-list" {...(!remindersEnabled ? { inert: true } : {})}>
            {renderSoundRow('reminder')}
            {shouldShowRow('reminders-sound') && shouldShowRow('reminders-alarm-sound') ? (
              <div className="sheet-divider" />
            ) : null}
            {renderSoundRow('alarm')}

            {hasSystemSoundSettings && shouldShowRow('reminders-channels') ? (
              <>
                <div className="sheet-divider" />
                <div
                  className={`sheet-row ${isRowHighlighted('reminders-channels') ? 'settings-row--search-match' : ''}`.trim()}
                >
                  <div className="settings-field-title">{t('settingsRemindersChannelsTitle')}</div>
                </div>
                {androidChannels.map((ch) => (
                  <button
                    key={ch.id}
                    type="button"
                    className="sheet-row sheet-row--interactive settings-reminders-channel-btn"
                    data-testid={`settings-reminders-channel-${ch.id}`}
                    onClick={() => void openAndroidNotificationChannel(ch.id)}
                  >
                    <span className="settings-field-desc" style={{ color: 'var(--brulion-fg)' }}>
                      {ch.label}
                    </span>
                    <ExternalLink
                      size={16}
                      className="settings-reminders-channel-btn__ext"
                      aria-hidden="true"
                    />
                  </button>
                ))}
              </>
            ) : null}
          </div>
        </div>
      ) : null}

      {/* Group F — Test Notification */}
      {showTestCard ? (
        <div
          className={!remindersEnabled ? 'settings-reminders-group--disabled' : undefined}
          aria-disabled={!remindersEnabled || undefined}
          data-testid="reminders-group-test"
        >
          <div className="settings-group-label">{t('settingsRemindersTestGroup')}</div>
          <div className="sheet-list" {...(!remindersEnabled ? { inert: true } : {})}>
            <div
              className={`sheet-row settings-row--stack-mobile ${isRowHighlighted('reminders-test') ? 'settings-row--search-match' : ''}`.trim()}
            >
              <div style={{ minWidth: 0 }}>
                <div className="settings-field-title">{t('settingsRemindersTestTitle')}</div>
                <div className="settings-field-desc">{t('settingsRemindersTestDesc')}</div>
              </div>
              <div className="settings-conflicts-actions settings-reminders-test-actions">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  loading={testingKind === 'reminder'}
                  disabled={testingKind === 'alarm'}
                  icon={testingKind !== 'reminder' ? <Bell size={14} /> : undefined}
                  data-testid="settings-reminders-test-reminder"
                  onClick={() => void handleSendTest(false)}
                >
                  {t('settingsRemindersTestReminderBtn')}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  loading={testingKind === 'alarm'}
                  disabled={testingKind === 'reminder'}
                  icon={testingKind !== 'alarm' ? <AlarmClock size={14} /> : undefined}
                  title={t('settingsRemindersTestAlarmTooltip', { minutes: alarmRingMinutes })}
                  data-testid="settings-reminders-test-alarm"
                  onClick={() => void handleSendTest(true)}
                >
                  {t('settingsRemindersTestAlarmBtn')}
                </Button>
              </div>
            </div>

            {testResult ? (
              <div
                className={`settings-sync-test-result settings-reminders-test-result ${testResult.result.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'}`}
                role="status"
                aria-live="polite"
                data-testid="settings-reminders-test-result"
              >
                {testResult.result.ok ? (
                  <Check size={15} aria-hidden="true" />
                ) : (
                  <CircleAlert size={15} aria-hidden="true" />
                )}
                <span className="settings-sync-test-result__text">
                  {testResult.result.message}
                </span>
                {testResult.result.ok ? (
                  <Badge kind="neutral">
                    <span className="voice-meta">
                      {formatBackendBadge(testResult.result.backend)}
                    </span>
                  </Badge>
                ) : (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    onClick={() => void handleSendTest(testResult.kind === 'alarm')}
                  >
                    {t('settingsRemindersTestTryAgain')}
                  </Button>
                )}
              </div>
            ) : null}
          </div>
        </div>
      ) : null}

      {/* Group G — Upcoming Reminders & View Shortcuts */}
      {showUpcomingCard ? (
        <div data-testid="settings-reminders-upcoming">
          <div className="settings-group-label">
            <span className="settings-group-label__left">
              <span>{t('settingsRemindersUpcomingGroup')}</span>
              {remindersEnabled && upcomingItems.length > 0 ? (
                <span className="voice-meta">{upcomingItems.length}</span>
              ) : null}
            </span>
          </div>
          <div className="sheet-list">
            {!remindersEnabled ? (
              <div className="sheet-row">
                <div className="settings-field-desc">
                  {t('settingsRemindersUpcomingOffNotice')}
                </div>
              </div>
            ) : visibleUpcoming.length > 0 ? (
              visibleUpcoming.map((item, idx) => (
                <div key={item.id}>
                  {idx > 0 ? <div className="sheet-divider" /> : null}
                  <div className="settings-reminder-item settings-reminder-item--upcoming">
                    <button
                      type="button"
                      className="settings-reminder-item__main"
                      onClick={() => {
                        if (item.path) onOpenNote(item.path);
                      }}
                    >
                      {item.alarm ? (
                        <AlarmClock
                          size={16}
                          className="settings-reminder-item__icon"
                          aria-hidden="true"
                        />
                      ) : (
                        <Bell
                          size={16}
                          className="settings-reminder-item__icon"
                          aria-hidden="true"
                        />
                      )}
                      <span className="settings-reminder-item__text">
                        <span className="settings-reminder-item__title">{item.title}</span>
                        {item.body ? (
                          <span className="settings-reminder-item__body">{item.body}</span>
                        ) : null}
                      </span>
                      <Chip kind="reminder">
                        <span className="voice-meta">
                          {item.date === todayStr ? item.time : `${item.date} ${item.time}`}
                        </span>
                      </Chip>
                    </button>
                  </div>
                </div>
              ))
            ) : (
              <div className="sheet-row">
                <div className="settings-field-desc">{t('settingsRemindersNone')}</div>
              </div>
            )}
            <div className="sheet-divider" />
            <div className="sheet-row">
              <div className="settings-conflicts-actions">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<Calendar size={14} />}
                  onClick={onOpenCalendar}
                >
                  {t('settingsRemindersOpenCalendar')}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<ListChecks size={14} />}
                  onClick={onOpenTasks}
                >
                  {t('settingsRemindersOpenTasks')}
                </Button>
              </div>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}
