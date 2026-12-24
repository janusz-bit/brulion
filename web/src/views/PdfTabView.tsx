import { FileText, Quote } from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  loadBrowserParity,
  pdfInspect,
  resolveVaultAssetUrl,
  type AttachmentItem,
  type PdfAnnotationDto,
  type PdfInspectResultDto,
  type PdfOutlineEntryDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { draftSave } from '@/shell/draftFlush';
import { getPdfCiteDraft, setPdfCiteDraft } from '@/shell/sessionDrafts';
import { PdfViewer } from '@/views/m10a/pdf/PdfViewer';

const EMPTY_OUTLINE: PdfOutlineEntryDto[] = [];
const EMPTY_ANNOTATIONS: PdfAnnotationDto[] = [];

export function formatPdfJournalCitation(
  filePath: string,
  pageNumber: number,
  excerpt = '',
): string {
  const deepLink = `![[${filePath}#page=${Math.max(1, pageNumber)}]]`;
  const trimmed = excerpt.trim();
  return trimmed ? `> ${trimmed} — ${deepLink}` : deepLink;
}

export function PdfTabView() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const activeTabId = useAppStore((s) => s.activeTabId);
  const tabs = useAppStore((s) => s.tabs);
  const openPage = useAppStore((s) => s.openPage);
  const journalDays = useAppStore((s) => s.journalDays);
  const captureToToday = useAppStore((s) => s.captureToToday);
  const pushToast = useAppStore((s) => s.pushToast);

  const activeTab = useMemo(() => tabs.find((tb) => tb.id === activeTabId), [tabs, activeTabId]);
  const parsePdfTarget = (raw: string | undefined): { path: string; page: number | null } => {
    if (!raw) return { path: '', page: null };
    const hashIdx = raw.indexOf('#');
    if (hashIdx < 0) return { path: raw, page: null };
    const path = raw.slice(0, hashIdx);
    const frag = raw.slice(hashIdx + 1);
    const m = /page=(\d+)/i.exec(frag);
    return { path, page: m ? Math.max(1, Number(m[1])) : null };
  };
  const initialTarget = parsePdfTarget(activeTab?.target.filePath);
  const [pdfs, setPdfs] = useState<AttachmentItem[]>([]);
  const [selectedPath, setSelectedPath] = useState<string>(initialTarget.path);
  const [pageNumber, setPageNumber] = useState<number>(initialTarget.page ?? 1);
  const [zoom, setZoom] = useState<number | 'fit-width'>(100);
  const [copiedLink, setCopiedLink] = useState(false);
  const citeDraftKey = `${vaultPath ?? ''}\u0000${selectedPath}`;
  const [shownCiteKey, setShownCiteKey] = useState(citeDraftKey);
  const [citeExcerpt, setCiteExcerpt] = useState(() => getPdfCiteDraft(vaultPath, selectedPath));
  const [citing, setCiting] = useState(false);
  const [pdfInfo, setPdfInfo] = useState<PdfInspectResultDto | null>(null);
  const prevVaultPathRef = useRef<string | undefined>(vaultPath);

  if (shownCiteKey !== citeDraftKey) {
    setShownCiteKey(citeDraftKey);
    setCiteExcerpt(getPdfCiteDraft(vaultPath, selectedPath));
  }

  useEffect(() => {
    if (activeTab?.target.filePath) {
      const parsed = parsePdfTarget(activeTab.target.filePath);
      setSelectedPath(parsed.path);
      if (parsed.page !== null) {
        setPageNumber(parsed.page);
      }
    }
  }, [activeTab?.target.filePath]);

  useEffect(() => {
    if (!client) return;
    let cancelled = false;
    const vaultChanged = prevVaultPathRef.current !== vaultPath;
    if (vaultChanged) {
      prevVaultPathRef.current = vaultPath;
      setPdfInfo(null);
      setPageNumber(1);
    }
    void client
      .call('attachments.list', { kind: 'pdf' })
      .then((res) => {
        if (cancelled) return;
        setPdfs(res.items);
        setSelectedPath((prev) => {
          if (vaultChanged) {
            return res.items[0]?.path || '';
          }
          if (prev && res.items.some((item) => item.path === prev)) {
            return prev;
          }
          return prev || res.items[0]?.path || '';
        });
      })
      .catch(() => {
        if (!cancelled) setPdfs([]);
      });
    return () => {
      cancelled = true;
    };
  }, [client, vaultPath]);

  useEffect(() => {
    if (!selectedPath) {
      setPdfInfo(null);
      return;
    }
    let cancelled = false;
    if (isTauriRuntime()) {
      void pdfInspect(selectedPath)
        .then((info) => {
          if (!cancelled) setPdfInfo(info);
        })
        .catch(() => {
          if (!cancelled) setPdfInfo(null);
        });
    } else {
      void loadBrowserParity().then((parity) => {
        if (!cancelled) setPdfInfo(parity.browserPdfInspect(selectedPath));
      });
    }
    return () => {
      cancelled = true;
    };
  }, [selectedPath, vaultPath]);

  const activePdf = useMemo(
    () => pdfs.find((p) => p.path === selectedPath) ?? null,
    [pdfs, selectedPath],
  );

  const handleCopyDeepLink = () => {
    if (!selectedPath) return;
    const link = `![[${selectedPath}#page=${pageNumber}]]`;
    if (typeof navigator !== 'undefined' && navigator.clipboard) {
      void navigator.clipboard.writeText(link).catch(() => {});
    }
    setCopiedLink(true);
    window.setTimeout(() => setCopiedLink(false), 1600);
  };

  const handleCiteToJournal = async (e?: FormEvent) => {
    e?.preventDefault();
    if (!selectedPath || citing) return;
    const citation = formatPdfJournalCitation(selectedPath, pageNumber, citeExcerpt);
    setCiting(true);
    try {
      if (journalDays.length > 0) {
        await captureToToday(citation);
      } else if (client) {
        const now = new Date();
        const todayIso = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
        const day = await client.call('journal.dayPage', { date: todayIso });
        await client.call('editor.command', {
          pageId: day.pageId,
          command: { type: 'appendBlock', text: citation },
        });
      }
      setCiteExcerpt('');
      setPdfCiteDraft(vaultPath, selectedPath, '');
      pushToast({
        id: `pdf-cite-${Date.now()}`,
        message: t('pdfCitedToast'),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `pdf-cite-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setCiting(false);
    }
  };

  const pageCount = Math.max(1, activePdf?.pageCount ?? 1);
  const outline = pdfInfo?.outline ?? EMPTY_OUTLINE;
  const annotations = pdfInfo?.annotations ?? EMPTY_ANNOTATIONS;

  return (
    <div className="view-container view-container--wide pdf-tab-view" data-testid="pdf-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{activePdf?.name ?? t('pdfViewerTitle')}</h1>
          <p className="view-subtitle">{selectedPath || t('pdfViewerSubtitle')}</p>
        </div>
        {activePdf && activePdf.referencedBy.length > 0 ? (
          <div className="pdf-refs">
            {activePdf.referencedBy.map((r) => (
              <Button
                key={r.pageId}
                variant="secondary"
                size="sm"
                onClick={() => void openPage(r.pageId)}
              >
                {r.pageTitle}
              </Button>
            ))}
          </div>
        ) : null}
      </header>

      {selectedPath ? (
        <form
          className="pdf-cite-bar"
          data-testid="pdf-cite-bar"
          onSubmit={(e) => draftSave(handleCiteToJournal(e))}
        >
          <span className="pdf-cite-bar__badge voice-meta" aria-hidden="true">
            <Quote size={13} />
            <span>#{pageNumber}</span>
          </span>
          <input
            type="text"
            className="b-field b-field--page pdf-cite-bar__input"
            data-testid="pdf-cite-input"
            aria-label={t('pdfCitePlaceholder')}
            placeholder={t('pdfCitePlaceholder')}
            value={citeExcerpt}
            disabled={citing}
            onChange={(e) => {
              const next = e.target.value;
              setCiteExcerpt(next);
              setPdfCiteDraft(vaultPath, selectedPath, next);
            }}
          />
          <Button
            type="submit"
            variant="secondary"
            size="sm"
            loading={citing}
            icon={<Quote size={13} />}
            data-testid="pdf-cite-to-journal-btn"
          >
            {t('pdfCiteToJournal')}
          </Button>
        </form>
      ) : null}

      <div className="pdf-stage">
        {selectedPath ? (
          <PdfViewer
            filePath={selectedPath}
            fileName={activePdf?.name ?? selectedPath.split('/').pop() ?? t('pdfViewerTitle')}
            pdfSrc={resolveVaultAssetUrl(vaultPath ?? '', selectedPath, activePdf?.previewUrl)}
            pageCount={pageCount}
            page={pageNumber}
            onPageChange={setPageNumber}
            zoom={zoom}
            onZoomChange={setZoom}
            outline={outline}
            annotations={annotations}
            excerpt={activePdf?.ocrSnippet}
            toolbar="full"
            onCopyDeepLink={handleCopyDeepLink}
            copiedLink={copiedLink}
            onAnnotationPersisted={() => {
              if (!selectedPath) return;
              if (isTauriRuntime()) {
                void pdfInspect(selectedPath)
                  .then((info) => setPdfInfo(info))
                  .catch(() => {});
              } else {
                void loadBrowserParity().then((parity) =>
                  setPdfInfo(parity.browserPdfInspect(selectedPath)),
                );
              }
            }}
            toolbarLeading={
              <select
                className="bases-select"
                aria-label={t('pdfSelectAria')}
                data-testid="pdf-file-select"
                value={selectedPath}
                onChange={(e) => {
                  setSelectedPath(e.target.value);
                  setPageNumber(1);
                }}
              >
                {pdfs.length === 0 ? <option value="">{t('pdfNoneInVault')}</option> : null}
                {pdfs.map((pdf) => (
                  <option key={pdf.id} value={pdf.path}>
                    {pdf.name}
                  </option>
                ))}
              </select>
            }
          />
        ) : (
          <div className="m10a-empty pdf-placeholder">
            <FileText size={36} aria-hidden="true" />
            <p className="voice-reading">{t('pdfEmptyPick')}</p>
          </div>
        )}
      </div>
    </div>
  );
}
