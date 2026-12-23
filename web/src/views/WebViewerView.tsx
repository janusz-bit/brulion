import { AlertCircle, ArrowLeft, ArrowRight, BookmarkPlus, ExternalLink, Globe, RotateCw } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, openExternalUrl } from '@/rpc';
import { createNewPage } from '@/rpc/createNewPage';
import { useAppStore } from '@/store/appStore';

export type WebViewerUrlCheck =
  | { ok: true; url: string }
  | { ok: false; reason: 'empty' | 'scheme' | 'invalid' };

export function inspectWebViewerUrl(raw: string): WebViewerUrlCheck {
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false, reason: 'empty' };
  const hasExplicitScheme =
    /^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed) && !/^[a-zA-Z0-9.-]+:\d+(?:\/|$)/.test(trimmed);
  const candidate = hasExplicitScheme ? trimmed : `https://${trimmed}`;
  try {
    const parsed = new URL(candidate);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return { ok: false, reason: 'scheme' };
    }
    return { ok: true, url: parsed.toString() };
  } catch {
    if (hasExplicitScheme && !/^https?:/i.test(trimmed)) {
      return { ok: false, reason: 'scheme' };
    }
    return { ok: false, reason: 'invalid' };
  }
}

export function normalizeWebViewerUrl(raw: string): string {
  const checked = inspectWebViewerUrl(raw);
  return checked.ok ? checked.url : '';
}

