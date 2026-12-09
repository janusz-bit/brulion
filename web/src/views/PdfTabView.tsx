import { Check, Copy, FileText, Printer, ZoomIn, ZoomOut } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Button, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { AttachmentItem } from '@/rpc';
import { useAppStore } from '@/store/appStore';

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
  const [zoom, setZoom] = useState<number>(100);
  const [copiedLink, setCopiedLink] = useState(false);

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

  return (
    <div className="view-container view-container--wide pdf-tab-view" data-testid="pdf-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{activePdf?.name ?? t('pdfViewerTitle')}</h1>
          <p className="view-subtitle">{selectedPath || t('pdfViewerSubtitle')}</p>
        </div>
        <div className="bases-toolbar">
          <select
            className="bases-select"
            aria-label={t('pdfSelectAria')}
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
          <label className="pdf-page-input-wrap">
            <span className="voice-meta">#page=</span>
            <input
              type="number"
              min={1}
              max={activePdf?.pageCount ?? 9999}
              className="pdf-page-input"
              value={pageNumber}
              onChange={(e) => setPageNumber(Math.max(1, Number(e.target.value) || 1))}
            />
          </label>
          <Button
            variant="icon"
            aria-label={t('canvasZoomOut')}
            icon={<ZoomOut size={15} />}
            onClick={() => setZoom((z) => Math.max(50, z - 15))}
          />
          <span className="voice-meta">{zoom}%</span>
          <Button
            variant="icon"
            aria-label={t('canvasZoomIn')}
            icon={<ZoomIn size={15} />}
            onClick={() => setZoom((z) => Math.min(250, z + 15))}
          />
          <Button
            variant="secondary"
            size="sm"
            icon={copiedLink ? <Check size={14} /> : <Copy size={14} />}
            onClick={handleCopyDeepLink}
            disabled={!selectedPath}
          >
            {t('pdfCopyLinkBtn')}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            icon={<Printer size={14} />}
            onClick={() => window.print()}
          >
            {t('printPdfBtn')}
          </Button>
        </div>
      </header>

      <div className="pdf-stage">
        {activePdf?.previewUrl ? (
          <iframe
            title={activePdf.name}
            src={`${activePdf.previewUrl}#page=${pageNumber}&zoom=${zoom}`}
            className="pdf-iframe"
          />
        ) : (
          <div className="pdf-placeholder">
            <FileText size={36} aria-hidden="true" />
            <p className="voice-reading">
              {selectedPath ? `${selectedPath} — page ${pageNumber}` : t('pdfNoneInVault')}
            </p>
            {activePdf?.pageCount ? (
              <Chip kind="neutral">{activePdf.pageCount} pages</Chip>
            ) : null}
            {activePdf?.ocrSnippet ? (
              <p className="voice-meta pdf-ocr">{activePdf.ocrSnippet}</p>
            ) : null}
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
          </div>
        )}
      </div>
    </div>
  );
}
