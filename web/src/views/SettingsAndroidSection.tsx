import {
  CalendarDays,
  Camera,
  Check,
  CircleAlert,
  Copy,
  ExternalLink,
  FolderOpen,
  LayoutGrid,
  ListChecks,
  Lock,
  Music2,
  Printer,
  RefreshCw,
  Share2,
  ShieldCheck,
  Smartphone,
  StickyNote,
  Wrench,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Badge, Button, Chip, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  ackAndroidWidgetInbox,
  getAndroidWidgetStatus,
  isAndroidPlayBuild,
  pickAndroidRingtone,
  pickAndroidSafTree,
  publishAndroidWidgetSnapshot,
  runAndroidBackgroundCheckNow,
  scheduleAndroidBackgroundCheck,
  setAndroidAgentService,
  syncAndroidSafFolder,
  type AndroidPermissionKind,
  type AndroidPermissionsState,
  type AndroidWidgetStatus,
  type AppSettingsSnapshot,
} from '@/rpc';
import {
  applyAndroidWidgetInbox,
  widgetInboxSavedCount,
  widgetInboxSummaryItems,
} from '@/shell/widgetInbox';
import { agentServiceState, useRunningAgents } from '@/shell/agentActivity';
import { useAppStore } from '@/store/appStore';
import {
  InlineConfirm,
  SettingsCard,
  SettingsSaveStatus,
  SettingsSwitchRow,
  useSaveStatus,
} from './SettingsM7Primitives';
import { AndroidBatteryOptimizationRow } from './AndroidBatteryOptimizationRow';

export interface AndroidPermissionRowItem {
  kind: AndroidPermissionKind;
  title: string;
  desc: string;
  granted: boolean;
}

