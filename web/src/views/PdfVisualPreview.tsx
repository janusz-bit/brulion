import { useEffect, useState, type CSSProperties } from 'react';
import { BrulionIcon } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime, type PdfAnnotationDto, type PdfOutlineEntryDto } from '@/rpc';
import { PdfViewer } from '@/views/m10a/pdf/PdfViewer';

export const PDF_ZOOM_LEVELS = [75, 100, 125, 150] as const;
export type PdfZoomLevel = (typeof PDF_ZOOM_LEVELS)[number];

export interface PdfVisualPreviewProps {
  fileName: string;
  /** Vault-relative path to enable real canvas PDF rendering via `pdf_render_page`. */
  filePath?: string;
  /** Renderable local PDF URL (Tauri asset://, data:, blob:, http(s):). */
  pdfSrc?: string;
  activePage: number;
  totalPages: number;
  zoom: PdfZoomLevel;
  outline: PdfOutlineEntryDto[];
  annotations: PdfAnnotationDto[];
  /** OCR / text excerpt shown on the first page of the structural preview card. */
  excerpt?: string;
  onJumpToPage: (page: number) => void;
  onAnnotationPersisted?: () => void;
}

/** Decorative text-line widths (percent) for the calm structural page sheet. */
const SHEET_LINE_WIDTHS = [96, 88, 92, 74, 90, 62];

/** Returns the outline heading that covers `page` (deepest/latest heading at or before it). */
export function findActiveOutlineEntry(
  outline: PdfOutlineEntryDto[],
  page: number,
): PdfOutlineEntryDto | null {
  let best: PdfOutlineEntryDto | null = null;
  for (const entry of outline) {
    if (entry.page <= 0 || entry.page > page) continue;
    if (!best || entry.page >= best.page) {
      best = entry;
    }
  }
  return best;
}

/**
 * Visual PDF page preview synced with the outline and incremental annotations.
 *
 * Uses the interactive canvas `PdfViewer` whenever a vault `filePath` is provided in Tauri;
 * preserves the iframe fallback when a direct `pdfSrc` is provided outside Tauri (jsdom/mock);
 * otherwise falls back to the calm Nocny 2 / Papier 2 page card.
 */
