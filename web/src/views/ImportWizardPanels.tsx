import {
  AlertTriangle,
  Check,
  Copy,
  ExternalLink,
  Eye,
  EyeOff,
  FileUp,
  Lock,
  Trash2,
} from 'lucide-react';
import {
  type DragEvent,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { Badge, Button, Chip, EmptyState, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type {
  CsvFileAnalysisDto,
  CsvImportOptionsDto,
  IoMemoryFileDto,
} from '@/rpc/protocol';
import {
  cloudAirtableListBases,
  cloudAirtableListTables,
  type CloudAirtableBaseDto,
  type CloudAirtableTableDto,
  cloudMsTodoCancelAuth,
  cloudMsTodoPollAuth,
  cloudMsTodoStartAuth,
  cloudOneNoteListNotebooks,
  type CloudOneNoteNotebookDto,
  cloudTodoistVerify,
  type ImportRunResult,
  openExternalUrl,
} from '@/rpc/nativeBridge';

export type CloudServiceId = 'mstodo' | 'onenote' | 'todoist' | 'airtable';

export interface CloudImportSelection {
  service: CloudServiceId;
  msSessionId: string | null;
  msSignedIn: boolean;
  oneNoteNotebookIds: string[];
  todoistToken: string;
  todoistVerified: boolean;
  airtableToken: string;
  airtableBaseId: string;
  airtableBaseName: string;
  airtableTableId: string;
}

export interface CloudImportPanelProps {
  value: CloudImportSelection;
  onChange: (next: CloudImportSelection) => void;
  nativeTauri: boolean;
  disabled?: boolean;
}

type OAuthState = 'idle' | 'requesting' | 'pending' | 'success' | 'expired' | 'denied' | 'error';

function isMicrosoftCloudService(service: CloudServiceId): boolean {
  return service === 'mstodo' || service === 'onenote';
}

function formatCountdown(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${m}:${String(r).padStart(2, '0')}`;
}

export function CloudImportPanel({
  value,
  onChange,
  nativeTauri,
  disabled = false,
}: CloudImportPanelProps) {
  const { t } = useI18n();
  const [msClientId, setMsClientId] = useState('');
  const [msAuthority, setMsAuthority] = useState('consumers');
  const [oauthState, setOauthState] = useState<OAuthState>(value.msSignedIn ? 'success' : 'idle');
  const [userCode, setUserCode] = useState('');
  const [verificationUri, setVerificationUri] = useState('https://microsoft.com/devicelogin');
  const [expiresIn, setExpiresIn] = useState(900);
  const [accountLabel, setAccountLabel] = useState('');
  const [oauthError, setOauthError] = useState<string | null>(null);
  const [copiedCode, setCopiedCode] = useState(false);

  const [notebooks, setNotebooks] = useState<CloudOneNoteNotebookDto[]>([]);
  const [loadingNotebooks, setLoadingNotebooks] = useState(false);

  const [showTodoistToken, setShowTodoistToken] = useState(false);
  const [verifyingTodoist, setVerifyingTodoist] = useState(false);
  const [todoistStatus, setTodoistStatus] = useState<{ ok: boolean; msg: string } | null>(null);

  const [showAirtableToken, setShowAirtableToken] = useState(false);
  const [loadingBases, setLoadingBases] = useState(false);
  const [bases, setBases] = useState<CloudAirtableBaseDto[]>([]);
  const [tables, setTables] = useState<CloudAirtableTableDto[]>([]);
  const [airtableError, setAirtableError] = useState<string | null>(null);

  const pollTimerRef = useRef<number | null>(null);
  const tickTimerRef = useRef<number | null>(null);
  const mountedRef = useRef(true);
  const pendingSessionIdRef = useRef<string | null>(null);
  // Async results merge into the latest selection, never into the `value` an
  // earlier render captured (which would revert whatever changed meanwhile).
  const valueRef = useRef(value);
  const onChangeRef = useRef(onChange);
  useLayoutEffect(() => {
    valueRef.current = value;
    onChangeRef.current = onChange;
  });
  // Bumped whenever a Microsoft sign-in stops (new start, cancel, service
  // change, unmount): a poll or start result from an older generation is dropped.
  const msAuthGenRef = useRef(0);
  // Bumped by every Airtable base/table request and by anything that makes
  // an in-flight one obsolete (token edit, service change).
  const airtableSeqRef = useRef(0);
  const todoistSeqRef = useRef(0);

  const mergeValue = (patch: Partial<CloudImportSelection>) => {
    const next = { ...valueRef.current, ...patch };
    valueRef.current = next;
    onChangeRef.current(next);
  };

  const clearTimers = () => {
    if (pollTimerRef.current !== null) {
      window.clearInterval(pollTimerRef.current);
      pollTimerRef.current = null;
    }
    if (tickTimerRef.current !== null) {
      window.clearInterval(tickTimerRef.current);
      tickTimerRef.current = null;
    }
  };

  const stopMsAuth = () => {
    clearTimers();
    msAuthGenRef.current += 1;
  };

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      stopMsAuth();
      airtableSeqRef.current += 1;
      todoistSeqRef.current += 1;
      const pendingId = pendingSessionIdRef.current;
      if (pendingId) {
        pendingSessionIdRef.current = null;
        void cloudMsTodoCancelAuth(pendingId).catch(() => {});
      }
    };
  }, []);

  const loadOneNoteNotebooks = async (sessionId: string, gen: number) => {
    const current = () => mountedRef.current && gen === msAuthGenRef.current;
    setLoadingNotebooks(true);
    try {
      const list = await cloudOneNoteListNotebooks(sessionId);
      if (!current() || valueRef.current.service !== 'onenote') return;
      setNotebooks(list);
      mergeValue({
        msSessionId: sessionId,
        msSignedIn: true,
        oneNoteNotebookIds: list.map((n) => n.id),
      });
    } catch (err) {
      if (!current()) return;
      setOauthError(err instanceof Error ? err.message : String(err));
    } finally {
      if (current()) {
        setLoadingNotebooks(false);
      }
    }
  };

  const handleStartMsAuth = async () => {
    if (!nativeTauri || disabled) return;
    stopMsAuth();
    const gen = msAuthGenRef.current;
    const current = () => mountedRef.current && gen === msAuthGenRef.current;
    if (pendingSessionIdRef.current) {
      const prevId = pendingSessionIdRef.current;
      pendingSessionIdRef.current = null;
      void cloudMsTodoCancelAuth(prevId).catch(() => {});
    }
    setOauthState('requesting');
    setOauthError(null);
    try {
      const scope = value.service === 'onenote' ? 'Notes.Read' : 'Tasks.Read';
      const started = await cloudMsTodoStartAuth({
        clientId: msClientId.trim(),
        authority: msAuthority.trim() || 'consumers',
        scope,
      });
      if (!current() || !isMicrosoftCloudService(valueRef.current.service)) {
        void cloudMsTodoCancelAuth(started.sessionId).catch(() => {});
        return;
      }
      pendingSessionIdRef.current = started.sessionId;
      const safeExpires = Number.isFinite(started.expiresInSeconds)
        ? started.expiresInSeconds
        : 900;
      setUserCode(started.userCode);
      setVerificationUri(started.verificationUri);
      setExpiresIn(safeExpires);
      setOauthState('pending');
      mergeValue({ msSessionId: started.sessionId, msSignedIn: false });

      tickTimerRef.current = window.setInterval(() => {
        if (!current()) return;
        setExpiresIn((prev) => Math.max(0, prev - 1));
      }, 1000);

      const intervalSecs = Number.isFinite(started.intervalSeconds) ? started.intervalSeconds : 5;
      const pollMs = Math.max(1000, intervalSecs * 1000);
      pollTimerRef.current = window.setInterval(() => {
        void cloudMsTodoPollAuth(started.sessionId)
          .then((res) => {
            if (!current()) return;
            if (!isMicrosoftCloudService(valueRef.current.service)) {
              stopMsAuth();
              return;
            }
            setExpiresIn(res.expiresInSeconds);
            if (res.status === 'signed_in') {
              clearTimers();
              pendingSessionIdRef.current = null;
              setAccountLabel(res.account ?? 'Microsoft Account');
              setOauthState('success');
              if (valueRef.current.service === 'onenote') {
                void loadOneNoteNotebooks(started.sessionId, gen);
              } else {
                mergeValue({ msSessionId: started.sessionId, msSignedIn: true });
              }
            } else if (res.status === 'expired') {
              clearTimers();
              pendingSessionIdRef.current = null;
              setOauthState('expired');
            } else if (res.status === 'declined') {
              clearTimers();
              pendingSessionIdRef.current = null;
              setOauthState('denied');
              setOauthError(res.message ?? t('settingsIoOauthDenied'));
            } else if (res.status === 'error') {
              clearTimers();
              pendingSessionIdRef.current = null;
              setOauthState('error');
              setOauthError(res.message ?? 'Microsoft sign-in failed');
            }
          })
          .catch(() => {
            // keep polling on transient error
          });
      }, pollMs);
    } catch (err) {
      if (!current()) return;
      setOauthState('error');
      setOauthError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCancelMsAuth = async () => {
    stopMsAuth();
    const gen = msAuthGenRef.current;
    const sessionToCancel = pendingSessionIdRef.current ?? value.msSessionId;
    pendingSessionIdRef.current = null;
    if (sessionToCancel) {
      try {
        await cloudMsTodoCancelAuth(sessionToCancel);
      } catch {
        // ignore cancellation failure when resetting local auth state
      }
    }
    if (!mountedRef.current || gen !== msAuthGenRef.current) return;
    setOauthState('idle');
    setUserCode('');
    setAccountLabel('');
    setNotebooks([]);
    mergeValue({ msSessionId: null, msSignedIn: false, oneNoteNotebookIds: [] });
  };

  const handleCopyCode = async () => {
    if (!userCode) return;
    try {
      await navigator.clipboard.writeText(userCode);
      if (!mountedRef.current) return;
      setCopiedCode(true);
      window.setTimeout(() => {
        if (mountedRef.current) setCopiedCode(false);
      }, 2000);
    } catch {
      // ignore clipboard errors
    }
  };

  const handleVerifyTodoist = async () => {
    todoistSeqRef.current += 1;
    const seq = todoistSeqRef.current;
    const token = value.todoistToken;
    // Only the latest verification of the token still in the field counts.
    const current = () =>
      mountedRef.current &&
      seq === todoistSeqRef.current &&
      valueRef.current.service === 'todoist' &&
      valueRef.current.todoistToken === token;
    setVerifyingTodoist(true);
    setTodoistStatus(null);
    try {
      const res = await cloudTodoistVerify(token);
      if (!current()) return;
      setTodoistStatus({
        ok: res.ok,
        msg: res.ok ? t('settingsIoCloudVerified') : res.message || t('settingsIoCloudRejected'),
      });
      mergeValue({ todoistVerified: res.ok });
    } catch (err) {
      if (!current()) return;
      setTodoistStatus({
        ok: false,
        msg: err instanceof Error ? err.message : t('settingsIoCloudRejected'),
      });
      mergeValue({ todoistVerified: false });
    } finally {
      if (mountedRef.current && seq === todoistSeqRef.current) {
        setVerifyingTodoist(false);
      }
    }
  };

  const isCurrentAirtableRequest = (seq: number, token: string) =>
    mountedRef.current &&
    seq === airtableSeqRef.current &&
    valueRef.current.service === 'airtable' &&
    valueRef.current.airtableToken === token;

  const handleLoadAirtableBases = async () => {
    airtableSeqRef.current += 1;
    const seq = airtableSeqRef.current;
    const token = value.airtableToken;
    const current = () => isCurrentAirtableRequest(seq, token);
    setLoadingBases(true);
    setAirtableError(null);
    try {
      const list = await cloudAirtableListBases(token);
      if (!current()) return;
      setBases(list);
      const firstBase = list[0];
      if (firstBase) {
        const tbls = await cloudAirtableListTables(token, firstBase.id);
        if (!current()) return;
        setTables(tbls);
        mergeValue({
          airtableBaseId: firstBase.id,
          airtableBaseName: firstBase.name,
          airtableTableId: tbls[0]?.id ?? '',
        });
      }
    } catch (err) {
      if (!current()) return;
      setAirtableError(err instanceof Error ? err.message : String(err));
    } finally {
      if (mountedRef.current && seq === airtableSeqRef.current) {
        setLoadingBases(false);
      }
    }
  };

  const handleSelectBase = async (baseId: string) => {
    // A newer pick (or a base reload) supersedes this one: its tables, or its
    // error, arriving late must not bring this base back.
    airtableSeqRef.current += 1;
    const seq = airtableSeqRef.current;
    const token = value.airtableToken;
    const base = bases.find((b) => b.id === baseId);
    const baseName = base?.name ?? baseId;
    setLoadingBases(false);
    setAirtableError(null);
    setTables([]);
    mergeValue({ airtableBaseId: baseId, airtableBaseName: baseName, airtableTableId: '' });
    if (!baseId) return;
    try {
      const tbls = await cloudAirtableListTables(token, baseId);
      if (!isCurrentAirtableRequest(seq, token)) return;
      setTables(tbls);
      mergeValue({
        airtableBaseId: baseId,
        airtableBaseName: baseName,
        airtableTableId: tbls[0]?.id ?? '',
      });
    } catch (err) {
      if (!isCurrentAirtableRequest(seq, token)) return;
      setAirtableError(err instanceof Error ? err.message : String(err));
    }
  };

  const hostLabel = verificationUri.replace(/^https?:\/\//, '');
  const isMicrosoftService = isMicrosoftCloudService(value.service);

  return (
    <div className="settings-sync-form">
      <div className="io-option-row">
        <span className="settings-sync-label">{t('settingsIoCloudServiceLabel')}</span>
        <SegmentedControl<CloudServiceId>
          role="radiogroup"
          ariaLabel={t('settingsIoCloudServiceLabel')}
          data-testid="io-import-cloud-service"
          testIdPrefix="io-import-cloud-service"
          value={value.service}
          onChange={(service) => {
            stopMsAuth();
            airtableSeqRef.current += 1;
            todoistSeqRef.current += 1;
            setLoadingBases(false);
            setVerifyingTodoist(false);
            const sessionToCancel = pendingSessionIdRef.current ?? value.msSessionId;
            pendingSessionIdRef.current = null;
            if (sessionToCancel) {
              void cloudMsTodoCancelAuth(sessionToCancel).catch(() => {});
            }
            setOauthState('idle');
            setOauthError(null);
            setNotebooks([]);
            mergeValue({
              service,
              msSessionId: null,
              msSignedIn: false,
              oneNoteNotebookIds: [],
            });
          }}
          options={[
            { value: 'mstodo', label: t('settingsIoCloudMsTodo'), disabled },
            { value: 'onenote', label: t('settingsIoCloudOneNote'), disabled },
            { value: 'todoist', label: t('settingsIoCloudTodoist'), disabled },
            { value: 'airtable', label: t('settingsIoCloudAirtable'), disabled },
          ]}
        />
      </div>

      {isMicrosoftService ? (
        <div
          role="presentation"
          className={`io-panel ${oauthState === 'pending' ? 'io-oauth' : ''}`}
          data-testid="io-import-oauth-card"
          onKeyDown={(e) => {
            if (e.key === 'Escape' && oauthState === 'pending') {
              void handleCancelMsAuth();
            }
          }}
        >
          {oauthState === 'idle' || oauthState === 'requesting' || oauthState === 'error' || oauthState === 'denied' ? (
            <>
              <div className="io-grid-2">
                <label className="settings-sync-field" htmlFor="io-ms-client-id">
                  <span className="settings-sync-label">{t('settingsIoOauthClientIdLabel')}</span>
                  <input
                    id="io-ms-client-id"
                    type="text"
                    className="b-field voice-meta"
                    data-testid="io-import-ms-client-id-input"
                    placeholder="3f2504e0-4f89-41d3-9a0c-0305e82c3301"
                    disabled={disabled || oauthState === 'requesting'}
                    value={msClientId}
                    onChange={(e) => setMsClientId(e.target.value)}
                  />
                </label>
                <label className="settings-sync-field" htmlFor="io-ms-authority">
                  <span className="settings-sync-label">{t('settingsIoOauthAuthorityLabel')}</span>
                  <input
                    id="io-ms-authority"
                    type="text"
                    className="b-field voice-meta"
                    disabled={disabled || oauthState === 'requesting'}
                    value={msAuthority}
                    onChange={(e) => setMsAuthority(e.target.value)}
                  />
                </label>
              </div>

              {oauthError ? (
                <div className="io-result-banner io-result-banner--error" role="alert">
                  <span>{oauthError}</span>
                </div>
              ) : null}

              <div>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  loading={oauthState === 'requesting'}
                  disabled={!nativeTauri || disabled || !msClientId.trim()}
                  data-testid="io-import-oauth-signin-btn"
                  onClick={() => void handleStartMsAuth()}
                >
                  {oauthState === 'error' || oauthState === 'denied'
                    ? t('settingsIoOauthRetryBtn')
                    : t('settingsIoOauthSignInBtn')}
                </Button>
              </div>
            </>
          ) : null}

          {oauthState === 'pending' ? (
            <>
              <div className="io-oauth__step">
                <span>1. {t('settingsIoOauthStepOpen')}</span>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<ExternalLink size={14} />}
                  data-testid="io-import-oauth-open-btn"
                  onClick={() => void openExternalUrl(verificationUri)}
                >
                  {t('settingsIoOauthOpenBtn', { host: hostLabel })}
                </Button>
              </div>

              <div className="settings-sync-field">
                <span className="settings-sync-label">2. {t('settingsIoOauthStepCode')}</span>
                <div className="io-oauth__code-row">
                  <code
                    className="io-oauth__code"
                    data-testid="io-import-oauth-code"
                    aria-label={userCode.split('').join(' ')}
                  >
                    {userCode}
                  </code>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    icon={copiedCode ? <Check size={14} /> : <Copy size={14} />}
                    data-testid="io-import-oauth-copy-btn"
                    onClick={() => void handleCopyCode()}
                  >
                    {copiedCode ? t('settingsIoOauthCopied') : t('settingsIoOauthCopyBtn')}
                  </Button>
                </div>
              </div>

              <div className="io-oauth__status" role="status" data-testid="io-import-oauth-status">
                <Spinner size={14} />
                <span>{t('settingsIoOauthWaiting', { time: formatCountdown(expiresIn) })}</span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="io-import-oauth-cancel-btn"
                  onClick={() => void handleCancelMsAuth()}
                >
                  {t('settingsIoOauthCancelBtn')}
                </Button>
              </div>
            </>
          ) : null}

          {oauthState === 'expired' ? (
            <div className="io-banner--warning" role="status">
              <AlertTriangle size={15} aria-hidden="true" />
              <span>{t('settingsIoOauthExpired')}</span>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                onClick={() => void handleStartMsAuth()}
              >
                {t('settingsIoOauthNewCodeBtn')}
              </Button>
            </div>
          ) : null}

          {oauthState === 'success' ? (
            <>
              <div className="io-panel__head">
                <span data-testid="io-import-oauth-account">
                  <Badge kind="success">
                    {t('settingsIoOauthSignedIn', { account: accountLabel || 'Microsoft' })}
                  </Badge>
                </span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="io-import-oauth-signout-btn"
                  onClick={() => void handleCancelMsAuth()}
                >
                  {t('settingsIoOauthSignOutBtn')}
                </Button>
              </div>

              {value.service === 'onenote' ? (
                <div className="settings-sync-field">
                  <div className="io-panel__head">
                    <span className="settings-sync-label">{t('settingsIoOneNoteListLabel')}</span>
                    {notebooks.length > 0 ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        data-testid="io-import-onenote-select-all"
                        onClick={() => {
                          const allSelected =
                            value.oneNoteNotebookIds.length === notebooks.length;
                          onChange({
                            ...value,
                            oneNoteNotebookIds: allSelected ? [] : notebooks.map((n) => n.id),
                          });
                        }}
                      >
                        {t('settingsIoOneNoteSelectAll')}
                      </Button>
                    ) : null}
                  </div>
                  {loadingNotebooks ? (
                    <div className="io-oauth__status">
                      <Spinner size={14} />
                      <span>{t('settingsIoCsvAnalyzing')}</span>
                    </div>
                  ) : notebooks.length === 0 ? (
                    <EmptyState message={t('settingsIoOneNoteEmpty')} />
                  ) : (
                    <ul
                      className="io-onenote-list"
                      data-testid="io-import-onenote-list"
                    >
                      {notebooks.map((nb) => {
                        const checked = value.oneNoteNotebookIds.includes(nb.id);
                        return (
                          <li key={nb.id}>
                            <label
                              className="io-onenote-item"
                              data-testid={`io-import-onenote-item-${nb.id}`}
                            >
                              <input
                                type="checkbox"
                                checked={checked}
                                onChange={() => {
                                  const nextIds = checked
                                    ? value.oneNoteNotebookIds.filter((id) => id !== nb.id)
                                    : [...value.oneNoteNotebookIds, nb.id];
                                  onChange({ ...value, oneNoteNotebookIds: nextIds });
                                }}
                              />
                              <span>{nb.name}</span>
                            </label>
                          </li>
                        );
                      })}
                    </ul>
                  )}
                </div>
              ) : null}
            </>
          ) : null}
        </div>
      ) : null}

      {value.service === 'todoist' ? (
        <div className="io-panel">
          <div className="settings-sync-field">
            <div className="io-panel__head">
              <label className="settings-sync-label" htmlFor="io-todoist-token">
                {t('settingsIoTodoistTokenLabel')}
              </label>
              <a
                href="https://app.todoist.com/app/settings/integrations/developer"
                target="_blank"
                rel="noopener noreferrer"
                className="voice-meta"
                onClick={(e) => {
                  e.preventDefault();
                  void openExternalUrl('https://app.todoist.com/app/settings/integrations/developer');
                }}
              >
                {t('settingsIoTodoistTokenHelp')}
              </a>
            </div>
            <div className="io-secret-wrap">
              <input
                id="io-todoist-token"
                type={showTodoistToken ? 'text' : 'password'}
                autoComplete="off"
                className="b-field voice-meta"
                data-testid="io-import-todoist-token-input"
                value={value.todoistToken}
                onChange={(e) => {
                  todoistSeqRef.current += 1;
                  setVerifyingTodoist(false);
                  setTodoistStatus(null);
                  mergeValue({ todoistToken: e.target.value, todoistVerified: false });
                }}
              />
              <button
                type="button"
                className="b-btn b-btn--ghost b-btn--sm"
                aria-label={
                  showTodoistToken ? t('settingsIoHideSecret') : t('settingsIoShowSecret')
                }
                onClick={() => setShowTodoistToken((p) => !p)}
              >
                {showTodoistToken ? <EyeOff size={14} /> : <Eye size={14} />}
              </button>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                loading={verifyingTodoist}
                disabled={!nativeTauri || !value.todoistToken.trim()}
                data-testid="io-import-todoist-verify-btn"
                onClick={() => void handleVerifyTodoist()}
              >
                {t('settingsIoCloudVerifyBtn')}
              </Button>
            </div>
          </div>

          {todoistStatus ? (
            <div data-testid="io-import-cloud-status" role="status">
              <Badge kind={todoistStatus.ok ? 'success' : 'danger'}>{todoistStatus.msg}</Badge>
            </div>
          ) : null}
        </div>
      ) : null}

      {value.service === 'airtable' ? (
        <div className="io-panel">
          <div className="settings-sync-field">
            <label className="settings-sync-label" htmlFor="io-airtable-token">
              {t('settingsIoAirtableTokenLabel')}
            </label>
            <div className="io-secret-wrap">
              <input
                id="io-airtable-token"
                type={showAirtableToken ? 'text' : 'password'}
                autoComplete="off"
                className="b-field voice-meta"
                data-testid="io-import-airtable-token-input"
                value={value.airtableToken}
                onChange={(e) => {
                  airtableSeqRef.current += 1;
                  setLoadingBases(false);
                  setAirtableError(null);
                  mergeValue({ airtableToken: e.target.value });
                }}
              />
              <button
                type="button"
                className="b-btn b-btn--ghost b-btn--sm"
                aria-label={
                  showAirtableToken ? t('settingsIoHideSecret') : t('settingsIoShowSecret')
                }
                onClick={() => setShowAirtableToken((p) => !p)}
              >
                {showAirtableToken ? <EyeOff size={14} /> : <Eye size={14} />}
              </button>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                loading={loadingBases}
                disabled={!nativeTauri || !value.airtableToken.trim()}
                data-testid="io-import-airtable-load-btn"
                onClick={() => void handleLoadAirtableBases()}
              >
                {t('settingsIoAirtableLoadBtn')}
              </Button>
            </div>
          </div>

          <div className="io-grid-2">
            <label className="settings-sync-field" htmlFor="io-airtable-base">
              <span className="settings-sync-label">{t('settingsIoAirtableBaseLabel')}</span>
              <select
                id="io-airtable-base"
                className="b-field"
                disabled={bases.length === 0}
                data-testid="io-import-airtable-base-select"
                value={value.airtableBaseId}
                onChange={(e) => void handleSelectBase(e.target.value)}
              >
                <option value="">—</option>
                {bases.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.name}
                  </option>
                ))}
              </select>
            </label>

            <label className="settings-sync-field" htmlFor="io-airtable-table">
              <span className="settings-sync-label">{t('settingsIoAirtableTableLabel')}</span>
              <select
                id="io-airtable-table"
                className="b-field"
                disabled={tables.length === 0}
                data-testid="io-import-airtable-table-select"
                value={value.airtableTableId}
                onChange={(e) => onChange({ ...value, airtableTableId: e.target.value })}
              >
                <option value="">—</option>
                {tables.map((tbl) => (
                  <option key={tbl.id} value={tbl.id}>
                    {tbl.name} ({tbl.fields})
                  </option>
                ))}
              </select>
            </label>
          </div>

          {airtableError ? (
            <div
              className="io-result-banner io-result-banner--error"
              data-testid="io-import-cloud-status"
              role="alert"
            >
              <span>{airtableError}</span>
            </div>
          ) : null}
        </div>
      ) : null}

      <div className="io-note" data-testid="io-import-token-note">
        <Lock size={13} aria-hidden="true" />
        <span>{t('settingsIoCloudTokenNote')}</span>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// CSV Column Mapping Panel (`io-import-csv-panel`)
// ---------------------------------------------------------------------------

export interface ImportCsvMappingProps {
  analysis: CsvFileAnalysisDto | null;
  analyzing: boolean;
  error: string | null;
  options: CsvImportOptionsDto;
  onChange: (next: CsvImportOptionsDto) => void;
  onValidationChange?: (valid: boolean) => void;
}

const COLUMN_TYPES = [
  { value: 'text', key: 'settingsIoCsvTypeText' as const },
  { value: 'number', key: 'settingsIoCsvTypeNumber' as const },
  { value: 'date', key: 'settingsIoCsvTypeDate' as const },
  { value: 'checkbox', key: 'settingsIoCsvTypeCheckbox' as const },
  { value: 'tags', key: 'settingsIoCsvTypeTags' as const },
  { value: 'link', key: 'settingsIoCsvTypeLink' as const },
  { value: 'skip', key: 'settingsIoCsvTypeSkip' as const },
];

export function ImportCsvMappingPanel({
  analysis,
  analyzing,
  error,
  options,
  onChange,
  onValidationChange,
}: ImportCsvMappingProps) {
  const { t, tp } = useI18n();
  // Rust reads `mode` as a string and imports anything but `table` as pages.
  const mode: 'pages' | 'table' = options.mode === 'table' ? 'table' : 'pages';
  const columns = analysis?.columns ?? [];

  const columnErrors = useMemo(() => {
    const errors: Record<number, 'empty' | 'duplicate'> = {};
    const seen = new Map<string, number>();
    columns.forEach((col, idx) => {
      const override = options.columns?.[col.name];
      const kind = override?.kind ?? col.kind;
      if (kind === 'skip') return;
      const prop = (override?.property ?? col.property).trim().toLowerCase();
      if (!prop) {
        errors[idx] = 'empty';
        return;
      }
      const prevIdx = seen.get(prop);
      if (prevIdx !== undefined) {
        errors[idx] = 'duplicate';
        errors[prevIdx] = 'duplicate';
      } else {
        seen.set(prop, idx);
      }
    });
    return errors;
  }, [columns, options.columns]);

  const hasErrors = Object.keys(columnErrors).length > 0;
  useEffect(() => {
    onValidationChange?.(!hasErrors);
  }, [hasErrors, onValidationChange]);

  const updateColumn = (colName: string, defaultProp: string, defaultKind: string, patch: { kind?: string; property?: string }) => {
    const prev = options.columns?.[colName] ?? { property: defaultProp, kind: defaultKind };
    onChange({
      ...options,
      columns: {
        ...options.columns,
        [colName]: { ...prev, ...patch },
      },
    });
  };

  return (
    <div className="io-panel" data-testid="io-import-csv-panel">
      <div className="io-panel__head">
        <span>{t('settingsIoCsvPanelTitle')}</span>
        {analysis ? (
          <span className="voice-meta">
            {t('settingsIoCsvStats', {
              rows: tp('countRows', analysis.rowCount),
              cols: tp('countColumns', analysis.columns.length),
            })}
          </span>
        ) : null}
      </div>

      {analyzing && !analysis ? (
        <div className="io-oauth__status" role="status">
          <Spinner size={14} />
          <span>{t('settingsIoCsvAnalyzing')}</span>
        </div>
      ) : null}

      {error ? (
        <div
          className="io-result-banner io-result-banner--error"
          data-testid="io-import-csv-error"
          role="alert"
        >
          <span>{error}</span>
        </div>
      ) : null}

      {analysis ? (
        <>
          <div className="io-option-row">
            <span className="settings-sync-label">{t('settingsIoCsvModeLabel')}</span>
            <SegmentedControl<'pages' | 'table'>
              role="radiogroup"
              ariaLabel={t('settingsIoCsvModeLabel')}
              data-testid="io-import-csv-mode"
              testIdPrefix="io-import-csv-mode"
              value={mode}
              onChange={(nextMode) => onChange({ ...options, mode: nextMode })}
              options={[
                { value: 'pages', label: t('settingsIoCsvModePages') },
                { value: 'table', label: t('settingsIoCsvModeTable') },
              ]}
            />
          </div>

          <div className="io-grid-2">
            <label className="settings-sync-field" htmlFor="io-csv-sep">
              <span className="settings-sync-label">{t('settingsIoCsvSeparatorLabel')}</span>
              <select
                id="io-csv-sep"
                className="b-field"
                data-testid="io-import-csv-separator-select"
                value={options.separator ?? ''}
                onChange={(e) => onChange({ ...options, separator: e.target.value || undefined })}
              >
                <option value="">{t('settingsIoCsvAuto')}</option>
                <option value=",">,</option>
                <option value=";">;</option>
                <option value={'\t'}>{t('settingsIoCsvSeparatorTab')}</option>
                <option value="|">|</option>
              </select>
            </label>

            <label className="settings-sync-field" htmlFor="io-csv-enc">
              <span className="settings-sync-label">{t('settingsIoCsvEncodingLabel')}</span>
              <select
                id="io-csv-enc"
                className="b-field"
                data-testid="io-import-csv-encoding-select"
                value={options.encoding ?? ''}
                onChange={(e) => onChange({ ...options, encoding: e.target.value || undefined })}
              >
                <option value="">
                  {t('settingsIoCsvAuto')} ({analysis.encoding || 'UTF-8'})
                </option>
                <option value="UTF-8">UTF-8</option>
                <option value="Windows-1250">Windows-1250</option>
                <option value="ISO-8859-2">ISO-8859-2</option>
                <option value="UTF-16">UTF-16</option>
              </select>
            </label>
          </div>

          <div className="io-toggle-row">
            <span className="settings-field-title">{t('settingsIoCsvHeaderLabel')}</span>
            <button
              type="button"
              role="switch"
              aria-checked={options.header ?? analysis.header}
              aria-label={t('settingsIoCsvHeaderLabel')}
              className={`b-switch${(options.header ?? analysis.header) ? ' b-switch--on' : ''}`}
              data-testid="io-import-csv-header-toggle"
              onClick={() =>
                onChange({ ...options, header: !(options.header ?? analysis.header) })
              }
            >
              <span className="b-switch__track" aria-hidden="true">
                <span className="b-switch__thumb" />
              </span>
            </button>
          </div>

          {mode === 'pages' ? (
            <>
              <div className="io-grid-2">
                <label className="settings-sync-field" htmlFor="io-csv-title-col">
                  <span className="settings-sync-label">{t('settingsIoCsvTitleColumnLabel')}</span>
                  <select
                    id="io-csv-title-col"
                    className="b-field"
                    disabled={Boolean(options.titleTemplate?.trim())}
                    data-testid="io-import-csv-title-column-select"
                    value={options.titleColumn ?? analysis.titleColumn}
                    onChange={(e) => onChange({ ...options, titleColumn: e.target.value })}
                  >
                    {columns.map((c) => (
                      <option key={c.name} value={c.name}>
                        {c.name}
                      </option>
                    ))}
                  </select>
                  {options.titleTemplate?.trim() ? (
                    <span className="voice-meta">{t('settingsIoCsvTitleTemplateHint')}</span>
                  ) : null}
                </label>

                <label className="settings-sync-field" htmlFor="io-csv-title-tpl">
                  <span className="settings-sync-label">{t('settingsIoCsvTitleTemplateLabel')}</span>
                  <input
                    id="io-csv-title-tpl"
                    type="text"
                    className="b-field voice-meta"
                    data-testid="io-import-csv-title-template-input"
                    placeholder="{{Title}}"
                    value={options.titleTemplate ?? ''}
                    onChange={(e) => onChange({ ...options, titleTemplate: e.target.value })}
                  />
                  <div className="io-chip-bar">
                    {columns.slice(0, 6).map((c) => (
                      <Chip
                        key={c.name}
                        kind="neutral"
                        onClick={() =>
                          onChange({
                            ...options,
                            titleTemplate: `${options.titleTemplate ?? ''}{{${c.name}}}`,
                          })
                        }
                      >
                        <span className="voice-meta">{`{{${c.name}}}`}</span>
                      </Chip>
                    ))}
                  </div>
                </label>
              </div>

              <div className="io-grid-2">
                <label className="settings-sync-field" htmlFor="io-csv-body-col">
                  <span className="settings-sync-label">{t('settingsIoCsvBodyColumnLabel')}</span>
                  <select
                    id="io-csv-body-col"
                    className="b-field"
                    data-testid="io-import-csv-body-column-select"
                    value={options.bodyColumn ?? analysis.bodyColumn}
                    onChange={(e) => onChange({ ...options, bodyColumn: e.target.value })}
                  >
                    <option value="">{t('settingsIoCsvNone')}</option>
                    {columns.map((c) => (
                      <option key={c.name} value={c.name}>
                        {c.name}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="settings-sync-field" htmlFor="io-csv-folder-tpl">
                  <span className="settings-sync-label">
                    {t('settingsIoCsvFolderTemplateLabel')}
                  </span>
                  <input
                    id="io-csv-folder-tpl"
                    type="text"
                    className="b-field voice-meta"
                    data-testid="io-import-csv-folder-template-input"
                    placeholder="CRM/{{Status}}"
                    value={options.folderTemplate ?? ''}
                    onChange={(e) => onChange({ ...options, folderTemplate: e.target.value })}
                  />
                </label>
              </div>
            </>
          ) : null}

          <div className="io-toggle-row">
            <div>
              <div className="settings-field-title">{t('settingsIoCsvBaseLabel')}</div>
              <div className="settings-field-desc">{t('settingsIoCsvBaseDesc')}</div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={options.base ?? false}
              aria-label={t('settingsIoCsvBaseLabel')}
              className={`b-switch${(options.base ?? false) ? ' b-switch--on' : ''}`}
              data-testid="io-import-csv-base-toggle"
              onClick={() => onChange({ ...options, base: !(options.base ?? false) })}
            >
              <span className="b-switch__track" aria-hidden="true">
                <span className="b-switch__thumb" />
              </span>
            </button>
          </div>

          <div className="settings-sync-field">
            <span className="settings-sync-label">{t('settingsIoCsvColumnsTitle')}</span>
            <div className="io-table-wrap">
              <table
                className="io-table io-table--mapping"
                data-testid="io-import-csv-mapping-table"
              >
                <thead>
                  <tr>
                    <th scope="col">{t('settingsIoCsvColHeader')}</th>
                    <th scope="col">{t('settingsIoCsvColDetected')}</th>
                    <th scope="col">{t('settingsIoCsvColType')}</th>
                    <th scope="col">{t('settingsIoCsvColKey')}</th>
                  </tr>
                </thead>
                <tbody>
                  {columns.map((col, idx) => {
                    const ov = options.columns?.[col.name];
                    const kind = ov?.kind ?? col.kind;
                    const prop = ov?.property ?? col.property;
                    const skipped = kind === 'skip';
                    const err = columnErrors[idx];
                    const badgeKind =
                      col.inferred === 'date' ||
                      col.inferred === 'number' ||
                      col.inferred === 'checkbox' ||
                      col.inferred === 'link'
                        ? 'info'
                        : 'neutral';

                    return (
                      <tr
                        key={col.name}
                        data-skipped={skipped ? 'true' : undefined}
                        data-testid={`io-import-csv-col-row-${idx}`}
                      >
                        <td data-label={t('settingsIoCsvColHeader')}>{col.name}</td>
                        <td data-label={t('settingsIoCsvColDetected')}>
                          <Badge kind={badgeKind}>{col.inferred}</Badge>
                        </td>
                        <td data-label={t('settingsIoCsvColType')}>
                          <select
                            className="b-field"
                            data-testid={`io-import-csv-col-type-${idx}`}
                            value={kind}
                            onChange={(e) =>
                              updateColumn(col.name, col.property, col.kind, {
                                kind: e.target.value,
                              })
                            }
                          >
                            {COLUMN_TYPES.map((ct) => (
                              <option key={ct.value} value={ct.value}>
                                {t(ct.key)}
                              </option>
                            ))}
                          </select>
                        </td>
                        <td data-label={t('settingsIoCsvColKey')}>
                          <input
                            type="text"
                            className="b-field voice-meta"
                            disabled={skipped}
                            aria-invalid={err ? 'true' : undefined}
                            data-testid={`io-import-csv-col-key-${idx}`}
                            value={prop}
                            onChange={(e) =>
                              updateColumn(col.name, col.property, col.kind, {
                                property: e.target.value,
                              })
                            }
                          />
                          {err === 'duplicate' ? (
                            <div className="b-field-error">{t('settingsIoCsvKeyDuplicate')}</div>
                          ) : err === 'empty' ? (
                            <div className="b-field-error">{t('settingsIoCsvKeyEmpty')}</div>
                          ) : null}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </div>

          <div className="settings-sync-field">
            <div className="io-panel__head">
              <span>{t('settingsIoCsvPreviewTitle')}</span>
              <span className="voice-meta">
                {tp('settingsIoCsvPreviewCaption', analysis.rowCount, { shown: Math.min(8, analysis.rows.length) })}
              </span>
            </div>
            <div className="io-table-wrap" aria-busy={analyzing ? 'true' : undefined}>
              <table
                className="io-table io-table--preview"
                data-testid="io-import-csv-preview-table"
              >
                <thead>
                  <tr>
                    {columns.map((c) => (
                      <th key={c.name} scope="col">
                        {c.name}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {analysis.rows.slice(0, 8).map((row, rIdx) => (
                    <tr key={rIdx}>
                      {columns.map((c, cIdx) => {
                        const cell = row[cIdx] ?? '';
                        return (
                          <td key={c.name} title={cell || undefined}>
                            {cell || '—'}
                          </td>
                        );
                      })}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        </>
      ) : null}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Dry-Run Import Preview Panel (`io-import-preview`)
// ---------------------------------------------------------------------------

export interface ImportPreviewPanelProps {
  preview: ImportRunResult;
  committing: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ImportPreviewPanel({
  preview,
  committing,
  onConfirm,
  onCancel,
}: ImportPreviewPanelProps) {
  const { t } = useI18n();
  const headingRef = useRef<HTMLDivElement | null>(null);
  const samplePaths = preview.samplePaths ?? [];
  const totalCount = preview.importedPages + preview.importedAssets;

  useEffect(() => {
    headingRef.current?.focus();
  }, []);

  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
    <div
      className="io-panel"
      data-testid="io-import-preview"
      role="status"
      onKeyDown={(e) => {
        if (e.key === 'Escape' && !committing) {
          onCancel();
        }
      }}
    >
      <div ref={headingRef} tabIndex={-1} className="io-panel__head">
        <span>{t('settingsIoImportPreviewTitle')}</span>
      </div>

      <div className="io-stats">
        <div className="io-stat" data-testid="io-import-preview-pages">
          <span className="io-stat__value">{preview.importedPages}</span>
          <span className="voice-meta">{t('settingsIoImportPreviewPages')}</span>
        </div>
        <div className="io-stat" data-testid="io-import-preview-assets">
          <span className="io-stat__value">{preview.importedAssets}</span>
          <span className="voice-meta">{t('settingsIoImportPreviewAssets')}</span>
        </div>
        <div
          className={`io-stat ${preview.skipped > 0 ? 'io-stat--warn' : ''}`}
          data-testid="io-import-preview-skipped"
        >
          <span className="io-stat__value">{preview.skipped}</span>
          <span className="voice-meta">{t('settingsIoImportPreviewSkipped')}</span>
        </div>
      </div>

      {totalCount === 0 ? (
        <EmptyState message={t('settingsIoImportPreviewEmpty')} />
      ) : samplePaths.length > 0 ? (
        <div className="settings-sync-field" data-testid="io-import-preview-paths">
          <span className="settings-sync-label">{t('settingsIoImportPreviewPaths')}</span>
          <ul className="io-preview-paths">
            {samplePaths.slice(0, 5).map((p) => (
              <li key={p}>
                <code className="inline-code io-result-path">{p}</code>
              </li>
            ))}
          </ul>
          {totalCount > 5 ? (
            <span className="voice-meta">
              {t('settingsIoImportPreviewMore', { count: totalCount - 5 })}
            </span>
          ) : null}
        </div>
      ) : null}

      {preview.warnings.length > 0 ? (
        <div className="io-warnings-box" data-testid="io-import-preview-warnings">
          <div className="io-warnings-box__title">
            {t('settingsIoImportWarningsTitle', { count: preview.warnings.length })}
          </div>
          <ul className="io-warnings-list">
            {preview.warnings.slice(0, 6).map((w, i) => (
              <li key={`${i}-${w}`}>{w}</li>
            ))}
          </ul>
        </div>
      ) : null}

      <div className="io-panel__footer">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={committing}
          data-testid="io-import-preview-cancel-btn"
          onClick={onCancel}
        >
          {t('settingsIoImportPreviewCancelBtn')}
        </Button>
        <Button
          type="button"
          variant="primary"
          size="sm"
          loading={committing}
          disabled={totalCount === 0}
          data-testid="io-import-confirm-btn"
          onClick={onConfirm}
        >
          {t('settingsIoImportConfirmBtn')}
        </Button>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// WASM Browser File Dropzone (`io-import-dropzone`)
// ---------------------------------------------------------------------------

export interface WasmImportDropzoneProps {
  extensions: string[];
  files: Array<IoMemoryFileDto & { size: number }>;
  onChange: (next: Array<IoMemoryFileDto & { size: number }>) => void;
  disabled?: boolean;
}

async function readFileAsBase64(file: File): Promise<string> {
  if (typeof file.arrayBuffer === 'function') {
    const buf = await file.arrayBuffer();
    const bytes = new Uint8Array(buf);
    let binary = '';
    const chunk = 0x8000;
    for (let i = 0; i < bytes.length; i += chunk) {
      binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
    }
    return btoa(binary);
  }
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error('Failed to read file'));
    reader.onload = () => {
      const result = typeof reader.result === 'string' ? reader.result : '';
      const comma = result.indexOf(',');
      resolve(comma >= 0 ? result.slice(comma + 1) : '');
    };
    reader.readAsDataURL(file);
  });
}

export function WasmImportDropzone({
  extensions,
  files,
  onChange,
  disabled = false,
}: WasmImportDropzoneProps) {
  const { t, tp } = useI18n();
  const inputRef = useRef<HTMLInputElement | null>(null);
  const [dragging, setDragging] = useState(false);
  const [rejectedCount, setRejectedCount] = useState(0);

  const normalizedExts = extensions
    .map((e) => e.replace(/^\*/, '').toLowerCase())
    .filter((e) => e.startsWith('.'));

  const ingestFileList = async (list: FileList | File[]) => {
    const incoming = Array.from(list);
    let rejected = 0;
    const accepted: Array<IoMemoryFileDto & { size: number }> = [];
    for (const f of incoming) {
      const lower = f.name.toLowerCase();
      if (normalizedExts.length > 0 && !normalizedExts.some((ext) => lower.endsWith(ext))) {
        rejected += 1;
        continue;
      }
      try {
        const b64 = await readFileAsBase64(f);
        const rel = (f as File & { webkitRelativePath?: string }).webkitRelativePath || f.name;
        accepted.push({ path: rel, contentBase64: b64, size: f.size });
      } catch {
        rejected += 1;
      }
    }
    setRejectedCount(rejected);
    if (accepted.length > 0) {
      onChange([...files, ...accepted]);
    }
  };

  const handleDrop = (e: DragEvent<HTMLButtonElement>) => {
    e.preventDefault();
    setDragging(false);
    if (disabled || !e.dataTransfer.files?.length) return;
    void ingestFileList(e.dataTransfer.files);
  };

  return (
    <div className="settings-sync-field">
      <input
        ref={inputRef}
        type="file"
        multiple
        accept={normalizedExts.length > 0 ? normalizedExts.join(',') : undefined}
        style={{ display: 'none' }}
        data-testid="io-import-file-input"
        onChange={(e) => {
          if (e.target.files?.length) {
            void ingestFileList(e.target.files);
          }
          e.target.value = '';
        }}
      />

      {files.length === 0 ? (
        <button
          type="button"
          className="io-dropzone"
          data-drag={dragging ? 'over' : undefined}
          data-testid="io-import-dropzone"
          disabled={disabled}
          onClick={() => inputRef.current?.click()}
          onDragOver={(e) => {
            e.preventDefault();
            setDragging(true);
          }}
          onDragLeave={() => setDragging(false)}
          onDrop={handleDrop}
        >
          <FileUp size={20} aria-hidden="true" />
          <span>{dragging ? t('settingsIoDropzoneOver') : t('settingsIoDropzoneIdle')}</span>
          {extensions.length > 0 ? (
            <div className="io-chip-bar">
              {extensions.slice(0, 6).map((ext) => (
                <Chip key={ext} kind="neutral">
                  <span className="voice-meta">{ext}</span>
                </Chip>
              ))}
            </div>
          ) : null}
        </button>
      ) : (
        <div className="io-panel">
          <ul className="io-file-list" data-testid="io-import-file-list">
            {files.map((f, idx) => (
              <li key={`${f.path}-${idx}`}>
                <span>{f.path}</span>
                <span className="voice-meta">{Math.max(1, Math.round(f.size / 1024))} KB</span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={t('settingsIoDropzoneRemove', { name: f.path })}
                  icon={<Trash2 size={13} />}
                  data-testid={`io-import-file-remove-${idx}`}
                  onClick={() => onChange(files.filter((_, i) => i !== idx))}
                />
              </li>
            ))}
          </ul>
          <div>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={disabled}
              onClick={() => inputRef.current?.click()}
            >
              {t('settingsIoDropzoneAddMore')}
            </Button>
          </div>
        </div>
      )}

      {rejectedCount > 0 ? (
        <div className="io-banner--warning" role="status">
          <AlertTriangle size={14} aria-hidden="true" />
          <span>{tp('settingsIoDropzoneRejected', rejectedCount)}</span>
        </div>
      ) : null}
    </div>
  );
}
