import {
  BookOpen,
  Check,
  ChevronDown,
  ChevronUp,
  Copy,
  FileText,
  Highlighter,
  MessageSquareText,
  MoveHorizontal,
  PanelLeft,
  Printer,
  Quote,
  RectangleVertical,
  Search,
  StickyNote,
  TextCursor,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from 'react';
import { Button, Menu, Popover, SegmentedControl, Spinner, type MenuEntry, type PopoverAnchor } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  loadBrowserParity,
  pdfAddVisualAnnotation,
  pdfRenderPage,
  pdfSearchText,
  type PdfAnnotationDto,
  type PdfOutlineEntryDto,
  type PdfRenderedPageDto,
  type PdfSearchHitDto,
  type PdfTextSpanDto,
} from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { draftSave } from '@/shell/draftFlush';
import {
  findPdfNoteCardDraftAt,
  getOpenPdfNoteCardDraft,
  removePdfNoteCardDraftAt,
  upsertPdfNoteCardDraft,
} from '@/shell/sessionDrafts';
import { readCurrentViewport, useViewport } from '@/shell/useViewport';
import { useAppStore } from '@/store/appStore';
import { M10aFindBar } from '@/views/m10a/shared/M10aPrimitives';
import '@/styles/views/PdfViewer.css';

const EMPTY_OUTLINE: PdfOutlineEntryDto[] = [];
const EMPTY_ANNOTATIONS: PdfAnnotationDto[] = [];

export type PdfHighlightColor = 'yellow' | 'green' | 'blue' | 'pink';
export type PdfTool = 'select' | 'highlight' | 'note';
export type PdfSpread = 'single' | 'two';
export type PdfRailTab = 'thumbnails' | 'outline' | 'annotations';

