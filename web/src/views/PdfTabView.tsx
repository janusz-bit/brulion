import { FileText } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  browserPdfInspect,
  isTauriRuntime,
  pdfInspect,
  resolveVaultAssetUrl,
  type AttachmentItem,
  type PdfAnnotationDto,
  type PdfInspectResultDto,
  type PdfOutlineEntryDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { PdfViewer } from '@/views/m10a/pdf/PdfViewer';

const EMPTY_OUTLINE: PdfOutlineEntryDto[] = [];
const EMPTY_ANNOTATIONS: PdfAnnotationDto[] = [];

export function PdfTabView() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const activeTabId = useAppStore((s) => s.activeTabId);
  const tabs = useAppStore((s) => s.tabs);
  const openPage = useAppStore((s) => s.openPage);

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
  const [pdfInfo, setPdfInfo] = useState<PdfInspectResultDto | null>(null);
  const prevVaultPathRef = useRef<string | undefined>(vaultPath);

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
      setPdfInfo(browserPdfInspect(selectedPath));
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
                setPdfInfo(browserPdfInspect(selectedPath));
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
