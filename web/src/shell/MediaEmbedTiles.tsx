import {
  Check,
  ChevronLeft,
  ChevronRight,
  Copy,
  Download,
  ExternalLink,
  FileText,
  Film,
  FolderOpen,
  Frame,
  Maximize2,
  MoreHorizontal,
  Music,
  Share2,
  Sun,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type SyntheticEvent,
} from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isSafeExternalUrl, isTauriRuntime, openExternalUrl } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  copyNotebookImage,
  getImageActionCapabilities,
  revealNotebookImage,
  saveNotebookImageCopy,
  shareNotebookImage,
} from './imageActions';
import { recordQaMenu } from './qaCoverage';
import { isPrivateHost, parseWebPictureUrl } from './webPictures';

const TRANSPARENT_IMAGE_RE = /\.(?:png|svg|webp|gif)(?:[?#]|$)/i;
const MIN_IMG_WIDTH = 64;
const MAX_IMG_WIDTH = 1200;
const RESIZE_STEP = 8;

export interface ImageEmbedProps {
  index: number;
  src: string;
  alt: string;
  /** Vault-relative path for images stored in the active notebook (e.g. `assets/photo.png`). */
  vaultPath?: string;
  width?: number;
  height?: number;
  isWebImage?: boolean;
  onOpenLightbox?: (src: string, alt: string, vaultPath?: string) => void;
  onResizeWidth?: (width: number | null) => void;
  onDownloadWebImage?: (src: string) => void;
}

export function ImageEmbed({
  index,
  src,
  alt,
  vaultPath,
  width,
  height,
  isWebImage = false,
  onOpenLightbox,
  onResizeWidth,
  onDownloadWebImage,
}: ImageEmbedProps) {
  const { t } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const pushToast = useAppStore((s) => s.pushToast);
  const [framed, setFramed] = useState(false);
  const [lightBacking, setLightBacking] = useState(false);
  const [barOpen, setBarOpen] = useState(false);
  const [copiedUrl, setCopiedUrl] = useState(false);
  const [copiedImage, setCopiedImage] = useState(false);
  // The address that failed to load: another address (the attachment index arriving after a
  // cold start) is tried at once instead of keeping the old error.
  const [failedSrc, setFailedSrc] = useState<string | null>(null);
  const loadError = failedSrc === src;
  const [resizing, setResizing] = useState(false);
  const [liveWidth, setLiveWidth] = useState<number | undefined>(width);

  const figureRef = useRef<HTMLElement>(null);
  const imgRef = useRef<HTMLImageElement>(null);
  const startRef = useRef<{ x: number; y: number; width: number; axis: 'e' | 's' } | null>(null);
  const preResizeWidthRef = useRef<number | undefined>(width);

  useEffect(() => {
    setLiveWidth(width);
  }, [width]);

  const showLightBackingToggle = TRANSPARENT_IMAGE_RE.test(src) || TRANSPARENT_IMAGE_RE.test(alt);

  const clampWidth = (val: number): number => {
    const parentW = figureRef.current?.parentElement?.clientWidth || MAX_IMG_WIDTH;
    const maxW = Math.max(MIN_IMG_WIDTH, Math.min(MAX_IMG_WIDTH, parentW));
    const snapped = Math.round(val / RESIZE_STEP) * RESIZE_STEP;
    return Math.max(MIN_IMG_WIDTH, Math.min(maxW, snapped));
  };

  const handlePointerDown = (axis: 'e' | 's', ev: ReactPointerEvent<HTMLSpanElement>) => {
    ev.preventDefault();
    ev.stopPropagation();
    const curW =
      liveWidth ?? Math.round(figureRef.current?.getBoundingClientRect().width || 320);
    preResizeWidthRef.current = liveWidth;
    startRef.current = { x: ev.clientX, y: ev.clientY, width: curW, axis };
    setResizing(true);
    setLiveWidth(curW);
    try {
      ev.currentTarget.setPointerCapture(ev.pointerId);
    } catch {
      // Ignore synthetic events in tests.
    }
  };

  const handlePointerMove = (ev: ReactPointerEvent<HTMLSpanElement>) => {
    const st = startRef.current;
    if (!st) return;
    ev.preventDefault();
    ev.stopPropagation();
    const delta = st.axis === 'e' ? ev.clientX - st.x : ev.clientY - st.y;
    setLiveWidth(clampWidth(st.width + delta));
  };

  const handlePointerUp = (ev: ReactPointerEvent<HTMLSpanElement>) => {
    if (!startRef.current) return;
    ev.stopPropagation();
    const nextW = liveWidth ?? startRef.current.width;
    startRef.current = null;
    setResizing(false);
    try {
      ev.currentTarget.releasePointerCapture(ev.pointerId);
    } catch {
      // Ignore synthetic events in tests.
    }
    onResizeWidth?.(clampWidth(nextW));
  };

  const handleSliderKeyDown = (ev: KeyboardEvent<HTMLSpanElement>) => {
    ev.stopPropagation();
    const curW =
      liveWidth ?? Math.round(figureRef.current?.getBoundingClientRect().width || 320);
    const step = ev.shiftKey ? 40 : RESIZE_STEP;
    if (ev.key === 'ArrowRight' || ev.key === 'ArrowDown') {
      ev.preventDefault();
      const next = clampWidth(curW + step);
      setLiveWidth(next);
      onResizeWidth?.(next);
    } else if (ev.key === 'ArrowLeft' || ev.key === 'ArrowUp') {
      ev.preventDefault();
      const next = clampWidth(curW - step);
      setLiveWidth(next);
      onResizeWidth?.(next);
    } else if (ev.key === 'Home') {
      ev.preventDefault();
      setLiveWidth(MIN_IMG_WIDTH);
      onResizeWidth?.(MIN_IMG_WIDTH);
    } else if (ev.key === 'End') {
      ev.preventDefault();
      const maxW = clampWidth(MAX_IMG_WIDTH);
      setLiveWidth(maxW);
      onResizeWidth?.(maxW);
    } else if (ev.key === 'Enter') {
      ev.preventDefault();
      onResizeWidth?.(clampWidth(curW));
    } else if (ev.key === 'Escape') {
      ev.preventDefault();
      setLiveWidth(preResizeWidthRef.current);
      setResizing(false);
    }
  };

  const handleCopyUrl = async () => {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(src);
      }
    } catch {
      // Ignore headless clipboard restriction.
    }
    setCopiedUrl(true);
    window.setTimeout(() => setCopiedUrl(false), 1200);
  };

  const imageTarget = {
    src,
    vaultPath,
    alt,
    imgElement: imgRef.current,
  };
  const caps = getImageActionCapabilities(platform, Boolean(vaultPath));

  const handleCopyImage = async () => {
    const res = await copyNotebookImage(imageTarget, platform);
    if (res.ok) {
      setCopiedImage(true);
      window.setTimeout(() => setCopiedImage(false), 1500);
      pushToast({
        id: `img-copy-${Date.now()}`,
        message: t('mediaImageCopied'),
        tone: 'success',
      });
    } else {
      pushToast({
        id: `img-copy-err-${Date.now()}`,
        message: t('mediaImageCopyFailed'),
        tone: 'danger',
      });
    }
  };

  const handleShareImage = async () => {
    const res = await shareNotebookImage(imageTarget, {
      chooserTitle: t('mediaImageShare'),
      platform,
    });
    if (!res.ok && !res.cancelled) {
      pushToast({
        id: `img-share-err-${Date.now()}`,
        message: t('mediaImageShareFailed'),
        tone: 'danger',
      });
    }
  };

  const handleSaveImageCopy = async () => {
    const res = await saveNotebookImageCopy(imageTarget, {
      dialogTitle: t('mediaImageSaveCopy'),
      platform,
    });
    if (res.cancelled) return;
    if (res.ok) {
      pushToast({
        id: `img-save-${Date.now()}`,
        message: t('mediaImageSavedCopy'),
        tone: 'success',
      });
    } else {
      pushToast({
        id: `img-save-err-${Date.now()}`,
        message: t('mediaImageSaveFailed'),
        tone: 'danger',
      });
    }
  };

  const handleRevealImage = async () => {
    const ok = await revealNotebookImage(imageTarget, platform);
    if (!ok) {
      pushToast({
        id: `img-reveal-err-${Date.now()}`,
        message: t('mediaImageRevealFailed'),
        tone: 'danger',
      });
    }
  };

  const currentWidthVal = liveWidth ?? 320;
  const toolbarId = `image-toolbar-${index}`;

  // The viewer takes the Escape key, so the toolbar behind it must not hold a capture listener
  // (it would swallow the first Escape) nor stay drawn under the viewer.
  const openLightbox = () => {
    setBarOpen(false);
    onOpenLightbox?.(src, alt, vaultPath);
  };

  const closeBarAndBlur = useCallback(() => {
    setBarOpen(false);
    const active = document.activeElement;
    if (active instanceof HTMLElement && figureRef.current?.contains(active)) {
      active.blur();
    }
  }, []);

  useEffect(() => {
    if (!barOpen) return;
    recordQaMenu('image-embed-toolbar');
    const onPointerDown = (ev: MouseEvent | TouchEvent) => {
      const target = ev.target;
      if (target instanceof Node && figureRef.current?.contains(target)) return;
      closeBarAndBlur();
    };
    const onKeyDown = (ev: globalThis.KeyboardEvent) => {
      if (ev.key === 'Escape') {
        ev.preventDefault();
        ev.stopPropagation();
        closeBarAndBlur();
      }
    };
    window.addEventListener('mousedown', onPointerDown, true);
    window.addEventListener('touchstart', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('mousedown', onPointerDown, true);
      window.removeEventListener('touchstart', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [barOpen, closeBarAndBlur]);

  const handleFigureKeyDown = (ev: KeyboardEvent<HTMLElement>) => {
    if (ev.key === 'Escape') {
      if (barOpen || figureRef.current?.contains(document.activeElement)) {
        ev.preventDefault();
        ev.stopPropagation();
        closeBarAndBlur();
      }
      return;
    }
    if ((ev.key === 'Enter' || ev.key === ' ') && ev.target === figureRef.current) {
      ev.preventDefault();
      ev.stopPropagation();
      setBarOpen((v) => !v);
    }
  };

  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- the figure is the focus target of the image: Enter opens its toolbar, Escape closes it (WAI-ARIA APG)
    <figure
      ref={figureRef}
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
      tabIndex={0}
      className="met-img"
      data-testid={`image-embed-${index}`}
      data-framed={framed ? 'true' : 'false'}
      data-backing={lightBacking ? 'light' : 'default'}
      data-resizing={resizing ? 'true' : 'false'}
      data-bar-open={barOpen ? 'true' : 'false'}
      style={liveWidth ? { width: `${liveWidth}px` } : undefined}
      onKeyDown={handleFigureKeyDown}
      onPointerEnter={() => recordQaMenu('image-embed-toolbar')}
      onFocus={() => recordQaMenu('image-embed-toolbar')}
      onClick={(e) => {
        e.stopPropagation();
        setBarOpen((v) => !v);
      }}
    >
      {loadError ? (
        <span className="rich-error-inline" role="alert">
          {t('mediaImageLoadError')}
        </span>
      ) : (
        // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions -- a click opens the viewer, the toolbar's Open button is the keyboard path
        <img
          ref={imgRef}
          src={src}
          alt={alt}
          data-vault-path={vaultPath || undefined}
          width={liveWidth ?? width}
          height={liveWidth !== undefined && liveWidth !== width ? undefined : height}
          className="met-img__el ofm-embed__img"
          loading="lazy"
          decoding="async"
          referrerPolicy={isWebImage ? 'no-referrer' : undefined}
          onError={() => setFailedSrc(src)}
          onLoad={() => setFailedSrc(null)}
          onClick={(e) => {
            e.stopPropagation();
            if (onOpenLightbox) {
              openLightbox();
            } else {
              setBarOpen((v) => !v);
            }
          }}
        />
      )}

      <button
        type="button"
        className="met-img__bar-toggle rbv-icon-btn"
        data-testid={`image-toolbar-toggle-${index}`}
        aria-label={t('mediaImageToolbarAria')}
        aria-expanded={barOpen}
        aria-controls={toolbarId}
        title={t('mediaImageToolbarAria')}
        onClick={(e) => {
          e.stopPropagation();
          setBarOpen((v) => !v);
        }}
      >
        <MoreHorizontal size={14} aria-hidden="true" />
      </button>

      {/* oxlint-disable-next-line jsx-a11y/click-events-have-key-events -- the handler only keeps the click from reaching the editor line under the toolbar; it is not an action */}
      <div
        tabIndex={-1}
        id={toolbarId}
        className="met-img__bar rbv-toolbar"
        role="toolbar"
        aria-label={t('mediaImageToolbarAria')}
        data-testid={toolbarId}
        onClick={(e) => e.stopPropagation()}
      >
        {onOpenLightbox && !loadError ? (
          <Button
            variant="icon"
            className="rbv-icon-btn"
            data-testid={`image-open-${index}`}
            aria-label={t('mediaImageOpen')}
            title={t('mediaImageOpen')}
            onClick={openLightbox}
          >
            <Maximize2 size={14} aria-hidden="true" />
          </Button>
        ) : null}
        <button
          type="button"
          className="rbv-icon-btn"
          data-testid={`image-frame-toggle-${index}`}
          aria-label={t('mediaImageFrame')}
          aria-pressed={framed}
          title={t('mediaImageFrame')}
          onClick={() => setFramed((v) => !v)}
        >
          <Frame size={14} aria-hidden="true" />
        </button>

        {showLightBackingToggle ? (
          <button
            type="button"
            className="rbv-icon-btn"
            data-testid={`image-backing-toggle-${index}`}
            aria-label={t('mediaImageBacking')}
            aria-pressed={lightBacking}
            title={t('mediaImageBacking')}
            onClick={() => setLightBacking((v) => !v)}
          >
            <Sun size={14} aria-hidden="true" />
          </button>
        ) : null}

        {!isWebImage && !loadError ? (
          <>
            <span className="rbv-toolbar__sep" aria-hidden="true" />
            <button
              type="button"
              className="rbv-icon-btn"
              data-testid={`image-copy-${index}`}
              aria-label={t('mediaImageCopy')}
              title={t('mediaImageCopy')}
              onClick={() => void handleCopyImage()}
            >
              {copiedImage ? (
                <Check size={14} aria-hidden="true" />
              ) : (
                <Copy size={14} aria-hidden="true" />
              )}
            </button>
            {caps.canShare ? (
              <button
                type="button"
                className="rbv-icon-btn"
                data-testid={`image-share-${index}`}
                aria-label={t('mediaImageShare')}
                title={t('mediaImageShare')}
                onClick={() => void handleShareImage()}
              >
                <Share2 size={14} aria-hidden="true" />
              </button>
            ) : caps.canSaveCopy ? (
              <button
                type="button"
                className="rbv-icon-btn"
                data-testid={`image-save-${index}`}
                aria-label={t('mediaImageSaveCopy')}
                title={t('mediaImageSaveCopy')}
                onClick={() => void handleSaveImageCopy()}
              >
                <Download size={14} aria-hidden="true" />
              </button>
            ) : null}
            {caps.canReveal ? (
              <button
                type="button"
                className="rbv-icon-btn"
                data-testid={`image-reveal-${index}`}
                aria-label={t('mediaImageReveal')}
                title={t('mediaImageReveal')}
                onClick={() => void handleRevealImage()}
              >
                <FolderOpen size={14} aria-hidden="true" />
              </button>
            ) : null}
          </>
        ) : null}

        {isWebImage && isSafeExternalUrl(src) ? (
          <>
            <span className="rbv-toolbar__sep" aria-hidden="true" />
            <button
              type="button"
              className="rbv-icon-btn"
              data-testid={`image-open-${index}`}
              aria-label={t('mediaImageOpen')}
              title={t('mediaImageOpen')}
              onClick={() => {
                if (isTauriRuntime()) {
                  void openExternalUrl(src);
                } else {
                  window.open(src, '_blank', 'noopener,noreferrer');
                }
              }}
            >
              <ExternalLink size={14} aria-hidden="true" />
            </button>
            <button
              type="button"
              className="rbv-icon-btn"
              data-testid={`image-copy-url-${index}`}
              aria-label={t('mediaImageCopyUrl')}
              title={t('mediaImageCopyUrl')}
              onClick={() => void handleCopyUrl()}
            >
              {copiedUrl ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
            </button>
            <button
              type="button"
              className="rbv-icon-btn"
              data-testid={`image-download-${index}`}
              aria-label={t('mediaImageDownload')}
              title={t('mediaImageDownload')}
              onClick={() => onDownloadWebImage?.(src)}
            >
              <Download size={14} aria-hidden="true" />
            </button>
          </>
        ) : null}
      </div>

      {copiedUrl ? (
        <span className="rbv-sr-only" aria-live="polite">
          {t('mediaImageUrlCopied')}
        </span>
      ) : null}
      {copiedImage ? (
        <span className="rbv-sr-only" aria-live="polite">
          {t('mediaImageCopied')}
        </span>
      ) : null}

      <span
        role="slider"
        tabIndex={0}
        className="met-img__handle met-img__handle--e"
        data-testid={`image-resize-handle-e-${index}`}
        aria-orientation="horizontal"
        aria-valuemin={MIN_IMG_WIDTH}
        aria-valuemax={MAX_IMG_WIDTH}
        aria-valuenow={currentWidthVal}
        aria-valuetext={t('mediaImageWidthValue', { width: currentWidthVal })}
        aria-label={t('mediaImageResizeAria')}
        onPointerDown={(e) => handlePointerDown('e', e)}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onDoubleClick={(e) => {
          e.stopPropagation();
          setLiveWidth(undefined);
          onResizeWidth?.(null);
        }}
        onKeyDown={handleSliderKeyDown}
      />
      <span
        role="slider"
        tabIndex={0}
        className="met-img__handle met-img__handle--s"
        data-testid={`image-resize-handle-s-${index}`}
        aria-orientation="vertical"
        aria-valuemin={MIN_IMG_WIDTH}
        aria-valuemax={MAX_IMG_WIDTH}
        aria-valuenow={currentWidthVal}
        aria-valuetext={t('mediaImageWidthValue', { width: currentWidthVal })}
        aria-label={t('mediaImageResizeAria')}
        onPointerDown={(e) => handlePointerDown('s', e)}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onDoubleClick={(e) => {
          e.stopPropagation();
          setLiveWidth(undefined);
          onResizeWidth?.(null);
        }}
        onKeyDown={handleSliderKeyDown}
      />

      <output
        className="met-img__size rbv-quiet-pill"
        data-testid={`image-width-pill-${index}`}
      >
        {t('mediaImageWidthValue', { width: currentWidthVal })}
      </output>
    </figure>
  );
}

export interface PdfEmbedTileProps {
  index: number;
  name: string;
  initialPage?: number;
  totalPages?: number;
  sizeLabel?: string;
  previewUrl?: string | null;
  error?: string | null;
  onOpenPdf?: (page: number) => void;
}

export function PdfEmbedTile({
  index,
  name,
  initialPage = 1,
  totalPages = 1,
  sizeLabel,
  previewUrl,
  error,
  onOpenPdf,
}: PdfEmbedTileProps) {
  const { t, tp } = useI18n();
  const [page, setPage] = useState(Math.max(1, initialPage));
  const safeTotal = Math.max(page, totalPages);

  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
    <div
      className="met-pdf"
      role="group"
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
      tabIndex={0}
      aria-label={t('mediaPdfAria', { name })}
      data-testid={`pdf-embed-${index}`}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          onOpenPdf?.(page);
        }
      }}
    >
      {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- the preview pages with the arrow keys: one tab stop with its own key handling (WAI-ARIA APG) */}
      <div
        className="met-pdf__preview"
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
        tabIndex={0}
        data-testid={`pdf-embed-preview-${index}`}
        onKeyDown={(e) => {
          if (e.key === 'ArrowLeft') {
            e.preventDefault();
            setPage((p) => Math.max(1, p - 1));
          } else if (e.key === 'ArrowRight') {
            e.preventDefault();
            setPage((p) => Math.min(safeTotal, p + 1));
          }
        }}
      >
        {previewUrl ? (
          <img src={previewUrl} alt={name} className="met-img__el" loading="lazy" decoding="async" />
        ) : (
          <FileText size={28} aria-hidden="true" />
        )}
        <span
          className="met-pdf__badge rbv-quiet-pill"
          data-testid={`pdf-embed-page-badge-${index}`}
        >
          {t('mediaPdfPageBadge', { page, total: safeTotal })}
        </span>
      </div>

      <div className="met-pdf__info">
        <div className="met-pdf__meta">
          <span className="met-pdf__name" title={name}>
            {name}
          </span>
          <span className="met-pdf__sub">
            {error
              ? t('mediaPdfPreviewError')
              : tp('mediaPdfMeta', safeTotal, { size: sizeLabel || 'PDF' })}
          </span>
        </div>

        <div className="met-pdf__actions">
          <button
            type="button"
            className="rbv-icon-btn"
            data-testid={`pdf-embed-prev-${index}`}
            aria-label={t('mediaPdfPrevPage')}
            disabled={page <= 1}
            onClick={() => setPage((p) => Math.max(1, p - 1))}
          >
            <ChevronLeft size={14} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="rbv-icon-btn"
            data-testid={`pdf-embed-next-${index}`}
            aria-label={t('mediaPdfNextPage')}
            disabled={page >= safeTotal}
            onClick={() => setPage((p) => Math.min(safeTotal, p + 1))}
          >
            <ChevronRight size={14} aria-hidden="true" />
          </button>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid={`pdf-embed-open-${index}`}
            onClick={() => onOpenPdf?.(page)}
          >
            {t('mediaPdfOpen')}
          </Button>
        </div>
      </div>
    </div>
  );
}