function escapeYamlDoubleQuoted(value: string): string {
  return value
    .replace(/\\/g, '\\\\')
    .replace(/"/g, '\\"')
    .replace(/\r?\n/g, ' ');
}

export function WebViewerView() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const openPage = useAppStore((s) => s.openPage);
  const pushToast = useAppStore((s) => s.pushToast);
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);

  const rawInitialUrl = tabs.find((tb) => tb.id === activeTabId)?.target.url ?? '';
  const initialCheck = inspectWebViewerUrl(rawInitialUrl);
  const initialUrl = initialCheck.ok ? initialCheck.url : '';
  const initialErrorReason =
    !initialCheck.ok && initialCheck.reason !== 'empty' ? initialCheck.reason : null;
  const [inputUrl, setInputUrl] = useState(initialUrl || rawInitialUrl.trim());
  const [history, setHistory] = useState<string[]>(initialUrl ? [initialUrl] : []);
  const [historyIdx, setHistoryIdx] = useState(initialUrl ? 0 : -1);
  const [urlErrorReason, setUrlErrorReason] = useState<'scheme' | 'invalid' | null>(
    initialErrorReason,
  );
  const [reloadKey, setReloadKey] = useState(0);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setInputUrl(initialUrl || rawInitialUrl.trim());
    setHistory(initialUrl ? [initialUrl] : []);
    setHistoryIdx(initialUrl ? 0 : -1);
    setUrlErrorReason(initialErrorReason);
  }, [initialUrl, initialErrorReason, rawInitialUrl]);

  const currentUrl = historyIdx >= 0 ? (history[historyIdx] ?? '') : '';

  const navigateUrl = (raw: string) => {
    const checked = inspectWebViewerUrl(raw);
    if (!checked.ok) {
      setUrlErrorReason(checked.reason === 'empty' ? null : checked.reason);
      return;
    }
    setUrlErrorReason(null);
    const trimmedHist = history.slice(0, historyIdx + 1);
    trimmedHist.push(checked.url);
    setHistory(trimmedHist);
    setHistoryIdx(trimmedHist.length - 1);
    setInputUrl(checked.url);
  };

  const urlErrorText =
    urlErrorReason === 'scheme'
      ? t('webViewerUnsupportedScheme')
      : urlErrorReason === 'invalid'
        ? t('webViewerInvalidUrl')
        : null;

  const handleSaveToVault = async () => {
    if (!client || !currentUrl) return;
    setSaving(true);
    try {
      let host = 'Web Clipping';
      try {
        host = new URL(currentUrl).hostname.replace(/^www\./, '');
      } catch {
        // fallback host title
      }
      const created = await createNewPage(client, `Clip — ${host}`);
      const escapedSource = escapeYamlDoubleQuoted(currentUrl);
      await client.call('page.write', {
        pageId: created.id,
        content: `---\nsource: "${escapedSource}"\ntags:\n  - web-clipping\n---\n# ${host}\n\nSource: [${currentUrl}](${currentUrl})\n`,
      });
      await openPage(created.id);
    } catch (err) {
      pushToast({
        id: `web-viewer-save-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="view-container view-container--wide web-viewer-view" data-testid="web-viewer-view">
      <header className="web-viewer-bar">
        <div className="web-viewer-bar__nav">
          <Button
            variant="icon"
            aria-label={t('back')}
            disabled={historyIdx <= 0}
            icon={<ArrowLeft size={15} />}
            onClick={() => {
              const next = Math.max(0, historyIdx - 1);
              setHistoryIdx(next);
              setInputUrl(history[next] ?? '');
              setUrlErrorReason(null);
            }}
          />
          <Button
            variant="icon"
            aria-label={t('forward')}
            disabled={historyIdx < 0 || historyIdx >= history.length - 1}
            icon={<ArrowRight size={15} />}
            onClick={() => {
              const next = Math.min(history.length - 1, historyIdx + 1);
              setHistoryIdx(next);
              setInputUrl(history[next] ?? '');
              setUrlErrorReason(null);
            }}
          />
          <Button
            variant="icon"
            aria-label={t('webViewerReload')}
            disabled={!currentUrl}
            icon={<RotateCw size={15} />}
            onClick={() => setReloadKey((k) => k + 1)}
          />
        </div>

        <form
          className="web-viewer-bar__form"
          onSubmit={(e) => {
            e.preventDefault();
            navigateUrl(inputUrl);
          }}
        >
          <Globe size={14} className="web-viewer-bar__icon" aria-hidden="true" />
          <input
            type="text"
            className="web-viewer-bar__input"
            placeholder="https://obsidian.md"
            value={inputUrl}
            aria-invalid={urlErrorText !== null || undefined}
            aria-describedby={urlErrorText !== null ? 'web-viewer-error' : undefined}
            onChange={(e) => {
              setInputUrl(e.target.value);
              if (urlErrorReason !== null) setUrlErrorReason(null);
            }}
          />
          <Button type="submit" variant="secondary" size="sm">
            {t('webViewerGo')}
          </Button>
        </form>

        <div className="web-viewer-bar__actions">
          <Button
            variant="primary"
            size="sm"
            loading={saving}
            disabled={!currentUrl}
            icon={<BookmarkPlus size={14} />}
            onClick={() => void handleSaveToVault()}
          >
            {t('webViewerSaveVault')}
          </Button>
          {currentUrl ? (
            <Button
              type="button"
              variant="icon"
              size="sm"
              className="web-viewer-bar__ext"
              aria-label={t('webViewerOpenExternal')}
              title={t('webViewerOpenExternal')}
              icon={<ExternalLink size={14} />}
              onClick={() => void openExternalUrl(currentUrl)}
            />
          ) : null}
        </div>
      </header>

      {urlErrorText ? (
        <div
          id="web-viewer-error"
          className="web-viewer-error"
          role="alert"
          data-testid="web-viewer-error"
        >
          <AlertCircle size={15} style={{ flexShrink: 0 }} aria-hidden="true" />
          <span>{urlErrorText}</span>
        </div>
      ) : null}

      <div className="web-viewer-stage">
        {currentUrl ? (
          <iframe
            key={`${currentUrl}-${reloadKey}`}
            src={currentUrl}
            title={currentUrl}
            sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
            referrerPolicy="no-referrer"
            className="web-viewer-iframe"
          />
        ) : (
          <div className="pdf-placeholder">
            <Globe size={36} aria-hidden="true" />
            <p className="voice-reading">{t('webViewerEmptyHint')}</p>
          </div>
        )}
      </div>
    </div>
  );
}
