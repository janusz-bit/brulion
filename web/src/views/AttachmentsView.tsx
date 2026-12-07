import {
  ChevronLeft,
  ChevronRight,
  File,
  FileAudio,
  FileText,
  Image as ImageIcon,
  LayoutGrid,
  Link2,
  List,
  Paperclip,
  Search,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Badge, Button, Chip, EmptyState, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  resolveVaultAssetUrl,
  type AttachmentFilterKind,
  type AttachmentItem,
  type AttachmentKind,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function iconForKind(kind: AttachmentKind, size = 20) {
  switch (kind) {
    case 'image':
      return <ImageIcon size={size} strokeWidth={1.75} />;
    case 'pdf':
      return <FileText size={size} strokeWidth={1.75} />;
    case 'audio':
      return <FileAudio size={size} strokeWidth={1.75} />;
    case 'other':
      return <File size={size} strokeWidth={1.75} />;
  }
}

export function AttachmentsView() {
  const { t } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const attachments = useAppStore((s) => s.attachments);
  const totalBytes = useAppStore((s) => s.attachmentsTotalBytes);
  const activeKind = useAppStore((s) => s.attachmentsKind);
  const query = useAppStore((s) => s.attachmentsQuery);
  const loadAttachments = useAppStore((s) => s.loadAttachments);
  const openPage = useAppStore((s) => s.openPage);

  const [layout, setLayout] = useState<'grid' | 'list'>('grid');
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [pdfPage, setPdfPage] = useState(1);

  const selectedItem = useMemo<AttachmentItem | null>(
    () => (selectedId ? attachments.find((a) => a.id === selectedId) ?? null : null),
    [attachments, selectedId],
  );

  const selectedPreviewUrl = useMemo(
    () =>
      selectedItem?.kind === 'image'
        ? resolveVaultAssetUrl(vaultPath, selectedItem.path, selectedItem.previewUrl)
        : undefined,
    [selectedItem, vaultPath],
  );

  useEffect(() => {
    setPdfPage(1);
  }, [selectedId]);

  useEffect(() => {
    if (!selectedItem) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setSelectedId(null);
      } else if (selectedItem.kind === 'pdf' && selectedItem.pageCount) {
        if (event.key === 'ArrowRight') {
          setPdfPage((prev) => Math.min(selectedItem.pageCount ?? 1, prev + 1));
        } else if (event.key === 'ArrowLeft') {
          setPdfPage((prev) => Math.max(1, prev - 1));
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [selectedItem]);

  const pdfCount = useMemo(
    () => attachments.filter((item) => item.kind === 'pdf').length,
    [attachments],
  );

  const filters: Array<{ id: AttachmentFilterKind; label: string }> = [
    { id: 'all', label: t('attachmentsFilterAll') },
    { id: 'image', label: t('attachmentsFilterImages') },
    { id: 'pdf', label: t('attachmentsFilterPdf') },
    { id: 'audio', label: t('attachmentsFilterAudio') },
    { id: 'other', label: t('attachmentsFilterOther') },
  ];

  const handleJumpToPage = (pageId: string) => {
    setSelectedId(null);
    void openPage(pageId, {
      title: t('navAttachments'),
      target: { destination: 'attachments' },
    });
  };

  return (
    <div className="view-container" data-testid="attachments-view">
      <div className="view-header">
        <div>
          <h1 className="view-title">{t('navAttachments')}</h1>
          <p className="view-subtitle">{t('attachmentsSubtitle')}</p>
        </div>
        <SegmentedControl<'grid' | 'list'>
          ariaLabel={t('navAttachments')}
          value={layout}
          onChange={setLayout}
          options={[
            {
              value: 'grid',
              label: t('attachmentsViewGrid'),
              icon: <LayoutGrid size={13} aria-hidden="true" />,
            },
            {
              value: 'list',
              label: t('attachmentsViewList'),
              icon: <List size={13} aria-hidden="true" />,
            },
          ]}
        />
      </div>

      <div className="attachments-kpi-strip" data-testid="attachments-kpi-strip">
        <div className="attachments-kpi">
          <span className="attachments-kpi__label">{t('attachmentsKpiStorage')}</span>
          <span className="attachments-kpi__value voice-meta" data-testid="attachments-total-bytes">
            {formatBytes(totalBytes)}
          </span>
        </div>
        <div className="attachments-kpi">
          <span className="attachments-kpi__label">{t('attachmentsKpiFiles')}</span>
          <span className="attachments-kpi__value voice-meta" data-testid="attachments-count">
            {attachments.length}
          </span>
        </div>
        <div className="attachments-kpi">
          <span className="attachments-kpi__label">{t('attachmentsKpiPdfs')}</span>
          <span className="attachments-kpi__value voice-meta">{pdfCount}</span>
        </div>
      </div>

      <div className="attachments-toolbar">
        <div className="attachments-search-wrap">
          <Search size={15} className="attachments-search-icon" aria-hidden="true" />
          <input
            type="search"
            className="b-field b-field--capsule attachments-search-input"
            aria-label={t('attachmentsSearchPlaceholder')}
            placeholder={t('attachmentsSearchPlaceholder')}
            value={query}
            onChange={(e) => void loadAttachments(activeKind, e.target.value)}
          />
        </div>

        <div className="filter-strip" role="group" aria-label={t('navAttachments')}>
          {filters.map((filter) => (
            <Chip
              key={filter.id}
              kind={activeKind === filter.id ? 'accent' : 'neutral'}
              active={activeKind === filter.id}
              onClick={() => void loadAttachments(filter.id, query)}
            >
              {filter.label}
            </Chip>
          ))}
        </div>
      </div>

      {attachments.length === 0 ? (
        <EmptyState message={t('attachmentsEmpty')} />
      ) : (
        <div
          className={layout === 'grid' ? 'attachments-grid' : 'attachments-list'}
          data-testid="attachments-collection"
          data-layout={layout}
        >
          {attachments.map((item) => {
            const cardPreviewUrl =
              item.kind === 'image'
                ? resolveVaultAssetUrl(vaultPath, item.path, item.previewUrl)
                : undefined;
            return (
              <article
                key={item.id}
                className={`attachment-card ${layout === 'list' ? 'attachment-card--list' : ''}`.trim()}
                data-testid={`attachment-card-${item.id}`}
              >
                <button
                  type="button"
                  className="attachment-card__preview"
                  aria-label={`${t('attachmentsPreviewBtn')}: ${item.name}`}
                  onClick={() => setSelectedId(item.id)}
                >
                  {item.kind === 'image' && cardPreviewUrl ? (
                    <img
                      src={cardPreviewUrl}
                      alt={item.name}
                      className="attachment-card__img"
                    />
                  ) : (
                    <div className="attachment-card__icon-stage">
                      <span className="attachment-card__kind-icon" aria-hidden="true">
                        {iconForKind(item.kind, layout === 'list' ? 18 : 26)}
                      </span>
                      {item.kind === 'pdf' && item.pageCount ? (
                        <Badge kind="neutral">
                          {t('attachmentsPagesCount', { count: item.pageCount })}
                        </Badge>
                      ) : null}
                    </div>
                  )}
                </button>

                <div className="attachment-card__body">
                  <div className="attachment-card__top">
                    <button
                      type="button"
                      className="attachment-card__name"
                      onClick={() => setSelectedId(item.id)}
                    >
                      {item.name}
                    </button>
                    <span className="attachment-card__size voice-meta">
                      {formatBytes(item.sizeBytes)}
                    </span>
                  </div>

                  <div className="attachment-card__meta voice-meta">
                    <span>{item.path}</span>
                    <span>·</span>
                    <span>{item.updatedAt}</span>
                  </div>

                  {item.ocrSnippet ? (
                    <p className="attachment-card__ocr">{item.ocrSnippet}</p>
                  ) : null}

                  <div className="attachment-card__refs">
                    <span className="attachment-card__refs-label">
                      <Link2 size={12} aria-hidden="true" />
                      <span>{t('attachmentsReferencedIn')}:</span>
                    </span>
                    {item.referencedBy.length === 0 ? (
                      <span className="attachment-card__refs-empty">
                        {t('attachmentsNoBacklinks')}
                      </span>
                    ) : (
                      item.referencedBy.map((ref) => (
                        <button
                          key={`${item.id}-${ref.pageId}`}
                          type="button"
                          className="attachment-ref-link"
                          onClick={() => handleJumpToPage(ref.pageId)}
                        >
                          {ref.pageTitle}
                        </button>
                      ))
                    )}
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {selectedItem ? (
        <div
          className="attachment-drawer-backdrop"
          role="presentation"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) {
              setSelectedId(null);
            }
          }}
        >
          <aside
            className="attachment-drawer"
            role="dialog"
            aria-modal="true"
            aria-label={selectedItem.name}
            data-testid="attachment-preview-drawer"
          >
            <header className="modal-header">
              <div className="modal-header__title-group">
                <Paperclip size={17} className="modal-header__icon" aria-hidden="true" />
                <h2 className="modal-header__title attachment-drawer__title">
                  {selectedItem.name}
                </h2>
              </div>
              <Button
                variant="icon"
                aria-label={t('close')}
                icon={<X size={16} />}
                onClick={() => setSelectedId(null)}
              />
            </header>

            <div className="attachment-drawer__body">
              {selectedItem.kind === 'image' && selectedPreviewUrl ? (
                <div className="attachment-lightbox__frame" data-testid="attachment-image-preview">
                  <img
                    src={selectedPreviewUrl}
                    alt={selectedItem.name}
                    className="attachment-lightbox__img"
                  />
                </div>
              ) : null}

              {selectedItem.kind === 'pdf' ? (
                <div className="attachment-pdf-preview" data-testid="attachment-pdf-preview">
                  <div className="attachment-pdf-pager">
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={pdfPage <= 1}
                      aria-label={t('attachmentsPdfPrevPage')}
                      icon={<ChevronLeft size={14} />}
                      onClick={() => setPdfPage((prev) => Math.max(1, prev - 1))}
                    />
                    <span
                      className="voice-meta attachment-pdf-pager__label"
                      data-testid="attachment-pdf-page-indicator"
                    >
                      {t('attachmentsPdfPageIndicator', {
                        current: pdfPage,
                        total: selectedItem.pageCount ?? 1,
                      })}
                    </span>
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={pdfPage >= (selectedItem.pageCount ?? 1)}
                      aria-label={t('attachmentsPdfNextPage')}
                      icon={<ChevronRight size={14} />}
                      onClick={() =>
                        setPdfPage((prev) => Math.min(selectedItem.pageCount ?? 1, prev + 1))
                      }
                    />
                  </div>

                  <div className="attachment-pdf-sheet">
                    <div className="attachment-pdf-sheet__head voice-meta">
                      <span>{selectedItem.name}</span>
                      <span>
                        {pdfPage} / {selectedItem.pageCount ?? 1}
                      </span>
                    </div>
                    <p className="attachment-pdf-sheet__body voice-reading">
                      {selectedItem.ocrSnippet ?? selectedItem.path}
                    </p>
                  </div>
                </div>
              ) : null}

              {selectedItem.ocrSnippet ? (
                <section className="attachment-drawer__section" data-testid="attachment-ocr-snippet">
                  <h3 className="attachment-drawer__section-title">
                    {selectedItem.kind === 'audio'
                      ? t('attachmentsTranscriptHeading')
                      : t('attachmentsOcrHeading')}
                  </h3>
                  <p className="attachment-drawer__ocr-box voice-reading">
                    {selectedItem.ocrSnippet}
                  </p>
                </section>
              ) : null}

              <section className="attachment-drawer__section">
                <h3 className="attachment-drawer__section-title">{t('attachmentsFileDetails')}</h3>
                <dl className="attachment-details-list">
                  <div className="attachment-details-row">
                    <dt>{t('settingsBackupsColName')}</dt>
                    <dd className="voice-meta">{selectedItem.path}</dd>
                  </div>
                  <div className="attachment-details-row">
                    <dt>{t('settingsBackupsColSize')}</dt>
                    <dd className="voice-meta">{formatBytes(selectedItem.sizeBytes)}</dd>
                  </div>
                  <div className="attachment-details-row">
                    <dt>{t('settingsBackupsColDate')}</dt>
                    <dd className="voice-meta">{selectedItem.updatedAt}</dd>
                  </div>
                  {selectedItem.pageCount ? (
                    <div className="attachment-details-row">
                      <dt>{t('pages')}</dt>
                      <dd className="voice-meta">
                        {t('attachmentsPagesCount', { count: selectedItem.pageCount })}
                      </dd>
                    </div>
                  ) : null}
                </dl>
              </section>

              <section className="attachment-drawer__section">
                <h3 className="attachment-drawer__section-title">
                  {t('attachmentsReferencedIn')}
                </h3>
                {selectedItem.referencedBy.length === 0 ? (
                  <p className="attachment-card__refs-empty">{t('attachmentsNoBacklinks')}</p>
                ) : (
                  <div className="attachment-drawer__refs">
                    {selectedItem.referencedBy.map((ref) => (
                      <Button
                        key={`drawer-${selectedItem.id}-${ref.pageId}`}
                        variant="secondary"
                        size="sm"
                        icon={<Link2 size={13} />}
                        onClick={() => handleJumpToPage(ref.pageId)}
                      >
                        {ref.pageTitle}
                      </Button>
                    ))}
                  </div>
                )}
              </section>
            </div>
          </aside>
        </div>
      ) : null}
    </div>
  );
}