export function AndroidPermissionRows({
  permissions,
  playBuild = false,
  requestingPermission,
  onRequest,
  heading,
}: {
  permissions: AndroidPermissionsState;
  playBuild?: boolean;
  requestingPermission: AndroidPermissionKind | null;
  onRequest: (kind: AndroidPermissionKind) => void;
  heading?: string;
}) {
  const { t } = useI18n();
  const rows: AndroidPermissionRowItem[] = [
    {
      kind: 'allFiles',
      title: t('settingsAndroidPermAllFilesTitle'),
      desc: t('settingsAndroidPermAllFilesDesc'),
      granted: permissions.allFiles,
    },
    {
      kind: 'notifications',
      title: t('settingsAndroidPermNotificationsTitle'),
      desc: t('settingsAndroidPermNotificationsDesc'),
      granted: permissions.notifications,
    },
    {
      kind: 'exactAlarms',
      title: t('settingsAndroidPermExactAlarmsTitle'),
      desc: t('settingsAndroidPermExactAlarmsDesc'),
      granted: permissions.exactAlarms,
    },
    {
      kind: 'fullScreenIntent',
      title: t('settingsAndroidPermFullScreenTitle'),
      desc: t('settingsAndroidPermFullScreenDesc'),
      granted: permissions.fullScreenIntent,
    },
  ];

  return (
    <div
      className="settings-android-permissions"
      data-testid="settings-android-permissions"
    >
      {heading ? <div className="shell-tree__section-title">{heading}</div> : null}
      {rows.map((perm) => {
        const unusedInPlay = playBuild && perm.kind === 'allFiles';
        return (
          <div
            key={perm.kind}
            className={`sheet-row ${perm.granted || unusedInPlay ? '' : 'settings-row--stack-mobile'}`.trim()}
            data-testid={`settings-android-perm-${perm.kind}`}
          >
            <div>
              <div className="settings-field-title">{perm.title}</div>
              <div className="settings-field-desc">{perm.desc}</div>
            </div>
            <div className="settings-perm-actions">
              {unusedInPlay ? (
                <Chip kind="neutral">{t('androidSetPermNotUsed')}</Chip>
              ) : (
                <>
                  <Chip kind={perm.granted ? 'done' : 'reminder'}>
                    {perm.granted
                      ? t('settingsAndroidPermGranted')
                      : t('settingsAndroidPermActionNeeded')}
                  </Chip>
                  {!perm.granted ? (
                    <Button
                      variant="secondary"
                      size="sm"
                      data-testid={`settings-android-perm-btn-${perm.kind}`}
                      loading={requestingPermission === perm.kind}
                      onClick={() => onRequest(perm.kind)}
                    >
                      {t('settingsAndroidPermRequestBtn')}
                    </Button>
                  ) : null}
                </>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}

const AUTOMATION_EXAMPLES = [
  { id: 'today', labelKey: 'androidSetExampleToday', code: 'brulion://today' },
  {
    id: 'capture',
    labelKey: 'androidSetExampleCapture',
    code: 'brulion://capture?text=Kup%20mleko',
  },
  {
    id: 'open',
    labelKey: 'androidSetExampleOpen',
    code: 'brulion://open?path=Projekty/Plan.md',
  },
  {
    id: 'tasker',
    labelKey: 'androidSetExampleTasker',
    code: 'io.github.januszbit.brulion.action.RUN',
  },
] as const;

const BG_INTERVALS = [15, 30, 60, 180, 360] as const;

function formatShortTime(iso: string | undefined): string {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
}

export function SettingsAndroidSection({
  isAndroid,
  permissions,
  requestingPermission,
  onRequestPermission,
  onRefreshPermissions,
}: {
  isAndroid: boolean;
  permissions: AndroidPermissionsState;
  requestingPermission: AndroidPermissionKind | null;
  onRequestPermission: (kind: AndroidPermissionKind) => Promise<void> | void;
  onRefreshPermissions?: () => Promise<void> | void;
}) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const runningAgents = useRunningAgents();
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);

  const {
    status: saveStatus,
    isMounted,
    beginSave,
    endSave,
    runPatch,
    runAction,
    retryFailed,
  } = useSaveStatus<Partial<AppSettingsSnapshot>>();
  const [announcement, setAnnouncement] = useState('');
  const [playBuild, setPlayBuild] = useState(false);

  // Card 1: SAF sync state
  const [safBusy, setSafBusy] = useState(false);
  const [safLastSync, setSafLastSync] = useState<string | null>(null);
  const [safError, setSafError] = useState<string | null>(null);
  const [confirmUnlinkSaf, setConfirmUnlinkSaf] = useState(false);

  // Card 2: Widgets state
  const [widgetStatus, setWidgetStatus] = useState<AndroidWidgetStatus>({
    tasksCount: 0,
    calendarCount: 0,
    notesCount: 0,
    pendingInbox: 0,
  });
  const [widgetsBusy, setWidgetsBusy] = useState(false);
  const [widgetsProcessBusy, setWidgetsProcessBusy] = useState(false);
  const [widgetsFeedback, setWidgetsFeedback] = useState<string | null>(null);
  const [widgetsError, setWidgetsError] = useState<string | null>(null);
  /** The entries the last processing could not save: still queued until saved or discarded. */
  const [inboxFailed, setInboxFailed] = useState<{ ids: string[]; message: string } | null>(null);
  const [confirmInboxDiscard, setConfirmInboxDiscard] = useState(false);

  // Card 3: Copy feedback
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [copyError, setCopyError] = useState(false);
  const copyTimerRef = useRef<number | null>(null);

  // Card 4: Background check & AgentService
  const [bgBusy, setBgBusy] = useState(false);
  const [bgLastRunAt, setBgLastRunAt] = useState<string | null>(null);
  const [bgLastOk, setBgLastOk] = useState<boolean | null>(null);
  const [bgError, setBgError] = useState<string | null>(null);
  const [agentServiceRunning, setAgentServiceRunning] = useState(false);

  // Card 5: Ringtone picker focus restoration
  const reminderRingtoneChooseRef = useRef<HTMLButtonElement | null>(null);
  const alarmRingtoneChooseRef = useRef<HTMLButtonElement | null>(null);

  const prevPermissionsRef = useRef<AndroidPermissionsState>(permissions);

  const savePatch = useCallback(
    (patch: Partial<AppSettingsSnapshot>) => runPatch(patch, updateSettings),
    [runPatch, updateSettings],
  );

  /** "Try again": the failed settings patches and the failed ringtone resets alike. */
  const retryFailedSaves = useCallback(
    () => retryFailed(updateSettings),
    [retryFailed, updateSettings],
  );

  useEffect(() => {
    if (!isAndroid) return;
    let active = true;
    void isAndroidPlayBuild().then((isPlay) => {
      if (active) setPlayBuild(isPlay);
    });
    return () => {
      active = false;
    };
  }, [isAndroid]);

  useEffect(() => {
    if (!isAndroid) return;
    let active = true;
    setInboxFailed(null);
    setConfirmInboxDiscard(false);
    void getAndroidWidgetStatus(vaultPath).then((status) => {
      if (active) setWidgetStatus(status);
    });
    return () => {
      active = false;
    };
  }, [isAndroid, vaultPath]);

  useEffect(() => {
    if (!isAndroid || !onRefreshPermissions) return;
    const onVisibility = () => {
      if (document.visibilityState === 'visible') {
        void onRefreshPermissions();
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => document.removeEventListener('visibilitychange', onVisibility);
  }, [isAndroid, onRefreshPermissions]);

  useEffect(() => {
    const prev = prevPermissionsRef.current;
    const labels: Record<AndroidPermissionKind, string> = {
      allFiles: t('settingsAndroidPermAllFilesTitle'),
      notifications: t('settingsAndroidPermNotificationsTitle'),
      exactAlarms: t('settingsAndroidPermExactAlarmsTitle'),
      fullScreenIntent: t('settingsAndroidPermFullScreenTitle'),
    };
    for (const kind of ['allFiles', 'notifications', 'exactAlarms', 'fullScreenIntent'] as const) {
      if (!prev[kind] && permissions[kind]) {
        setAnnouncement(t('androidSetPermGrantedAnnounce', { name: labels[kind] }));
      }
    }
    prevPermissionsRef.current = permissions;
  }, [permissions, t]);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
        copyTimerRef.current = null;
      }
    };
  }, []);

  if (!isAndroid) {
    const previewItems = [
      {
        id: 'permissions',
        icon: <ShieldCheck size={18} aria-hidden="true" />,
        title: t('androidSetCardPermsTitle'),
        desc: t('androidSetCardPermsDesc'),
      },
      {
        id: 'widgets',
        icon: <LayoutGrid size={18} aria-hidden="true" />,
        title: t('androidSetCardWidgetsTitle'),
        desc: t('androidSetCardWidgetsDesc'),
      },
      {
        id: 'capture',
        icon: <Share2 size={18} aria-hidden="true" />,
        title: t('androidSetCardCaptureTitle'),
        desc: t('androidSetCardCaptureDesc'),
      },
      {
        id: 'background',
        icon: <RefreshCw size={18} aria-hidden="true" />,
        title: t('androidSetCardBackgroundTitle'),
        desc: t('androidSetCardBackgroundDesc'),
      },
      {
        id: 'helpers',
        icon: <Wrench size={18} aria-hidden="true" />,
        title: t('androidSetCardHelpersTitle'),
        desc: t('androidSetCardHelpersDesc'),
      },
    ];

    return (
      <div className="sheet-list" data-testid="settings-android-section">
        <h1 className="view-title settings-section-title">{t('settingsSectionAndroid')}</h1>
        <p className="settings-intro">{t('settingsAndroidDesc')}</p>
        <div className="sp-note" data-testid="settings-android-notice">
          {t('settingsAndroidNonAndroidNotice')}
        </div>
        {/* oxlint-disable-next-line jsx-a11y/no-redundant-roles -- role=list on a ul without list markers keeps the list semantics in WebKit and VoiceOver, which drop them otherwise */}
        <ul className="sa-preview" data-testid="settings-android-preview" role="list">
          {previewItems.map((item) => (
            <li
              key={item.id}
              className="sa-preview__item"
              data-testid={`settings-android-preview-${item.id}`}
            >
              {item.icon}
              <div>
                <div className="settings-field-title">{item.title}</div>
                <div className="settings-field-desc">{item.desc}</div>
              </div>
            </li>
          ))}
        </ul>
      </div>
    );
  }

  const relevantPermKinds: AndroidPermissionKind[] = playBuild
    ? ['notifications', 'exactAlarms', 'fullScreenIntent']
    : ['allFiles', 'notifications', 'exactAlarms', 'fullScreenIntent'];
  const grantedCount = relevantPermKinds.filter((k) => permissions[k]).length;
  const totalPerms = relevantPermKinds.length;
  const allPermsGranted = grantedCount === totalPerms;

  const safTreeUri = settings?.androidSafTreeUri ?? '';
  const safFolderName = settings?.androidSafFolderName ?? '';
  const shareDest: 'journal' | 'newNote' =
    settings?.androidShareTargetMode === 'newNote' ? 'newNote' : 'journal';
  const shareImmediate = Boolean(settings?.androidShareImmediate);
  const bgEnabled = settings?.androidBackgroundCheckEnabled !== false;
  const bgMinutes = settings?.androidBackgroundCheckMinutes ?? 60;
  const agentServiceEnabled = settings?.androidAgentServiceEnabled !== false;
  const nativeSpellcheck = settings?.androidNativeSpellcheck !== false;
  const reminderRingtoneUri = settings?.androidReminderRingtoneUri ?? '';
  const reminderRingtoneTitle = settings?.androidReminderRingtoneTitle ?? '';
  const alarmRingtoneUri = settings?.androidAlarmRingtoneUri ?? '';
  const alarmRingtoneTitle = settings?.androidAlarmRingtoneTitle ?? '';

  const activeAgentSessions = runningAgents.length;
  const isAgentRunning = agentServiceRunning || (agentServiceEnabled && activeAgentSessions > 0);

  const handleChooseSaf = async () => {
    setSafError(null);
    try {
      const picked = await pickAndroidSafTree();
      if (picked.cancelled || !picked.uri) return;
      await savePatch({
        androidSafTreeUri: picked.uri,
        androidSafFolderName: picked.displayName || picked.uri,
      });
    } catch (err) {
      setSafError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSyncSaf = async () => {
    const trimmedVaultPath = (vaultPath || '').trim();
    if (!safTreeUri || !trimmedVaultPath) return;
    setSafBusy(true);
    setSafError(null);
    try {
      const res = await syncAndroidSafFolder({
        treeUri: safTreeUri,
        localDir: trimmedVaultPath,
        direction: 'both',
      });
      if (res.error) {
        setSafError(
          res.error === 'not-allowed' ? t('androidSetSafAccessLost') : res.error,
        );
      } else {
        setSafLastSync(res.syncedAt);
        await refreshCoreData();
      }
    } catch (err) {
      setSafError(err instanceof Error ? err.message : String(err));
    } finally {
      setSafBusy(false);
    }
  };

  const handleUnlinkSaf = async () => {
    setConfirmUnlinkSaf(false);
    setSafError(null);
    setSafLastSync(null);
    await savePatch({ androidSafTreeUri: '', androidSafFolderName: '' });
  };

  const handleRefreshWidgets = async () => {
    if (!client) return;
    setWidgetsBusy(true);
    setWidgetsError(null);
    setWidgetsFeedback(null);
    try {
      const snap = await client.call('widgets.snapshot', {
        locked: lockStatus.locked,
      });
      const published = await publishAndroidWidgetSnapshot(snap.snapshotJson);
      const nextStatus = await getAndroidWidgetStatus(vaultPath);
      setWidgetStatus({
        ...nextStatus,
        tasksCount: published.tasksWidgets || nextStatus.tasksCount,
        calendarCount: published.calendarWidgets || nextStatus.calendarCount,
        notesCount: published.notesWidgets || nextStatus.notesCount,
        lastPublishedAt: snap.builtAt || nextStatus.lastPublishedAt,
      });
      setWidgetsFeedback(t('androidSetWidgetsRefreshed'));
    } catch (err) {
      setWidgetsError(err instanceof Error ? err.message : String(err));
    } finally {
      setWidgetsBusy(false);
    }
  };

  const handleProcessWidgetInbox = async () => {
    if (!client || !vaultPath || isDocsVault) return;
    setWidgetsProcessBusy(true);
    setWidgetsError(null);
    setWidgetsFeedback(null);
    setInboxFailed(null);
    setConfirmInboxDiscard(false);
    try {
      const { result, names } = await applyAndroidWidgetInbox(client, vaultPath);
      const count = result ? widgetInboxSavedCount(result) : 0;
      setWidgetsFeedback(t('androidSetWidgetsProcessed', { count }));
      const failed = result
        ? widgetInboxSummaryItems(result, t, names).find((item) => !item.ok)
        : undefined;
      if (result && failed) {
        setInboxFailed({ ids: result.failedIds, message: `${failed.text} · ${failed.error}` });
      }
      setWidgetStatus(await getAndroidWidgetStatus(vaultPath));
      await refreshCoreData();
    } catch (err) {
      setWidgetsError(err instanceof Error ? err.message : String(err));
    } finally {
      setWidgetsProcessBusy(false);
    }
  };

  const handleDiscardFailedInbox = async () => {
    if (!inboxFailed) return;
    setConfirmInboxDiscard(false);
    try {
      await ackAndroidWidgetInbox(inboxFailed.ids);
      setInboxFailed(null);
      setWidgetStatus(await getAndroidWidgetStatus(vaultPath));
    } catch (err) {
      setWidgetsError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCopyExample = async (id: string, value: string) => {
    setCopyError(false);
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(value);
      } else {
        throw new Error('Clipboard API unavailable');
      }
      // Unmounted while the clipboard was written: the cleanup has run, so no timer may start now.
      if (!isMounted()) return;
      setCopiedId(id);
      setAnnouncement(t('commonCopied'));
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = window.setTimeout(() => {
        copyTimerRef.current = null;
        setCopiedId(null);
      }, 1600);
    } catch {
      if (isMounted()) setCopyError(true);
    }
  };

  const handleBgToggle = async (next: boolean) => {
    setBgError(null);
    await savePatch({ androidBackgroundCheckEnabled: next });
    try {
      const status = await scheduleAndroidBackgroundCheck(next, bgMinutes);
      if (status.lastRunAt) setBgLastRunAt(status.lastRunAt);
      if (status.lastResult !== undefined) {
        setBgLastOk(status.lastResult === 'ok');
      } else if (status.lastRunAt && bgLastOk === null) {
        setBgLastOk(true);
      }
    } catch (err) {
      setBgError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleBgInterval = async (minutes: number) => {
    setBgError(null);
    await savePatch({ androidBackgroundCheckMinutes: minutes });
    try {
      const status = await scheduleAndroidBackgroundCheck(bgEnabled, minutes);
      if (status.lastRunAt) setBgLastRunAt(status.lastRunAt);
      if (status.lastResult !== undefined) {
        setBgLastOk(status.lastResult === 'ok');
      }
    } catch (err) {
      setBgError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleBgRunNow = async () => {
    setBgBusy(true);
    setBgError(null);
    try {
      const res = await runAndroidBackgroundCheckNow();
      setBgLastRunAt(res.ranAt);
      setBgLastOk(res.ok);
      if (!res.ok) setBgError(res.summary);
    } catch (err) {
      setBgLastOk(false);
      setBgError(err instanceof Error ? err.message : String(err));
    } finally {
      setBgBusy(false);
    }
  };

  const handleAgentServiceToggle = async (next: boolean) => {
    await savePatch({ androidAgentServiceEnabled: next });
    try {
      const res = await setAndroidAgentService(
        agentServiceState(runningAgents, next, lockStatus.locked, t),
      );
      setAgentServiceRunning(res.running);
    } catch {
      setAgentServiceRunning(false);
    }
  };

  const handlePickRingtone = async (kind: 'reminder' | 'alarm') => {
    const currentUri = kind === 'reminder' ? reminderRingtoneUri : alarmRingtoneUri;
    try {
      const res = await pickAndroidRingtone(
        kind,
        currentUri && currentUri !== 'silent' ? currentUri : undefined,
      );
      if (res.cancelled) return;
      const nextUri = res.mode === 'custom' ? res.uri : res.mode === 'silent' ? 'silent' : '';
      const nextTitle =
        res.mode === 'custom'
          ? res.title || res.uri
          : res.mode === 'silent'
            ? t('androidSetRingtoneSilent')
            : '';
      if (kind === 'reminder') {
        await savePatch({
          androidReminderRingtoneUri: nextUri,
          androidReminderRingtoneTitle: nextTitle,
        });
      } else {
        await savePatch({
          androidAlarmRingtoneUri: nextUri,
          androidAlarmRingtoneTitle: nextTitle,
        });
      }
    } catch {
      // The picker itself failed (`savePatch` never throws): nothing was sent, so the status line
      // shows the failure with nothing of its own for "Try again" to send.
      beginSave();
      endSave(false);
    }
  };

  const handleResetRingtone = async (kind: 'reminder' | 'alarm') => {
    let reset = false;
    // The native reset and the cleared setting are one save: "Try again" sends both again.
    await runAction(async () => {
      await pickAndroidRingtone(kind, undefined, { reset: true });
      await updateSettings(
        kind === 'reminder'
          ? { androidReminderRingtoneUri: '', androidReminderRingtoneTitle: '' }
          : { androidAlarmRingtoneUri: '', androidAlarmRingtoneTitle: '' },
      );
      reset = true;
    });
    if (!reset || !isMounted()) return;
    const chooseRef = kind === 'reminder' ? reminderRingtoneChooseRef : alarmRingtoneChooseRef;
    requestAnimationFrame(() => chooseRef.current?.focus());
  };

  return (
    <div className="sheet-list" data-testid="settings-android-section">
      <div className="sa-head-row">
        <h1 className="view-title settings-section-title">{t('settingsSectionAndroid')}</h1>
        <SettingsSaveStatus
          status={saveStatus}
          onRetry={retryFailedSaves}
          testId="settings-android-save-status"
        />
      </div>
      <p className="settings-intro">{t('settingsAndroidDesc')}</p>

      <div className="sp-sr" aria-live="polite" aria-atomic="true">
        {announcement}
      </div>

      <div className="sp-stack sa-stack">
        {/* Card 1: Permissions & storage */}
        <SettingsCard
          title={t('androidSetCardPermsTitle')}
          description={t('androidSetCardPermsDesc')}
          testId="settings-android-card-permissions"
          dataCard="android-permissions"
          headerRight={
            <Chip
              kind={allPermsGranted ? 'done' : 'reminder'}
              data-testid="settings-android-perm-count"
            >
              {t('androidSetPermCount', { granted: grantedCount, total: totalPerms })}
            </Chip>
          }
        >
          <div className="sa-card">
            <AndroidPermissionRows
              permissions={permissions}
              playBuild={playBuild}
              requestingPermission={requestingPermission}
              onRequest={(kind) => void onRequestPermission(kind)}
            />

            <div className="sheet-divider" />

            <div className="sp-subgroup" data-testid="settings-android-saf">
              <div className="sa-subgroup-head">
                <span className="sp-subgroup__title">{t('androidSetSafTitle')}</span>
                <Chip
                  kind={playBuild ? 'accent' : 'neutral'}
                  data-testid="settings-android-build-mode"
                >
                  {playBuild ? t('androidSetSafModePlay') : t('androidSetSafModeDirect')}
                </Chip>
              </div>
              <p className="settings-field-desc">{t('androidSetSafDesc')}</p>
              {!playBuild ? <p className="sp-hint">{t('androidSetSafDirectHint')}</p> : null}

              <div
                className={`sa-kv ${safTreeUri ? '' : 'sa-kv--empty'}`.trim()}
                data-testid="settings-android-saf-folder"
              >
                <FolderOpen size={18} aria-hidden="true" />
                <div className="sa-kv__body">
                  <div className="settings-field-title">
                    {safTreeUri ? safFolderName || safTreeUri : t('androidSetSafNotLinked')}
                  </div>
                  {safTreeUri ? (
                    <span className="sa-mono" title={safTreeUri}>
                      {safTreeUri}
                    </span>
                  ) : null}
                </div>
              </div>

              {confirmUnlinkSaf ? (
                <InlineConfirm
                  prompt={t('androidSetSafUnlinkPrompt')}
                  confirmLabel={t('androidSetSafUnlinkConfirm')}
                  testId="settings-android-saf-unlink-confirm"
                  confirmTestId="settings-android-saf-unlink-confirm-yes"
                  cancelTestId="settings-android-saf-unlink-confirm-no"
                  onConfirm={() => void handleUnlinkSaf()}
                  onCancel={() => setConfirmUnlinkSaf(false)}
                />
              ) : (
                <div className="sa-actions">
                  <Button
                    variant={playBuild && !safTreeUri ? 'primary' : 'secondary'}
                    size="sm"
                    data-testid="settings-android-saf-choose-btn"
                    onClick={() => void handleChooseSaf()}
                  >
                    {t('androidSetSafChoose')}
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={!safTreeUri}
                    loading={safBusy}
                    data-testid="settings-android-saf-sync-btn"
                    onClick={() => void handleSyncSaf()}
                  >
                    {t('androidSetSafSyncNow')}
                  </Button>
                  {safTreeUri ? (
                    <Button
                      variant="ghost"
                      size="sm"
                      data-testid="settings-android-saf-unlink-btn"
                      onClick={() => setConfirmUnlinkSaf(true)}
                    >
                      {t('androidSetSafUnlink')}
                    </Button>
                  ) : null}
                </div>
              )}

              <div
                className="sa-meta"
                role="status"
                aria-live="polite"
                data-testid="settings-android-saf-status"
              >
                {safBusy ? (
                  <>
                    <Spinner size={12} />
                    <span>{t('androidSetSafSyncing')}</span>
                  </>
                ) : safLastSync ? (
                  <span>
                    {t('androidSetSafLastSync', { time: formatShortTime(safLastSync) })}
                  </span>
                ) : (
                  <span>{t('androidSetSafNeverSynced')}</span>
                )}
              </div>

              {safError ? (
                <div
                  className="sp-inline-error"
                  role="alert"
                  data-testid="settings-android-saf-error"
                >
                  <CircleAlert size={13} aria-hidden="true" />
                  <span>{t('androidSetSafSyncFailed', { error: safError })}</span>
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => void handleSyncSaf()}
                  >
                    {t('commonRetry')}
                  </Button>
                </div>
              ) : null}
            </div>
          </div>
        </SettingsCard>

        {/* Card 2: Home-screen widgets */}
        <SettingsCard
          title={t('androidSetCardWidgetsTitle')}
          description={t('androidSetCardWidgetsDesc')}
          testId="settings-android-card-widgets"
          dataCard="android-widgets"
          headerRight={
            lockStatus.locked || lockStatus.pinConfigured ? (
              <Chip
                kind="accent"
                icon={<Lock size={13} />}
                data-testid="settings-android-widgets-locked"
              >
                {t('androidSetWidgetsLocked')}
              </Chip>
            ) : undefined
          }
        >
          <div className="sa-card">
            {/* oxlint-disable-next-line jsx-a11y/no-redundant-roles -- role=list on a ul without list markers keeps the list semantics in WebKit and VoiceOver, which drop them otherwise */}
            <ul className="sa-widgets" role="list">
              <li className="sa-widget" data-testid="settings-android-widget-tasks">
                <ListChecks size={18} aria-hidden="true" />
                <div>
                  <div className="settings-field-title">{t('androidSetWidgetTasks')}</div>
                  <div className="settings-field-desc">{t('androidSetWidgetTasksDesc')}</div>
                </div>
                <Chip kind={widgetStatus.tasksCount > 0 ? 'done' : 'neutral'}>
                  {widgetStatus.tasksCount > 0
                    ? t('androidSetWidgetPlaced')
                    : t('androidSetWidgetNotPlaced')}
                </Chip>
              </li>
              <li className="sa-widget" data-testid="settings-android-widget-calendar">
                <CalendarDays size={18} aria-hidden="true" />
                <div>
                  <div className="settings-field-title">{t('androidSetWidgetCalendar')}</div>
                  <div className="settings-field-desc">{t('androidSetWidgetCalendarDesc')}</div>
                </div>
                <Chip kind={widgetStatus.calendarCount > 0 ? 'done' : 'neutral'}>
                  {widgetStatus.calendarCount > 0
                    ? t('androidSetWidgetPlaced')
                    : t('androidSetWidgetNotPlaced')}
                </Chip>
              </li>
              <li className="sa-widget" data-testid="settings-android-widget-notes">
                <StickyNote size={18} aria-hidden="true" />
                <div>
                  <div className="settings-field-title">{t('androidSetWidgetNotes')}</div>
                  <div className="settings-field-desc">{t('androidSetWidgetNotesDesc')}</div>
                </div>
                <Chip kind={widgetStatus.notesCount > 0 ? 'done' : 'neutral'}>
                  {widgetStatus.notesCount > 0
                    ? t('androidSetWidgetPlaced')
                    : t('androidSetWidgetNotPlaced')}
                </Chip>
              </li>
            </ul>

            {lockStatus.locked || lockStatus.pinConfigured ? (
              <p className="sp-hint">{t('androidSetWidgetsLockedHint')}</p>
            ) : null}

            <div
              className="sa-meta"
              role="status"
              aria-live="polite"
              data-testid="settings-android-widgets-snapshot"
            >
              {widgetsFeedback ? (
                <span>{widgetsFeedback}</span>
              ) : widgetStatus.lastPublishedAt ? (
                <span>
                  {t('androidSetWidgetsSnapshot', {
                    time: formatShortTime(widgetStatus.lastPublishedAt),
                  })}
                </span>
              ) : (
                <span>{t('androidSetWidgetsSnapshotNever')}</span>
              )}
            </div>

            <div className="sheet-row settings-row--stack-mobile" data-testid="settings-android-widgets-inbox">
              <div>
                <div className="settings-field-title">{t('androidSetWidgetsInbox')}</div>
                <div className="settings-field-desc">{t('androidSetWidgetsInboxDesc')}</div>
              </div>
              <div className="settings-perm-actions">
                {widgetStatus.pendingInbox > 0 ? (
                  <Badge kind="accent" data-testid="settings-android-widgets-inbox-count">
                    {t('androidSetWidgetsInboxCount', { count: widgetStatus.pendingInbox })}
                  </Badge>
                ) : (
                  <span
                    className="settings-field-desc"
                    data-testid="settings-android-widgets-inbox-count"
                  >
                    {t('androidSetWidgetsInboxEmpty')}
                  </span>
                )}
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={widgetStatus.pendingInbox === 0 || isDocsVault}
                  loading={widgetsProcessBusy}
                  data-testid="settings-android-widgets-process-btn"
                  onClick={() => void handleProcessWidgetInbox()}
                >
                  {t('androidSetWidgetsProcess')}
                </Button>
              </div>
            </div>

            {inboxFailed && confirmInboxDiscard ? (
              <InlineConfirm
                prompt={inboxFailed.message}
                confirmLabel={t('androidShareDiscardConfirm')}
                testId="settings-android-widgets-inbox-discard-confirm"
                confirmTestId="settings-android-widgets-inbox-discard-yes"
                cancelTestId="settings-android-widgets-inbox-discard-no"
                onConfirm={() => void handleDiscardFailedInbox()}
                onCancel={() => setConfirmInboxDiscard(false)}
              />
            ) : inboxFailed ? (
              <div
                className="sp-inline-error"
                role="alert"
                data-testid="settings-android-widgets-inbox-failed"
              >
                <CircleAlert size={13} aria-hidden="true" />
                <span>{inboxFailed.message}</span>
                <Button
                  variant="ghost"
                  size="sm"
                  data-testid="settings-android-widgets-inbox-discard"
                  onClick={() => setConfirmInboxDiscard(true)}
                >
                  {t('androidShareDiscardConfirm')}
                </Button>
              </div>
            ) : null}

            <div className="sa-actions">
              <Button
                variant="secondary"
                size="sm"
                loading={widgetsBusy}
                data-testid="settings-android-widgets-refresh-btn"
                onClick={() => void handleRefreshWidgets()}
              >
                {t('androidSetWidgetsRefresh')}
              </Button>
            </div>

            {widgetsError ? (
              <div
                className="sp-inline-error"
                role="alert"
                data-testid="settings-android-widgets-error"
              >
                <CircleAlert size={13} aria-hidden="true" />
                <span>{t('androidSetWidgetsFailed', { error: widgetsError })}</span>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => void handleRefreshWidgets()}
                >
                  {t('commonRetry')}
                </Button>
              </div>
            ) : null}
          </div>
        </SettingsCard>

        {/* Card 3: Quick access, sharing & automation */}
        <SettingsCard
          title={t('androidSetCardCaptureTitle')}
          description={t('androidSetCardCaptureDesc')}
          testId="settings-android-card-capture"
          dataCard="android-capture"
        >
          <div className="sa-card sp-stack">
            <div className="sp-subgroup" data-testid="settings-android-share">
              <span className="sp-subgroup__title">{t('androidSetShareTitle')}</span>
              <p className="settings-field-desc">{t('androidSetShareDesc')}</p>
              <div className="sheet-row settings-row--stack-mobile">
                <div className="settings-field-title">{t('androidSetShareDest')}</div>
                <SegmentedControl<'journal' | 'newNote'>
                  role="radiogroup"
                  ariaLabel={t('androidSetShareDest')}
                  testIdPrefix="settings-android-share-dest"
                  value={shareDest}
                  onChange={(next) => void savePatch({ androidShareTargetMode: next })}
                  options={[
                    { value: 'journal', label: t('androidSetShareDestJournal') },
                    { value: 'newNote', label: t('androidSetShareDestNewNote') },
                  ]}
                />
              </div>
              <SettingsSwitchRow
                title={t('androidSetShareImmediate')}
                description={t('androidSetShareImmediateDesc')}
                checked={shareImmediate}
                testId="settings-android-share-immediate"
                onChange={(next) => void savePatch({ androidShareImmediate: next })}
              />
            </div>

            <div className="sheet-divider" />

            <div className="sp-subgroup" data-testid="settings-android-shortcuts">
              <div className="sa-kv">
                <Smartphone size={18} aria-hidden="true" />
                <div className="sa-kv__body">
                  <div className="settings-field-title">{t('androidSetTilesTitle')}</div>
                  <div className="sa-chiprow">
                    <Chip kind="neutral">{t('androidSetTileQuickNote')}</Chip>
                    <Chip kind="neutral">{t('androidSetTileQuickTask')}</Chip>
                  </div>
                  <p className="sp-hint">{t('androidSetTilesHint')}</p>
                </div>
              </div>
              <div className="sa-kv">
                <LayoutGrid size={18} aria-hidden="true" />
                <div className="sa-kv__body">
                  <div className="settings-field-title">{t('androidSetShortcutsTitle')}</div>
                  <div className="sa-chiprow">
                    <Chip kind="neutral">{t('androidSetTileQuickNote')}</Chip>
                    <Chip kind="neutral">{t('androidSetTileQuickTask')}</Chip>
                    <Chip kind="neutral">{t('androidSetShortcutToday')}</Chip>
                    <Chip kind="neutral">{t('androidSetShortcutSearch')}</Chip>
                  </div>
                  <p className="sp-hint">{t('androidSetShortcutsHint')}</p>
                </div>
              </div>
            </div>

            <div className="sheet-divider" />

            <div className="sp-subgroup" data-testid="settings-android-automation">
              <span className="sp-subgroup__title">{t('androidSetAutomationTitle')}</span>
              <p className="settings-field-desc">{t('androidSetAutomationDesc')}</p>
              {/* oxlint-disable-next-line jsx-a11y/no-redundant-roles -- role=list on a ul without list markers keeps the list semantics in WebKit and VoiceOver, which drop them otherwise */}
              <ul className="sa-examples" role="list">
                {AUTOMATION_EXAMPLES.map((example) => {
                  const label = t(example.labelKey);
                  const isCopied = copiedId === example.id;
                  return (
                    <li
                      key={example.id}
                      className="sa-example"
                      data-testid={`settings-android-example-${example.id}`}
                    >
                      <span className="settings-field-desc sa-example__label">{label}</span>
                      <code className="sp-code sa-example__code">{example.code}</code>
                      <Button
                        variant="icon"
                        className="sa-copy"
                        data-copied={isCopied ? 'true' : undefined}
                        data-testid={`settings-android-copy-${example.id}`}
                        aria-label={t('androidSetCopyAria', { name: label })}
                        icon={isCopied ? <Check size={16} /> : <Copy size={16} />}
                        onClick={() => void handleCopyExample(example.id, example.code)}
                      />
                    </li>
                  );
                })}
              </ul>
              {copyError ? (
                <div className="sp-inline-error" role="alert">
                  <CircleAlert size={13} aria-hidden="true" />
                  <span>{t('androidSetCopyFailed')}</span>
                </div>
              ) : null}
              <p className="sp-hint">{t('androidSetTaskerHint')}</p>
            </div>
          </div>
        </SettingsCard>

        {/* Card 4: Background services */}
        <SettingsCard
          title={t('androidSetCardBackgroundTitle')}
          description={t('androidSetCardBackgroundDesc')}
          testId="settings-android-card-background"
          dataCard="android-background"
          headerRight={
            isAgentRunning ? (
              <Badge kind="success" data-testid="settings-android-agent-running">
                <span className="sa-running-dot" aria-hidden="true" />
                <span>{t('androidSetAgentRunning')}</span>
              </Badge>
            ) : undefined
          }
        >
          <div className="sa-card">
            <SettingsSwitchRow
              title={t('androidSetBgCheck')}
              description={t('androidSetBgCheckDesc')}
              checked={bgEnabled}
              rowTestId="settings-android-bgcheck-row"
              testId="settings-android-bgcheck-switch"
              onChange={(next) => void handleBgToggle(next)}
            />

            <div
              className={`sheet-row settings-row--stack-mobile ${bgEnabled ? '' : 'sa-disabled'}`.trim()}
              aria-disabled={!bgEnabled || undefined}
            >
              <div className="settings-field-title">{t('androidSetBgInterval')}</div>
              <SegmentedControl<string>
                role="radiogroup"
                ariaLabel={t('androidSetBgInterval')}
                testIdPrefix="settings-android-bgcheck-interval"
                value={String(bgMinutes)}
                onChange={(val) => {
                  const parsed = Number(val);
                  if (Number.isFinite(parsed)) void handleBgInterval(parsed);
                }}
                options={BG_INTERVALS.map((mins) => ({
                  value: String(mins),
                  label: t(`androidSetBgInterval${mins}` as const),
                  disabled: !bgEnabled,
                }))}
              />
            </div>

            <div className="sheet-row settings-row--stack-mobile">
              <div
                className="sa-meta"
                role="status"
                aria-live="polite"
                data-testid="settings-android-bgcheck-status"
              >
                {bgBusy ? (
                  <>
                    <Spinner size={12} />
                    <span>{t('androidSetBgRunning')}</span>
                  </>
                ) : bgLastRunAt ? (
                  <span>
                    {t('androidSetBgLastRun', {
                      time: formatShortTime(bgLastRunAt),
                      result: bgLastOk
                        ? t('androidSetBgResultOk')
                        : t('androidSetBgResultFailed'),
                    })}
                  </span>
                ) : (
                  <span>{t('androidSetBgNeverRun')}</span>
                )}
              </div>
              <Button
                variant="secondary"
                size="sm"
                loading={bgBusy}
                data-testid="settings-android-bgcheck-run-btn"
                onClick={() => void handleBgRunNow()}
              >
                {t('androidSetBgRunNow')}
              </Button>
            </div>

            {bgError ? (
              <div className="sp-inline-error" role="alert">
                <CircleAlert size={13} aria-hidden="true" />
                <span>{bgError}</span>
                <Button variant="ghost" size="sm" onClick={() => void handleBgRunNow()}>
                  {t('commonRetry')}
                </Button>
              </div>
            ) : null}

            <div className="sheet-divider" />

            <AndroidBatteryOptimizationRow
              isAndroid={isAndroid}
              testIdPrefix="settings-android-battery"
            />

            <div className="sheet-divider" />

            <SettingsSwitchRow
              title={t('androidSetAgentService')}
              description={t('androidSetAgentServiceDesc')}
              checked={agentServiceEnabled}
              rowTestId="settings-android-agent-row"
              testId="settings-android-agent-switch"
              onChange={(next) => void handleAgentServiceToggle(next)}
            />

            <div
              className="sa-meta"
              role="status"
              aria-live="polite"
              data-testid="settings-android-agent-status"
            >
              {activeAgentSessions > 0
                ? t('androidSetAgentActive', { count: activeAgentSessions })
                : t('androidSetAgentIdle')}
            </div>

            {!permissions.notifications ? (
              <div className="sp-warn-note" role="status">
                {t('androidSetAgentNeedsNotif')}
              </div>
            ) : null}
          </div>
        </SettingsCard>

        {/* Card 5: Android helpers */}
        <SettingsCard
          title={t('androidSetCardHelpersTitle')}
          description={t('androidSetCardHelpersDesc')}
          testId="settings-android-card-helpers"
          dataCard="android-helpers"
        >
          <div className="sa-card">
            {(
              [
                {
                  kind: 'reminder' as const,
                  title: t('androidSetRingtoneReminder'),
                  uri: reminderRingtoneUri,
                  soundTitle: reminderRingtoneTitle,
                  chooseRef: reminderRingtoneChooseRef,
                },
                {
                  kind: 'alarm' as const,
                  title: t('androidSetRingtoneAlarm'),
                  uri: alarmRingtoneUri,
                  soundTitle: alarmRingtoneTitle,
                  chooseRef: alarmRingtoneChooseRef,
                },
              ] as const
            ).map((row) => {
              const displayTitle =
                row.soundTitle ||
                (row.uri === 'silent'
                  ? t('androidSetRingtoneSilent')
                  : t('androidSetRingtoneDefault'));
              const isCustom = Boolean(row.uri);
              return (
                <div
                  key={row.kind}
                  className="sheet-row settings-row--stack-mobile"
                  data-testid={`settings-android-ringtone-${row.kind}`}
                >
                  <div>
                    <div className="settings-field-title">{row.title}</div>
                    <div
                      className="settings-field-desc sa-ringtone-title"
                      data-testid={`settings-android-ringtone-${row.kind}-title`}
                    >
                      <Music2 size={14} aria-hidden="true" />
                      <span>{displayTitle}</span>
                    </div>
                  </div>
                  <div className="settings-perm-actions">
                    <Button
                      ref={row.chooseRef}
                      variant="secondary"
                      size="sm"
                      data-testid={`settings-android-ringtone-${row.kind}-choose-btn`}
                      onClick={() => void handlePickRingtone(row.kind)}
                    >
                      {t('androidSetRingtoneChoose')}
                    </Button>
                    {isCustom ? (
                      <Button
                        variant="ghost"
                        size="sm"
                        aria-label={t('androidSetRingtoneResetAria', { name: row.title })}
                        data-testid={`settings-android-ringtone-${row.kind}-reset-btn`}
                        onClick={() => void handleResetRingtone(row.kind)}
                      >
                        {t('androidSetRingtoneReset')}
                      </Button>
                    ) : null}
                  </div>
                </div>
              );
            })}

            <SettingsSwitchRow
              title={t('androidSetSpellcheck')}
              description={t('androidSetSpellcheckDesc')}
              checked={nativeSpellcheck}
              rowTestId="settings-android-spellcheck-row"
              testId="settings-android-spellcheck-switch"
              onChange={(next) => void savePatch({ androidNativeSpellcheck: next })}
            />

            <div className="sheet-divider" />

            <div className="sp-subgroup" data-testid="settings-android-capabilities">
              <span className="sp-subgroup__title">{t('androidSetCapsTitle')}</span>
              {/* oxlint-disable-next-line jsx-a11y/no-redundant-roles -- role=list on a ul without list markers keeps the list semantics in WebKit and VoiceOver, which drop them otherwise */}
              <ul className="sa-caps" role="list">
                <li className="sa-cap">
                  <ExternalLink size={18} aria-hidden="true" />
                  <div>
                    <div className="settings-field-title">{t('androidSetCapOpenWith')}</div>
                    <div className="settings-field-desc">{t('androidSetCapOpenWithDesc')}</div>
                  </div>
                </li>
                <li className="sa-cap">
                  <Printer size={18} aria-hidden="true" />
                  <div>
                    <div className="settings-field-title">{t('androidSetCapPrint')}</div>
                    <div className="settings-field-desc">{t('androidSetCapPrintDesc')}</div>
                  </div>
                </li>
                <li className="sa-cap">
                  <Camera size={18} aria-hidden="true" />
                  <div>
                    <div className="settings-field-title">{t('androidSetCapCamera')}</div>
                    <div className="settings-field-desc">{t('androidSetCapCameraDesc')}</div>
                  </div>
                </li>
              </ul>
            </div>
          </div>
        </SettingsCard>
      </div>
    </div>
  );
}
