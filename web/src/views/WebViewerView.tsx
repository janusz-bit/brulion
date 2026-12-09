import { ArrowLeft, ArrowRight, BookmarkPlus, ExternalLink, Globe, RotateCw } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

function normalizeUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  return `https://${trimmed}`;
}

export function WebViewerView() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const openPage = useAppStore((s) => s.openPage);
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);

  const initialUrl = tabs.find((tb) => tb.id === activeTabId)?.target.url ?? '';
  const [inputUrl, setInputUrl] = useState(initialUrl);
  const [history, setHistory] = useState<string[]>(initialUrl ? [initialUrl] : []);
  const [historyIdx, setHistoryIdx] = useState(initialUrl ? 0 : -1);
  const [reloadKey, setReloadKey] = useState(0);
  const [saving, setSaving] = useState(false);

  const currentUrl = historyIdx >= 0 ? (history[historyIdx] ?? '') : '';

  const navigateUrl = (raw: string) => {
    const next = normalizeUrl(raw);
    if (!next) return;
    const trimmedHist = history.slice(0, historyIdx + 1);
    trimmedHist.push(next);
    setHistory(trimmedHist);
    setHistoryIdx(trimmedHist.length - 1);
    setInputUrl(next);
  };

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
      const created = await client.call('page.create', { title: `Clip — ${host}` });
      await client.call('page.write', {
        pageId: created.id,
        content: `---\nsource: "${currentUrl}"\ntags:\n  - web-clipping\n---\n# ${host}\n\nSource: [${currentUrl}](${currentUrl})\n`,
      });
      await openPage(created.id);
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
            onChange={(e) => setInputUrl(e.target.value)}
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
            <a
              href={currentUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="web-viewer-bar__ext"
              title={t('webViewerOpenExternal')}
            >
              <ExternalLink size={14} />
            </a>
          ) : null}
        </div>
      </header>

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