export function PdfVisualPreview({
  fileName,
  filePath,
  pdfSrc,
  activePage,
  totalPages,
  zoom,
  outline,
  annotations,
  excerpt,
  onJumpToPage,
  onAnnotationPersisted,
}: PdfVisualPreviewProps) {
  const { t } = useI18n();
  const [localZoom, setLocalZoom] = useState<number | 'fit-width'>(zoom);
  useEffect(() => {
    setLocalZoom(zoom);
  }, [zoom]);
  const safeTotal = Math.max(1, totalPages);
  const page = Math.min(Math.max(1, activePage), safeTotal);
  const activeChapter = findActiveOutlineEntry(outline, page);
  const pageAnnotations = annotations.filter((ann) => ann.page === page);
  const progressPct = safeTotal <= 1 ? 100 : Math.round(((page - 1) / (safeTotal - 1)) * 100);
  const chapterTicks = outline.filter((entry) => entry.page > 0 && entry.page <= safeTotal);

  const canUseCanvas = Boolean(filePath && isTauriRuntime() && typeof document !== 'undefined');
  const mode = pdfSrc || canUseCanvas ? 'native' : 'fallback';
  const renderer = canUseCanvas ? 'canvas' : 'iframe';

  return (
    <section
      className={`pdf-visual-preview pdf-visual-preview--${mode}`}
      data-testid="pdf-visual-preview"
      data-mode={mode}
      data-renderer={renderer}
      data-page={page}
      data-zoom={zoom}
      aria-label={t('pdfPreviewHeading')}
    >
      <div className="pdf-visual-preview__progress" aria-label={t('pdfPreviewProgressAria')}>
        <span className="pdf-visual-preview__progress-fill" style={{ width: `${progressPct}%` }} />
        {chapterTicks.map((entry, idx) => (
          <button
            key={`${entry.title}-${entry.page}-${idx}`}
            type="button"
            className={`pdf-visual-preview__tick ${entry.page === page ? 'pdf-visual-preview__tick--active' : ''}`.trim()}
            style={{
              left: `${safeTotal <= 1 ? 0 : ((entry.page - 1) / (safeTotal - 1)) * 100}%`,
            }}
            title={entry.title}
            aria-label={t('pdfPreviewJumpToChapter', { title: entry.title, page: entry.page })}
            onClick={() => onJumpToPage(entry.page)}
          />
        ))}
      </div>

      {renderer === 'canvas' && filePath ? (
        <div className="pdf-visual-preview__viewport">
          <PdfViewer
            filePath={filePath}
            fileName={fileName}
            pdfSrc={pdfSrc}
            pageCount={safeTotal}
            page={page}
            onPageChange={onJumpToPage}
            zoom={localZoom}
            onZoomChange={setLocalZoom}
            outline={outline}
            annotations={annotations}
            excerpt={excerpt}
            embedded
            toolbar="compact"
            onAnnotationPersisted={onAnnotationPersisted}
          />
        </div>
      ) : pdfSrc ? (
        <div className="pdf-visual-preview__viewport">
          <iframe
            // Re-mount on page/zoom change: embedded PDF viewers ignore fragment-only updates.
            key={`${pdfSrc}#${page}-${zoom}`}
            className="pdf-visual-preview__frame"
            title={t('pdfPreviewFrameTitle', { name: fileName, page })}
            src={`${pdfSrc}#page=${page}&zoom=${zoom}`}
            data-testid="pdf-visual-preview-frame"
          />
        </div>
      ) : (
        <div className="pdf-visual-preview__viewport pdf-visual-preview__viewport--card">
          <article
            className="pdf-page-card"
            data-testid="pdf-preview-fallback-card"
            style={{ '--pdf-preview-scale': String(zoom / 100) } as CSSProperties}
          >
            <header className="pdf-page-card__head">
              <span className="pdf-page-card__file">
                <BrulionIcon name="file-text" size={13} />
                <span>{fileName}</span>
              </span>
              <span className="pdf-page-card__page" data-testid="pdf-preview-card-page">
                {page} / {safeTotal}
              </span>
            </header>

            <div className="pdf-page-card__sheet">
              {activeChapter ? (
                <p className="pdf-page-card__chapter" data-testid="pdf-preview-active-chapter">
                  <span className="pdf-page-card__chapter-label">{t('pdfPreviewChapterLabel')}</span>
                  <span className="pdf-page-card__chapter-title">{activeChapter.title}</span>
                </p>
              ) : null}

              {page === 1 && excerpt ? (
                <p className="pdf-page-card__excerpt voice-reading">{excerpt}</p>
              ) : null}

              <div className="pdf-page-card__lines" aria-hidden="true">
                {SHEET_LINE_WIDTHS.map((width, idx) => (
                  <span key={idx} className="pdf-page-card__line" style={{ width: `${width}%` }} />
                ))}
              </div>

              {pageAnnotations.length > 0 ? (
                <div className="pdf-page-card__notes-wrap">
                  <span className="pdf-page-card__notes-label">
                    {t('pdfPreviewAnnotationsOnPage', { count: pageAnnotations.length })}
                  </span>
                  <ul className="pdf-page-card__notes" data-testid="pdf-preview-page-annotations">
                    {pageAnnotations.map((ann) => (
                      <li key={`${ann.page}-${ann.index}`} className="pdf-page-card__note">
                        <BrulionIcon name="message-square" size={13} />
                        <span className="pdf-page-card__note-text">{ann.text || ann.kind}</span>
                        {ann.author ? (
                          <span className="pdf-page-card__note-author">{ann.author}</span>
                        ) : null}
                      </li>
                    ))}
                  </ul>
                </div>
              ) : (
                <p className="pdf-page-card__empty">{t('pdfPreviewNoAnnotationsOnPage')}</p>
              )}
            </div>

            <footer className="pdf-page-card__foot">
              <span>{t('pdfPreviewPageOf', { current: page, total: safeTotal })}</span>
            </footer>
          </article>
        </div>
      )}

      {renderer === 'canvas' ? null : mode === 'native' ? (
        // The canvas viewer has its own status line (chapter and annotations on the page): a
        // second one here said the same twice. This one is for the iframe, which has none.
        <footer className="pdf-visual-preview__meta voice-meta" data-testid="pdf-preview-meta">
          {activeChapter ? (
            <span className="pdf-visual-preview__chapter" data-testid="pdf-preview-active-chapter">
              {activeChapter.title}
            </span>
          ) : null}
          <span>{t('pdfPreviewAnnotationsOnPage', { count: pageAnnotations.length })}</span>
        </footer>
      ) : (
        <p className="pdf-visual-preview__hint" data-testid="pdf-preview-native-hint">
          <BrulionIcon name="info" size={13} />
          <span>{t('pdfPreviewNativeHint')}</span>
        </p>
      )}
    </section>
  );
}
