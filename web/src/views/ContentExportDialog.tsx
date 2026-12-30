import {
  Download,
  ExternalLink,
  FileCode,
  FileJson,
  FileText,
  FolderOpen,
  Globe,
  X,
} from 'lucide-react';
import { type KeyboardEvent, useEffect, useRef, useState } from 'react';
import { Button, Chip, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  ioRunExport,
  isDesktopTauri,
  isTauriRuntime,
  openExternalPath,
  pickVaultDirectory,
} from '@/rpc';
import {
  ContributionIcon,
  contributionKey,
  useContributionRunner,
  useSlotItems,
} from '@/shell/ShellContributionItems';
import { useAppStore } from '@/store/appStore';
import type { ExtensionContributionDto } from '@/rpc';
import {
  DEFAULT_PAPER_OPTIONS,
  ExportProtectBox,
  PaperOptionsPanel,
  type PaperOptionsState,
} from './PaperOptionsPanel';

export type ContentExportFormatId =
  | 'pdf'
  | 'html-single'
  | 'markdown'
  | 'docx'
  | 'pandoc'
  | 'json';

export interface ContentExportDialogProps {
  open: boolean;
  pageId: string;
  pageTitle: string;
  onClose: () => void;
}

const STORAGE_KEY = 'brulion.contentExport.prefs.v1';

interface StoredPrefs {
  format: ContentExportFormatId;
  paper: PaperOptionsState;
  destDir: string;
}

function loadPrefs(): StoredPrefs {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<StoredPrefs>;
      return {
        format: parsed.format ?? 'pdf',
        paper: { ...DEFAULT_PAPER_OPTIONS, ...parsed.paper },
        destDir: typeof parsed.destDir === 'string' ? parsed.destDir : '',
      };
    }
  } catch {
    // ignore storage errors
  }
  return { format: 'pdf', paper: { ...DEFAULT_PAPER_OPTIONS }, destDir: '' };
}

function savePrefs(prefs: StoredPrefs): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // ignore storage errors
  }
}

