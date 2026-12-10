import { FileText } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime, pdfInspect, type AttachmentItem, type PdfInspectResultDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { PdfViewer } from '@/views/m10a/pdf/PdfViewer';

export function PdfTabView() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const activeTabId = useAppStore((s) => s.activeTabId);
  const tabs = useAppStore((s) => s.tabs);
  const openPage = useAppStore((s) => s.openPage);

  const activeTab = useMemo(() => tabs.find((tb) => tb.id === activeTabId), [tabs, activeTabId]);
  const [pdfs, setPdfs] = useState<AttachmentItem[]>([]);
  const [selectedPath, setSelectedPath] = useState<string>(activeTab?.target.filePath ?? '');
  const [pageNumber, setPageNumber] = useState<number>(1);
  const [zoom, setZoom] = useState<number | 'fit-width'>(100);
  const [copiedLink, setCopiedLink] = useState(false);
  const [pdfInfo, setPdfInfo] = useState<PdfInspectResultDto | null>(null);

  useEffect(() => {
    if (activeTab?.target.filePath) {
      setSelectedPath(activeTab.target.filePath);
    }
  }, [activeTab?.target.filePath]);

  useEffect(() => {
    if (!client) return;
    void client.call('attachments.list', { kind: 'pdf' }).then((res) => {
      setPdfs(res.items);
      setSelectedPath((prev) => prev || res.items[0]?.path || '');
    });
  }, [client]);

  useEffect(() => {
    if (!selectedPath || !isTauriRuntime()) {
      setPdfInfo(null);
      return;
    }
    let cancelled = false;
    void pdfInspect(selectedPath)
      .then((info) => {
        if (!cancelled) setPdfInfo(info);
      })
      .catch(() => {
        if (!cancelled) setPdfInfo(null);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedPath]);

  const activePdf = useMemo(
    () => pdfs.find((p) => p.path === selectedPath) ?? null,
    [pdfs, selectedPath],
  );

  const handleCopyDeepLink = () => {
    if (!selectedPath) return;
    const link = `![[${selectedPath}#page=${pageNumber}]]`;
    if (typeof navigator !== 'undefined' && navigator.clipboard) {
      void navigator.clipboard.writeText(link);
    }
    setCopiedLink(true);
    window.setTimeout(() => setCopiedLink(false), 1600);
  };

  const pageCount = Math.max(1, activePdf?.pageCount ?? 1);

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
            pdfSrc={activePdf?.previewUrl}
            pageCount={pageCount}
            page={pageNumber}
            onPageChange={setPageNumber}
            zoom={zoom}
            onZoomChange={setZoom}
            outline={pdfInfo?.outline ?? []}
            annotations={pdfInfo?.annotations ?? []}
            excerpt={activePdf?.ocrSnippet}
            toolbar="full"
            onCopyDeepLink={handleCopyDeepLink}
            copiedLink={copiedLink}
            onAnnotationPersisted={() => {
              if (isTauriRuntime() && selectedPath) {
                void pdfInspect(selectedPath).then((info) => setPdfInfo(info));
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