export interface PdfRectN {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface PdfVisualAnnotation {
  id: string;
  page: number;
  kind: 'highlight' | 'note';
  color: PdfHighlightColor;
  rects: PdfRectN[];
  anchor?: { x: number; y: number };
  quote?: string;
  text: string;
  author?: string;
}

export interface PdfViewerProps {
  filePath: string;
  fileName: string;
  pdfSrc?: string;
  pageCount: number;
  page: number;
  onPageChange: (page: number) => void;
  zoom: number | 'fit-width';
  onZoomChange: (z: number | 'fit-width') => void;
  outline?: PdfOutlineEntryDto[];
  annotations?: PdfAnnotationDto[];
  excerpt?: string;
  embedded?: boolean;
  toolbar?: 'full' | 'compact' | 'none';
  toolbarLeading?: ReactNode;
  onCopyDeepLink?: () => void;
  copiedLink?: boolean;
  onAnnotationPersisted?: () => void;
}

const ZOOM_PRESETS = [50, 75, 100, 125, 150, 200, 250] as const;
const HIGHLIGHT_COLORS: PdfHighlightColor[] = ['yellow', 'green', 'blue', 'pink'];

function findActiveOutline(outline: PdfOutlineEntryDto[], page: number): PdfOutlineEntryDto | null {
  let best: PdfOutlineEntryDto | null = null;
  for (const entry of outline) {
    if (entry.page <= 0 || entry.page > page) continue;
    if (!best || entry.page >= best.page) best = entry;
  }
  return best;
}

function dtoToVisualAnnotation(dto: PdfAnnotationDto, idx: number): PdfVisualAnnotation {
  const kind = dto.kind.toLowerCase().includes('highlight') ? 'highlight' : 'note';
  const yNorm = Math.min(0.86, 0.14 + (idx % 6) * 0.11);
  return {
    id: `ann-${dto.page}-${dto.index}-${idx}`,
    page: Math.max(1, dto.page),
    kind,
    color: 'yellow',
    rects:
      kind === 'highlight'
        ? [{ x: 0.1, y: yNorm, width: 0.65, height: 0.035 }]
        : [],
    anchor: kind === 'note' ? { x: 0.84, y: yNorm } : undefined,
    text: dto.text || dto.kind,
    author: dto.author,
  };
}

function synthesizeTextSpans(
  fileName: string,
  pageNumber: number,
  excerpt?: string,
  plainText?: string,
): PdfTextSpanDto[] {
  const source = (plainText && plainText.trim()) || (pageNumber === 1 && excerpt ? excerpt : '');
  const rawLines = source
    ? source.split(/\r?\n/).filter((l) => l.trim().length > 0)
    : [`${fileName} — ${pageNumber}`];
  return rawLines.slice(0, 32).map((line, idx) => ({
    text: line,
    x: 0.08,
    y: Math.min(0.92, 0.1 + idx * 0.036),
    width: Math.min(0.84, Math.max(0.2, line.length * 0.011)),
    height: 0.028,
  }));
}

interface PageCanvasProps {
  pageNumber: number;
  widthPx: number;
  ratio: number;
  rendered: PdfRenderedPageDto | null;
  loading: boolean;
  error: string | null;
  fileName: string;
  excerpt?: string;
  active: boolean;
  tool: PdfTool;
  annotations: PdfVisualAnnotation[];
  matches: PdfSearchHitDto[];
  currentMatchIdx: number | null;
  pulseId: string | null;
  onRetry: () => void;
  onPageClickForNote: (page: number, anchor: { x: number; y: number }) => void;
  onTextSelected: (page: number, quote: string, rects: PdfRectN[], anchor: { x: number; y: number }) => void;
  onClickAnnotation: (ann: PdfVisualAnnotation) => void;
}

function PdfPageCard({
  pageNumber,
  widthPx,
  ratio,
  rendered,
  loading,
  error,
  fileName,
  excerpt,
  active,
  tool,
  annotations,
  matches,
  currentMatchIdx,
  pulseId,
  onRetry,
  onPageClickForNote,
  onTextSelected,
  onClickAnnotation,
}: PageCanvasProps) {
  const { t } = useI18n();
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const pageWrapRef = useRef<HTMLDivElement>(null);

  const spans = useMemo<PdfTextSpanDto[]>(() => {
    if (rendered && Array.isArray(rendered.textSpans) && rendered.textSpans.length > 0) {
      return rendered.textSpans;
    }
    return synthesizeTextSpans(fileName, pageNumber, excerpt, rendered?.plainText);
  }, [rendered, fileName, pageNumber, excerpt]);

  const heightPx = Math.max(1, Math.round(widthPx * ratio));

  // Render high-DPI bitmap or vector fallback page onto <canvas> using CSS custom property tokens
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    if (typeof navigator !== 'undefined' && /\bjsdom\b/i.test(navigator.userAgent)) {
      return;
    }
    let ctx: CanvasRenderingContext2D | null = null;
    try {
      ctx = canvas.getContext('2d');
    } catch {
      ctx = null;
    }
    if (!ctx) return;

    const dpr = Math.min(2, typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1);
    canvas.width = Math.max(1, Math.round(widthPx * dpr));
    canvas.height = Math.max(1, Math.round(heightPx * dpr));
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const styles = typeof window !== 'undefined' ? window.getComputedStyle(canvas) : null;
    const pageBg = styles?.getPropertyValue('--brulion-preview-light-bg').trim() || 'Canvas';
    const inkFg = styles?.getPropertyValue('--brulion-preview-light-fg').trim() || 'CanvasText';
    const mutedFg = styles?.getPropertyValue('--brulion-fg-muted').trim() || 'GrayText';
    const borderCol = styles?.getPropertyValue('--brulion-border-subtle').trim() || 'GrayText';

    ctx.fillStyle = pageBg;
    ctx.fillRect(0, 0, widthPx, heightPx);

    if (rendered?.imageDataUrl && typeof Image !== 'undefined') {
      // A bitmap that finishes loading after this effect was replaced (another file, page or
      // zoom) or after unmount must not paint over the newer frame.
      let cancelled = false;
      const img = new Image();
      img.onload = () => {
        if (cancelled || !ctx) return;
        ctx.drawImage(img, 0, 0, widthPx, heightPx);
      };
      img.src = rendered.imageDataUrl;
      return () => {
        cancelled = true;
        img.onload = null;
      };
    }

    // Clean document sheet canvas drawing when native rasterizer image is unavailable
    ctx.fillStyle = mutedFg;
    ctx.font = '11px sans-serif';
    ctx.fillText(fileName, Math.round(widthPx * 0.08), 28);
    ctx.fillText(String(pageNumber), Math.round(widthPx * 0.88), 28);

    ctx.strokeStyle = borderCol;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(widthPx * 0.08, 38);
    ctx.lineTo(widthPx * 0.92, 38);
    ctx.stroke();

    ctx.fillStyle = inkFg;
    ctx.font = `${Math.max(11, Math.round(widthPx * 0.022))}px serif`;
    for (const sp of spans) {
      const x = sp.x * widthPx;
      const y = sp.y * heightPx + Math.max(12, sp.height * heightPx);
      ctx.fillText(sp.text.slice(0, 120), x, y, widthPx * 0.84);
    }
  }, [rendered?.imageDataUrl, widthPx, heightPx, fileName, pageNumber, spans]);

  const handleMouseUp = (e: ReactMouseEvent<HTMLDivElement>) => {
    if (tool === 'note') {
      const wrap = pageWrapRef.current;
      if (!wrap) return;
      const rect = wrap.getBoundingClientRect();
      const x = Math.max(0.05, Math.min(0.95, (e.clientX - rect.left) / (rect.width || 1)));
      const y = Math.max(0.05, Math.min(0.95, (e.clientY - rect.top) / (rect.height || 1)));
      onPageClickForNote(pageNumber, { x, y });
      return;
    }

    const sel = typeof window !== 'undefined' ? window.getSelection() : null;
    const text = sel?.toString().trim() ?? '';
    if (!text || !pageWrapRef.current) return;
    const wrapRect = pageWrapRef.current.getBoundingClientRect();
    let rects: PdfRectN[] = [];
    try {
      const range = sel!.getRangeAt(0);
      const clientRects = Array.from(range.getClientRects());
      rects = clientRects
        .filter((r) => r.width > 1 && r.height > 1)
        .map((r) => ({
          x: Math.max(0, Math.min(1, (r.left - wrapRect.left) / (wrapRect.width || 1))),
          y: Math.max(0, Math.min(1, (r.top - wrapRect.top) / (wrapRect.height || 1))),
          width: Math.max(0.02, Math.min(1, r.width / (wrapRect.width || 1))),
          height: Math.max(0.018, Math.min(0.2, r.height / (wrapRect.height || 1))),
        }));
    } catch {
      rects = [];
    }
    if (rects.length === 0) {
      rects = [{ x: 0.1, y: 0.2, width: 0.55, height: 0.032 }];
    }
    const first = rects[0]!;
    onTextSelected(pageNumber, text, rects, {
      x: wrapRect.left + (first.x + first.width / 2) * wrapRect.width,
      y: wrapRect.top + first.y * wrapRect.height,
    });
  };

  return (
    <div
      role="presentation"
      ref={pageWrapRef}
      className="pdfv-page"
      data-page={pageNumber}
      data-testid={`pdf-page-${pageNumber}`}
      aria-current={active ? 'page' : undefined}
      style={
        {
          '--m10a-page-w': `${widthPx}px`,
          // CSS `aspect-ratio` is width / height, while `ratio` (and so the bitmap) is height / width:
          // handing `ratio` over unchanged squashed every portrait page into a landscape box.
          '--m10a-page-ratio': String(widthPx / heightPx),
        } as CSSProperties
      }
      onMouseUp={handleMouseUp}
    >
      <canvas
        ref={canvasRef}
        className="pdfv-page__canvas"
        data-testid={`pdf-page-canvas-${pageNumber}`}
        width={widthPx}
        height={heightPx}
      />

      {/* Transparent selectable text layer */}
      <div className="pdfv-text" data-testid={`pdf-text-layer-${pageNumber}`}>
        {spans.map((sp, idx) => (
          <span
            key={idx}
            className="pdfv-text__span"
            style={{
              left: `${(sp.x * 100).toFixed(2)}%`,
              top: `${(sp.y * 100).toFixed(2)}%`,
              width: `${(sp.width * 100).toFixed(2)}%`,
              height: `${Math.max(2, sp.height * 100).toFixed(2)}%`,
            }}
          >
            {sp.text}
          </span>
        ))}
      </div>

      {/* Visual annotations & search matches overlay */}
      <div className="pdfv-ann" data-testid={`pdf-annotation-layer-${pageNumber}`}>
        {matches.map((m, idx) => (
          <div
            key={`m-${m.page}-${idx}`}
            className={`pdfv-match ${currentMatchIdx === idx ? 'pdfv-match--current' : ''}`.trim()}
            data-testid={`pdf-search-match-${idx}`}
            style={{
              left: `${(m.x * 100).toFixed(2)}%`,
              top: `${(m.y * 100).toFixed(2)}%`,
              width: `${Math.max(4, m.width * 100).toFixed(2)}%`,
              height: `${Math.max(2.2, m.height * 100).toFixed(2)}%`,
            }}
          />
        ))}

        {annotations.map((ann) =>
          ann.kind === 'highlight' ? (
            ann.rects.map((r, rIdx) => (
              <button
                key={`${ann.id}-r-${rIdx}`}
                type="button"
                className="pdfv-hl"
                data-color={ann.color}
                data-pulse={pulseId === ann.id ? 'true' : undefined}
                data-testid={`pdf-highlight-${ann.id}`}
                aria-label={ann.quote || ann.text}
                title={ann.text}
                style={{
                  left: `${(r.x * 100).toFixed(2)}%`,
                  top: `${(r.y * 100).toFixed(2)}%`,
                  width: `${(r.width * 100).toFixed(2)}%`,
                  height: `${(r.height * 100).toFixed(2)}%`,
                }}
                onClick={(ev) => {
                  ev.stopPropagation();
                  onClickAnnotation(ann);
                }}
              />
            ))
          ) : ann.anchor ? (
            <button
              key={ann.id}
              type="button"
              className="pdfv-pin"
              data-color={ann.color}
              data-pulse={pulseId === ann.id ? 'true' : undefined}
              data-testid={`pdf-note-pin-${ann.id}`}
              aria-label={ann.text}
              title={ann.text}
              style={{
                left: `${(ann.anchor.x * 100).toFixed(2)}%`,
                top: `${(ann.anchor.y * 100).toFixed(2)}%`,
              }}
              onClick={(ev) => {
                ev.stopPropagation();
                onClickAnnotation(ann);
              }}
            >
              <StickyNote size={12} aria-hidden="true" />
            </button>
          ) : null,
        )}
      </div>

      {loading ? (
        <div className="pdfv-page__state">
          <Spinner size={16} />
          <span>{t('pdfRendering', { page: pageNumber })}</span>
        </div>
      ) : null}

      {error ? (
        <div className="pdfv-page__state pdfv-page__state--error">
          <span>{error}</span>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid={`pdf-page-retry-${pageNumber}`}
            onClick={onRetry}
          >
            {t('retry')}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

export function PdfViewer({
  filePath,
  fileName,
  pageCount,
  page,
  onPageChange,
  zoom,
  onZoomChange,
  outline: initialOutline = EMPTY_OUTLINE,
  annotations: initialAnnotations = EMPTY_ANNOTATIONS,
  excerpt,
  embedded = false,
  toolbar = 'full',
  toolbarLeading,
  onCopyDeepLink,
  copiedLink = false,
  onAnnotationPersisted,
}: PdfViewerProps) {
  const { t } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const pushToast = useAppStore((s) => s.pushToast);
  const viewport = useViewport();

  const [railOpen, setRailOpen] = useState(
    () => !embedded && readCurrentViewport().mode === 'desktop',
  );
  const [railTab, setRailTab] = useState<PdfRailTab>('thumbnails');
  const [spread, setSpread] = useState<PdfSpread>('single');
  const [tool, setTool] = useState<PdfTool>('select');
  const [highlightColor, setHighlightColor] = useState<PdfHighlightColor>('yellow');
  const [zoomMenuOpen, setZoomMenuOpen] = useState(false);
  const zoomMenuBtnRef = useRef<HTMLButtonElement | null>(null);
  const closeZoomMenu = useCallback(() => setZoomMenuOpen(false), []);
  const zoomMenuEntries: MenuEntry[] = [
    ...ZOOM_PRESETS.map((lvl) => ({
      id: String(lvl),
      label: `${lvl}%`,
      run: () => onZoomChange(lvl),
    })),
    { id: 'fit-width', label: t('pdfZoomFitWidth'), run: () => onZoomChange('fit-width') },
  ];

  // Each rendered page remembers the scale it was rendered at, so a zoom change re-renders it
  // while the older bitmap stays on screen until the new one arrives.
  const [pageCache, setPageCache] = useState<
    Record<number, { scale: number; dto: PdfRenderedPageDto }>
  >({});
  const [loadingPages, setLoadingPages] = useState<Record<number, boolean>>({});
  const [pageErrors, setPageErrors] = useState<Record<number, string>>({});
  const [detectedTotalPages, setDetectedTotalPages] = useState<number>(Math.max(1, pageCount));
  const [liveOutline, setLiveOutline] = useState<PdfOutlineEntryDto[]>(initialOutline);
  const [localAnnotations, setLocalAnnotations] = useState<PdfVisualAnnotation[]>(() =>
    initialAnnotations.map(dtoToVisualAnnotation),
  );
  const [pulseId, setPulseId] = useState<string | null>(null);

  // Search state
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [searchCase, setSearchCase] = useState(false);
  const [searching, setSearching] = useState(false);
  const [searchHits, setSearchHits] = useState<PdfSearchHitDto[]>([]);
  const [activeHitIdx, setActiveHitIdx] = useState(0);

  // Selection popover & sticky note editor state
  const [selectionDraft, setSelectionDraft] = useState<{
    page: number;
    quote: string;
    rects: PdfRectN[];
    anchor: { x: number; y: number };
  } | null>(null);
  const initialNoteCardDraft = getOpenPdfNoteCardDraft(vaultPath, filePath);
  const [noteDraft, setNoteDraft] = useState<{
    id?: string;
    page: number;
    anchor: { x: number; y: number };
    quote?: string;
    text: string;
    color: PdfHighlightColor;
  } | null>(() =>
    initialNoteCardDraft
      ? {
          ...(initialNoteCardDraft.id ? { id: initialNoteCardDraft.id } : {}),
          page: initialNoteCardDraft.page,
          anchor: initialNoteCardDraft.anchor,
          quote: initialNoteCardDraft.quote,
          text: initialNoteCardDraft.text,
          color: initialNoteCardDraft.color,
        }
      : null,
  );
  const [noteDraftRestored, setNoteDraftRestored] = useState(() => Boolean(initialNoteCardDraft));

  const dismissNoteDraft = useCallback(() => {
    setNoteDraft((cur) => {
      if (cur && !cur.id && cur.text.trim().length > 0) {
        upsertPdfNoteCardDraft(vaultPath, filePath, { ...cur, open: false });
      }
      return null;
    });
  }, [vaultPath, filePath]);

  const scrollRef = useRef<HTMLDivElement>(null);
  const pageJumpRef = useRef<HTMLInputElement>(null);
  const isOverlayRail = embedded || viewport.mode !== 'desktop';

  const closeSearch = useCallback(() => {
    setSearchOpen(false);
    setSearchQuery('');
    setSearchHits([]);
    scrollRef.current?.focus();
  }, []);

  useAndroidBackHandler(selectionDraft !== null, BACK_PRIORITY.POPOVER, () => {
    setSelectionDraft(null);
  });
  useAndroidBackHandler(searchOpen, BACK_PRIORITY.MODAL + 5, closeSearch);
  useAndroidBackHandler(railOpen && isOverlayRail, BACK_PRIORITY.MODAL, () => {
    setRailOpen(false);
  });

  const [stageContentWidth, setStageContentWidth] = useState<number>(0);

  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const horizontalPad = viewport.mode === 'phone' ? 20 : 36;
    const measureClient = () => {
      const cw = Math.round(el.clientWidth);
      const next = cw > 0 ? Math.max(180, cw - horizontalPad) : 0;
      setStageContentWidth((prev) => (prev === next ? prev : next));
    };
    measureClient();
    if (typeof ResizeObserver !== 'undefined') {
      const ro = new ResizeObserver((entries) => {
        const entry = entries[0];
        const rectW = entry?.contentRect?.width ?? 0;
        const next =
          rectW > 0
            ? Math.max(180, Math.floor(rectW) - 4)
            : el.clientWidth > 0
              ? Math.max(180, Math.round(el.clientWidth) - horizontalPad)
              : 0;
        setStageContentWidth((prev) => (prev === next ? prev : next));
      });
      ro.observe(el);
      return () => ro.disconnect();
    }
    window.addEventListener('resize', measureClient);
    return () => window.removeEventListener('resize', measureClient);
  }, [viewport.mode]);

  const totalPages = Math.max(1, pageCount || 1, detectedTotalPages);
  const safePage = Math.min(Math.max(1, page), totalPages);
  const numericZoom = zoom === 'fit-width' ? 110 : zoom;
  const fitPageWidth =
    stageContentWidth > 0
      ? spread === 'two' && viewport.mode === 'desktop'
        ? Math.max(180, Math.floor((stageContentWidth - 16) / 2))
        : stageContentWidth
      : 0;
  const base100Width = fitPageWidth > 0 ? Math.min(640, fitPageWidth) : 640;
  const pageWidthPx =
    zoom === 'fit-width'
      ? fitPageWidth > 0
        ? fitPageWidth
        : Math.round((640 * 110) / 100)
      : Math.max(140, Math.round((base100Width * numericZoom) / 100));
  const renderScale = Math.min(2, Math.max(0.75, numericZoom / 100));

  const renderedPages = useMemo(() => {
    const pages: Record<number, PdfRenderedPageDto> = {};
    for (const [p, entry] of Object.entries(pageCache)) pages[Number(p)] = entry.dto;
    return pages;
  }, [pageCache]);

  // The file and scale renders are currently wanted for. A `pdfRenderPage` call made for any
  // other request (an earlier file or zoom, or after unmount) is dropped when it settles: it
  // touches neither the page cache nor the page count, outline, annotations, errors or loading
  // flags. Updated in a layout effect so no settled promise sees the new props with an old key.
  const activeRequestRef = useRef<string | null>(null);
  // Pages with a render in flight for the active request (`key#page`); a ref, so a re-render
  // between the request and its state update cannot start the same render twice.
  const inFlightRef = useRef<Set<string>>(new Set());
  const requestKey = `${filePath}\u0000${renderScale}`;

  useLayoutEffect(() => {
    activeRequestRef.current = requestKey;
    inFlightRef.current = new Set();
    // Pages still loading belong to the superseded request; the loader starts them again.
    setLoadingPages({});
    setPageErrors({});
    return () => {
      activeRequestRef.current = null;
    };
  }, [requestKey]);

  // Another file: nothing of the previous file's state may remain, while a saved draft for the
  // target file comes back.
  useLayoutEffect(() => {
    setPageCache({});
    setDetectedTotalPages(Math.max(1, pageCount));
    setLiveOutline(initialOutline);
    setLocalAnnotations(initialAnnotations.map(dtoToVisualAnnotation));
    setSelectionDraft(null);
    const saved = getOpenPdfNoteCardDraft(vaultPath, filePath);
    if (saved) {
      setNoteDraft({
        ...(saved.id ? { id: saved.id } : {}),
        page: saved.page,
        anchor: saved.anchor,
        quote: saved.quote,
        text: saved.text,
        color: saved.color,
      });
      setNoteDraftRestored(true);
    } else {
      setNoteDraft(null);
      setNoteDraftRestored(false);
    }
    // Only a new file or vault resets this state; prop updates for the same file have effects of their own.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [vaultPath, filePath]);

  useEffect(() => {
    setDetectedTotalPages(Math.max(1, pageCount));
  }, [pageCount]);

  useEffect(() => {
    setLiveOutline(initialOutline);
  }, [initialOutline]);

  useEffect(() => {
    setLocalAnnotations(initialAnnotations.map(dtoToVisualAnnotation));
  }, [initialAnnotations]);

  // Load rendered page(s) via native Tauri `pdf_render_page` when running in Tauri
  const loadPage = useCallback(
    async (pageNum: number) => {
      if (!filePath || !isTauriRuntime()) return;
      const key = requestKey;
      if (activeRequestRef.current !== key) return;
      const flightKey = `${key}#${pageNum}`;
      if (inFlightRef.current.has(flightKey)) return;
      const inFlight = inFlightRef.current;
      inFlight.add(flightKey);
      const isCurrent = () => activeRequestRef.current === key;
      setLoadingPages((prev) => ({ ...prev, [pageNum]: true }));
      setPageErrors((prev) => {
        const next = { ...prev };
        delete next[pageNum];
        return next;
      });
      try {
        const res = await pdfRenderPage(filePath, pageNum, renderScale);
        if (!isCurrent()) return;
        if (!res || typeof res.totalPages !== 'number') {
          setPageErrors((prev) => ({ ...prev, [pageNum]: t('pdfLoadFailed') }));
          return;
        }
        setPageCache((prev) => ({ ...prev, [pageNum]: { scale: renderScale, dto: res } }));
        if (res.totalPages > 0) setDetectedTotalPages(res.totalPages);
        if (Array.isArray(res.outline) && res.outline.length > 0) setLiveOutline(res.outline);
        if (
          Array.isArray(res.annotations) &&
          res.annotations.length > 0 &&
          initialAnnotations.length === 0
        ) {
          setLocalAnnotations(res.annotations.map(dtoToVisualAnnotation));
        }
      } catch (err) {
        if (!isCurrent()) return;
        setPageErrors((prev) => ({
          ...prev,
          [pageNum]: err instanceof Error ? err.message : t('pdfLoadFailed'),
        }));
      } finally {
        inFlight.delete(flightKey);
        if (isCurrent()) setLoadingPages((prev) => ({ ...prev, [pageNum]: false }));
      }
    },
    [filePath, requestKey, renderScale, initialAnnotations.length, t],
  );

  // Determine visible pages (window around safePage for smooth performance)
  const visiblePageNumbers = useMemo(() => {
    const start = Math.max(1, safePage - 1);
    const end = Math.min(totalPages, spread === 'two' ? safePage + 2 : safePage + 1);
    const nums: number[] = [];
    for (let p = start; p <= end; p += 1) nums.push(p);
    return nums;
  }, [safePage, totalPages, spread]);

  useEffect(() => {
    if (!filePath || !isTauriRuntime()) return;
    for (const p of visiblePageNumbers) {
      if (pageCache[p]?.scale !== renderScale && !loadingPages[p] && !pageErrors[p]) {
        void loadPage(p);
      }
    }
  }, [filePath, visiblePageNumbers, pageCache, renderScale, loadingPages, pageErrors, loadPage]);

  // Run search when query changes
  useEffect(() => {
    const q = searchQuery.trim();
    if (!searchOpen || !q) {
      setSearchHits([]);
      setActiveHitIdx(0);
      return;
    }
    let cancelled = false;
    setSearching(true);

    const runSearch = async () => {
      if (isTauriRuntime() && filePath) {
        try {
          const res = await pdfSearchText(filePath, q, searchCase);
          if (!cancelled) {
            setSearchHits(res.hits);
            setActiveHitIdx(0);
            if (res.hits[0]) onPageChange(res.hits[0].page);
          }
          return;
        } catch {
          // Fall back to client-side search below
        }
      }
      // Client-side search across rendered text / excerpt / fileName
      const needle = searchCase ? q : q.toLowerCase();
      const hits: PdfSearchHitDto[] = [];
      for (let p = 1; p <= Math.min(totalPages, 50); p += 1) {
        const spans =
          renderedPages[p]?.textSpans ??
          synthesizeTextSpans(fileName, p, excerpt, renderedPages[p]?.plainText);
        spans.forEach((sp, idx) => {
          const hay = searchCase ? sp.text : sp.text.toLowerCase();
          const pos = hay.indexOf(needle);
          if (pos >= 0) {
            hits.push({
              page: p,
              index: idx,
              snippet: sp.text,
              matchStart: pos,
              matchEnd: pos + q.length,
              x: sp.x,
              y: sp.y,
              width: Math.max(0.15, sp.width * 0.5),
              height: Math.max(0.025, sp.height),
            });
          }
        });
      }
      if (!cancelled) {
        setSearchHits(hits);
        setActiveHitIdx(0);
        if (hits[0]) onPageChange(hits[0].page);
      }
    };

    const timer = window.setTimeout(() => {
      void runSearch().finally(() => {
        if (!cancelled) setSearching(false);
      });
    }, 150);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [searchOpen, searchQuery, searchCase, filePath, totalPages, renderedPages, fileName, excerpt, onPageChange]);

  const jumpToSearchHit = (nextIdx: number) => {
    if (searchHits.length === 0) return;
    const wrapped = ((nextIdx % searchHits.length) + searchHits.length) % searchHits.length;
    setActiveHitIdx(wrapped);
    const hit = searchHits[wrapped];
    if (hit) onPageChange(hit.page);
  };

  const persistAnnotation = async (ann: Omit<PdfVisualAnnotation, 'id'>): Promise<boolean> => {
    const tempId = `local-${Date.now()}-${Math.floor(Math.random() * 1000)}`;
    const optimistic: PdfVisualAnnotation = { ...ann, id: tempId };
    setLocalAnnotations((prev) => [...prev, optimistic]);
    setSelectionDraft(null);

    if (isTauriRuntime() && filePath) {
      try {
        const rect = ann.rects[0] ?? {
          x: ann.anchor?.x ?? 0.15,
          y: ann.anchor?.y ?? 0.2,
          width: 0.4,
          height: 0.035,
        };
        await pdfAddVisualAnnotation({
          relativePath: filePath,
          page: ann.page,
          kind: ann.kind,
          text: ann.text,
          left: rect.x,
          top: rect.y,
          width: rect.width,
          height: rect.height,
          color: ann.color,
        });
        onAnnotationPersisted?.();
        return true;
      } catch {
        setLocalAnnotations((prev) => prev.filter((a) => a.id !== tempId));
        pushToast({
          id: `pdf-ann-err-${Date.now()}`,
          message: t('pdfAnnotationSaveFailed'),
          tone: 'danger',
        });
        return false;
      }
    } else if (filePath) {
      try {
        (await loadBrowserParity()).browserPdfAddAnnotation({
          relativePath: filePath,
          page: ann.page,
          text: ann.text,
          author: ann.author,
        });
        onAnnotationPersisted?.();
        return true;
      } catch {
        setLocalAnnotations((prev) => prev.filter((a) => a.id !== tempId));
        pushToast({
          id: `pdf-ann-err-${Date.now()}`,
          message: t('pdfAnnotationSaveFailed'),
          tone: 'danger',
        });
        return false;
      }
    }
    return true;
  };

  const handleTextSelected = (
    p: number,
    quote: string,
    rects: PdfRectN[],
    anchor: { x: number; y: number },
  ) => {
    if (tool === 'highlight') {
      void persistAnnotation({
        page: p,
        kind: 'highlight',
        color: highlightColor,
        rects,
        quote,
        text: quote,
      });
      return;
    }
    setSelectionDraft({ page: p, quote, rects, anchor });
  };

  const handleCopyQuote = () => {
    if (!selectionDraft) return;
    const text = `> ${selectionDraft.quote}\n[[${filePath || fileName}#page=${selectionDraft.page}]]`;
    if (typeof navigator !== 'undefined' && navigator.clipboard) {
      void navigator.clipboard.writeText(text);
    }
    pushToast({
      id: `pdf-quote-${Date.now()}`,
      message: t('pdfQuoteCopiedToast'),
      tone: 'success',
    });
    setSelectionDraft(null);
  };

  const handleSaveNoteCard = () => {
    if (!noteDraft) return;
    const draftSnapshot = noteDraft;
    const clean = draftSnapshot.text.trim();
    if (!clean) {
      removePdfNoteCardDraftAt(vaultPath, filePath, draftSnapshot);
      setNoteDraftRestored(false);
      setNoteDraft(null);
      return;
    }
    if (draftSnapshot.id) {
      setLocalAnnotations((prev) =>
        prev.map((a) =>
          a.id === draftSnapshot.id ? { ...a, text: clean, color: draftSnapshot.color } : a,
        ),
      );
      setNoteDraftRestored(false);
      setNoteDraft(null);
      return;
    }
    setNoteDraftRestored(false);
    setNoteDraft(null);
    const saved = persistAnnotation({
      page: draftSnapshot.page,
      kind: 'note',
      color: draftSnapshot.color,
      rects: [],
      anchor: draftSnapshot.anchor,
      quote: draftSnapshot.quote,
      text: clean,
    }).then((ok) => {
      if (ok) {
        removePdfNoteCardDraftAt(vaultPath, filePath, draftSnapshot);
      } else {
        upsertPdfNoteCardDraft(vaultPath, filePath, { ...draftSnapshot, open: true });
        setNoteDraft((cur) => cur ?? draftSnapshot);
        setNoteDraftRestored(true);
      }
    });
    draftSave(saved);
  };

  const handleDeleteNoteCard = () => {
    if (noteDraft?.id) {
      setLocalAnnotations((prev) => prev.filter((a) => a.id !== noteDraft.id));
    }
    if (noteDraft) {
      removePdfNoteCardDraftAt(vaultPath, filePath, noteDraft);
    }
    setNoteDraftRestored(false);
    setNoteDraft(null);
  };

  const handleJumpToAnnotation = (ann: PdfVisualAnnotation) => {
    onPageChange(ann.page);
    setPulseId(ann.id);
    window.setTimeout(() => setPulseId((cur) => (cur === ann.id ? null : cur)), 1800);
  };

  const handleKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement | null;
    if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA')) return;

    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      setSearchOpen(true);
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'b') {
      e.preventDefault();
      setRailOpen((v) => !v);
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'g') {
      e.preventDefault();
      pageJumpRef.current?.focus();
      pageJumpRef.current?.select();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key === '0') {
      e.preventDefault();
      onZoomChange(100);
      return;
    }
    if (e.key === 'ArrowLeft' || e.key === 'PageUp') {
      e.preventDefault();
      onPageChange(Math.max(1, safePage - 1));
    } else if (e.key === 'ArrowRight' || e.key === 'PageDown') {
      e.preventDefault();
      onPageChange(Math.min(totalPages, safePage + 1));
    } else if (e.key === 'Home') {
      e.preventDefault();
      onPageChange(1);
    } else if (e.key === 'End') {
      e.preventDefault();
      onPageChange(totalPages);
    } else if (!e.ctrlKey && !e.metaKey) {
      const k = e.key.toLowerCase();
      if (k === 's') setTool('select');
      else if (k === 'h') setTool('highlight');
      else if (k === 'n') setTool('note');
      else if (tool === 'highlight' && ['1', '2', '3', '4'].includes(k)) {
        setHighlightColor(HIGHLIGHT_COLORS[Number(k) - 1]!);
      }
    }
  };

  const activeChapter = useMemo(() => findActiveOutline(liveOutline, safePage), [liveOutline, safePage]);
  const currentPageAnnotationsCount = useMemo(
    () => localAnnotations.filter((a) => a.page === safePage).length,
    [localAnnotations, safePage],
  );

  const colorLabel = (c: PdfHighlightColor) => {
    switch (c) {
      case 'yellow':
        return t('pdfColorYellow');
      case 'green':
        return t('pdfColorGreen');
      case 'blue':
        return t('pdfColorBlue');
      default:
        return t('pdfColorPink');
    }
  };

  const noteAnchor = useMemo<PopoverAnchor | null>(() => {
    if (!noteDraft) return null;
    const pageEl = scrollRef.current?.querySelector<HTMLElement>(
      `[data-testid="pdf-page-${noteDraft.page}"]`,
    );
    if (pageEl) {
      const r = pageEl.getBoundingClientRect();
      return {
        x: r.left + noteDraft.anchor.x * (r.width || 0),
        y: r.top + noteDraft.anchor.y * (r.height || 0),
      };
    }
    return { x: 24, y: 120 };
  }, [noteDraft]);

  return (
    <div
      role="presentation"
      className={`pdfv ${embedded ? 'pdfv--embedded' : ''}`.trim()}
      data-testid="pdf-viewer"
      data-renderer="canvas"
      data-tool={tool}
      data-spread={spread}
      onKeyDown={handleKeyDown}
    >
      {toolbar !== 'none' ? (
        <div className="pdfv-toolbar bases-toolbar">
          {toolbarLeading ? <div className="pdfv-toolbar__group">{toolbarLeading}</div> : null}

          <div className="pdfv-toolbar__group">
            <button
              type="button"
              className="m10a-iconbtn"
              aria-label={railOpen ? t('pdfSidebarHide') : t('pdfSidebarShow')}
              aria-pressed={railOpen}
              title={railOpen ? t('pdfSidebarHide') : t('pdfSidebarShow')}
              data-testid="pdf-sidebar-toggle"
              onClick={() => setRailOpen((v) => !v)}
            >
              <PanelLeft size={15} />
            </button>
          </div>

          {toolbar === 'full' ? (
            <>
              <div className="pdfv-toolbar__group">
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('pdfPrevPage')}
                  disabled={safePage <= 1}
                  data-testid="pdf-nav-prev"
                  onClick={() => onPageChange(Math.max(1, safePage - 1))}
                >
                  <ChevronUp size={15} />
                </button>
                <input
                  ref={pageJumpRef}
                  type="number"
                  min={1}
                  max={totalPages}
                  className="pdf-page-input"
                  aria-label={t('pdfPageJumpAria')}
                  data-testid="pdf-page-jump-input"
                  value={safePage}
                  onChange={(e) =>
                    onPageChange(Math.max(1, Math.min(totalPages, Number(e.target.value) || 1)))
                  }
                />
                <span className="pdfv-toolbar__total voice-meta" data-testid="pdf-page-total">
                  / {totalPages}
                </span>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('pdfNextPage')}
                  disabled={safePage >= totalPages}
                  data-testid="pdf-nav-next"
                  onClick={() => onPageChange(Math.min(totalPages, safePage + 1))}
                >
                  <ChevronDown size={15} />
                </button>
              </div>

              <div className="pdfv-toolbar__group pdfv-toolbar__zoom">
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('canvasZoomOut')}
                  data-testid="pdf-zoom-dec"
                  onClick={() => onZoomChange(Math.max(50, numericZoom - 15))}
                >
                  <ZoomOut size={15} />
                </button>
                <button
                  ref={zoomMenuBtnRef}
                  type="button"
                  className="m10a-iconbtn pdfv-zoom-val"
                  aria-haspopup="menu"
                  aria-expanded={zoomMenuOpen}
                  data-testid="pdf-zoom-menu-btn"
                  onClick={() => setZoomMenuOpen((v) => !v)}
                >
                  {zoom === 'fit-width' ? t('pdfZoomFitWidth') : `${numericZoom}%`}
                </button>
                <Menu
                  open={zoomMenuOpen}
                  onClose={closeZoomMenu}
                  anchor={{ element: zoomMenuBtnRef.current }}
                  triggerRef={zoomMenuBtnRef}
                  look="m10a"
                  aria-label={t('pdfZoomMenuAria')}
                  testId="pdf-zoom-menu"
                  qaName="pdf-zoom-menu"
                  itemTestIdPrefix="pdf-zoom-preset-"
                  entries={zoomMenuEntries}
                />
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('canvasZoomIn')}
                  data-testid="pdf-zoom-inc"
                  onClick={() => onZoomChange(Math.min(250, numericZoom + 15))}
                >
                  <ZoomIn size={15} />
                </button>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('pdfZoomFitWidth')}
                  title={t('pdfZoomFitWidth')}
                  aria-pressed={zoom === 'fit-width'}
                  data-testid="pdf-zoom-fit-width"
                  onClick={() => onZoomChange('fit-width')}
                >
                  <MoveHorizontal size={15} />
                </button>
              </div>

              <div className="pdfv-toolbar__group">
                <SegmentedControl<PdfSpread>
                  ariaLabel={t('pdfSpreadAria')}
                  testIdPrefix="pdf-spread"
                  value={spread}
                  onChange={setSpread}
                  options={[
                    {
                      value: 'single',
                      label: t('pdfSpreadSingle'),
                      icon: <RectangleVertical size={13} />,
                    },
                    {
                      value: 'two',
                      label: t('pdfSpreadTwoUp'),
                      icon: <BookOpen size={13} />,
                    },
                  ]}
                />
              </div>
            </>
          ) : null}

          <div className="pdfv-toolbar__spacer" />

          <div className="pdfv-toolbar__group" role="radiogroup" aria-label={t('pdfAnnotateModeAria')}>
            <button
              type="button"
              role="radio"
              aria-checked={tool === 'select'}
              className="m10a-iconbtn"
              aria-label={t('pdfToolSelect')}
              title={t('pdfToolSelect')}
              data-testid="pdf-tool-select"
              onClick={() => setTool('select')}
            >
              <TextCursor size={15} />
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={tool === 'highlight'}
              className="m10a-iconbtn"
              aria-label={t('pdfToolHighlight')}
              title={t('pdfToolHighlight')}
              data-testid="pdf-tool-highlight"
              onClick={() => setTool('highlight')}
            >
              <Highlighter size={15} />
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={tool === 'note'}
              className="m10a-iconbtn"
              aria-label={t('pdfToolNote')}
              title={t('pdfToolNote')}
              data-testid="pdf-tool-note"
              onClick={() => setTool('note')}
            >
              <StickyNote size={15} />
            </button>

            {tool === 'highlight' ? (
              <div className="pdfv-hl-dots" role="group" aria-label={t('pdfHighlightColorAria')}>
                {HIGHLIGHT_COLORS.map((c) => (
                  <button
                    key={c}
                    type="button"
                    className="pdfv-hl-dot"
                    data-color={c}
                    aria-label={colorLabel(c)}
                    aria-pressed={highlightColor === c}
                    data-testid={`pdf-hl-color-${c}`}
                    onClick={() => setHighlightColor(c)}
                  />
                ))}
              </div>
            ) : null}
          </div>

          <div className="pdfv-toolbar__group">
            <button
              type="button"
              className="m10a-iconbtn"
              aria-label={t('pdfSearchOpen')}
              aria-pressed={searchOpen}
              title={t('pdfSearchOpen')}
              data-testid="pdf-search-btn"
              onClick={() => setSearchOpen((v) => !v)}
            >
              <Search size={15} />
            </button>
            {toolbar === 'full' && onCopyDeepLink ? (
              <Button
                variant="secondary"
                size="sm"
                icon={copiedLink ? <Check size={14} /> : <Copy size={14} />}
                data-testid="pdf-copy-link-btn"
                onClick={onCopyDeepLink}
                disabled={!filePath}
              >
                {t('pdfCopyLinkBtn')}
              </Button>
            ) : null}
            {toolbar === 'full' ? (
              <Button
                variant="secondary"
                size="sm"
                icon={<Printer size={14} />}
                data-testid="pdf-print-btn"
                onClick={() => window.print()}
              >
                {t('printPdfBtn')}
              </Button>
            ) : null}
          </div>
        </div>
      ) : null}

      <div className="pdfv-body" data-rail={railOpen ? 'open' : 'closed'}>
        {railOpen ? (
          <aside className="pdfv-rail" data-testid="pdf-rail" aria-label={t('pdfSidebarTabsAria')}>
            <SegmentedControl<PdfRailTab>
              ariaLabel={t('pdfSidebarTabsAria')}
              testIdPrefix="pdf-rail-tab"
              value={railTab}
              onChange={setRailTab}
              options={[
                { value: 'thumbnails', label: t('pdfSidebarThumbnails') },
                { value: 'outline', label: t('pdfSidebarOutline') },
                { value: 'annotations', label: t('pdfSidebarAnnotations') },
              ]}
            />

            <div className="pdfv-rail__panel">
              {railTab === 'thumbnails' ? (
                <div className="pdfv-thumbs" data-testid="pdf-thumbnails">
                  {Array.from({ length: Math.min(totalPages, 120) }, (_, i) => i + 1).map((p) => {
                    const thumbData = renderedPages[p]?.imageDataUrl;
                    return (
                      <button
                        key={p}
                        type="button"
                        className="pdfv-thumb"
                        aria-current={p === safePage ? 'page' : undefined}
                        data-testid={`pdf-thumb-${p}`}
                        onClick={() => onPageChange(p)}
                      >
                        <span className="pdfv-thumb__preview">
                          {thumbData ? (
                            <img src={thumbData} alt="" />
                          ) : (
                            <FileText size={18} aria-hidden="true" />
                          )}
                        </span>
                        <span className="pdfv-thumb__num">{p}</span>
                      </button>
                    );
                  })}
                </div>
              ) : railTab === 'outline' ? (
                liveOutline.length === 0 ? (
                  <p className="m10a-empty">{t('pdfOutlineEmpty')}</p>
                ) : (
                  <div className="pdfv-outline" data-testid="pdf-outline-tree">
                    {liveOutline.map((entry, idx) => (
                      <button
                        key={`${entry.title}-${entry.page}-${idx}`}
                        type="button"
                        className={`pdfv-outline__row ${activeChapter?.title === entry.title && activeChapter?.page === entry.page ? 'pdfv-outline__row--active' : ''}`.trim()}
                        style={{ '--m10a-depth': String(entry.level || 0) } as CSSProperties}
                        data-testid={`pdf-outline-row-${idx}`}
                        onClick={() => onPageChange(Math.max(1, entry.page))}
                      >
                        <span className="pdfv-outline__title">{entry.title}</span>
                        <span className="pdfv-outline__page">{entry.page}</span>
                      </button>
                    ))}
                  </div>
                )
              ) : localAnnotations.length === 0 ? (
                <p className="m10a-empty">{t('pdfAnnotationsEmpty')}</p>
              ) : (
                <div className="pdfv-annlist" data-testid="pdf-annotation-list">
                  {localAnnotations.map((ann) => (
                    <button
                      key={ann.id}
                      type="button"
                      className="pdfv-annrow"
                      aria-current={ann.page === safePage ? 'true' : undefined}
                      aria-label={`${ann.text} — ${t('pdfPageAria', { page: ann.page })}`}
                      data-testid={`pdf-annotation-row-${ann.id}`}
                      onClick={() => handleJumpToAnnotation(ann)}
                    >
                      <span className="pdfv-annrow__mark" data-color={ann.color} aria-hidden="true" />
                      <span className="pdfv-annrow__body">
                        <span className="pdfv-annrow__text">{ann.text}</span>
                        <span className="pdfv-annrow__page">
                          {t('pdfPageAria', { page: ann.page })}
                        </span>
                      </span>
                    </button>
                  ))}
                </div>
              )}
            </div>
          </aside>
        ) : null}

        <div className="pdfv-stage" data-tool={tool}>
          <div
            ref={scrollRef}
            className="pdfv-scroll"
            data-testid="pdf-scroll"
            data-spread={spread}
            // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
            tabIndex={0}
          >
            {visiblePageNumbers.map((p) => {
              const rendered = renderedPages[p] ?? null;
              const ratio =
                rendered && rendered.width > 0 && rendered.height > 0
                  ? rendered.height / rendered.width
                  : 1.414;
              const pageMatches = searchHits.filter((h) => h.page === p);
              const activeHitOnPage =
                searchHits[activeHitIdx]?.page === p
                  ? pageMatches.indexOf(searchHits[activeHitIdx]!)
                  : null;
              return (
                <PdfPageCard
                  key={p}
                  pageNumber={p}
                  widthPx={pageWidthPx}
                  ratio={ratio}
                  rendered={rendered}
                  loading={Boolean(loadingPages[p])}
                  error={pageErrors[p] ?? null}
                  fileName={fileName}
                  excerpt={excerpt}
                  active={p === safePage}
                  tool={tool}
                  annotations={localAnnotations.filter((a) => a.page === p)}
                  matches={pageMatches}
                  currentMatchIdx={activeHitOnPage !== null && activeHitOnPage >= 0 ? activeHitOnPage : null}
                  pulseId={pulseId}
                  onRetry={() => void loadPage(p)}
                  onPageClickForNote={(pageNum, anchor) => {
                    if (noteDraft && !noteDraft.id && noteDraft.text.trim().length > 0) {
                      upsertPdfNoteCardDraft(vaultPath, filePath, { ...noteDraft, open: false });
                    }
                    const saved = findPdfNoteCardDraftAt(vaultPath, filePath, pageNum, anchor);
                    const restoredText = saved ? saved.text : '';
                    const next = {
                      page: pageNum,
                      anchor: saved?.anchor ?? anchor,
                      text: restoredText,
                      color: saved?.color ?? highlightColor,
                    };
                    setNoteDraft(next);
                    setNoteDraftRestored(restoredText.length > 0);
                    if (restoredText.length > 0) {
                      upsertPdfNoteCardDraft(vaultPath, filePath, { ...next, open: true });
                    }
                  }}
                  onTextSelected={handleTextSelected}
                  onClickAnnotation={(ann) => {
                    if (ann.kind === 'note') {
                      setNoteDraft({
                        id: ann.id,
                        page: ann.page,
                        anchor: ann.anchor ?? { x: 0.5, y: 0.3 },
                        text: ann.text,
                        color: ann.color,
                      });
                    } else {
                      handleJumpToAnnotation(ann);
                    }
                  }}
                />
              );
            })}
          </div>

          {searchOpen ? (
            <M10aFindBar
              query={searchQuery}
              onQueryChange={setSearchQuery}
              current={activeHitIdx}
              total={searchHits.length}
              searching={searching}
              onPrev={() => jumpToSearchHit(activeHitIdx - 1)}
              onNext={() => jumpToSearchHit(activeHitIdx + 1)}
              onClose={closeSearch}
              placeholder={t('pdfSearchPlaceholder')}
              ariaLabel={t('pdfSearchOpen')}
              caseSensitive={searchCase}
              onToggleCase={() => setSearchCase((v) => !v)}
              variant="floating"
              testIdPrefix="pdf-search"
            />
          ) : null}

          {selectionDraft ? (
            <div
              className="m10a-pill pdfv-selpop"
              role="toolbar"
              aria-label={t('pdfSelectionPopoverAria')}
              data-testid="pdf-selection-popover"
            >
              {HIGHLIGHT_COLORS.map((c) => (
                <button
                  key={c}
                  type="button"
                  className="pdfv-hl-dot"
                  data-color={c}
                  aria-label={colorLabel(c)}
                  data-testid={`pdf-sel-highlight-${c}`}
                  onClick={() =>
                    void persistAnnotation({
                      page: selectionDraft.page,
                      kind: 'highlight',
                      color: c,
                      rects: selectionDraft.rects,
                      quote: selectionDraft.quote,
                      text: selectionDraft.quote,
                    })
                  }
                />
              ))}
              <button
                type="button"
                className="m10a-iconbtn"
                aria-label={t('pdfSelAddNote')}
                title={t('pdfSelAddNote')}
                data-testid="pdf-sel-add-note"
                onClick={() => {
                  if (noteDraft && !noteDraft.id && noteDraft.text.trim().length > 0) {
                    upsertPdfNoteCardDraft(vaultPath, filePath, { ...noteDraft, open: false });
                  }
                  const first = selectionDraft.rects[0];
                  const anchor = {
                    x: first ? Math.min(0.9, first.x + first.width) : 0.8,
                    y: first ? first.y : 0.25,
                  };
                  const saved = findPdfNoteCardDraftAt(
                    vaultPath,
                    filePath,
                    selectionDraft.page,
                    anchor,
                    selectionDraft.quote,
                  );
                  const restoredText = saved ? saved.text : '';
                  const next = {
                    page: selectionDraft.page,
                    anchor: saved?.anchor ?? anchor,
                    quote: selectionDraft.quote,
                    text: restoredText,
                    color: saved?.color ?? highlightColor,
                  };
                  setNoteDraft(next);
                  setNoteDraftRestored(restoredText.length > 0);
                  if (restoredText.length > 0) {
                    upsertPdfNoteCardDraft(vaultPath, filePath, { ...next, open: true });
                  }
                  setSelectionDraft(null);
                }}
              >
                <MessageSquareText size={14} />
              </button>
              <button
                type="button"
                className="m10a-iconbtn"
                aria-label={t('pdfSelCopyQuote')}
                title={t('pdfSelCopyQuote')}
                data-testid="pdf-sel-copy-quote"
                onClick={handleCopyQuote}
              >
                <Quote size={14} />
              </button>
            </div>
          ) : null}

          <Popover
            open={Boolean(noteDraft)}
            onClose={dismissNoteDraft}
            anchor={noteAnchor}
            closeOnScroll={false}
            look="m10a"
            className="pdfv-notecard"
            aria-label={t('pdfToolNote')}
            testId="pdf-note-card"
          >
            {noteDraft ? (
              <>
                {noteDraftRestored && !noteDraft.id && noteDraft.text.trim().length > 0 ? (
                  <div className="capture__draft-bar" data-testid="pdf-note-draft-restored">
                    <span>{t('captureDraftRestored')}</span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-testid="pdf-note-draft-clear"
                      onClick={() => {
                        removePdfNoteCardDraftAt(vaultPath, filePath, noteDraft);
                        setNoteDraftRestored(false);
                        setNoteDraft({ ...noteDraft, text: '' });
                      }}
                    >
                      {t('captureDraftClear')}
                    </Button>
                  </div>
                ) : null}
                <textarea
                  className="b-input pdfv-notecard__text"
                  rows={3}
                  value={noteDraft.text}
                  placeholder={t('pdfNotePlaceholder')}
                  data-testid="pdf-note-text"
                  onChange={(e) => {
                    const next = { ...noteDraft, text: e.target.value };
                    setNoteDraft(next);
                    if (!next.id) {
                      upsertPdfNoteCardDraft(vaultPath, filePath, { ...next, open: true });
                    }
                  }}
                  onKeyDown={(e) => {
                    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                      e.preventDefault();
                      handleSaveNoteCard();
                    }
                  }}
                />
                <div className="pdfv-notecard__actions">
                  <Button
                    type="button"
                    variant="danger"
                    size="sm"
                    data-testid="pdf-note-delete-btn"
                    onClick={handleDeleteNoteCard}
                  >
                    {t('pdfNoteDelete')}
                  </Button>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    data-testid="pdf-note-save-btn"
                    onClick={handleSaveNoteCard}
                  >
                    {t('pdfNoteSave')}
                  </Button>
                </div>
              </>
            ) : null}
          </Popover>
        </div>
      </div>

      <footer className="pdfv-status voice-meta" data-testid="pdf-status">
        <span>
          {activeChapter ? activeChapter.title : t('pdfPagesCount', { count: totalPages })}
        </span>
        {tool === 'note' ? <span>{t('pdfNoteClickHint')}</span> : null}
        <span>{t('pdfPreviewAnnotationsOnPage', { count: currentPageAnnotationsCount })}</span>
      </footer>
    </div>
  );
}
