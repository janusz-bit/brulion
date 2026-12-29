import {
  ArrowLeftRight,
  Calendar,
  Plus,
  RefreshCw,
  Trash2,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Chip, Spinner } from '@/components';
import { caldavSyncResultText } from '@/i18n/caldavSyncText';
import { useI18n } from '@/i18n/useI18n';
import {
  caldavGetConfig,
  caldavSaveConfig,
  caldavTestConnection,
  isTauriRuntime,
  isWasmRuntime,
  normalizeRpcError,
  type CalDavConfigDto,
  type CalDavSyncResult,
  type CalDavTestResult,
  type SaveCalDavAccountPayload,
  type SaveCalDavConfigPayload,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

export interface EditableAccount {
  id: string;
  isPrimary: boolean;
  label: string;
  enabled: boolean;
  serverUrl: string;
  username: string;
  password: string;
  hasPassword: boolean;
  clearPassword: boolean;
  emailsText: string;
  calendarUrl: string;
  calendarName: string;
  taskListUrl: string;
  syncTasksBidirectional: boolean;
  alarmsEnabled: boolean;
}

function splitEmails(raw: string): string[] {
  return raw
    .split(/[,;\n]+/)
    .map((s) => s.trim().replace(/^mailto:/i, '').trim().toLowerCase())
    .filter(Boolean);
}

function hostOf(url: string): string {
  try {
    return new URL(url).host || url;
  } catch {
    return url;
  }
}

export function accountsFromConfig(cfg: CalDavConfigDto): EditableAccount[] {
  const list: EditableAccount[] = [];
  const hasPrimary =
    cfg.serverUrl.trim().length > 0 ||
    cfg.calendarUrl.trim().length > 0 ||
    cfg.taskListUrl.trim().length > 0 ||
    cfg.username.trim().length > 0;
  if (hasPrimary || cfg.extraAccounts.length === 0) {
    const cfgPrimaryLabel = (cfg as CalDavConfigDto & { label?: string }).label?.trim();
    list.push({
      id: 'a-primary',
      isPrimary: true,
      label: cfgPrimaryLabel || 'CalDAV',
      enabled: true,
      serverUrl: cfg.serverUrl,
      username: cfg.username,
      password: '',
      hasPassword: cfg.hasPassword,
      clearPassword: false,
      emailsText: (cfg.emailAddresses ?? []).join(', '),
      calendarUrl: cfg.calendarUrl,
      calendarName: '',
      taskListUrl: cfg.taskListUrl,
      syncTasksBidirectional: cfg.syncTasksBidirectional,
      alarmsEnabled: cfg.alarmsEnabled !== false,
    });
  }
  for (const extra of cfg.extraAccounts ?? []) {
    list.push({
      id: extra.id,
      isPrimary: false,
      label: extra.label || hostOf(extra.serverUrl) || 'CalDAV',
      enabled: extra.enabled !== false,
      serverUrl: extra.serverUrl,
      username: extra.username,
      password: '',
      hasPassword: extra.hasPassword,
      clearPassword: false,
      emailsText: (extra.emailAddresses ?? []).join(', '),
      calendarUrl: extra.calendarUrl,
      calendarName: extra.calendarName,
      taskListUrl: extra.taskListUrl,
      syncTasksBidirectional: extra.syncTasksBidirectional,
      alarmsEnabled: extra.alarmsEnabled !== false,
    });
  }
  return list;
}

export function buildCalDavSavePayload(
  list: EditableAccount[],
  feedsRaw: string,
): SaveCalDavConfigPayload & { label?: string } {
  const primary = list.find((a) => a.isPrimary) ?? null;
  const extras: SaveCalDavAccountPayload[] = list
    .filter((a) => a !== primary)
    .filter(
      (a) =>
        a.serverUrl.trim().length > 0 ||
        a.calendarUrl.trim().length > 0 ||
        a.taskListUrl.trim().length > 0,
    )
    .map((a) => ({
      id: a.id,
      label: a.label.trim() || hostOf(a.serverUrl) || 'CalDAV',
      enabled: a.enabled,
      serverUrl: a.serverUrl.trim(),
      username: a.username.trim(),
      password: a.password.length > 0 ? a.password : null,
      clearPassword: a.clearPassword,
      emailAddresses: splitEmails(a.emailsText),
      calendarUrl: a.calendarUrl.trim(),
      calendarName: a.calendarName.trim() || a.label.trim(),
      taskListUrl: a.taskListUrl.trim(),
      syncTasksBidirectional: a.syncTasksBidirectional,
      alarmsEnabled: a.alarmsEnabled,
    }));
  const icsFeedUrls = feedsRaw
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  const primaryHas = Boolean(
    primary &&
      (primary.serverUrl.trim().length > 0 ||
        primary.calendarUrl.trim().length > 0 ||
        primary.taskListUrl.trim().length > 0),
  );
  const enabled = primaryHas || extras.length > 0 || icsFeedUrls.length > 0;
  return {
    enabled,
    ...(primary ? { label: primary.label.trim() || hostOf(primary.serverUrl) || 'CalDAV' } : {}),
    serverUrl: primary?.serverUrl.trim() ?? '',
    username: primary?.username.trim() ?? '',
    password: primary && primary.password.length > 0 ? primary.password : null,
    // When primary is deleted while extra accounts remain, explicitly clear the orphaned primary
    // credential slot while keeping surviving extra accounts intact under their own IDs.
    clearPassword: primary ? primary.clearPassword : true,
    emailAddresses: primary ? splitEmails(primary.emailsText) : [],
    calendarUrl: primary?.calendarUrl.trim() ?? '',
    taskListUrl: primary?.taskListUrl.trim() ?? '',
    icsFeedUrls,
    syncTasksBidirectional: primary?.syncTasksBidirectional ?? false,
    alarmsEnabled: primary ? primary.alarmsEnabled : true,
    extraAccounts: extras,
  };
}

function emptyNewAccount(): EditableAccount {
  return {
    id: `acct-${Date.now().toString(36)}`,
    isPrimary: false,
    label: '',
    enabled: true,
    serverUrl: '',
    username: '',
    password: '',
    hasPassword: false,
    clearPassword: false,
    emailsText: '',
    calendarUrl: '',
    calendarName: '',
    taskListUrl: '',
    syncTasksBidirectional: false,
    alarmsEnabled: true,
  };
}

export function SettingsCalDavCard() {
  const { t, language } = useI18n();
  const setCaldavConfigStore = useAppStore((s) => s.setCaldavConfig);
  const syncCaldavNowStore = useAppStore((s) => s.syncCaldavNow);
  const pushToast = useAppStore((s) => s.pushToast);
  // The browser build cannot reach a CalDAV server (another origin, no CORS for PROPFIND/REPORT):
  // it says so instead of trying, and keeps the settings for the desktop and Android apps.
  const browserOnly = isWasmRuntime() && !isTauriRuntime();

  const [accounts, setAccounts] = useState<EditableAccount[]>([]);
  const [openAccountId, setOpenAccountId] = useState<string | null>('a-primary');
  const [draft, setDraft] = useState<EditableAccount | null>(null);
  const [addingNew, setAddingNew] = useState(false);
  const [icsFeedsText, setIcsFeedsText] = useState('');
  const [savedIcsFeedsText, setSavedIcsFeedsText] = useState('');
  const [lastSyncedAt, setLastSyncedAt] = useState('');

  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testingRowId, setTestingRowId] = useState<string | null>(null);
  const [rowTestResults, setRowTestResults] = useState<Record<string, { ok: boolean; msg: string }>>(
    {},
  );
  const [syncing, setSyncing] = useState(false);
  const [confirmRemoveId, setConfirmRemoveId] = useState<string | null>(null);
  const cancelRemoveBtnRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    if (confirmRemoveId) {
      cancelRemoveBtnRef.current?.focus();
    }
  }, [confirmRemoveId]);
  const [testResult, setTestResult] = useState<CalDavTestResult | null>(null);
  const [syncResult, setSyncResult] = useState<CalDavSyncResult | null>(null);
  const labelInputRef = useRef<HTMLInputElement | null>(null);
  const mountedRef = useRef(true);
  const rowTestTimersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());

  useEffect(() => {
    mountedRef.current = true;
    const timers = rowTestTimersRef.current;
    return () => {
      mountedRef.current = false;
      for (const timer of timers.values()) {
        clearTimeout(timer);
      }
      timers.clear();
    };
  }, []);

  const hydrate = (cfg: CalDavConfigDto, keepOpenId?: string | null) => {
    const nextAccounts = accountsFromConfig(cfg);
    setAccounts(nextAccounts);
    const feeds = cfg.icsFeedUrls.join('\n');
    setIcsFeedsText(feeds);
    setSavedIcsFeedsText(feeds);
    setLastSyncedAt(cfg.lastSyncedAt);
    setCaldavConfigStore(cfg);

    const configuredCount = nextAccounts.filter(
      (a) =>
        a.serverUrl.trim().length > 0 ||
        a.calendarUrl.trim().length > 0 ||
        a.taskListUrl.trim().length > 0,
    ).length;

    let targetOpen: string | null = null;
    if (keepOpenId && nextAccounts.some((a) => a.id === keepOpenId)) {
      targetOpen = keepOpenId;
    } else if (configuredCount <= 1) {
      targetOpen = nextAccounts[0]?.id ?? 'a-primary';
    } else {
      targetOpen = null;
    }
    setOpenAccountId(targetOpen);
    setAddingNew(false);
    setDraft(targetOpen ? { ...(nextAccounts.find((a) => a.id === targetOpen) ?? nextAccounts[0]!) } : null);
  };

  useEffect(() => {
    let active = true;
    void caldavGetConfig().then((cfg) => {
      if (!active) return;
      hydrate(cfg);
      setTestResult(null);
      setSyncResult(null);
    });
    return () => {
      active = false;
    };
    // Hydrate once on mount.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const configuredAccounts = useMemo(
    () =>
      accounts.filter(
        (a) =>
          a.serverUrl.trim().length > 0 ||
          a.calendarUrl.trim().length > 0 ||
          a.taskListUrl.trim().length > 0,
      ),
    [accounts],
  );

  const buildPayloadFromList = (list: EditableAccount[], feedsRaw: string) =>
    buildCalDavSavePayload(list, feedsRaw);

  const mergedAccountsWithDraft = (): EditableAccount[] => {
    if (!draft) return accounts;
    const exists = accounts.some((a) => a.id === draft.id);
    if (exists) {
      return accounts.map((a) => (a.id === draft.id ? draft : a));
    }
    return [...accounts, draft];
  };

  const handleSave = async (customList?: EditableAccount[], keepOpenId?: string | null) => {
    if (saving) return;
    setSaving(true);
    try {
      const nextList = customList ?? mergedAccountsWithDraft();
      const saved = await caldavSaveConfig(buildPayloadFromList(nextList, icsFeedsText));
      hydrate(saved, keepOpenId);
      pushToast({
        id: `caldav-saved-${Date.now()}`,
        message: t('settingsCaldavSavedToast'),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `caldav-save-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSaving(false);
    }
  };

  const handleTestDraft = async () => {
    if (testing || !draft || browserOnly) return;
    setTesting(true);
    setTestResult(null);
    try {
      const payload: SaveCalDavConfigPayload = {
        enabled: true,
        serverUrl: draft.serverUrl.trim(),
        username: draft.username.trim(),
        password: draft.password.length > 0 ? draft.password : null,
        clearPassword: draft.clearPassword,
        calendarUrl: draft.calendarUrl.trim(),
        taskListUrl: draft.taskListUrl.trim(),
        icsFeedUrls: [],
        syncTasksBidirectional: draft.syncTasksBidirectional,
        ...(draft.isPrimary ? {} : { accountId: draft.id }),
      };
      const res = await caldavTestConnection(payload);
      setTestResult(res);
    } catch (err) {
      setTestResult({
        ok: false,
        message: normalizeRpcError(err).message,
        calendars: [],
      });
    } finally {
      setTesting(false);
    }
  };

  const handleTestAccountRow = async (acct: EditableAccount) => {
    if (testingRowId || browserOnly) return;
    setTestingRowId(acct.id);
    const prevTimer = rowTestTimersRef.current.get(acct.id);
    if (prevTimer !== undefined) {
      clearTimeout(prevTimer);
      rowTestTimersRef.current.delete(acct.id);
    }
    try {
      const res = await caldavTestConnection({
        enabled: true,
        serverUrl: acct.serverUrl.trim(),
        username: acct.username.trim(),
        password: null,
        clearPassword: false,
        calendarUrl: acct.calendarUrl.trim(),
        taskListUrl: acct.taskListUrl.trim(),
        icsFeedUrls: [],
        syncTasksBidirectional: acct.syncTasksBidirectional,
        ...(acct.isPrimary ? {} : { accountId: acct.id }),
      });
      if (!mountedRef.current) return;
      setRowTestResults((prev) => ({
        ...prev,
        [acct.id]: { ok: res.ok, msg: res.message },
      }));
      const existing = rowTestTimersRef.current.get(acct.id);
      if (existing !== undefined) clearTimeout(existing);
      const timer = setTimeout(() => {
        rowTestTimersRef.current.delete(acct.id);
        if (!mountedRef.current) return;
        setRowTestResults((prev) => {
          const copy = { ...prev };
          delete copy[acct.id];
          return copy;
        });
      }, 6000);
      rowTestTimersRef.current.set(acct.id, timer);
    } catch (err) {
      if (!mountedRef.current) return;
      const msg = normalizeRpcError(err).message;
      setRowTestResults((prev) => ({
        ...prev,
        [acct.id]: { ok: false, msg },
      }));
    } finally {
      if (mountedRef.current) setTestingRowId(null);
    }
  };

  const handleSyncNow = async () => {
    if (syncing || browserOnly) return;
    setSyncing(true);
    setSyncResult(null);
    try {
      const nextList = mergedAccountsWithDraft();
      const saved = await caldavSaveConfig(buildPayloadFromList(nextList, icsFeedsText));
      hydrate(saved, openAccountId);
      const res = await syncCaldavNowStore();
      setSyncResult(res);
      const latest = await caldavGetConfig();
      setLastSyncedAt(latest.lastSyncedAt);
      setCaldavConfigStore(latest);
      pushToast({
        id: `caldav-sync-${Date.now()}`,
        message: caldavSyncResultText(res, language),
        tone: res.ok ? 'success' : 'danger',
      });
    } catch (err) {
      const message = normalizeRpcError(err).message;
      setSyncResult({
        ok: false,
        eventsSynced: 0,
        tasksPulled: 0,
        tasksPushed: 0,
        tasksSynced: false,
        failedSources: 0,
        message,
      });
      pushToast({
        id: `caldav-sync-err-${Date.now()}`,
        message,
        tone: 'danger',
      });
    } finally {
      setSyncing(false);
    }
  };

  const handleRemoveAccount = async (targetId: string) => {
    // Keep surviving extra accounts with their original ids so the backend preserves
    // their stored passwords and labels rather than overwriting them with the removed primary slot.
    const remaining = accounts.filter((a) => a.id !== targetId);
    setConfirmRemoveId(null);
    setOpenAccountId(null);
    setDraft(null);
    await handleSave(remaining, null);
  };

  const openEditorFor = (acct: EditableAccount) => {
    setAddingNew(false);
    setConfirmRemoveId(null);
    setTestResult(null);
    if (openAccountId === acct.id) {
      setOpenAccountId(null);
      setDraft(null);
    } else {
      setOpenAccountId(acct.id);
      setDraft({ ...acct });
    }
  };

  const openAddNewAccount = () => {
    const fresh = emptyNewAccount();
    setAddingNew(true);
    setConfirmRemoveId(null);
    setTestResult(null);
    setOpenAccountId(fresh.id);
    setDraft(fresh);
    requestAnimationFrame(() => labelInputRef.current?.focus());
  };

  const renderAccountEditor = (current: EditableAccount) => (
    <div className="settings-sync-form caldav-account-editor">
      {!current.isPrimary || configuredAccounts.length >= 1 ? (
        <label className="settings-sync-field" htmlFor="caldav-account-label">
          <span className="settings-sync-label">{t('settingsCaldavAccountLabel')}</span>
          <input
            ref={labelInputRef}
            id="caldav-account-label"
            type="text"
            className="b-field"
            data-testid="caldav-account-label-input"
            placeholder={t('settingsCaldavAccountLabelPlaceholder')}
            value={current.label}
            onChange={(e) => setDraft({ ...current, label: e.target.value })}
          />
        </label>
      ) : null}

      <label className="settings-sync-field" htmlFor="caldav-server-url">
        <span className="settings-sync-label">{t('settingsCaldavServerUrlLabel')}</span>
        <input
          id="caldav-server-url"
          type="url"
          className="b-field"
          data-testid="caldav-server-url-input"
          placeholder={t('settingsCaldavServerUrlPlaceholder')}
          value={current.serverUrl}
          onChange={(e) => {
            setDraft({ ...current, serverUrl: e.target.value });
            setTestResult(null);
          }}
        />
      </label>

      <div className="integration-grid-2">
        <label className="settings-sync-field" htmlFor="caldav-username">
          <span className="settings-sync-label">{t('settingsCaldavUsernameLabel')}</span>
          <input
            id="caldav-username"
            type="text"
            autoComplete="username"
            className="b-field"
            data-testid="caldav-username-input"
            placeholder={t('settingsCaldavUsernamePlaceholder')}
            value={current.username}
            onChange={(e) => {
              setDraft({ ...current, username: e.target.value });
              setTestResult(null);
            }}
          />
        </label>

        <div className="settings-sync-field">
          <label className="settings-sync-label" htmlFor="caldav-password">
            {t('settingsCaldavPasswordLabel')}
          </label>
          <div className="settings-sync-input-row">
            <input
              id="caldav-password"
              type="password"
              autoComplete="current-password"
              className="b-field"
              data-testid="caldav-password-input"
              placeholder={
                current.hasPassword && !current.clearPassword
                  ? t('settingsCaldavPasswordSavedPlaceholder')
                  : t('settingsCaldavPasswordPlaceholder')
              }
              value={current.password}
              onChange={(e) => {
                const nextPwd = e.target.value;
                setDraft({
                  ...current,
                  password: nextPwd,
                  clearPassword: nextPwd.length > 0 ? false : current.clearPassword,
                });
                setTestResult(null);
              }}
            />
            {current.hasPassword && !current.clearPassword ? (
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="caldav-clear-password-btn"
                onClick={() => {
                  setDraft({ ...current, clearPassword: true, password: '' });
                  setTestResult(null);
                }}
              >
                {t('settingsGithubClearToken')}
              </Button>
            ) : null}
          </div>
        </div>
      </div>

      <label className="settings-sync-field" htmlFor="caldav-calendar-url">
        <span className="settings-sync-label">{t('settingsCaldavCalendarUrlLabel')}</span>
        <input
          id="caldav-calendar-url"
          type="url"
          className="b-field"
          data-testid="caldav-calendar-url-input"
          placeholder={t('settingsCaldavCalendarUrlPlaceholder')}
          value={current.calendarUrl}
          onChange={(e) => setDraft({ ...current, calendarUrl: e.target.value })}
        />
      </label>

      <label className="settings-sync-field" htmlFor="caldav-task-list-url">
        <span className="settings-sync-label">{t('settingsCaldavTaskListUrlLabel')}</span>
        <input
          id="caldav-task-list-url"
          type="url"
          className="b-field"
          data-testid="caldav-task-list-url-input"
          placeholder={t('settingsCaldavTaskListUrlPlaceholder')}
          value={current.taskListUrl}
          onChange={(e) => setDraft({ ...current, taskListUrl: e.target.value })}
        />
      </label>

      <label className="settings-sync-field" htmlFor="caldav-account-emails">
        <span className="settings-sync-label">{t('settingsCaldavEmails')}</span>
        <input
          id="caldav-account-emails"
          type="text"
          className="b-field"
          data-testid="caldav-account-emails-input"
          placeholder={t('settingsCaldavEmailsPlaceholder')}
          value={current.emailsText}
          onChange={(e) => setDraft({ ...current, emailsText: e.target.value })}
        />
        <span className="calendar-form__hint">{t('settingsCaldavEmailsHint')}</span>
      </label>

      <div className="settings-sync-e2e">
        <div className="settings-sync-e2e__row">
          <div>
            <div className="settings-field-title">{t('settingsCaldavAlarmsToggle')}</div>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={current.alarmsEnabled}
            aria-label={t('settingsCaldavAlarmsToggle')}
            className={`b-switch ${current.alarmsEnabled ? 'b-switch--on' : ''}`.trim()}
            data-testid="caldav-account-alarms-toggle"
            onClick={() => setDraft({ ...current, alarmsEnabled: !current.alarmsEnabled })}
          >
            <span className="b-switch__track" aria-hidden="true">
              <span className="b-switch__thumb" />
            </span>
          </button>
        </div>

        <div className="settings-sync-e2e__row">
          <div>
            <div className="settings-field-title">{t('settingsCaldavTasksBidiTitle')}</div>
            <div className="settings-field-desc">{t('settingsCaldavTasksBidiDesc')}</div>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={current.syncTasksBidirectional}
            aria-label={t('settingsCaldavTasksBidiTitle')}
            className={`b-switch ${current.syncTasksBidirectional ? 'b-switch--on' : ''}`.trim()}
            data-testid="caldav-tasks-bidi-toggle"
            onClick={() =>
              setDraft({ ...current, syncTasksBidirectional: !current.syncTasksBidirectional })
            }
          >
            <span className="b-switch__track" aria-hidden="true">
              <span className="b-switch__thumb" />
            </span>
          </button>
        </div>
      </div>

      <div className="settings-sync-actions">
        <Button
          type="button"
          variant="secondary"
          size="sm"
          data-testid="caldav-discover-btn"
          loading={testing}
          disabled={saving || syncing || browserOnly}
          onClick={() => void handleTestDraft()}
        >
          {t('settingsCaldavDiscoverBtn')}
        </Button>
        {configuredAccounts.length >= 1 || addingNew ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => {
              setOpenAccountId(null);
              setDraft(null);
              setAddingNew(false);
              setTestResult(null);
            }}
          >
            {t('calendarEventCancel')}
          </Button>
        ) : null}
        <Button
          type="button"
          variant="secondary"
          size="sm"
          data-testid="caldav-save-btn"
          loading={saving}
          disabled={testing || syncing}
          onClick={() => void handleSave()}
        >
          {t('settingsCaldavSaveBtn')}
        </Button>
      </div>

      {testResult ? (
        <div
          className={`settings-sync-test-result ${
            testResult.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'
          }`.trim()}
          data-testid="caldav-discover-banner"
          role="status"
        >
          <Chip kind={testResult.ok ? 'done' : 'overdue'}>
            {testResult.ok ? t('settingsSyncTestOk') : t('settingsSyncTestFailed')}
          </Chip>
          <div className="settings-sync-test-result__text">
            <span>{testResult.message}</span>
          </div>
        </div>
      ) : null}

      {testResult && testResult.calendars.length > 0 ? (
        <div className="integration-discovered-list" data-testid="caldav-discovered-list">
          <div className="settings-sync-label">
            {t('settingsCaldavDiscoveredTitle', { count: testResult.calendars.length })}
          </div>
          {testResult.calendars.map((cal) => (
            <div key={cal.url} className="integration-discovered-row">
              <div className="integration-discovered-info">
                <span className="settings-field-title">{cal.displayName}</span>
                <div className="integration-discovered-badges">
                  {cal.supportsEvents ? (
                    <Chip kind="scheduled">{t('settingsCaldavSupportsEvents')}</Chip>
                  ) : null}
                  {cal.supportsTasks ? (
                    <Chip kind="due">{t('settingsCaldavSupportsTasks')}</Chip>
                  ) : null}
                </div>
              </div>
              <div className="integration-discovered-actions">
                {cal.supportsEvents ? (
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    onClick={() =>
                      setDraft({
                        ...current,
                        calendarUrl: cal.url,
                        calendarName: current.calendarName || cal.displayName,
                      })
                    }
                  >
                    {t('settingsCaldavUseEventsBtn')}
                  </Button>
                ) : null}
                {cal.supportsTasks ? (
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    onClick={() =>
                      setDraft({
                        ...current,
                        taskListUrl: cal.url,
                        syncTasksBidirectional: true,
                      })
                    }
                  >
                    {t('settingsCaldavUseTasksBtn')}
                  </Button>
                ) : null}
              </div>
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );

  const anyHasPassword = accounts.some((a) => a.hasPassword && !a.clearPassword);
  const feedsDirty = icsFeedsText !== savedIcsFeedsText;

  return (
    <section className="integration-subcard" data-testid="settings-caldav-card">
      <div className="integration-subcard__header">
        <div>
          <div className="settings-field-title integration-subcard__heading">
            <Calendar size={15} />
            <span>{t('settingsCaldavCardTitle')}</span>
          </div>
          <div className="settings-field-desc">{t('settingsCaldavCardDesc')}</div>
        </div>
        {anyHasPassword ? (
          <Chip kind="done" className="voice-meta">
            {t('settingsGithubTokenSavedBadge')}
          </Chip>
        ) : null}
      </div>

      {browserOnly ? (
        <div
          className="settings-field-desc caldav-browser-notice"
          role="note"
          data-testid="caldav-browser-notice"
        >
          {t('settingsCaldavBrowserNotice')}
        </div>
      ) : null}

      {configuredAccounts.length === 0 && !addingNew ? (
        draft ? (
          renderAccountEditor(draft)
        ) : null
      ) : (
        <div className="caldav-accounts-wrap">
          <div className="settings-group-label">
            {t('settingsCaldavAccountsCount', { count: configuredAccounts.length })}
          </div>
          <div className="sheet-list caldav-accounts" data-testid="caldav-account-list">
            {configuredAccounts.map((acct) => {
              const isOpen = openAccountId === acct.id && draft !== null;
              const isConfirming = confirmRemoveId === acct.id;
              const rowTest = rowTestResults[acct.id];
              const displayName = acct.label || hostOf(acct.serverUrl) || 'CalDAV';
              return (
                <div
                  key={acct.id}
                  className={`caldav-account ${isOpen ? 'caldav-account--open' : ''}`.trim()}
                  data-testid="caldav-account-row"
                  data-account-id={acct.id}
                >
                  {isConfirming ? (
                    <div
                      role="presentation"
                      onKeyDown={(e) => {
                        if (e.key === 'Escape') {
                          e.preventDefault();
                          e.stopPropagation();
                          setConfirmRemoveId(null);
                        }
                      }}
                    >
                      <div
                        className="calendar-confirm"
                        role="group"
                        aria-label={t('settingsCaldavRemoveConfirm', { name: displayName })}
                      >
                        <span>{t('settingsCaldavRemoveConfirm', { name: displayName })}</span>
                        <div className="calendar-confirm__actions">
                          <Button
                            ref={cancelRemoveBtnRef}
                            type="button"
                            variant="secondary"
                            size="sm"
                            onClick={() => setConfirmRemoveId(null)}
                          >
                            {t('calendarEventCancel')}
                          </Button>
                          <Button
                            type="button"
                            variant="danger"
                            size="sm"
                            onClick={() => void handleRemoveAccount(acct.id)}
                          >
                            {t('settingsCaldavRemoveShort')}
                          </Button>
                        </div>
                      </div>
                    </div>
                  ) : (
                    <>
                      <div className="sheet-row caldav-account__summary settings-row--stack-mobile">
                        <div className="caldav-account__info">
                          <div className="settings-field-title">{displayName}</div>
                          <div
                            className="settings-field-desc voice-meta"
                            title={acct.serverUrl}
                          >
                            {[hostOf(acct.serverUrl), acct.username].filter(Boolean).join(' · ')}
                          </div>
                          <div className="caldav-account__chips">
                            {acct.calendarUrl ? (
                              <Chip kind="neutral">{t('settingsCaldavChipEvents')}</Chip>
                            ) : null}
                            {acct.syncTasksBidirectional ? (
                              <Chip kind="neutral" icon={<ArrowLeftRight size={11} />}>
                                {t('settingsCaldavChipTasks')}
                              </Chip>
                            ) : null}
                            {acct.alarmsEnabled ? (
                              <Chip kind="neutral">{t('settingsCaldavChipAlarms')}</Chip>
                            ) : null}
                            {rowTest ? (
                              <Chip kind={rowTest.ok ? 'done' : 'overdue'}>
                                {rowTest.ok ? t('settingsSyncTestOk') : t('settingsSyncTestFailed')}
                              </Chip>
                            ) : null}
                          </div>
                        </div>

                        <div className="caldav-account__actions">
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            data-testid="caldav-account-test-btn"
                            disabled={testingRowId !== null || syncing || browserOnly}
                            onClick={() => void handleTestAccountRow(acct)}
                          >
                            {testingRowId === acct.id ? (
                              <Spinner size={13} />
                            ) : (
                              t('settingsCaldavTestShort')
                            )}
                          </Button>
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            aria-expanded={isOpen}
                            data-testid="caldav-account-edit-btn"
                            onClick={() => openEditorFor(acct)}
                          >
                            {t('settingsCaldavEditShort')}
                          </Button>
                          <Button
                            type="button"
                            variant="icon"
                            aria-label={`${t('settingsCaldavRemoveShort')} ${displayName}`}
                            data-testid="caldav-account-remove-btn"
                            icon={<Trash2 size={15} />}
                            onClick={() => setConfirmRemoveId(acct.id)}
                          />
                        </div>
                      </div>
                      {isOpen && draft ? renderAccountEditor(draft) : null}
                    </>
                  )}
                </div>
              );
            })}

            {addingNew && draft ? (
              <div className="caldav-account caldav-account--open">
                {renderAccountEditor(draft)}
              </div>
            ) : (
              <button
                type="button"
                className="sheet-row sheet-row--interactive caldav-account-add"
                data-testid="caldav-account-add-btn"
                onClick={openAddNewAccount}
              >
                <span className="calendar-day-view__row-lead">
                  <Plus size={15} aria-hidden="true" />
                  <span>{t('settingsCaldavAddAccount')}</span>
                </span>
              </button>
            )}
          </div>
        </div>
      )}

      <div className="caldav-feeds-group">
        <label className="settings-sync-field" htmlFor="caldav-ics-feeds">
          <span className="settings-group-label">{t('settingsCaldavFeedsGroup')}</span>
          <textarea
            id="caldav-ics-feeds"
            className="b-field integration-textarea"
            data-testid="caldav-ics-feeds-input"
            placeholder={t('settingsCaldavIcsFeedsPlaceholder')}
            value={icsFeedsText}
            onChange={(e) => setIcsFeedsText(e.target.value)}
          />
        </label>
        {feedsDirty && !draft ? (
          <div className="settings-sync-actions">
            <Button
              type="button"
              variant="secondary"
              size="sm"
              data-testid="caldav-feeds-save-btn"
              loading={saving}
              onClick={() => void handleSave(accounts, null)}
            >
              {t('calendarEventSave')}
            </Button>
          </div>
        ) : null}
      </div>

      <div className="caldav-footer-bar">
        {lastSyncedAt ? (
          <div className="integration-meta-row voice-meta">
            <span>{t('settingsCaldavLastSyncMeta', { time: lastSyncedAt })}</span>
          </div>
        ) : (
          <span />
        )}
        <Button
          type="button"
          variant="primary"
          size="sm"
          data-testid="caldav-sync-btn"
          icon={<RefreshCw size={14} />}
          loading={syncing}
          disabled={saving || testing || browserOnly}
          onClick={() => void handleSyncNow()}
        >
          {t('settingsCaldavSyncNowBtn')}
        </Button>
      </div>

      {syncResult ? (
        <div
          className={`settings-sync-test-result ${
            syncResult.ok ? 'settings-sync-test-result--ok' : 'settings-sync-test-result--error'
          }`.trim()}
          data-testid="caldav-sync-banner"
          role="status"
        >
          <Chip kind={syncResult.ok ? 'done' : 'overdue'}>
            {syncResult.ok ? t('settingsGithubSyncOkBadge') : t('settingsGithubSyncErrorBadge')}
          </Chip>
          <div className="settings-sync-test-result__text">
            <span>{caldavSyncResultText(syncResult, language)}</span>
          </div>
        </div>
      ) : null}
    </section>
  );
}