function triggerBrowserDownload(fileName: string, mimeType: string, contentBase64: string): void {
  const binary = atob(contentBase64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  const blob = new Blob([bytes], { type: mimeType || 'application/octet-stream' });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = fileName;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

const FORMAT_META: Array<{
  id: ContentExportFormatId;
  ext: string;
  labelKey:
    | 'contentExportFormatPdf'
    | 'contentExportFormatHtml'
    | 'contentExportFormatMarkdown'
    | 'contentExportFormatDocx'
    | 'contentExportFormatPandoc'
    | 'contentExportFormatJson';
}> = [
  { id: 'pdf', ext: '.pdf', labelKey: 'contentExportFormatPdf' },
  { id: 'html-single', ext: '.html', labelKey: 'contentExportFormatHtml' },
  { id: 'markdown', ext: '.md', labelKey: 'contentExportFormatMarkdown' },
  { id: 'docx', ext: '.docx', labelKey: 'contentExportFormatDocx' },
  { id: 'pandoc', ext: '.zip', labelKey: 'contentExportFormatPandoc' },
  { id: 'json', ext: '.json', labelKey: 'contentExportFormatJson' },
];

export function ContentExportDialog({
  open,
  pageId,
  pageTitle,
  onClose,
}: ContentExportDialogProps) {
  const { t } = useI18n();
  const exportSinglePage = useAppStore((s) => s.exportSinglePage);
  const client = useAppStore((s) => s.client);
  const shareItems = useSlotItems('share');
  const { busyKey: shareBusyKey, run: runContribution } = useContributionRunner();
  const platform = useAppStore((s) => s.platform);
  const nativeTauri = isTauriRuntime();
  const desktopNative = isDesktopTauri(platform);

  const initial = loadPrefs();
  const [format, setFormat] = useState<ContentExportFormatId>(initial.format);
  const [paper, setPaper] = useState<PaperOptionsState>(initial.paper);
  const [protectHtml, setProtectHtml] = useState(false);
  const [password, setPassword] = useState('');
  const [passwordHint, setPasswordHint] = useState('');
  const [passwordTouched, setPasswordTouched] = useState(false);
  const [destDir, setDestDir] = useState(initial.destDir);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [successPath, setSuccessPath] = useState<string | null>(null);
  const [downloadedName, setDownloadedName] = useState<string | null>(null);

  const errorBannerRef = useRef<HTMLDivElement | null>(null);
  const tileRefs = useRef<Record<string, HTMLButtonElement | null>>({});

  useEffect(() => {
    if (!open) return;
    setError(null);
    setSuccessPath(null);
    setDownloadedName(null);
    setPasswordTouched(false);
    window.setTimeout(() => {
      tileRefs.current[format]?.focus();
    }, 0);
  }, [open, pageId]);

  useEffect(() => {
    savePrefs({ format, paper, destDir });
  }, [format, paper, destDir]);

  const needsPassword = format === 'html-single' && protectHtml && password.trim().length === 0;
  const needsDest = nativeTauri && destDir.trim().length === 0;
  const canRun = !running && !needsPassword && !needsDest;

  const handleBrowseFolder = async () => {
    const picked = await pickVaultDirectory({
      defaultPath: destDir.trim() || undefined,
      title: t('contentExportDestLabel'),
    });
    if (picked) {
      setDestDir(picked);
      setError(null);
    }
  };

  const handleRun = async () => {
    if (running) return;
    if (needsPassword) {
      setPasswordTouched(true);
      return;
    }
    if (needsDest) {
      setError(t('contentExportDestRequired'));
      return;
    }
    setRunning(true);
    setError(null);
    setSuccessPath(null);
    setDownloadedName(null);
    try {
      if (nativeTauri) {
        const exporterId = format === 'markdown' ? 'markdown-zip' : format;
        const res = await ioRunExport({
          exporterId,
          destinationPath: destDir.trim(),
          pageIds: [pageId],
          ...(format === 'pdf'
            ? {
                paperSize: paper.paperSize,
                marginMm: paper.marginMm,
                includeToc: paper.includeToc,
                pageNumbers: paper.pageNumbers,
              }
            : {}),
          ...(format === 'html-single' && protectHtml && password.trim()
            ? {
                password: password.trim(),
                ...(passwordHint.trim() ? { passwordHint: passwordHint.trim() } : {}),
              }
            : {}),
        });
        setSuccessPath(res.outputPath);
      } else {
        const res = await exportSinglePage({
          pageId,
          format,
          ...(format === 'pdf'
            ? {
                paperSize: paper.paperSize,
                marginMm: paper.marginMm,
                includeToc: paper.includeToc,
                pageNumbers: paper.pageNumbers,
              }
            : {}),
          ...(format === 'html-single' && protectHtml && password.trim()
            ? {
                password: password.trim(),
                ...(passwordHint.trim() ? { passwordHint: passwordHint.trim() } : {}),
              }
            : {}),
        });
        if (!res) {
          throw new Error('Export failed');
        }
        triggerBrowserDownload(res.fileName, res.mimeType, res.contentBase64);
        setDownloadedName(res.fileName);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      window.setTimeout(() => errorBannerRef.current?.focus(), 0);
    } finally {
      setRunning(false);
    }
  };

  // An extension's share action takes the page (docs/EXTENSIONS.md "Items of the UI"): its
  // command gets its Markdown as stored and its name, and the dialog closes, exporting nothing.
  const takeShare = async (item: ExtensionContributionDto) => {
    if (!client) return;
    try {
      const page = await client.call('page.read', { pageId });
      await runContribution(item, {
        pagePath: pageId,
        shared: { text: page.content, title: page.title, incoming: false },
      });
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleTileKeyDown = (e: KeyboardEvent<HTMLButtonElement>, idx: number) => {
    const cols = 3;
    let nextIdx = idx;
    if (e.key === 'ArrowRight') nextIdx = (idx + 1) % FORMAT_META.length;
    else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + FORMAT_META.length) % FORMAT_META.length;
    else if (e.key === 'ArrowDown') nextIdx = (idx + cols) % FORMAT_META.length;
    else if (e.key === 'ArrowUp')
      nextIdx = (idx - cols + FORMAT_META.length) % FORMAT_META.length;
    else return;
    e.preventDefault();
    const next = FORMAT_META[nextIdx];
    if (next) {
      setFormat(next.id);
      tileRefs.current[next.id]?.focus();
    }
  };

  const handleDialogKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && canRun) {
      e.preventDefault();
      void handleRun();
    }
  };

  const formatIcon = (id: ContentExportFormatId) => {
    switch (id) {
      case 'html-single':
        return <Globe size={16} aria-hidden="true" />;
      case 'json':
        return <FileJson size={16} aria-hidden="true" />;
      case 'pandoc':
        return <FileCode size={16} aria-hidden="true" />;
      default:
        return <FileText size={16} aria-hidden="true" />;
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => {
        if (!running) onClose();
      }}
      ariaLabel={t('contentExportTitle')}
      className="lifecycle-modal"
    >
      <div role="presentation" data-testid="content-export-dialog" onKeyDown={handleDialogKeyDown}>
      <div className="lifecycle-modal__header">
        <div className="lifecycle-modal__heading">
          <Download size={18} aria-hidden="true" />
          <h2>{t('contentExportTitle')}</h2>
        </div>
        <Button
          variant="icon"
          aria-label={t('close')}
          disabled={running}
          onClick={onClose}
          icon={<X size={16} />}
        />
      </div>

      <div className="lifecycle-modal__body">
        <div className="settings-field-desc">“{pageTitle}”</div>

        <div className="settings-sync-field">
          <span className="settings-sync-label">{t('contentExportFormatLabel')}</span>
          <div
            className="export-formats"
            role="radiogroup"
            aria-label={t('contentExportFormatLabel')}
          >
            {FORMAT_META.map((item, idx) => {
              const selected = format === item.id;
              return (
                <button
                  key={item.id}
                  ref={(el) => {
                    tileRefs.current[item.id] = el;
                  }}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  disabled={running}
                  tabIndex={selected ? 0 : -1}
                  className="export-format"
                  data-testid={`content-export-format-${item.id}`}
                  onClick={() => {
                    setFormat(item.id);
                    setError(null);
                    setSuccessPath(null);
                    setDownloadedName(null);
                  }}
                  onKeyDown={(e) => handleTileKeyDown(e, idx)}
                >
                  {formatIcon(item.id)}
                  <span>{t(item.labelKey)}</span>
                  <span className="voice-meta">{item.ext}</span>
                </button>
              );
            })}
          </div>
        </div>

        {format === 'pdf' ? (
          <PaperOptionsPanel
            value={paper}
            onChange={setPaper}
            testIdPrefix="content-export-paper"
            disabled={running}
          />
        ) : null}

        {format === 'html-single' ? (
          <ExportProtectBox
            enabled={protectHtml}
            password={password}
            hint={passwordHint}
            showPasswordError={passwordTouched && needsPassword}
            disabled={running}
            testIdPrefix="content-export"
            onToggle={(next) => {
              setProtectHtml(next);
              if (!next) {
                setPassword('');
                setPasswordHint('');
                setPasswordTouched(false);
              }
            }}
            onPasswordChange={(val) => {
              setPassword(val);
              setError(null);
            }}
            onHintChange={setPasswordHint}
            onPasswordBlur={() => setPasswordTouched(true)}
          />
        ) : null}

        {nativeTauri ? (
          <div className="settings-sync-field">
            <label className="settings-sync-label" htmlFor="content-export-dest">
              {t('contentExportDestLabel')}
            </label>
            <div className="settings-sync-input-row">
              <input
                id="content-export-dest"
                type="text"
                disabled={running}
                className="b-field voice-meta"
                data-testid="content-export-dest-input"
                placeholder={t('settingsIoExportDestPlaceholder')}
                value={destDir}
                onChange={(e) => {
                  setDestDir(e.target.value);
                  setError(null);
                }}
              />
              {desktopNative ? (
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  disabled={running}
                  icon={<FolderOpen size={14} />}
                  data-testid="content-export-browse-btn"
                  onClick={() => void handleBrowseFolder()}
                >
                  {t('settingsIoBrowseFolderBtn')}
                </Button>
              ) : null}
            </div>
            {needsDest ? (
              <div className="settings-field-desc">{t('contentExportDestRequired')}</div>
            ) : null}
          </div>
        ) : (
          <div className="io-note" data-testid="content-export-download-note">
            <Download size={14} aria-hidden="true" />
            <span>{t('contentExportDownloadNote')}</span>
          </div>
        )}

        {error ? (
          <div
            ref={errorBannerRef}
            tabIndex={-1}
            className="io-result-banner io-result-banner--error"
            data-testid="content-export-error"
            role="alert"
          >
            <span>{error}</span>
          </div>
        ) : null}

        {successPath || downloadedName ? (
          <div
            className="io-result-banner io-result-banner--ok"
            data-testid="content-export-result"
            role="status"
          >
            <div className="io-result-banner__summary">
              <Chip kind="done">
                {successPath
                  ? t('contentExportSuccess', { path: successPath })
                  : t('contentExportDownloaded', { name: downloadedName ?? '' })}
              </Chip>
              {successPath ? <code className="inline-code io-result-path">{successPath}</code> : null}
              {successPath && desktopNative ? (
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<ExternalLink size={14} />}
                  data-testid="content-export-open-btn"
                  onClick={() => void openExternalPath(successPath)}
                >
                  {t('contentExportOpenFolderBtn')}
                </Button>
              ) : null}
            </div>
          </div>
        ) : null}

        {shareItems.length > 0 ? (
          <div
            className="ext-share-actions"
            role="group"
            aria-label={t('extSlotMenuGroup')}
            data-testid="ext-contrib-share"
          >
            {shareItems.map((item) => (
              <Button
                key={contributionKey(item)}
                type="button"
                variant="secondary"
                size="sm"
                icon={<ContributionIcon name={item.icon} size={14} />}
                disabled={running || shareBusyKey !== null}
                loading={shareBusyKey === contributionKey(item)}
                title={t('extSlotItemAria', { title: item.label, name: item.extensionTitle })}
                data-testid={`ext-contrib-share-${item.id}`}
                onClick={() => void takeShare(item)}
              >
                {item.label}
              </Button>
            ))}
          </div>
        ) : null}

        <div className="export-dialog__footer">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={running}
            data-testid="content-export-cancel-btn"
            onClick={onClose}
          >
            {successPath || downloadedName ? t('contentExportDoneBtn') : t('cancel')}
          </Button>
          <Button
            type="button"
            variant="primary"
            size="sm"
            icon={<Download size={14} />}
            loading={running}
            aria-disabled={!canRun ? 'true' : undefined}
            data-testid="content-export-run-btn"
            onClick={() => void handleRun()}
          >
            {nativeTauri ? t('contentExportRunBtn') : t('contentExportDownloadBtn')}
          </Button>
        </div>
      </div>
      </div>
    </Modal>
  );
}
