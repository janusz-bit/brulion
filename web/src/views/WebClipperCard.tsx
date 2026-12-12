import { Check, Copy, Globe, RefreshCw, Scissors } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Badge, Button, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  clipperGetStatus,
  clipperInstallHost,
  clipperPreviewClip,
  type ClipperPreviewResult,
  clipperSaveConfig,
  type ClipperStatusDto,
  clipperUninstallHost,
  DEFAULT_CLIPPER_CONFIG,
  isDesktopTauri,
  type PersistedClipperConfig,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

const CHROME_EXT_ID_RE = /^[a-p]{32}$/;

export function WebClipperCard() {
  const { t } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const desktopNative = isDesktopTauri(platform);

  const [status, setStatus] = useState<ClipperStatusDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [busyBrowserId, setBusyBrowserId] = useState<string | null>(null);
  const [connectingAll, setConnectingAll] = useState(false);
  const [toastMsg, setToastMsg] = useState<string | null>(null);
  const [config, setConfig] = useState<PersistedClipperConfig>({ ...DEFAULT_CLIPPER_CONFIG });
  const [extraIdsInput, setExtraIdsInput] = useState('');
  const [extraIdsError, setExtraIdsError] = useState<string | null>(null);
  const [savedNotice, setSavedNotice] = useState(false);

  const [testUrl, setTestUrl] = useState('');
  const [testingClip, setTestingClip] = useState(false);
  const [testPreview, setTestPreview] = useState<ClipperPreviewResult | null>(null);
  const [testError, setTestError] = useState<string | null>(null);
  const [copiedPreview, setCopiedPreview] = useState(false);

  const saveTimerRef = useRef<number | null>(null);
  const savedNoticeTimerRef = useRef<number | null>(null);
  const hydratedRef = useRef(false);
  const configRef = useRef<PersistedClipperConfig>(config);
  configRef.current = config;

  const loadStatus = async () => {
    if (!desktopNative) return;
    setLoading(true);
    try {
      const res = await clipperGetStatus();
      setStatus(res);
      configRef.current = res.config;
      setConfig(res.config);
      setExtraIdsInput(res.config.extraChromeIds.join(', '));
      hydratedRef.current = true;
    } catch {
      // ignore initial load error
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadStatus();
    return () => {
      if (saveTimerRef.current !== null) {
        window.clearTimeout(saveTimerRef.current);
      }
      if (savedNoticeTimerRef.current !== null) {
        window.clearTimeout(savedNoticeTimerRef.current);
      }
    };
  }, [desktopNative]);

  const scheduleSave = (
    nextCfg: PersistedClipperConfig,
    rawExtraIds: string,
    extraIdsEdited = false,
  ) => {
    if (!desktopNative || !hydratedRef.current) return;
    const parsedIds = rawExtraIds
      .split(',')
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean);
    const badId = parsedIds.find((id) => !CHROME_EXT_ID_RE.test(id));
    let payload: PersistedClipperConfig;
    if (badId) {
      setExtraIdsError(t('settingsClipperExtraIdsInvalid', { id: badId }));
      if (extraIdsEdited) {
        return;
      }
      // Do not let an invalid draft in extraChromeIds block saving other settings;
      // preserve the last valid extraChromeIds until the user fixes the field.
      payload = { ...nextCfg };
    } else {
      setExtraIdsError(null);
      payload = { ...nextCfg, extraChromeIds: parsedIds };
    }
    if (saveTimerRef.current !== null) {
      window.clearTimeout(saveTimerRef.current);
    }
    saveTimerRef.current = window.setTimeout(() => {
      void clipperSaveConfig(payload)
        .then(() => {
          setSavedNotice(true);
          if (savedNoticeTimerRef.current !== null) {
            window.clearTimeout(savedNoticeTimerRef.current);
          }
          savedNoticeTimerRef.current = window.setTimeout(() => setSavedNotice(false), 2000);
        })
        .catch((err) => {
          setTestError(err instanceof Error ? err.message : String(err));
        });
    }, 400);
  };

  const updateConfig = (patch: Partial<PersistedClipperConfig>) => {
    const next = { ...configRef.current, ...patch };
    configRef.current = next;
    setConfig(next);
    scheduleSave(next, extraIdsInput, false);
  };

  const sortedBrowsers = [...(status?.browsers ?? [])].sort((a, b) => {
    const rank = (x: typeof a) => (x.connected ? 0 : x.detected ? 1 : 2);
    return rank(a) - rank(b);
  });

  const detectedDisconnected = sortedBrowsers.filter((b) => b.detected && !b.connected);

  const handleToggleBrowser = async (browserId: string, connected: boolean) => {
    setBusyBrowserId(browserId);
    setToastMsg(null);
    try {
      const next = connected
        ? await clipperUninstallHost([browserId])
        : await clipperInstallHost([browserId], config.extraChromeIds);
      setStatus(next);
    } catch (err) {
      setTestError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyBrowserId(null);
    }
  };

  const handleConnectAll = async () => {
    if (detectedDisconnected.length === 0) return;
    setConnectingAll(true);
    setToastMsg(null);
    try {
      const ids = detectedDisconnected.map((b) => b.id);
      const next = await clipperInstallHost(ids, config.extraChromeIds);
      setStatus(next);
      setToastMsg(t('settingsClipperConnectedToast', { count: ids.length }));
    } catch (err) {
      setTestError(err instanceof Error ? err.message : String(err));
    } finally {
      setConnectingAll(false);
    }
  };

  const handleRunTestClip = async () => {
    if (!testUrl.trim() || testingClip) return;
    setTestingClip(true);
    setTestError(null);
    setTestPreview(null);
    try {
      const res = await clipperPreviewClip({
        url: testUrl.trim(),
        config,
      });
      setTestPreview(res);
    } catch (err) {
      setTestError(
        t('settingsClipperTestError', {
          reason: err instanceof Error ? err.message : String(err),
        }),
      );
    } finally {
      setTestingClip(false);
    }
  };

  const copyMarkdown = async () => {
    if (!testPreview) return;
    try {
      await navigator.clipboard.writeText(testPreview.markdown);
      setCopiedPreview(true);
      window.setTimeout(() => setCopiedPreview(false), 2000);
    } catch {
      // clipboard unavailable
    }
  };

  return (
    <div className="io-card" data-testid="web-clipper-card">
      <div className="io-card__header">
        <div className="settings-field-title io-card__title">
          <Scissors size={16} aria-hidden="true" />
          <span>{t('settingsClipperTitle')}</span>
        </div>
        <div className="settings-field-desc">{t('settingsClipperDesc')}</div>
      </div>

      {!desktopNative ? (
        <div className="settings-field-desc" data-testid="clipper-desktop-only-notice">
          {t('settingsClipperDesktopOnly')}
        </div>
      ) : (
        <div className="settings-sync-form">
          <div className="io-panel__head">
            <span>{t('settingsClipperBrowsersTitle')}</span>
            <div className="io-chip-bar">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                loading={connectingAll}
                disabled={detectedDisconnected.length === 0 || loading}
                data-testid="clipper-connect-all-btn"
                onClick={() => void handleConnectAll()}
              >
                {t('settingsClipperConnectAllBtn')}
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                aria-label={t('settingsClipperRescanBtn')}
                icon={<RefreshCw size={14} />}
                loading={loading}
                data-testid="clipper-rescan-btn"
                onClick={() => void loadStatus()}
              />
            </div>
          </div>

          {toastMsg ? (
            <div className="io-result-banner io-result-banner--ok" role="status">
              <span>{toastMsg}</span>
            </div>
          ) : null}

          <ul
            className="clipper-browsers"
            aria-busy={loading ? 'true' : undefined}
            data-testid="clipper-browser-list"
          >
            {sortedBrowsers.map((b) => (
              <li
                key={b.id}
                className="clipper-browser"
                data-installed={b.detected || b.connected ? 'true' : 'false'}
                data-testid={`clipper-browser-row-${b.id}`}
              >
                <Globe size={15} aria-hidden="true" />
                <span className="clipper-browser__name">{b.name}</span>
                <span data-testid={`clipper-browser-status-${b.id}`}>
                  {b.error ? (
                    <Badge kind="danger" title={b.error}>
                      {t('settingsClipperStatusError')}
                    </Badge>
                  ) : b.connected ? (
                    <Badge kind="success">{t('settingsClipperStatusConnected')}</Badge>
                  ) : b.detected ? (
                    <Badge kind="info">{t('settingsClipperStatusDetected')}</Badge>
                  ) : (
                    <Badge kind="neutral">{t('settingsClipperStatusMissing')}</Badge>
                  )}
                </span>
                {b.detected || b.connected ? (
                  <Button
                    type="button"
                    variant={b.connected ? 'ghost' : 'secondary'}
                    size="sm"
                    className={b.connected ? 'clipper-browser__disconnect' : undefined}
                    loading={busyBrowserId === b.id}
                    data-testid={`clipper-browser-toggle-${b.id}`}
                    onClick={() => void handleToggleBrowser(b.id, b.connected)}
                  >
                    {b.connected
                      ? t('settingsClipperDisconnectBtn')
                      : t('settingsClipperConnectBtn')}
                  </Button>
                ) : null}
              </li>
            ))}
          </ul>

          <div className="sheet-divider" />

          <div className="io-panel__head">
            <span>{t('settingsClipperDefaultsTitle')}</span>
            {savedNotice ? (
              <span className="voice-meta" role="status" data-testid="clipper-saved-status">
                {t('settingsClipperSaved')}
              </span>
            ) : null}
          </div>

          <div className="io-option-row">
            <span className="settings-sync-label">{t('settingsClipperDestinationLabel')}</span>
            <SegmentedControl<'new-page' | 'journal' | 'heading'>
              role="radiogroup"
              ariaLabel={t('settingsClipperDestinationLabel')}
              data-testid="clipper-destination"
              testIdPrefix="clipper-destination"
              value={config.destination}
              onChange={(destination) => updateConfig({ destination })}
              options={[
                { value: 'new-page', label: t('settingsClipperDestNewPage') },
                { value: 'journal', label: t('settingsClipperDestJournal') },
                { value: 'heading', label: t('settingsClipperDestHeading') },
              ]}
            />
          </div>

          <div className="io-grid-2">
            {config.destination === 'heading' ? (
              <label className="settings-sync-field" htmlFor="clipper-heading">
                <span className="settings-sync-label">{t('settingsClipperHeadingLabel')}</span>
                <input
                  id="clipper-heading"
                  type="text"
                  className="b-field"
                  data-testid="clipper-heading-input"
                  placeholder="## Clippings"
                  value={config.heading}
                  onChange={(e) => updateConfig({ heading: e.target.value })}
                />
              </label>
            ) : null}

            <label className="settings-sync-field" htmlFor="clipper-folder">
              <span className="settings-sync-label">{t('settingsClipperFolderLabel')}</span>
              <input
                id="clipper-folder"
                type="text"
                className="b-field"
                data-testid="clipper-folder-input"
                value={config.folder}
                onChange={(e) => updateConfig({ folder: e.target.value })}
              />
            </label>
          </div>

          <div className="io-option-row">
            <span className="settings-sync-label">{t('settingsClipperTemplateLabel')}</span>
            <SegmentedControl<'brulion' | 'obsidian' | 'joplin' | 'link'>
              role="radiogroup"
              ariaLabel={t('settingsClipperTemplateLabel')}
              data-testid="clipper-template"
              testIdPrefix="clipper-template"
              value={config.template}
              onChange={(template) => updateConfig({ template })}
              options={[
                { value: 'brulion', label: t('settingsClipperTemplateBrulion') },
                { value: 'obsidian', label: t('settingsClipperTemplateObsidian') },
                { value: 'joplin', label: t('settingsClipperTemplateJoplin') },
                { value: 'link', label: t('settingsClipperTemplateLink') },
              ]}
            />
          </div>

          <div className="io-toggle-row">
            <div>
              <div className="settings-field-title">{t('settingsClipperImagesLabel')}</div>
              <div className="settings-field-desc">{t('settingsClipperImagesDesc')}</div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={config.template === 'link' ? false : config.downloadImages}
              aria-label={t('settingsClipperImagesLabel')}
              disabled={config.template === 'link'}
              className={`b-switch${(config.template === 'link' ? false : config.downloadImages) ? ' b-switch--on' : ''}`}
              data-testid="clipper-images-toggle"
              onClick={() => updateConfig({ downloadImages: !config.downloadImages })}
            >
              <span className="b-switch__track" aria-hidden="true">
                <span className="b-switch__thumb" />
              </span>
            </button>
          </div>

          <label className="settings-sync-field" htmlFor="clipper-extra-ids">
            <span className="settings-sync-label">{t('settingsClipperExtraIdsLabel')}</span>
            <input
              id="clipper-extra-ids"
              type="text"
              className="b-field voice-meta"
              aria-invalid={extraIdsError ? 'true' : undefined}
              data-testid="clipper-extra-ids-input"
              placeholder="calcbkckojhmdfecpcohaangneahmkgg"
              value={extraIdsInput}
              onChange={(e) => {
                const val = e.target.value;
                setExtraIdsInput(val);
                scheduleSave(configRef.current, val, true);
              }}
            />
            {extraIdsError ? (
              <span className="b-field-error" role="alert">
                {extraIdsError}
              </span>
            ) : (
              <span className="voice-meta">{t('settingsClipperExtraIdsHint')}</span>
            )}
          </label>

          <div className="sheet-divider" />

          <div className="io-panel__head">
            <span>{t('settingsClipperTestTitle')}</span>
          </div>

          <div className="settings-sync-field">
            <label className="settings-sync-label" htmlFor="clipper-test-url">
              {t('settingsClipperTestUrlLabel')}
            </label>
            <div className="settings-sync-input-row">
              <input
                id="clipper-test-url"
                type="url"
                className="b-field voice-meta"
                data-testid="clipper-test-url-input"
                placeholder="https://example.org/article"
                value={testUrl}
                onChange={(e) => setTestUrl(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    void handleRunTestClip();
                  }
                }}
              />
              <Button
                type="button"
                variant="primary"
                size="sm"
                loading={testingClip}
                disabled={!testUrl.trim()}
                data-testid="clipper-test-run-btn"
                onClick={() => void handleRunTestClip()}
              >
                {t('settingsClipperTestRunBtn')}
              </Button>
            </div>
            <span className="voice-meta">{t('settingsClipperTestHint')}</span>
          </div>

          {testError ? (
            <div
              className="io-result-banner io-result-banner--error"
              data-testid="clipper-test-error"
              role="alert"
            >
              <span>{testError}</span>
            </div>
          ) : null}

          {testPreview ? (
            <div className="io-panel" data-testid="clipper-test-preview">
              <div className="io-panel__head">
                <div className="io-chip-bar">
                  <Badge kind="info">{t('settingsClipperTestDryRun')}</Badge>
                  <span className="voice-meta" data-testid="clipper-test-path">
                    {t('settingsClipperTestPath', { path: testPreview.targetPath })}
                  </span>
                </div>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  icon={copiedPreview ? <Check size={13} /> : <Copy size={13} />}
                  data-testid="clipper-test-copy-btn"
                  onClick={() => void copyMarkdown()}
                >
                  {copiedPreview ? t('settingsIoOauthCopied') : t('settingsClipperTestCopyBtn')}
                </Button>
              </div>
              <pre className="clipper-test__code">{testPreview.markdown}</pre>
            </div>
          ) : null}
        </div>
      )}
    </div>
  );
}