export interface TranscriptLine {
  timeLabel: string;
  seconds: number;
  text: string;
}

export function parseTimestampToSeconds(label: string): number {
  const parts = label.trim().split(':').map((p) => Number(p));
  if (parts.some((n) => !Number.isFinite(n))) return 0;
  if (parts.length === 3) return parts[0]! * 3600 + parts[1]! * 60 + parts[2]!;
  if (parts.length === 2) return parts[0]! * 60 + parts[1]!;
  return parts[0] ?? 0;
}

export function formatSecondsLabel(sec: number): string {
  const total = Math.max(0, Math.floor(sec));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) {
    return `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

/** What {@link canPlayEmbeddedMedia} found, once asked. */
let mediaBackendWorks: boolean | null = null;

/**
 * Whether this WebView can play media at all. The desktop app's Linux WebView (WebKitGTK) plays
 * through GStreamer, and when GStreamer's plugins are not installed (or not on its plugin path)
 * the first `<audio>` or `<video>` that starts to load ends the whole page's process: WebKit
 * builds its audio output unconditionally and aborts without it (docs/TAURI.md "Embedded audio
 * and video on Linux"). Asking what the engine can play is safe, so the tile asks first: PCM in a
 * WAV file needs no codec and every engine with a working media backend plays it — on Linux it
 * comes from the same plugin set as that audio output.
 *
 * Only asked in the app's own WebView: a browser's media backend is always there (and jsdom,
 * which the unit tests run in, answers "" to everything).
 */
export function canPlayEmbeddedMedia(): boolean {
  if (!isTauriRuntime() || typeof document === 'undefined') return true;
  if (mediaBackendWorks === null) {
    try {
      const probe = document.createElement('audio');
      mediaBackendWorks =
        typeof probe.canPlayType !== 'function' ||
        ['audio/wav', 'audio/x-wav'].some((type) => probe.canPlayType(type) !== '');
    } catch {
      mediaBackendWorks = true;
    }
  }
  return mediaBackendWorks;
}

/** Forgets what {@link canPlayEmbeddedMedia} found (unit tests). */
export function resetEmbeddedMediaSupport(): void {
  mediaBackendWorks = null;
}

const AUDIO_EXT_RE = /\.(?:mp3|m4a|wav|ogg|opus|flac|3gp)$/i;
const VIDEO_EXT_RE = /\.(?:mp4|webm|mov|mkv|ogv|m4v)$/i;
const WEBM_EXT_RE = /\.webm$/i;
/**
 * `recording-2026-12-14T09-05-00.webm`: the name the app's own recorders give a voice note
 * (`VoiceNoteStrip`, `AudioRecorderModal`), with whatever a second file of that name gets added.
 */
const VOICE_NOTE_RE = /(?:^|[\\/])recording-\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}[^\\/]*\.webm$/i;

/**
 * Whether a file is played as a sound (`<audio>`) or as a video (`<video>`), by its name; `null`
 * for a file that is neither. The one rule of a note's embeds (`InlineMarkdown`) and the
 * Attachments view's preview (docs/SYNTAX.md "Audio and video"):
 *
 * - `.mp3`, `.m4a`, `.wav`, `.ogg`, `.opus`, `.flac`, `.3gp` are sounds;
 * - `.mp4`, `.webm`, `.mov`, `.mkv`, `.ogv`, `.m4v` are videos. A `.webm` holds either, and only
 *   a `<video>` shows a picture, so it is a video as in Obsidian — in an `<audio>` a film would
 *   play without its picture;
 * - the app's own voice notes, `recording-<date>T<time>.webm`, are known to be sounds and are
 *   sounds from the start.
 *
 * Any other `.webm` that turns out to have no picture becomes a sound once its player has read
 * it: {@link MediaEmbedTileProps.soundWithoutPicture}, which {@link mayBeSoundOnly} is for.
 */
export function embeddedMediaKind(path: string): 'audio' | 'video' | null {
  const name = path.trim();
  if (VOICE_NOTE_RE.test(name) || AUDIO_EXT_RE.test(name)) return 'audio';
  if (VIDEO_EXT_RE.test(name)) return 'video';
  return null;
}

/** A video by its name whose file is often a sound alone: a `.webm`. */
export function mayBeSoundOnly(path: string): boolean {
  return WEBM_EXT_RE.test(path.trim()) && embeddedMediaKind(path) === 'video';
}

/**
 * What the tile's player is doing, as `data-state` on the tile: `unsupported` (this WebView has
 * no media backend; no player is made), `loading`, `ready` (the file's metadata was read),
 * `playing`, `paused`, `ended`, or `error` (the file is missing or cannot be decoded here).
 */
export type MediaEmbedState =
  | 'unsupported'
  | 'gated'
  | 'loading'
  | 'ready'
  | 'playing'
  | 'paused'
  | 'ended'
  | 'error';

export interface MediaEmbedTileProps {
  index: number;
  kind: 'audio' | 'video';
  src: string;
  name: string;
  durationLabel?: string;
  transcript?: TranscriptLine[];
  /**
   * For a `kind="video"` whose file may hold a sound alone (a `.webm`, {@link mayBeSoundOnly}):
   * when the player has read the file and found no picture in it (0 × 0), the tile becomes a
   * sound — `data-kind="audio"` and an `<audio>`, which goes on where the `<video>` was. Videos
   * of other formats are not asked: a player that does not know the picture's size yet must not
   * cost a film its picture.
   */
  soundWithoutPicture?: boolean;
}

export function MediaEmbedTile({
  index,
  kind,
  src,
  name,
  durationLabel,
  transcript = [],
  soundWithoutPicture = false,
}: MediaEmbedTileProps) {
  const { t } = useI18n();
  const webPicturesShown = useAppStore((s) => s.settings?.webPicturesShown === true);
  const [allowedSrc, setAllowedSrc] = useState<string | null>(null);
  const remoteUrl = parseWebPictureUrl(src);
  const privateHost = remoteUrl ? isPrivateHost(remoteUrl.hostname) : false;
  const remoteAllowed = !remoteUrl || (webPicturesShown && !privateHost) || allowedSrc === src;
  const [transcriptOpen, setTranscriptOpen] = useState(transcript.length > 0);
  const [currentTime, setCurrentTime] = useState(0);
  const [detectedDuration, setDetectedDuration] = useState<string>(durationLabel ?? '');
  const [state, setState] = useState<MediaEmbedState>(() =>
    canPlayEmbeddedMedia() ? 'loading' : 'unsupported',
  );
  // The `<video>` found no picture in the file (`soundWithoutPicture`): the tile is a sound.
  const [noPicture, setNoPicture] = useState(false);
  const shownKind = kind === 'video' && noPicture ? 'audio' : kind;
  // Where the `<video>` was when the `<audio>` took over, for the `<audio>` to go on from.
  const handoverRef = useRef<{ seconds: number; playing: boolean } | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const audioRef = useRef<HTMLAudioElement>(null);
  const videoRef = useRef<HTMLVideoElement>(null);
  const tileId = `media-transcript-panel-${index}`;

  const seekTo = useCallback(
    (seconds: number) => {
      const el = shownKind === 'audio' ? audioRef.current : videoRef.current;
      if (!el) return;
      try {
        el.currentTime = seconds;
        const p = el.play();
        if (p && typeof p.catch === 'function') {
          void p.catch(() => {});
        }
      } catch {
        // Ignore jsdom media stub limits.
      }
      setCurrentTime(seconds);
    },
    [shownKind],
  );

  // Another file in the same tile starts over (a tile that cannot play at all stays so).
  const shownSrcRef = useRef(src);
  useEffect(() => {
    if (shownSrcRef.current === src) return;
    shownSrcRef.current = src;
    handoverRef.current = null;
    setNoPicture(false);
    setState((prev) => (prev === 'unsupported' ? prev : 'loading'));
  }, [src]);

  useEffect(() => {
    const onGlobalSeek = (ev: Event) => {
      const detail = (
        ev as CustomEvent<{
          seconds: number;
          src?: string;
          target?: string;
          mediaIndex?: number;
        }>
      ).detail;
      if (!detail || !Number.isFinite(detail.seconds)) return;
      if (detail.src !== undefined) {
        if (detail.src !== src) return;
      } else if (detail.target !== undefined) {
        if (detail.target !== src && detail.target !== name) return;
      } else if (typeof detail.mediaIndex === 'number') {
        if (detail.mediaIndex !== index) return;
      } else if (typeof document !== 'undefined') {
        // Unscoped seek event: only handle if this is the sole player on screen so unrelated players are not sought.
        const allTiles = document.querySelectorAll('.met-media');
        if (allTiles.length > 1 && allTiles[0] !== rootRef.current) return;
      }
      seekTo(detail.seconds);
    };
    window.addEventListener('brulion:media-seek', onGlobalSeek);
    return () => window.removeEventListener('brulion:media-seek', onGlobalSeek);
  }, [seekTo, src, name, index]);

  const playerProps = {
    'data-testid': `media-embed-player-${index}`,
    onTimeUpdate: (e: SyntheticEvent<HTMLMediaElement>) =>
      setCurrentTime(e.currentTarget.currentTime),
    onLoadedMetadata: (e: SyntheticEvent<HTMLMediaElement>) => {
      const el = e.currentTarget;
      if (
        soundWithoutPicture &&
        el instanceof HTMLVideoElement &&
        el.videoWidth === 0 &&
        el.videoHeight === 0
      ) {
        // A sound in a video's file: the `<audio>` made instead reads it again and goes on from
        // here (a timestamp of the note may have asked for a moment and for Play already).
        handoverRef.current = { seconds: el.currentTime, playing: !el.paused };
        setNoPicture(true);
        setState('loading');
        return;
      }
      if (Number.isFinite(el.duration) && el.duration > 0) {
        setDetectedDuration(formatSecondsLabel(el.duration));
      }
      setState((prev) => (prev === 'loading' ? 'ready' : prev));
      const handover = handoverRef.current;
      handoverRef.current = null;
      if (handover) {
        try {
          if (handover.seconds > 0) el.currentTime = handover.seconds;
          if (handover.playing) {
            const p = el.play();
            if (p && typeof p.catch === 'function') {
              void p.catch(() => {});
            }
          }
        } catch {
          // Ignore jsdom media stub limits.
        }
      }
    },
    onPlaying: () => setState('playing'),
    onPause: (e: SyntheticEvent<HTMLMediaElement>) =>
      setState(e.currentTarget.ended ? 'ended' : 'paused'),
    onEnded: () => setState('ended'),
    // A missing file, a format this WebView has no decoder for, a broken stream: the tile says
    // so instead of showing a dead player.
    onError: () => setState('error'),
  };

  const activeLineIdx = transcript.reduce((acc, line, idx) => {
    if (currentTime >= line.seconds) return idx;
    return acc;
  }, -1);

  return (
    // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions -- the handler only keeps the click from reaching the editor line or card under it; it is not an action
    <div
      ref={rootRef}
      className="met-media"
      data-kind={shownKind}
      {...(remoteAllowed ? { 'data-media-src': src } : {})}
      data-state={remoteAllowed ? state : 'gated'}
      role="group"
      aria-label={
        shownKind === 'audio' ? t('mediaAudioAria', { name }) : t('mediaVideoAria', { name })
      }
      data-testid={`media-embed-${index}`}
      onClick={(e) => e.stopPropagation()}
    >
      <div className="met-media__head">
        {shownKind === 'audio' ? (
          <Music size={14} aria-hidden="true" />
        ) : (
          <Film size={14} aria-hidden="true" />
        )}
        <span>{name}</span>
        {detectedDuration ? (
          <span className="met-media__duration">{detectedDuration}</span>
        ) : null}
      </div>

      {!remoteAllowed && remoteUrl ? (
        <div
          className="ofm-web-img-gate"
          data-testid="web-media-gate"
          data-private-host={privateHost ? 'true' : 'false'}
        >
          <span className="ofm-web-img-gate__label">
            {t(
              shownKind === 'audio'
                ? privateHost
                  ? 'mediaAudioWebPrivateFrom'
                  : 'mediaAudioWebFrom'
                : privateHost
                  ? 'mediaVideoWebPrivateFrom'
                  : 'mediaVideoWebFrom',
              { host: remoteUrl.host },
            )}
          </span>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid="web-media-show"
            aria-label={t(
              shownKind === 'audio' ? 'mediaAudioWebShowAria' : 'mediaVideoWebShowAria',
              { host: remoteUrl.host },
            )}
            onClick={(e) => {
              e.stopPropagation();
              setAllowedSrc(src);
            }}
          >
            {t('mediaImageWebShow')}
          </Button>
        </div>
      ) : state === 'unsupported' || state === 'error' ? (
        <span className="rich-error-inline" role="alert" data-testid={`media-embed-error-${index}`}>
          {t('mediaNpError')}
        </span>
      ) : shownKind === 'audio' ? (
        // oxlint-disable-next-line jsx-a11y/media-has-caption -- the notebook has no caption track for the user's own recording; a caption feature would have to be built first, an empty track would only silence the rule
        <audio ref={audioRef} className="met-media__player" controls preload="metadata" src={src} {...playerProps} />
      ) : (
        // oxlint-disable-next-line jsx-a11y/media-has-caption -- the notebook has no caption track for the user's own recording; a caption feature would have to be built first, an empty track would only silence the rule
        <video ref={videoRef} className="met-media__player" controls preload="metadata" src={src} {...playerProps} />
      )}

      <div>
        <button
          type="button"
          className="met-media__transcript-toggle rbv-quiet-pill"
          data-testid={`media-transcript-toggle-${index}`}
          aria-expanded={transcriptOpen}
          aria-controls={tileId}
          onClick={() => setTranscriptOpen((v) => !v)}
        >
          {transcriptOpen ? t('mediaTranscriptHide') : t('mediaTranscriptShow')}
        </button>
      </div>

      <div
        id={tileId}
        className="met-media__transcript-wrap"
        data-open={transcriptOpen ? 'true' : 'false'}
      >
        <div
          className="met-media__transcript"
          role="region"
          aria-label={t('mediaTranscript')}
          data-testid={`media-transcript-${index}`}
        >
          {transcript.length === 0 ? (
            <div className="rbv-empty">{t('mediaTranscriptEmpty')}</div>
          ) : (
            <ol className="met-media__lines">
              {transcript.map((line, lineIdx) => (
                <li
                  key={`${line.seconds}-${lineIdx}`}
                  className="met-media__line"
                  data-active={activeLineIdx === lineIdx ? 'true' : 'false'}
                >
                  <button
                    type="button"
                    className="met-media__ts rbv-quiet-pill"
                    data-testid={`media-timestamp-${index}-${lineIdx}`}
                    aria-label={t('mediaSeekTo', { time: line.timeLabel })}
                    onClick={() => seekTo(line.seconds)}
                  >
                    {line.timeLabel}
                  </button>
                  <span className="met-media__text">{line.text}</span>
                </li>
              ))}
            </ol>
          )}
        </div>
      </div>
    </div>
  );
}

function findNearestMediaSrc(anchor: HTMLElement): string | undefined {
  const scope = anchor.closest('.note-canvas, .page-view, article') ?? document;
  const tiles = Array.from(scope.querySelectorAll<HTMLElement>('.met-media[data-media-src]'));
  if (tiles.length === 0) return undefined;
  let candidate: HTMLElement | null = null;
  for (const tile of tiles) {
    const rel = tile.compareDocumentPosition(anchor);
    if (rel & Node.DOCUMENT_POSITION_FOLLOWING) {
      candidate = tile;
    }
  }
  return (candidate ?? tiles[0])?.dataset.mediaSrc;
}

export function InlineTimestampPill({
  label,
  targetSrc,
}: {
  label: string;
  targetSrc?: string;
}) {
  const { t } = useI18n();
  const seconds = parseTimestampToSeconds(label);
  return (
    <button
      type="button"
      className="met-ts-inline rbv-quiet-pill"
      data-testid={`media-timestamp-inline-${seconds}`}
      aria-label={t('mediaSeekTo', { time: label })}
      onClick={(e) => {
        e.stopPropagation();
        const src = targetSrc ?? findNearestMediaSrc(e.currentTarget);
        window.dispatchEvent(
          new CustomEvent('brulion:media-seek', {
            detail: src ? { seconds, src } : { seconds },
          }),
        );
      }}
    >
      {label}
    </button>
  );
}
