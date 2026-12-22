import {
  Download,
  FileCode2,
  Moon,
  Redo2,
  Save,
  Trash2,
  Undo2,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type WheelEvent as ReactWheelEvent,
} from 'react';
import { Badge, Button, Chip, Modal, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  pdfRenderPage,
  type AttachmentItem,
  type DrawingElementDto,
  type DrawingPointDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { resolveTokenColorForSvg } from '@/styles/theme';
import { findVaultAttachment, resolveNoteAssetUrl } from './assetUrls';
import {
  allocateDrawingDraftId,
  areDrawingBaselinesEqual,
  areDrawingElementListsEqual,
  clearDrawingBoardDraft,
  getDrawingBoardDraft,
  listDrawingBoardDrafts,
  putAsideDrawingBoardDraft,
  setActiveDrawingDraftSecurity,
  type DrawingBaselineSnapshot,
  type DrawingBoardSessionDraft,
} from './sessionDrafts';
import { DiscardConfirm, useDiscardConfirm } from './useDiscardConfirm';
import { useViewport } from './useViewport';
import {
  buildPressureStrokePath,
  dashArrayFor,
  DrawingBackdropDialog,
  DrawingPaperDialog,
  DrawingSelectionBar,
  DrawingStylePanel,
  getElementBounds,
  INK_SWATCHES,
  InkBackdropButton,
  InkPaperButton,
  InkPaperPatternSvg,
  InkStatusBadges,
  InkToolDock,
  InkZoomPill,
  pointInPolygon,
  type InkBackdrop,
  type InkDash,
  type InkPaper,
  type InkSelectMode,
  type InkStyle,
  type InkStylusState,
  type InkTool,
} from '@/views/m10a/ink/InkControls';

type DrawingFormat = 'svg' | 'excalidraw';
type HandleDir = 'nw' | 'n' | 'ne' | 'e' | 'se' | 's' | 'sw' | 'w';

const CANVAS_WIDTH = 800;
const CANVAS_HEIGHT = 480;
const MIN_ZOOM = 0.1;
const MAX_ZOOM = 8;
const EMPTY_DRAWING_ELEMENTS: DrawingElementDto[] = [];

function serializeBackdropKey(b: InkBackdrop | null): string {
  return b ? JSON.stringify([b.path, b.page, b.opacity, b.visible]) : '';
}

function makeDrawingBaseline(
  width: number,
  height: number,
  els: DrawingElementDto[],
  paper: InkPaper,
  paperSpacing: number,
  backdrop: InkBackdrop | null,
  darkBacking: boolean | null,
): DrawingBaselineSnapshot {
  return {
    width,
    height,
    elements: els,
    paper,
    paperSpacing,
    backdropKey: serializeBackdropKey(backdrop),
    darkBacking,
  };
}

function normalizeLoadedOpacity(opacity: number | undefined, highlighter?: boolean): number {
  if (typeof opacity !== 'number' || !Number.isFinite(opacity)) {
    return highlighter ? 0.4 : 1;
  }
  const unit = opacity > 1 ? opacity / 100 : opacity;
  return Math.max(0.05, Math.min(1, unit));
}

function normalizeLoadedElements(items: DrawingElementDto[]): DrawingElementDto[] {
  return items.map((el) => ({
    ...el,
    opacity: normalizeLoadedOpacity(el.opacity, el.highlighter),
  }));
}

function toProtocolOpacity(opacity: number | undefined, highlighter?: boolean): number {
  const raw =
    typeof opacity === 'number' && Number.isFinite(opacity)
      ? opacity
      : highlighter
        ? 0.4
        : 1;
  const pct = Math.round(raw <= 1 ? raw * 100 : raw);
  return Math.max(5, Math.min(100, pct));
}

function defaultDrawingPath(format: DrawingFormat = 'svg'): string {
  const stamp = new Date().toISOString().replace(/[-:T]/g, '').slice(0, 14);
  return format === 'excalidraw'
    ? `assets/drawing-${stamp}.excalidraw.md`
    : `assets/drawing-${stamp}.svg`;
}

function withFormatExtension(path: string, format: DrawingFormat): string {
  const stripped = path
    .replace(/\.excalidraw\.md$/i, '')
    .replace(/\.excalidraw$/i, '')
    .replace(/\.svg$/i, '');
  const base = stripped.trim() || `assets/drawing-${Date.now()}`;
  return format === 'excalidraw' ? `${base}.excalidraw.md` : `${base}.svg`;
}

function buildArrowHeadPoints(x1: number, y1: number, x2: number, y2: number): string {
  const angle = Math.atan2(y2 - y1, x2 - x1);
  const headLen = 12;
  const a1 = angle - Math.PI / 6;
  const a2 = angle + Math.PI / 6;
  const p1x = x2 - headLen * Math.cos(a1);
  const p1y = y2 - headLen * Math.sin(a1);
  const p2x = x2 - headLen * Math.cos(a2);
  const p2y = y2 - headLen * Math.sin(a2);
  return `${x2.toFixed(1)},${y2.toFixed(1)} ${p1x.toFixed(1)},${p1y.toFixed(1)} ${p2x.toFixed(1)},${p2y.toFixed(1)}`;
}

function resolveLineEndpoints(el: DrawingElementDto): {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
} {
  if (el.points.length >= 2) {
    const first = el.points[0]!;
    const last = el.points[el.points.length - 1]!;
    return { x1: first.x, y1: first.y, x2: last.x, y2: last.y };
  }
  return {
    x1: el.x,
    y1: el.y,
    x2: el.x + el.width,
    y2: el.y + el.height,
  };
}

function translateElement(el: DrawingElementDto, dx: number, dy: number): DrawingElementDto {
  return {
    ...el,
    x: el.x + dx,
    y: el.y + dy,
    points: el.points.map((pt) => ({ ...pt, x: pt.x + dx, y: pt.y + dy })),
    svgPath: undefined,
  };
}

function scaleElementInBounds(
  el: DrawingElementDto,
  oldBox: { x: number; y: number; width: number; height: number },
  newBox: { x: number; y: number; width: number; height: number },
): DrawingElementDto {
  const sx = newBox.width / Math.max(1, oldBox.width);
  const sy = newBox.height / Math.max(1, oldBox.height);
  const mapX = (x: number) => newBox.x + (x - oldBox.x) * sx;
  const mapY = (y: number) => newBox.y + (y - oldBox.y) * sy;
  if (el.points.length > 0) {
    const nextPoints = el.points.map((pt) => ({ ...pt, x: mapX(pt.x), y: mapY(pt.y) }));
    return {
      ...el,
      x: mapX(el.x),
      y: mapY(el.y),
      width: el.width * sx,
      height: el.height * sy,
      points: nextPoints,
      svgPath: undefined,
    };
  }
  return {
    ...el,
    x: mapX(el.x),
    y: mapY(el.y),
    width: Math.max(4, el.width * sx),
    height: Math.max(4, el.height * sy),
    svgPath: undefined,
  };
}

function combinedBounds(items: DrawingElementDto[]): {
  x: number;
  y: number;
  width: number;
  height: number;
} | null {
  if (items.length === 0) return null;
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const el of items) {
    const b = getElementBounds(el);
    if (b.x < minX) minX = b.x;
    if (b.y < minY) minY = b.y;
    if (b.x + b.width > maxX) maxX = b.x + b.width;
    if (b.y + b.height > maxY) maxY = b.y + b.height;
  }
  return {
    x: minX,
    y: minY,
    width: Math.max(12, maxX - minX),
    height: Math.max(12, maxY - minY),
  };
}

function renderDrawingElement(
  el: DrawingElementDto,
  index: number,
  isEraser: boolean,
  usePressure: boolean,
  onErase: (id: string) => void,
) {
  const b = getElementBounds(el);
  const cx = b.x + b.width / 2;
  const cy = b.y + b.height / 2;
  const rotation = el.rotation ?? 0;
  const transform = Math.abs(rotation) > 0.05 ? `rotate(${rotation.toFixed(1)} ${cx.toFixed(1)} ${cy.toFixed(1)})` : undefined;
  const opacity = normalizeLoadedOpacity(el.opacity, el.highlighter);
  const dashArray = dashArrayFor(el.strokeDash as InkDash | undefined, el.strokeWidth);
  const highlighterClass = el.highlighter ? 'ink-highlighter' : undefined;

  const elKey = el.id || `el-${index}`;
  const commonProps = {
    'data-element-id': elKey,
    className: highlighterClass,
    opacity,
    transform,
    style: isEraser ? { cursor: 'pointer' } : undefined,
    onClick: isEraser
      ? (e: ReactMouseEvent) => {
          e.stopPropagation();
          onErase(el.id);
        }
      : undefined,
  };

  switch (el.kind) {
    case 'freedraw': {
      if (el.svgPath && el.svgPath.trim().length > 0 && el.points.length === 0) {
        return (
          <path
            key={elKey}
            {...commonProps}
            d={el.svgPath}
            fill="none"
            stroke={el.strokeColor}
            strokeWidth={el.strokeWidth}
            strokeDasharray={dashArray}
            strokeLinecap={el.highlighter ? 'butt' : 'round'}
            strokeLinejoin="round"
          />
        );
      }
      const { d, filled } = buildPressureStrokePath(
        el.points,
        el.strokeWidth,
        usePressure && !el.highlighter,
      );
      if (filled) {
        return <path key={elKey} {...commonProps} d={d} fill={el.strokeColor} stroke="none" />;
      }
      return (
        <path
          key={elKey}
          {...commonProps}
          d={d}
          fill="none"
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
          strokeDasharray={dashArray}
          strokeLinecap={el.highlighter ? 'butt' : 'round'}
          strokeLinejoin="round"
        />
      );
    }
    case 'rect': {
      return (
        <rect
          key={elKey}
          {...commonProps}
          x={el.x}
          y={el.y}
          width={Math.max(2, el.width)}
          height={Math.max(2, el.height)}
          rx={4}
          fill={el.fillColor && el.fillColor !== 'none' ? el.fillColor : 'none'}
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
          strokeDasharray={dashArray}
        />
      );
    }
    case 'ellipse': {
      const rx = Math.max(2, Math.abs(el.width) / 2);
      const ry = Math.max(2, Math.abs(el.height) / 2);
      const ecx = el.x + el.width / 2;
      const ecy = el.y + el.height / 2;
      return (
        <ellipse
          key={elKey}
          {...commonProps}
          cx={ecx}
          cy={ecy}
          rx={rx}
          ry={ry}
          fill={el.fillColor && el.fillColor !== 'none' ? el.fillColor : 'none'}
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
          strokeDasharray={dashArray}
        />
      );
    }
    case 'line': {
      const { x1, y1, x2, y2 } = resolveLineEndpoints(el);
      return (
        <line
          key={elKey}
          {...commonProps}
          x1={x1}
          y1={y1}
          x2={x2}
          y2={y2}
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
          strokeDasharray={dashArray}
          strokeLinecap="round"
        />
      );
    }
    case 'arrow': {
      const { x1, y1, x2, y2 } = resolveLineEndpoints(el);
      return (
        <g key={elKey} {...commonProps}>
          <line
            x1={x1}
            y1={y1}
            x2={x2}
            y2={y2}
            stroke={el.strokeColor}
            strokeWidth={el.strokeWidth}
            strokeDasharray={dashArray}
            strokeLinecap="round"
          />
          <polygon points={buildArrowHeadPoints(x1, y1, x2, y2)} fill={el.strokeColor} />
        </g>
      );
    }
    case 'text': {
      return (
        <text
          key={elKey}
          {...commonProps}
          x={el.x}
          y={el.y}
          fill={el.strokeColor}
          fontSize={Math.max(14, Math.min(28, el.height || 18))}
          fontFamily="var(--brulion-font-ui)"
        >
          {el.text ?? ''}
        </text>
      );
    }
  }
}

export function DrawingBoardModal() {
  const { t, tp, language } = useI18n();
  const viewport = useViewport();
  const viewportModeRef = useRef(viewport.mode);
  viewportModeRef.current = viewport.mode;
  const client = useAppStore((s) => s.client);
  const open = useAppStore((s) => s.drawingBoardOpen);
  const storeDraftId = useAppStore((s) => s.drawingDraftId);
  const openDrawingBoard = useAppStore((s) => s.openDrawingBoard);
  const closeDrawingBoard = useAppStore((s) => s.closeDrawingBoard);
  const openPage = useAppStore((s) => s.openPage);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const activePageId = useAppStore((s) => s.activePageId);
  const activePage = useAppStore((s) => s.activePage);
  const activePageEncryption = useAppStore((s) => s.activePageEncryption);
  const splitPage = useAppStore((s) => s.splitPage);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const pagesMeta = useAppStore((s) => s.pagesMeta);
  const tree = useAppStore((s) => s.tree);
  const activeDrawingPath = useAppStore((s) => s.activeDrawingPath);
  const insertTargetPageId = useAppStore((s) => s.drawingInsertTargetPageId);
  const drawingsList = useAppStore((s) => s.drawingsList);
  const dark = useAppStore((s) => s.dark);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const readDrawing = useAppStore((s) => s.readDrawing);
  const saveDrawing = useAppStore((s) => s.saveDrawing);
  const importExcalidraw = useAppStore((s) => s.importExcalidraw);

  const [tool, setTool] = useState<InkTool>('freedraw');
  const [selectMode, setSelectMode] = useState<InkSelectMode>('box');
  const [style, setStyle] = useState<InkStyle>({
    strokeColor: INK_SWATCHES[1]!.token,
    fillColor: null,
    strokeWidth: 3,
    dash: 'solid',
    opacity: 1,
  });
  const [stylus, setStylus] = useState<InkStylusState>({
    detected: false,
    pressure: 0.5,
    pressureEnabled: true,
    stylusOnly: false,
  });
  const [stylePanelOpen, setStylePanelOpen] = useState(() => viewport.mode !== 'phone');
  const prevOpenRef = useRef(false);
  const [darkBacking, setDarkBacking] = useState(dark);
  const [paper, setPaper] = useState<InkPaper>('blank');
  const [paperSpacing, setPaperSpacing] = useState(24);
  const [paperDialogOpen, setPaperDialogOpen] = useState(false);
  const [backdropDialogOpen, setBackdropDialogOpen] = useState(false);
  const [backdrop, setBackdrop] = useState<InkBackdrop | null>(null);
  const [attachments, setAttachments] = useState<AttachmentItem[]>([]);

  const [width, setWidth] = useState(CANVAS_WIDTH);
  const [height, setHeight] = useState(CANVAS_HEIGHT);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [isPanning, setIsPanning] = useState(false);
  const [spaceHeld, setSpaceHeld] = useState(false);

  const [format, setFormat] = useState<DrawingFormat>('svg');
  const [filePath, setFilePath] = useState(() => defaultDrawingPath('svg'));
  const [diskPath, setDiskPath] = useState<string | null>(activeDrawingPath);
  const [insertIntoNote, setInsertIntoNote] = useState(
    Boolean(!activeDrawingPath && insertTargetPageId),
  );
  const [textDraft, setTextDraft] = useState('');
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState('');
  const [draftRestored, setDraftRestored] = useState(false);
  const [conflictingStash, setConflictingStash] = useState<DrawingBoardSessionDraft | null>(null);
  const [importingPath, setImportingPath] = useState<string | null>(null);

  const [history, setHistory] = useState<DrawingElementDto[][]>([EMPTY_DRAWING_ELEMENTS]);
  const [historyIndex, setHistoryIndex] = useState(0);
  const [baseline, setBaseline] = useState<DrawingBaselineSnapshot>(() =>
    makeDrawingBaseline(CANVAS_WIDTH, CANVAS_HEIGHT, EMPTY_DRAWING_ELEMENTS, 'blank', 24, null, null),
  );
  const [diskBaseline, setDiskBaseline] = useState<DrawingBaselineSnapshot | null>(null);
  const [draftElement, setDraftElement] = useState<DrawingElementDto | null>(null);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [marquee, setMarquee] = useState<{ x: number; y: number; width: number; height: number } | null>(null);
  const [lassoPoints, setLassoPoints] = useState<Array<{ x: number; y: number }> | null>(null);

  const dragStartRef = useRef<DrawingPointDto | null>(null);
  const panOriginRef = useRef<{ clientX: number; clientY: number; panX: number; panY: number } | null>(null);
  const transformRef = useRef<
    | { kind: 'move'; start: DrawingPointDto; snapshot: DrawingElementDto[] }
    | {
        kind: 'scale';
        dir: HandleDir;
        start: DrawingPointDto;
        origBox: { x: number; y: number; width: number; height: number };
        snapshot: DrawingElementDto[];
      }
    | {
        kind: 'rotate';
        center: { x: number; y: number };
        startAngle: number;
        snapshot: DrawingElementDto[];
      }
    | null
  >(null);
  const svgRef = useRef<SVGSVGElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const darkToggledByHandRef = useRef(false);
  const endedOutcomeByDraftIdRef = useRef<Map<string, 'discarded'>>(new Map());
  const hydratedReadyDraftIdRef = useRef<string | null>(null);
  const skipHydrateForDraftIdRef = useRef<string | null>(null);
  const conflictingStashRef = useRef<DrawingBoardSessionDraft | null>(null);
  conflictingStashRef.current = conflictingStash;

  // Legacy tests that call `useAppStore.setState({ drawingBoardOpen: true })` directly without
  // `openDrawingBoard()` still get a stable per-target `draftId`.
  const fallbackDraftRef = useRef<{ targetKey: string; draftId: string } | null>(null);
  const fallbackTargetKey = `${vaultPath}\u0000${activeDrawingPath ?? ''}\u0000${insertTargetPageId ?? ''}`;
  if (!open || storeDraftId) {
    fallbackDraftRef.current = null;
  } else if (!fallbackDraftRef.current || fallbackDraftRef.current.targetKey !== fallbackTargetKey) {
    fallbackDraftRef.current = {
      targetKey: fallbackTargetKey,
      draftId: allocateDrawingDraftId(),
    };
  }
  const currentDraftId = open ? (storeDraftId ?? fallbackDraftRef.current?.draftId ?? null) : null;

  const elements = history[historyIndex] ?? EMPTY_DRAWING_ELEMENTS;
  const currentBackdropKey = useMemo(() => serializeBackdropKey(backdrop), [backdrop]);
  const dirty = useMemo(() => {
    if (textDraft.trim().length > 0) return true;
    if (paper !== baseline.paper || paperSpacing !== baseline.paperSpacing) return true;
    if (currentBackdropKey !== baseline.backdropKey) return true;
    if (baseline.darkBacking !== null && darkBacking !== baseline.darkBacking) return true;
    return !areDrawingElementListsEqual(elements, baseline.elements);
  }, [
    textDraft,
    paper,
    paperSpacing,
    currentBackdropKey,
    darkBacking,
    baseline,
    elements,
  ]);

  const markCurrentDraftDiscarded = useCallback(() => {
    if (currentDraftId) {
      endedOutcomeByDraftIdRef.current.set(currentDraftId, 'discarded');
      clearDrawingBoardDraft(vaultPath, currentDraftId);
    }
  }, [vaultPath, currentDraftId]);

  const performDiscardAndClose = useCallback(() => {
    markCurrentDraftDiscarded();
    setConflictingStash(null);
    setDraftRestored(false);
    closeDrawingBoard();
  }, [markCurrentDraftDiscarded, closeDrawingBoard]);

  const discard = useDiscardConfirm({
    dirty,
    open,
    busy: saving,
    fallbackFocusRef: stageRef,
    onDiscard: performDiscardAndClose,
  });
  const resetDiscard = discard.reset;

  const guardDiscardAndRun = useCallback(
    (action: () => void) => {
      discard.guardAction(() => {
        if (dirtyRef.current) {
          markCurrentDraftDiscarded();
        }
        action();
      });
    },
    [discard, markCurrentDraftDiscarded],
  );

  const pushElements = useCallback((next: DrawingElementDto[]) => {
    setHistory((prev) => [...prev.slice(0, historyIndex + 1), next].slice(-100));
    setHistoryIndex((idx) => Math.min(idx + 1, 99));
    setDraftRestored(false);
    setSaveError('');
  }, [historyIndex]);

  const replaceCurrentElements = useCallback(
    (next: DrawingElementDto[]) => {
      setHistory((prev) => {
        const copy = [...prev];
        copy[historyIndex] = next;
        return copy;
      });
    },
    [historyIndex],
  );

  // Load attachments list for backdrop picker
  useEffect(() => {
    if (!open || !client) return;
    let cancelled = false;
    void client
      .call('attachments.list', {})
      .then((res) => {
        if (!cancelled) setAttachments(res.items);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [open, client]);

  // The board's theme at the moment of an open/path transition. Read through a ref so a theme
  // flip while open never re-runs the load/reset effect below (it would wipe unsaved strokes).
  const darkRef = useRef(dark);
  darkRef.current = dark;
  const dirtyRef = useRef(dirty);
  dirtyRef.current = dirty;
  const insertTargetPageIdRef = useRef(insertTargetPageId);
  insertTargetPageIdRef.current = insertTargetPageId;

  // A drawing counts as encrypted only when saving it would actually insert into a note whose
  // encrypted content was unlocked while the board was open (R4, R5).
  const targetNoteHasUnlockedSecret = useMemo(() => {
    if (!insertIntoNote || !insertTargetPageId || lockStatus.locked) return false;
    if (
      activePage?.id === insertTargetPageId &&
      activePage.encrypted &&
      activePage.unlocked !== false
    ) {
      return true;
    }
    if (
      splitPage?.id === insertTargetPageId &&
      splitPage.encrypted &&
      splitPage.unlocked !== false
    ) {
      return true;
    }
    if (
      activePageId === insertTargetPageId &&
      activePageEncryption?.pageId === insertTargetPageId &&
      activePageEncryption.inlineSpans.length > 0 &&
      (activePageEncryption.isUnlocked ||
        activePageEncryption.inlineSpans.some((span) => span.decryptedText !== undefined))
    ) {
      return true;
    }
    if (pagesMeta.some((e) => e.id === insertTargetPageId && e.encrypted)) return true;
    if (tree?.folders.some((f) => f.pages.some((p) => p.id === insertTargetPageId && p.encrypted))) {
      return true;
    }
    return false;
  }, [
    insertIntoNote,
    insertTargetPageId,
    lockStatus.locked,
    activePage,
    splitPage,
    activePageId,
    activePageEncryption,
    pagesMeta,
    tree,
  ]);

  const touchedEncryptedByDraftRef = useRef<Map<string, boolean>>(new Map());
  if (currentDraftId && targetNoteHasUnlockedSecret) {
    touchedEncryptedByDraftRef.current.set(currentDraftId, true);
  }
  const targetEncrypted = Boolean(
    insertIntoNote &&
      insertTargetPageId &&
      (targetNoteHasUnlockedSecret ||
        (currentDraftId ? touchedEncryptedByDraftRef.current.get(currentDraftId) : false)),
  );

  useEffect(() => {
    if (!open || !currentDraftId) return;
    setActiveDrawingDraftSecurity(vaultPath, currentDraftId, {
      insertTargetPageId: insertIntoNote ? insertTargetPageId : null,
      targetEncrypted,
    });
    return () => {
      setActiveDrawingDraftSecurity(vaultPath, currentDraftId, null);
    };
  }, [open, vaultPath, currentDraftId, insertIntoNote, insertTargetPageId, targetEncrypted]);

  const snapshotsByDraftIdRef = useRef<
    Map<
      string,
      {
        dirty: boolean;
        vaultPath: string;
        draft: Omit<DrawingBoardSessionDraft, 'savedAtMs'>;
      }
    >
  >(new Map());

  // Only record a live snapshot for `currentDraftId` after local React state has hydrated for that
  // exact `draftId`, never overwriting the outgoing draft's snapshot during a target transition.
  if (open && currentDraftId && hydratedReadyDraftIdRef.current === currentDraftId) {
    snapshotsByDraftIdRef.current.set(currentDraftId, {
      dirty,
      vaultPath,
      draft: {
        draftId: currentDraftId,
        vaultPath,
        activeDrawingPath,
        diskPath,
        insertTargetPageId,
        targetEncrypted,
        insertIntoNote,
        filePath,
        format,
        width,
        height,
        darkBacking,
        paper,
        paperSpacing,
        backdrop,
        history,
        historyIndex,
        baseline,
        diskBaseline,
        textDraft,
        zoom,
        pan,
      },
    });
  }

  useEffect(() => {
    if (!open || dirty || !currentDraftId) return;
    if (hydratedReadyDraftIdRef.current !== currentDraftId) return;
    if (conflictingStashRef.current?.draftId === currentDraftId) return;
    clearDrawingBoardDraft(vaultPath, currentDraftId);
  }, [open, dirty, vaultPath, currentDraftId]);

  // A pristine new board follows the app theme for its backing; anything drawn, saved, loaded or
  // toggled by hand keeps its own backing.
  useEffect(() => {
    if (
      !open ||
      activeDrawingPath ||
      diskPath !== null ||
      baseline.darkBacking !== null ||
      dirtyRef.current ||
      darkToggledByHandRef.current
    ) {
      return;
    }
    setDarkBacking(dark);
  }, [dark, open, activeDrawingPath, diskPath, baseline.darkBacking]);

  useEffect(() => {
    const wasOpen = prevOpenRef.current;
    prevOpenRef.current = open;
    if (open && !wasOpen) {
      setStylePanelOpen(viewportModeRef.current !== 'phone');
    }
  }, [open]);

  const applyStashedDraft = useCallback(
    (
      stashed: DrawingBoardSessionDraft,
      nextBaseline?: DrawingBaselineSnapshot,
      nextDiskBaseline?: DrawingBaselineSnapshot | null,
    ) => {
      const resolvedBaseline = nextBaseline ?? stashed.baseline;
      const resolvedDiskBaseline =
        nextDiskBaseline !== undefined ? nextDiskBaseline : stashed.diskBaseline;
      const resolvedInsertIntoNote =
        stashed.insertTargetPageId !== null ? stashed.insertIntoNote : false;
      darkToggledByHandRef.current = true;
      setFilePath(stashed.filePath);
      setDiskPath(stashed.diskPath);
      setFormat(stashed.format);
      setWidth(stashed.width);
      setHeight(stashed.height);
      setDarkBacking(stashed.darkBacking);
      setPaper(stashed.paper);
      setPaperSpacing(stashed.paperSpacing);
      setBackdrop(stashed.backdrop);
      setHistory(stashed.history);
      setHistoryIndex(stashed.historyIndex);
      setBaseline(resolvedBaseline);
      setDiskBaseline(resolvedDiskBaseline);
      setTextDraft(stashed.textDraft);
      setZoom(stashed.zoom);
      setPan(stashed.pan);
      setInsertIntoNote(resolvedInsertIntoNote);
      setConflictingStash(null);
      setDraftRestored(true);
      if (stashed.targetEncrypted) {
        touchedEncryptedByDraftRef.current.set(stashed.draftId, true);
      }
      const restoredElements = stashed.history[stashed.historyIndex] ?? EMPTY_DRAWING_ELEMENTS;
      const restoredBackdropKey = serializeBackdropKey(stashed.backdrop);
      const restoredDirty =
        stashed.textDraft.trim().length > 0 ||
        stashed.paper !== resolvedBaseline.paper ||
        stashed.paperSpacing !== resolvedBaseline.paperSpacing ||
        restoredBackdropKey !== resolvedBaseline.backdropKey ||
        (resolvedBaseline.darkBacking !== null &&
          stashed.darkBacking !== resolvedBaseline.darkBacking) ||
        !areDrawingElementListsEqual(restoredElements, resolvedBaseline.elements);
      hydratedReadyDraftIdRef.current = stashed.draftId;
      snapshotsByDraftIdRef.current.set(stashed.draftId, {
        dirty: restoredDirty,
        vaultPath: stashed.vaultPath,
        draft: {
          ...stashed,
          insertIntoNote: resolvedInsertIntoNote,
          baseline: resolvedBaseline,
          diskBaseline: resolvedDiskBaseline,
        },
      });
    },
    [],
  );

  // Unified draft-ID lifecycle: every open board session is bound to `(vaultPath, currentDraftId)`.
  // Every ending is one of three explicit acts on `myDraftId`: saved (clears stash, updates
  // baseline), discarded (`endedOutcomeByDraftIdRef` marks `myDraftId` and deletes stash), or put
  // aside (the default whenever `myDraftId` ends dirty and its target note did not just lock).
  useEffect(() => {
    if (!open || !currentDraftId) {
      hydratedReadyDraftIdRef.current = null;
      return;
    }
    const myDraftId = currentDraftId;
    const myVaultPath = vaultPath;
    endedOutcomeByDraftIdRef.current.delete(myDraftId);

    const finalizeOnExit = () => {
      const wasHydrated = hydratedReadyDraftIdRef.current === myDraftId;
      if (wasHydrated) {
        hydratedReadyDraftIdRef.current = null;
      }
      const outcome = endedOutcomeByDraftIdRef.current.get(myDraftId);
      const snap = snapshotsByDraftIdRef.current.get(myDraftId);
      snapshotsByDraftIdRef.current.delete(myDraftId);
      if (outcome === 'discarded') {
        clearDrawingBoardDraft(myVaultPath, myDraftId);
        touchedEncryptedByDraftRef.current.delete(myDraftId);
        return;
      }
      if (!wasHydrated) {
        return;
      }
      if (snap && snap.dirty) {
        const live = useAppStore.getState();
        const targetPage = snap.draft.insertIntoNote ? snap.draft.insertTargetPageId : null;
        const lockedNow =
          Boolean(snap.draft.targetEncrypted && targetPage !== null) &&
          (live.lockStatus.locked ||
            live.lockStatus.keyringCount === 0 ||
            (live.activePage?.id === targetPage &&
              live.activePage.encrypted &&
              live.activePage.unlocked === false) ||
            (live.splitPage?.id === targetPage &&
              live.splitPage.encrypted &&
              live.splitPage.unlocked === false) ||
            (live.activePageId === targetPage &&
              live.activePageEncryption?.pageId === targetPage &&
              live.activePageEncryption.inlineSpans.length > 0 &&
              !live.activePageEncryption.isUnlocked &&
              !live.activePageEncryption.inlineSpans.some((s) => s.decryptedText !== undefined)));
        if (lockedNow) {
          clearDrawingBoardDraft(myVaultPath, myDraftId);
          touchedEncryptedByDraftRef.current.delete(myDraftId);
          return;
        }
        putAsideDrawingBoardDraft(myVaultPath, snap.draft);
      } else if (conflictingStashRef.current?.draftId !== myDraftId) {
        clearDrawingBoardDraft(myVaultPath, myDraftId);
      }
    };

    if (skipHydrateForDraftIdRef.current === myDraftId) {
      skipHydrateForDraftIdRef.current = null;
      hydratedReadyDraftIdRef.current = myDraftId;
      return finalizeOnExit;
    }

    let cancelled = false;
    hydratedReadyDraftIdRef.current = null;
    resetDiscard();
    setDraftElement(null);
    setSelectedIds([]);
    setMarquee(null);
    setLassoPoints(null);
    setSaveError('');
    setConflictingStash(null);
    dragStartRef.current = null;

    const stashed = getDrawingBoardDraft(myVaultPath, myDraftId);
    const pathToReadFromDisk = stashed ? stashed.diskPath : activeDrawingPath;

    if (stashed) {
      // Hydrate the stashed draft immediately on frame 0 so there is no empty-canvas flash and any
      // stroke drawn or interruption before an async disk check finishes is never lost.
      applyStashedDraft(stashed);
      if (!pathToReadFromDisk) {
        return () => {
          cancelled = true;
          finalizeOnExit();
        };
      }
      void readDrawing(pathToReadFromDisk).then(
        (scene) => {
          if (cancelled) return;
          const latestDraft =
            snapshotsByDraftIdRef.current.get(myDraftId)?.draft
              ? {
                  ...stashed,
                  ...snapshotsByDraftIdRef.current.get(myDraftId)!.draft,
                  savedAtMs: stashed.savedAtMs,
                }
              : stashed;
          if (!scene) {
            putAsideDrawingBoardDraft(myVaultPath, latestDraft);
            const diskDraftId = allocateDrawingDraftId();
            const emptySnap = makeDrawingBaseline(
              CANVAS_WIDTH,
              CANVAS_HEIGHT,
              EMPTY_DRAWING_ELEMENTS,
              'blank',
              24,
              null,
              null,
            );
            setConflictingStash(latestDraft);
            setDraftRestored(false);
            setHistory([EMPTY_DRAWING_ELEMENTS]);
            setHistoryIndex(0);
            setBaseline(emptySnap);
            setDiskBaseline(null);
            snapshotsByDraftIdRef.current.delete(myDraftId);
            hydratedReadyDraftIdRef.current = diskDraftId;
            skipHydrateForDraftIdRef.current = diskDraftId;
            useAppStore.setState({ drawingDraftId: diskDraftId });
            return;
          }
          const loadedWidth = scene.width || CANVAS_WIDTH;
          const loadedHeight = scene.height || CANVAS_HEIGHT;
          const loadedPaper = (scene.paperPattern as InkPaper) || 'blank';
          const loadedSpacing = scene.paperSpacing || 24;
          let loadedBackdrop: InkBackdrop | null = null;
          if (scene.backdropPath) {
            const isPdf = scene.backdropPath.toLowerCase().endsWith('.pdf');
            loadedBackdrop = {
              path: scene.backdropPath,
              url: '',
              kind: isPdf ? 'pdf' : 'image',
              page: scene.backdropPage || 1,
              pageCount: 1,
              opacity: scene.backdropOpacity ?? 0.5,
              visible: true,
            };
          }
          const loadedElements = normalizeLoadedElements(scene.elements);
          const currentDiskBaseline = makeDrawingBaseline(
            loadedWidth,
            loadedHeight,
            loadedElements,
            loadedPaper,
            loadedSpacing,
            loadedBackdrop,
            scene.darkBacking,
          );
          const expectedDiskBaseline = stashed.diskBaseline ?? stashed.baseline;
          if (areDrawingBaselinesEqual(currentDiskBaseline, expectedDiskBaseline)) {
            setDiskBaseline(currentDiskBaseline);
            return;
          }
          // The file changed on disk since the stash was taken (sync, another device): preserve
          // `latestDraft` (including any strokes added before `readDrawing` resolved) under its
          // own `draftId`, switch the clean disk view onto a fresh `draftId`, and offer the chip.
          putAsideDrawingBoardDraft(myVaultPath, latestDraft);
          const diskDraftId = allocateDrawingDraftId();
          setConflictingStash(latestDraft);
          setDraftRestored(false);
          setWidth(loadedWidth);
          setHeight(loadedHeight);
          setDarkBacking(scene.darkBacking);
          setPaper(loadedPaper);
          setPaperSpacing(loadedSpacing);
          setBackdrop(loadedBackdrop);
          setHistory([loadedElements]);
          setHistoryIndex(0);
          setBaseline(currentDiskBaseline);
          setDiskBaseline(currentDiskBaseline);
          setInsertIntoNote(false);
          snapshotsByDraftIdRef.current.delete(myDraftId);
          hydratedReadyDraftIdRef.current = diskDraftId;
          skipHydrateForDraftIdRef.current = diskDraftId;
          useAppStore.setState({ drawingDraftId: diskDraftId });
        },
        () => {},
      );
      return () => {
        cancelled = true;
        finalizeOnExit();
      };
    }

    darkToggledByHandRef.current = false;
    setDraftRestored(false);
    setTextDraft('');
    setZoom(1);
    setPan({ x: 0, y: 0 });
    setInsertIntoNote(Boolean(!activeDrawingPath && insertTargetPageId));
    const emptyBaseline = makeDrawingBaseline(
      CANVAS_WIDTH,
      CANVAS_HEIGHT,
      EMPTY_DRAWING_ELEMENTS,
      'blank',
      24,
      null,
      null,
    );
    setBaseline(emptyBaseline);
    setDiskBaseline(null);
    hydratedReadyDraftIdRef.current = myDraftId;

    if (pathToReadFromDisk) {
      setFilePath(pathToReadFromDisk);
      setDiskPath(pathToReadFromDisk);
      setFormat(
        pathToReadFromDisk.toLowerCase().includes('.excalidraw') ? 'excalidraw' : 'svg',
      );
      // Clear the previous drawing at once so a slow read never shows (or saves over) it.
      setBackdrop(null);
      setHistory([EMPTY_DRAWING_ELEMENTS]);
      setHistoryIndex(0);
      void readDrawing(pathToReadFromDisk).then(
        (scene) => {
          if (cancelled || !scene) return;
          const loadedWidth = scene.width || CANVAS_WIDTH;
          const loadedHeight = scene.height || CANVAS_HEIGHT;
          const loadedPaper = (scene.paperPattern as InkPaper) || 'blank';
          const loadedSpacing = scene.paperSpacing || 24;
          let loadedBackdrop: InkBackdrop | null = null;
          if (scene.backdropPath) {
            const isPdf = scene.backdropPath.toLowerCase().endsWith('.pdf');
            loadedBackdrop = {
              path: scene.backdropPath,
              url: '',
              kind: isPdf ? 'pdf' : 'image',
              page: scene.backdropPage || 1,
              pageCount: 1,
              opacity: scene.backdropOpacity ?? 0.5,
              visible: true,
            };
          }
          const loadedElements = normalizeLoadedElements(scene.elements);
          const currentDiskBaseline = makeDrawingBaseline(
            loadedWidth,
            loadedHeight,
            loadedElements,
            loadedPaper,
            loadedSpacing,
            loadedBackdrop,
            scene.darkBacking,
          );

          setWidth(loadedWidth);
          setHeight(loadedHeight);
          setDarkBacking(scene.darkBacking);
          setPaper(loadedPaper);
          setPaperSpacing(loadedSpacing);
          setBackdrop(loadedBackdrop);
          setHistory((prev) =>
            prev.length <= 1 && (prev[0]?.length ?? 0) === 0
              ? [loadedElements]
              : [loadedElements, ...prev.slice(1).map((stepEls) => [...loadedElements, ...stepEls])],
          );
          setBaseline(currentDiskBaseline);
          setDiskBaseline(currentDiskBaseline);
        },
        () => {},
      );
    } else {
      setFormat('svg');
      setFilePath(defaultDrawingPath('svg'));
      setDiskPath(null);
      setWidth(CANVAS_WIDTH);
      setHeight(CANVAS_HEIGHT);
      setDarkBacking(darkRef.current);
      setPaper('blank');
      setPaperSpacing(24);
      setBackdrop(null);
      setHistory([EMPTY_DRAWING_ELEMENTS]);
      setHistoryIndex(0);
    }
    return () => {
      cancelled = true;
      finalizeOnExit();
    };
  }, [
    open,
    vaultPath,
    currentDraftId,
    activeDrawingPath,
    insertTargetPageId,
    readDrawing,
    resetDiscard,
    applyStashedDraft,
  ]);

  // Resolve a saved image backdrop (stored by path only) into a displayable URL: the vault
  // attachment's preview URL (browser/WASM), or the asset protocol URL on Tauri.
  useEffect(() => {
    if (!backdrop || backdrop.kind !== 'image' || backdrop.url) return;
    const path = backdrop.path;
    const hit = findVaultAttachment(path, attachments);
    const url = hit
      ? resolveNoteAssetUrl(hit.path, vaultPath, attachments)
      : isTauriRuntime() && path.trim()
        ? resolveNoteAssetUrl(path, vaultPath, attachments)
        : null;
    if (!url) return;
    setBackdrop((prev) => (prev && prev.path === path && !prev.url ? { ...prev, url } : prev));
  }, [backdrop, attachments, vaultPath]);

  // Resolve PDF backdrop page bitmap via Tauri when backdrop is a PDF
  useEffect(() => {
    if (!backdrop || backdrop.kind !== 'pdf' || !isTauriRuntime()) return;
    let cancelled = false;
    void pdfRenderPage(backdrop.path, backdrop.page, 1.25)
      .then((res) => {
        if (cancelled) return;
        setBackdrop((prev) =>
          prev && prev.path === backdrop.path
            ? {
                ...prev,
                url: res.imageDataUrl ?? prev.url,
                pageCount: Math.max(1, res.totalPages),
              }
            : prev,
        );
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [backdrop?.path, backdrop?.page, backdrop?.kind]);

  const viewBoxW = width / zoom;
  const viewBoxH = height / zoom;
  const viewBoxStr = `${pan.x} ${pan.y} ${viewBoxW} ${viewBoxH}`;

  const toCanvasPoint = (e: ReactPointerEvent<SVGSVGElement>): DrawingPointDto => {
    const svg = svgRef.current;
    const rawPressure =
      typeof e.pressure === 'number' && Number.isFinite(e.pressure) && e.pressure > 0
        ? e.pressure
        : 0.5;
    if (!svg) return { x: 100, y: 100, pressure: rawPressure };
    const rect = svg.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) {
      return {
        x: Math.round(e.clientX || 120),
        y: Math.round(e.clientY || 120),
        pressure: rawPressure,
      };
    }
    const x = pan.x + ((e.clientX - rect.left) / rect.width) * viewBoxW;
    const y = pan.y + ((e.clientY - rect.top) / rect.height) * viewBoxH;
    return {
      x: Math.round(x * 10) / 10,
      y: Math.round(y * 10) / 10,
      pressure: rawPressure,
    };
  };

  const trackStylus = (e: ReactPointerEvent<SVGSVGElement>) => {
    if (e.pointerType === 'pen') {
      const pressure =
        typeof e.pressure === 'number' && Number.isFinite(e.pressure) && e.pressure > 0
          ? e.pressure
          : 0.5;
      setStylus((prev) => ({ ...prev, detected: true, pressure }));
    }
  };

  const handleStyleChange = (patch: Partial<InkStyle>) => {
    setStyle((prev) => ({ ...prev, ...patch }));
    if (selectedIds.length > 0) {
      const idSet = new Set(selectedIds);
      pushElements(
        elements.map((el) =>
          idSet.has(el.id)
            ? {
                ...el,
                ...(patch.strokeColor !== undefined ? { strokeColor: patch.strokeColor } : {}),
                ...(patch.fillColor !== undefined
                  ? { fillColor: patch.fillColor ?? 'none' }
                  : {}),
                ...(patch.strokeWidth !== undefined ? { strokeWidth: patch.strokeWidth } : {}),
                ...(patch.dash !== undefined ? { strokeDash: patch.dash } : {}),
                ...(patch.opacity !== undefined ? { opacity: patch.opacity } : {}),
              }
            : el,
        ),
      );
    }
  };

  const handleEraseElement = (id: string) => {
    const next = elements.filter((el) => el.id !== id);
    if (next.length !== elements.length) {
      pushElements(next);
      setSelectedIds((prev) => prev.filter((s) => s !== id));
    }
  };

  const expandSelectionWithGroups = useCallback(
    (ids: string[]): string[] => {
      const groupIds = new Set<string>();
      for (const el of elements) {
        if (ids.includes(el.id) && el.groupId) groupIds.add(el.groupId);
      }
      if (groupIds.size === 0) return Array.from(new Set(ids));
      return Array.from(
        new Set([
          ...ids,
          ...elements.filter((el) => el.groupId && groupIds.has(el.groupId)).map((el) => el.id),
        ]),
      );
    },
    [elements],
  );

  const selectedElements = useMemo(() => {
    const idSet = new Set(selectedIds);
    return elements.filter((el) => idSet.has(el.id));
  }, [elements, selectedIds]);

  const selectionBounds = useMemo(() => combinedBounds(selectedElements), [selectedElements]);

  const handlePointerDown = (e: ReactPointerEvent<SVGSVGElement>) => {
    discard.noteWorkFocus(stageRef.current);
    if (stylus.stylusOnly && e.pointerType === 'touch') {
      return;
    }
    trackStylus(e);

    if (tool === 'hand' || spaceHeld || e.button === 1) {
      setIsPanning(true);
      panOriginRef.current = {
        clientX: e.clientX,
        clientY: e.clientY,
        panX: pan.x,
        panY: pan.y,
      };
      return;
    }

    if (tool === 'eraser') return;

    const pt = toCanvasPoint(e);

    if (tool === 'select') {
      // Check if clicking inside an existing selected bounding box -> move
      if (
        selectionBounds &&
        pt.x >= selectionBounds.x &&
        pt.x <= selectionBounds.x + selectionBounds.width &&
        pt.y >= selectionBounds.y &&
        pt.y <= selectionBounds.y + selectionBounds.height &&
        !e.shiftKey
      ) {
        transformRef.current = { kind: 'move', start: pt, snapshot: elements };
        return;
      }

      // Hit-test topmost element
      for (let i = elements.length - 1; i >= 0; i -= 1) {
        const el = elements[i]!;
        const b = getElementBounds(el);
        const pad = 6;
        if (
          pt.x >= b.x - pad &&
          pt.x <= b.x + b.width + pad &&
          pt.y >= b.y - pad &&
          pt.y <= b.y + b.height + pad
        ) {
          const nextSel = e.shiftKey
            ? selectedIds.includes(el.id)
              ? selectedIds.filter((s) => s !== el.id)
              : expandSelectionWithGroups([...selectedIds, el.id])
            : expandSelectionWithGroups([el.id]);
          setSelectedIds(nextSel);
          transformRef.current = { kind: 'move', start: pt, snapshot: elements };
          return;
        }
      }

      // Empty space -> start marquee or lasso
      if (!e.shiftKey) setSelectedIds([]);
      dragStartRef.current = pt;
      if (selectMode === 'lasso') {
        setLassoPoints([pt]);
      } else {
        setMarquee({ x: pt.x, y: pt.y, width: 0, height: 0 });
      }
      return;
    }

    const id = `el-${Date.now()}-${Math.floor(Math.random() * 10000)}`;

    if (tool === 'text') {
      const label = textDraft.trim() || t('drawingDefaultText');
      pushElements([
        ...elements,
        {
          id,
          kind: 'text',
          x: pt.x,
          y: pt.y,
          width: Math.max(60, label.length * 10),
          height: 20,
          points: [],
          strokeColor: style.strokeColor,
          strokeWidth: style.strokeWidth,
          opacity: style.opacity,
          text: label,
        },
      ]);
      setTextDraft('');
      return;
    }

    dragStartRef.current = pt;
    if (tool === 'freedraw' || tool === 'highlighter') {
      const isHl = tool === 'highlighter';
      setDraftElement({
        id,
        kind: 'freedraw',
        x: pt.x,
        y: pt.y,
        width: 0,
        height: 0,
        points: [pt],
        strokeColor: style.strokeColor,
        strokeWidth: isHl ? Math.max(12, style.strokeWidth) : style.strokeWidth,
        strokeDash: isHl ? 'solid' : style.dash,
        opacity: isHl ? 0.4 : style.opacity,
        highlighter: isHl,
      });
    } else if (tool === 'rect' || tool === 'ellipse') {
      setDraftElement({
        id,
        kind: tool,
        x: pt.x,
        y: pt.y,
        width: 2,
        height: 2,
        points: [],
        strokeColor: style.strokeColor,
        fillColor: style.fillColor ?? undefined,
        strokeWidth: style.strokeWidth,
        strokeDash: style.dash,
        opacity: style.opacity,
      });
    } else if (tool === 'line' || tool === 'arrow') {
      setDraftElement({
        id,
        kind: tool,
        x: pt.x,
        y: pt.y,
        width: 0,
        height: 0,
        points: [pt, pt],
        strokeColor: style.strokeColor,
        strokeWidth: style.strokeWidth,
        strokeDash: style.dash,
        opacity: style.opacity,
      });
    }
  };

  const handlePointerMove = (e: ReactPointerEvent<SVGSVGElement>) => {
    if (stylus.stylusOnly && e.pointerType === 'touch') return;
    trackStylus(e);

    if (panOriginRef.current) {
      const svg = svgRef.current;
      const rect = svg?.getBoundingClientRect();
      const scaleX = rect && rect.width > 0 ? viewBoxW / rect.width : 1;
      const scaleY = rect && rect.height > 0 ? viewBoxH / rect.height : 1;
      const dx = (e.clientX - panOriginRef.current.clientX) * scaleX;
      const dy = (e.clientY - panOriginRef.current.clientY) * scaleY;
      setPan({
        x: Math.round(panOriginRef.current.panX - dx),
        y: Math.round(panOriginRef.current.panY - dy),
      });
      return;
    }

    if (transformRef.current) {
      const pt = toCanvasPoint(e);
      const idSet = new Set(selectedIds);
      const tr = transformRef.current;
      if (tr.kind === 'move') {
        const dx = pt.x - tr.start.x;
        const dy = pt.y - tr.start.y;
        replaceCurrentElements(
          tr.snapshot.map((el) => (idSet.has(el.id) ? translateElement(el, dx, dy) : el)),
        );
      } else if (tr.kind === 'scale') {
        const dx = pt.x - tr.start.x;
        const dy = pt.y - tr.start.y;
        const ob = tr.origBox;
        let x = ob.x;
        let y = ob.y;
        let w = ob.width;
        let h = ob.height;
        if (tr.dir.includes('e')) w = Math.max(12, ob.width + dx);
        if (tr.dir.includes('s')) h = Math.max(12, ob.height + dy);
        if (tr.dir.includes('w')) {
          const nw = Math.max(12, ob.width - dx);
          x = ob.x + (ob.width - nw);
          w = nw;
        }
        if (tr.dir.includes('n')) {
          const nh = Math.max(12, ob.height - dy);
          y = ob.y + (ob.height - nh);
          h = nh;
        }
        const nextBox = { x, y, width: w, height: h };
        replaceCurrentElements(
          tr.snapshot.map((el) => (idSet.has(el.id) ? scaleElementInBounds(el, ob, nextBox) : el)),
        );
      } else if (tr.kind === 'rotate') {
        const curAngle = Math.atan2(pt.y - tr.center.y, pt.x - tr.center.x);
        let deg = ((curAngle - tr.startAngle) * 180) / Math.PI;
        if (e.shiftKey) deg = Math.round(deg / 15) * 15;
        replaceCurrentElements(
          tr.snapshot.map((el) =>
            idSet.has(el.id) ? { ...el, rotation: (el.rotation ?? 0) + deg } : el,
          ),
        );
      }
      return;
    }

    const start = dragStartRef.current;
    if (!start) return;
    const pt = toCanvasPoint(e);

    if (tool === 'select') {
      if (selectMode === 'lasso' && lassoPoints) {
        setLassoPoints((prev) => (prev ? [...prev, pt] : [pt]));
      } else if (marquee) {
        setMarquee({
          x: Math.min(start.x, pt.x),
          y: Math.min(start.y, pt.y),
          width: Math.abs(pt.x - start.x),
          height: Math.abs(pt.y - start.y),
        });
      }
      return;
    }

    if (!draftElement) return;
    if (draftElement.kind === 'freedraw') {
      setDraftElement({ ...draftElement, points: [...draftElement.points, pt] });
    } else if (draftElement.kind === 'rect' || draftElement.kind === 'ellipse') {
      setDraftElement({
        ...draftElement,
        x: Math.min(start.x, pt.x),
        y: Math.min(start.y, pt.y),
        width: Math.abs(pt.x - start.x),
        height: Math.abs(pt.y - start.y),
      });
    } else if (draftElement.kind === 'line' || draftElement.kind === 'arrow') {
      setDraftElement({
        ...draftElement,
        x: start.x,
        y: start.y,
        width: pt.x - start.x,
        height: pt.y - start.y,
        points: [start, pt],
      });
    }
  };

  const handlePointerUp = () => {
    if (panOriginRef.current) {
      panOriginRef.current = null;
      setIsPanning(false);
      return;
    }

    if (transformRef.current) {
      const snapshot = transformRef.current.snapshot;
      transformRef.current = null;
      // Push committed transform onto undo stack
      setHistory((prev) => {
        const before = prev.slice(0, historyIndex);
        return [...before, snapshot, elements].slice(-100);
      });
      setHistoryIndex((idx) => Math.min(idx + 1, 99));
      return;
    }

    if (tool === 'select') {
      if (marquee) {
        const hits = elements
          .filter((el) => {
            const b = getElementBounds(el);
            return (
              b.x < marquee.x + marquee.width &&
              b.x + b.width > marquee.x &&
              b.y < marquee.y + marquee.height &&
              b.y + b.height > marquee.y
            );
          })
          .map((el) => el.id);
        setSelectedIds(expandSelectionWithGroups(hits));
        setMarquee(null);
      } else if (lassoPoints && lassoPoints.length >= 3) {
        const hits = elements
          .filter((el) => {
            const b = getElementBounds(el);
            return pointInPolygon(b.x + b.width / 2, b.y + b.height / 2, lassoPoints);
          })
          .map((el) => el.id);
        setSelectedIds(expandSelectionWithGroups(hits));
        setLassoPoints(null);
      } else {
        setLassoPoints(null);
      }
      dragStartRef.current = null;
      return;
    }

    if (!draftElement) return;
    let committed = draftElement;
    if (
      (committed.kind === 'rect' || committed.kind === 'ellipse') &&
      committed.width < 4 &&
      committed.height < 4
    ) {
      committed = { ...committed, width: 120, height: 72 };
    } else if (
      (committed.kind === 'line' || committed.kind === 'arrow') &&
      Math.hypot(committed.width, committed.height) < 4
    ) {
      const x1 = committed.x;
      const y1 = committed.y;
      const x2 = Math.min(width - 10, x1 + 120);
      committed = {
        ...committed,
        width: x2 - x1,
        height: 0,
        points: [
          { x: x1, y: y1, pressure: 0.5 },
          { x: x2, y: y1, pressure: 0.5 },
        ],
      };
    }
    pushElements([...elements, committed]);
    setDraftElement(null);
    dragStartRef.current = null;
  };

  const handleStageWheel = (e: ReactWheelEvent<HTMLDivElement>) => {
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault();
      const factor = e.deltaY < 0 ? 1.25 : 0.8;
      setZoom((z) => Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, Number((z * factor).toFixed(3)))));
    }
  };

  const handleZoomIn = () =>
    setZoom((z) => Math.min(MAX_ZOOM, Number((z * 1.25).toFixed(3))));
  const handleZoomOut = () =>
    setZoom((z) => Math.max(MIN_ZOOM, Number((z / 1.25).toFixed(3))));
  const handleZoomReset = () => {
    setZoom(1);
    setPan({ x: 0, y: 0 });
  };
  const handleZoomFit = () => {
    const b = combinedBounds(elements);
    if (!b) {
      handleZoomReset();
      return;
    }
    const pad = 32;
    const z = Math.max(
      MIN_ZOOM,
      Math.min(MAX_ZOOM, Math.min(width / (b.width + pad * 2), height / (b.height + pad * 2))),
    );
    setZoom(Number(z.toFixed(2)));
    setPan({ x: Math.round(b.x - pad), y: Math.round(b.y - pad) });
  };

  const handleGroupSelection = () => {
    if (selectedIds.length < 2) return;
    const gid = `grp-${Date.now()}`;
    const idSet = new Set(selectedIds);
    pushElements(elements.map((el) => (idSet.has(el.id) ? { ...el, groupId: gid } : el)));
  };

  const handleUngroupSelection = () => {
    const idSet = new Set(selectedIds);
    pushElements(
      elements.map((el) => (idSet.has(el.id) ? { ...el, groupId: undefined } : el)),
    );
  };

  const handleOrderSelection = (op: 'forward' | 'backward' | 'front' | 'back') => {
    if (selectedIds.length === 0) return;
    const idSet = new Set(selectedIds);
    const list = [...elements];
    if (op === 'front') {
      const rest = list.filter((e) => !idSet.has(e.id));
      const picked = list.filter((e) => idSet.has(e.id));
      pushElements([...rest, ...picked]);
    } else if (op === 'back') {
      const rest = list.filter((e) => !idSet.has(e.id));
      const picked = list.filter((e) => idSet.has(e.id));
      pushElements([...picked, ...rest]);
    } else if (op === 'forward') {
      for (let i = list.length - 2; i >= 0; i -= 1) {
        if (idSet.has(list[i]!.id) && !idSet.has(list[i + 1]!.id)) {
          const tmp = list[i]!;
          list[i] = list[i + 1]!;
          list[i + 1] = tmp;
        }
      }
      pushElements(list);
    } else {
      for (let i = 1; i < list.length; i += 1) {
        if (idSet.has(list[i]!.id) && !idSet.has(list[i - 1]!.id)) {
          const tmp = list[i]!;
          list[i] = list[i - 1]!;
          list[i - 1] = tmp;
        }
      }
      pushElements(list);
    }
  };

  const handleDuplicateSelection = () => {
    if (selectedIds.length === 0) return;
    const idSet = new Set(selectedIds);
    const clones = elements
      .filter((el) => idSet.has(el.id))
      .map((el, idx) =>
        translateElement(
          { ...el, id: `el-${Date.now()}-dup-${idx}`, groupId: undefined },
          20,
          20,
        ),
      );
    pushElements([...elements, ...clones]);
    setSelectedIds(clones.map((c) => c.id));
  };

  const handleDeleteSelection = () => {
    if (selectedIds.length === 0) return;
    const idSet = new Set(selectedIds);
    pushElements(elements.filter((el) => !idSet.has(el.id)));
    setSelectedIds([]);
  };

  const handleUndo = () => {
    if (historyIndex > 0) {
      setHistoryIndex((idx) => idx - 1);
      setSelectedIds([]);
    }
  };

  const handleRedo = () => {
    if (historyIndex < history.length - 1) {
      setHistoryIndex((idx) => idx + 1);
      setSelectedIds([]);
    }
  };

  const handleClear = () => {
    if (elements.length > 0) {
      pushElements([]);
      setSelectedIds([]);
    }
  };

  const handleLoadExistingSvg = async (path: string) => {
    const scene = await readDrawing(path);
    if (!scene) return;
    const loadedPaper = (scene.paperPattern as InkPaper) || 'blank';
    const loadedSpacing = scene.paperSpacing || 24;
    let loadedBackdrop: InkBackdrop | null = null;
    if (scene.backdropPath) {
      const isPdf = scene.backdropPath.toLowerCase().endsWith('.pdf');
      loadedBackdrop = {
        path: scene.backdropPath,
        url: '',
        kind: isPdf ? 'pdf' : 'image',
        page: scene.backdropPage || 1,
        pageCount: 1,
        opacity: scene.backdropOpacity ?? 0.5,
        visible: true,
      };
    }
    const loadedElements = normalizeLoadedElements(scene.elements);
    const loadedWidth = scene.width || CANVAS_WIDTH;
    const loadedHeight = scene.height || CANVAS_HEIGHT;
    const loadedBaseline = makeDrawingBaseline(
      loadedWidth,
      loadedHeight,
      loadedElements,
      loadedPaper,
      loadedSpacing,
      loadedBackdrop,
      scene.darkBacking,
    );
    const nextDraftId = allocateDrawingDraftId();
    setFilePath(path);
    setDiskPath(path);
    setFormat(path.toLowerCase().includes('.excalidraw') ? 'excalidraw' : 'svg');
    setWidth(loadedWidth);
    setHeight(loadedHeight);
    setDarkBacking(scene.darkBacking);
    setPaper(loadedPaper);
    setPaperSpacing(loadedSpacing);
    setBackdrop(loadedBackdrop);
    setHistory([loadedElements]);
    setHistoryIndex(0);
    setSelectedIds([]);
    setTextDraft('');
    setDraftRestored(false);
    setConflictingStash(null);
    setBaseline(loadedBaseline);
    setDiskBaseline(loadedBaseline);
    skipHydrateForDraftIdRef.current = nextDraftId;
    useAppStore.setState({ drawingDraftId: nextDraftId, activeDrawingPath: path });
  };

  const handleImportExcalidraw = async (sourcePath: string) => {
    setImportingPath(sourcePath);
    try {
      const res = await importExcalidraw(sourcePath);
      if (!res) return;
      setFilePath(res.path);
      const scene = await readDrawing(res.path);
      if (!scene) return;
      const loadedPaper = (scene.paperPattern as InkPaper) || 'blank';
      const loadedSpacing = scene.paperSpacing || 24;
      const loadedElements = normalizeLoadedElements(scene.elements);
      const loadedWidth = scene.width || CANVAS_WIDTH;
      const loadedHeight = scene.height || CANVAS_HEIGHT;
      const loadedBaseline = makeDrawingBaseline(
        loadedWidth,
        loadedHeight,
        loadedElements,
        loadedPaper,
        loadedSpacing,
        null,
        scene.darkBacking,
      );
      const nextDraftId = allocateDrawingDraftId();
      setDiskPath(res.path);
      setWidth(loadedWidth);
      setHeight(loadedHeight);
      setDarkBacking(scene.darkBacking);
      setPaper(loadedPaper);
      setPaperSpacing(loadedSpacing);
      setBackdrop(null);
      setHistory([loadedElements]);
      setHistoryIndex(0);
      setSelectedIds([]);
      setTextDraft('');
      setDraftRestored(false);
      setConflictingStash(null);
      setBaseline(loadedBaseline);
      setDiskBaseline(loadedBaseline);
      skipHydrateForDraftIdRef.current = nextDraftId;
      useAppStore.setState({ drawingDraftId: nextDraftId, activeDrawingPath: res.path });
    } finally {
      setImportingPath(null);
    }
  };

  const handleFormatChange = (nextFmt: DrawingFormat) => {
    setFormat(nextFmt);
    setFilePath((prev) => withFormatExtension(prev, nextFmt));
  };

  const handlePickBackdrop = (item: AttachmentItem) => {
    setBackdrop({
      path: item.path,
      url: item.previewUrl ?? '',
      kind: item.kind === 'pdf' ? 'pdf' : 'image',
      page: 1,
      pageCount: item.pageCount ?? 1,
      opacity: 0.5,
      visible: true,
    });
    setDraftRestored(false);
  };

  const handleSave = async () => {
    if (saving) return;
    const normalizedPath = filePath.trim() || defaultDrawingPath(format);
    const safePath = normalizedPath.startsWith('assets/')
      ? normalizedPath
      : `assets/${normalizedPath.replace(/^\/+/, '')}`;
    const finalPath = withFormatExtension(safePath, format);
    setSaving(true);
    setSaveError('');
    try {
      const portableElements = elements.map((el) => ({
        ...el,
        strokeColor: resolveTokenColorForSvg(el.strokeColor),
        ...(el.fillColor ? { fillColor: resolveTokenColorForSvg(el.fillColor) } : {}),
        opacity: toProtocolOpacity(el.opacity, el.highlighter),
      }));
      const res = await saveDrawing({
        path: finalPath,
        width,
        height,
        darkBacking,
        elements: portableElements,
        paperPattern: paper,
        paperSpacing,
        ...(backdrop ? { backdropPath: backdrop.path, backdropPage: backdrop.page, backdropOpacity: backdrop.opacity } : {}),
        ...(insertIntoNote && insertTargetPageId
          ? { insertIntoPageId: insertTargetPageId }
          : {}),
      });
      if (res) {
        const savedDiskSnap = makeDrawingBaseline(
          width,
          height,
          normalizeLoadedElements(portableElements),
          paper,
          paperSpacing,
          backdrop ? { ...backdrop, visible: true } : null,
          darkBacking,
        );
        setFilePath(res.path);
        setDiskPath(res.path);
        setBaseline(
          makeDrawingBaseline(width, height, elements, paper, paperSpacing, backdrop, darkBacking),
        );
        setDiskBaseline(savedDiskSnap);
        setTextDraft('');
        setDraftRestored(false);
        setConflictingStash(null);
        resetDiscard();
        clearDrawingBoardDraft(vaultPath, currentDraftId);
      }
    } catch (err) {
      setSaveError(t('drawingSaveFailed', { error: err instanceof Error ? err.message : '' }));
    } finally {
      setSaving(false);
    }
  };

  const svgDrawings = drawingsList.filter((d) => !d.isExcalidraw);
  const excalidrawSources = drawingsList.filter((d) => d.isExcalidraw);
  const canGroup = selectedIds.length >= 2;
  const canUngroup = selectedElements.some((el) => Boolean(el.groupId));

  const startScaleHandle = (dir: HandleDir, e: ReactPointerEvent<SVGRectElement>) => {
    e.stopPropagation();
    if (!selectionBounds || !svgRef.current) return;
    const svg = svgRef.current;
    const rect = svg.getBoundingClientRect();
    const pt = {
      x: pan.x + ((e.clientX - rect.left) / (rect.width || 1)) * viewBoxW,
      y: pan.y + ((e.clientY - rect.top) / (rect.height || 1)) * viewBoxH,
      pressure: 0.5,
    };
    transformRef.current = {
      kind: 'scale',
      dir,
      start: pt,
      origBox: selectionBounds,
      snapshot: elements,
    };
  };

  const startRotateHandle = (e: ReactPointerEvent<SVGCircleElement>) => {
    e.stopPropagation();
    if (!selectionBounds || !svgRef.current) return;
    const svg = svgRef.current;
    const rect = svg.getBoundingClientRect();
    const pt = {
      x: pan.x + ((e.clientX - rect.left) / (rect.width || 1)) * viewBoxW,
      y: pan.y + ((e.clientY - rect.top) / (rect.height || 1)) * viewBoxH,
    };
    const center = {
      x: selectionBounds.x + selectionBounds.width / 2,
      y: selectionBounds.y + selectionBounds.height / 2,
    };
    transformRef.current = {
      kind: 'rotate',
      center,
      startAngle: Math.atan2(pt.y - center.y, pt.x - center.x),
      snapshot: elements,
    };
  };

  const handleStageKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const target = e.target as HTMLElement | null;
    if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)) {
      return;
    }
    if (e.code === 'Space' && !spaceHeld) {
      setSpaceHeld(true);
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z') {
      e.preventDefault();
      if (e.shiftKey) handleRedo();
      else handleUndo();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'g') {
      e.preventDefault();
      if (e.shiftKey) handleUngroupSelection();
      else handleGroupSelection();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'd') {
      e.preventDefault();
      handleDuplicateSelection();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key === '0') {
      e.preventDefault();
      handleZoomReset();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key === '1') {
      e.preventDefault();
      handleZoomFit();
      return;
    }
    if (e.key === 'Delete' || e.key === 'Backspace') {
      if (selectedIds.length > 0) {
        e.preventDefault();
        handleDeleteSelection();
      }
      return;
    }
    if (e.key === 'Escape') {
      if (paperDialogOpen) {
        e.preventDefault();
        setPaperDialogOpen(false);
      } else if (backdropDialogOpen) {
        e.preventDefault();
        setBackdropDialogOpen(false);
      } else if (selectedIds.length > 0 && !discard.confirming) {
        e.preventDefault();
        setSelectedIds([]);
      }
      return;
    }
    if (selectedIds.length > 0 && ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(e.key)) {
      e.preventDefault();
      const step = e.shiftKey ? 10 : 1;
      const dx = e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0;
      const dy = e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0;
      const idSet = new Set(selectedIds);
      pushElements(elements.map((el) => (idSet.has(el.id) ? translateElement(el, dx, dy) : el)));
      return;
    }
    if (!e.ctrlKey && !e.metaKey && !e.altKey) {
      const k = e.key.toLowerCase();
      if (k === 'v') {
        if (e.shiftKey) setSelectMode((m) => (m === 'box' ? 'lasso' : 'box'));
        else setTool('select');
      } else if (k === 'h') setTool('hand');
      else if (k === 'p') setTool('freedraw');
      else if (k === 'm') setTool('highlighter');
      else if (k === 'r') setTool('rect');
      else if (k === 'o') setTool('ellipse');
      else if (k === 'l') setTool('line');
      else if (k === 'a') setTool('arrow');
      else if (k === 't') setTool('text');
      else if (k === 'e') setTool('eraser');
    }
  };

  const otherStashes = open
    ? listDrawingBoardDrafts(vaultPath, currentDraftId).filter(
        (d) => !conflictingStash || d.draftId !== conflictingStash.draftId,
      )
    : [];

  const formatStashBaseTargetLabel = (stash: DrawingBoardSessionDraft): string | null => {
    const pathLabel = stash.activeDrawingPath ?? stash.diskPath;
    if (pathLabel) {
      const parts = pathLabel.split(/[\\/]/);
      return parts[parts.length - 1] || pathLabel;
    }
    if (stash.insertTargetPageId) {
      const pid = stash.insertTargetPageId;
      if (activePage?.id === pid && activePage.title) return activePage.title;
      const meta = pagesMeta.find((p) => p.id === pid);
      if (meta?.title) return meta.title;
      for (const folder of tree?.folders ?? []) {
        const hit = folder.pages.find((p) => p.id === pid);
        if (hit?.title) return hit.title;
      }
      return pid.replace(/\.md$/i, '');
    }
    return null;
  };

  const otherStashLabels = useMemo(() => {
    if (otherStashes.length === 0) return [];
    const baseLabels = otherStashes.map((s) => formatStashBaseTargetLabel(s));
    const countsByBase = new Map<string, number>();
    for (const base of baseLabels) {
      const key = base ?? '';
      countsByBase.set(key, (countsByBase.get(key) ?? 0) + 1);
    }
    const hmFormatter = new Intl.DateTimeFormat(language, {
      hour: '2-digit',
      minute: '2-digit',
    });
    const hmsFormatter = new Intl.DateTimeFormat(language, {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });

    const hmLabels = otherStashes.map((s) => hmFormatter.format(new Date(s.savedAtMs)));
    const hmCollisionKeys = new Set<string>();
    const seenHm = new Set<string>();
    otherStashes.forEach((_, i) => {
      const base = baseLabels[i] ?? '';
      if ((countsByBase.get(base) ?? 0) < 2) return;
      const composite = `${base}\u0000${hmLabels[i]}`;
      if (seenHm.has(composite)) hmCollisionKeys.add(base);
      seenHm.add(composite);
    });

    const candidateTargets = otherStashes.map((s, i) => {
      const base = baseLabels[i];
      const baseKey = base ?? '';
      if ((countsByBase.get(baseKey) ?? 0) < 2) {
        return base;
      }
      const timeStr = hmCollisionKeys.has(baseKey)
        ? hmsFormatter.format(new Date(s.savedAtMs))
        : hmLabels[i]!;
      return base ? `${base}, ${timeStr}` : timeStr;
    });

    // If two stashes share the exact same second (e.g. rapid scripted stashes), disambiguate them.
    const targetCounts = new Map<string, number>();
    for (const cand of candidateTargets) {
      if (cand) targetCounts.set(cand, (targetCounts.get(cand) ?? 0) + 1);
    }
    const seenSeq = new Map<string, number>();
    return candidateTargets.map((cand) => {
      if (!cand || (targetCounts.get(cand) ?? 0) < 2) return cand;
      const seq = (seenSeq.get(cand) ?? 0) + 1;
      seenSeq.set(cand, seq);
      return `${cand} #${seq}`;
    });
  }, [otherStashes, language, activePage, pagesMeta, tree]);

  const handleRestoreStash = async (stash: DrawingBoardSessionDraft) => {
    if (
      stash.insertTargetPageId &&
      (activeDestination !== 'page' || activePageId !== stash.insertTargetPageId)
    ) {
      await openPage(stash.insertTargetPageId);
    }
    openDrawingBoard({
      draftId: stash.draftId,
    });
  };

  return (
    <Modal
      open={open}
      onClose={discard.requestClose}
      onEscape={() => {
        if (saving) {
          return true;
        }
        if (discard.confirming) {
          discard.keepEditing();
          return true;
        }
        if (paperDialogOpen) {
          setPaperDialogOpen(false);
          return true;
        }
        if (backdropDialogOpen) {
          setBackdropDialogOpen(false);
          return true;
        }
        return discard.handleEscape();
      }}
      ariaLabel={t('drawingBoardTitle')}
      className="b-modal--wide m10a-modal--stage"
    >
      <div className="drawing-board drawing-board--m10a" data-testid="drawing-board-modal">
        <div className="drawing-board__head">
          <div className="drawing-board__title-row">
            <h2 className="drawing-board__title">{t('drawingBoardTitle')}</h2>
            <Badge kind="neutral">
              {tp('drawingElementsCount', elements.length)}
            </Badge>
            {dirty ? (
              <Chip kind="reminder">
                <span data-testid="drawing-unsaved-badge">{t('drawingUnsavedBadge')}</span>
              </Chip>
            ) : null}
            {draftRestored && dirty ? (
              <Chip kind="neutral">
                <span data-testid="drawing-draft-restored">{t('captureDraftRestored')}</span>
              </Chip>
            ) : null}
            {conflictingStash ? (
              <Chip
                kind="overdue"
                data-testid="drawing-stash-disk-changed"
                onClick={() =>
                  guardDiscardAndRun(() => {
                    endedOutcomeByDraftIdRef.current.delete(conflictingStash.draftId);
                    skipHydrateForDraftIdRef.current = conflictingStash.draftId;
                    useAppStore.setState({ drawingDraftId: conflictingStash.draftId });
                    applyStashedDraft(conflictingStash, baseline, diskBaseline);
                  })
                }
              >
                {t('drawingStashDiskChanged')}
              </Chip>
            ) : null}
            {otherStashes.map((stash, idx) => {
              const label = otherStashLabels[idx] ?? null;
              return (
                <Chip
                  key={stash.draftId}
                  kind="reminder"
                  data-testid={idx === 0 ? 'drawing-stash-restore' : `drawing-stash-restore-${idx}`}
                  onClick={() =>
                    guardDiscardAndRun(() => {
                      void handleRestoreStash(stash);
                    })
                  }
                >
                  {label
                    ? t('drawingStashRestoreFor', { target: label })
                    : t('drawingStashRestore')}
                </Chip>
              );
            })}
          </div>
          <div className="drawing-board__head-actions">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={historyIndex === 0}
              icon={<Undo2 size={14} />}
              data-testid="drawing-undo-btn"
              onClick={handleUndo}
            >
              {t('editorUndo')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={historyIndex >= history.length - 1}
              icon={<Redo2 size={14} />}
              data-testid="drawing-redo-btn"
              onClick={handleRedo}
            >
              {t('editorRedo')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={elements.length === 0}
              icon={<Trash2 size={14} />}
              data-testid="drawing-clear-btn"
              onClick={handleClear}
            >
              {t('drawingClear')}
            </Button>
          </div>
        </div>

        {tool === 'text' ? (
          <div className="drawing-board__text-bar">
            <input
              type="text"
              className="b-field"
              data-testid="drawing-text-input"
              placeholder={t('drawingTextPlaceholder')}
              aria-label={t('drawingTextPlaceholder')}
              value={textDraft}
              onChange={(e) => setTextDraft(e.target.value)}
            />
            <span className="voice-meta">{t('drawingTextHint')}</span>
          </div>
        ) : null}

        {saveError ? (
          <div className="m10a-banner m10a-banner--danger" role="alert">
            {saveError}
          </div>
        ) : null}

        <div className="ink-workspace">
          <DrawingStylePanel
            style={style}
            onStyleChange={handleStyleChange}
            stylus={stylus}
            onStylusChange={(patch) => setStylus((prev) => ({ ...prev, ...patch }))}
            collapsed={!stylePanelOpen}
            openMobile={stylePanelOpen}
          />

          {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- the stage is the focus target of the drawing shortcuts (Space pans); drawing itself is a pointer gesture */}
          <div
            ref={stageRef}
            className="ink-stage"
            data-testid="drawing-ink-stage"
            // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
            tabIndex={0}
            data-tool={tool}
            data-panning={isPanning || spaceHeld ? 'true' : undefined}
            onKeyDown={handleStageKeyDown}
            onKeyUp={(e) => {
              if (e.code === 'Space') setSpaceHeld(false);
            }}
            onWheel={handleStageWheel}
          >
            <div
              className={`drawing-board__canvas-wrap ${darkBacking ? 'drawing-board__canvas-wrap--dark' : 'drawing-board__canvas-wrap--light'}`.trim()}
            >
              <svg
                ref={svgRef}
                className="drawing-board__svg"
                data-testid="drawing-svg-canvas"
                data-dark-backing={darkBacking ? 'true' : 'false'}
                viewBox={viewBoxStr}
                onPointerDown={handlePointerDown}
                onPointerMove={handlePointerMove}
                onPointerUp={handlePointerUp}
              >
                {darkBacking ? (
                  <rect
                    x={pan.x - width}
                    y={pan.y - height}
                    width={width * 3}
                    height={height * 3}
                    fill="var(--brulion-preview-dark-bg)"
                  />
                ) : (
                  <rect
                    x={pan.x - width}
                    y={pan.y - height}
                    width={width * 3}
                    height={height * 3}
                    fill="var(--brulion-preview-light-bg)"
                  />
                )}
                <InkPaperPatternSvg
                  pattern={paper}
                  spacing={paperSpacing}
                  width={width}
                  height={height}
                  idPrefix="modal-ink"
                />
                {backdrop && backdrop.visible && backdrop.url ? (
                  <image
                    href={backdrop.url}
                    x={0}
                    y={0}
                    width={width}
                    height={height}
                    opacity={backdrop.opacity}
                    preserveAspectRatio="xMidYMid meet"
                    pointerEvents="none"
                  />
                ) : null}
                {elements.map((el, idx) =>
                  renderDrawingElement(
                    el,
                    idx,
                    tool === 'eraser',
                    stylus.pressureEnabled,
                    handleEraseElement,
                  ),
                )}
                {draftElement
                  ? renderDrawingElement(
                      draftElement,
                      elements.length,
                      false,
                      stylus.pressureEnabled,
                      () => {},
                    )
                  : null}
              </svg>

              {/* Sibling overlay SVG keeps drawing-svg-canvas rect count clean for tests */}
              <svg
                className="ink-overlay"
                data-testid="drawing-overlay"
                viewBox={viewBoxStr}
                aria-hidden="true"
              >
                {marquee ? (
                  <rect
                    className="ink-marquee"
                    x={marquee.x}
                    y={marquee.y}
                    width={marquee.width}
                    height={marquee.height}
                  />
                ) : null}
                {lassoPoints && lassoPoints.length > 1 ? (
                  <polygon
                    className="ink-lasso"
                    points={lassoPoints.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' ')}
                  />
                ) : null}
                {selectionBounds ? (
                  <g data-testid="drawing-selection-box">
                    <rect
                      className="ink-sel__box"
                      x={selectionBounds.x - 4}
                      y={selectionBounds.y - 4}
                      width={selectionBounds.width + 8}
                      height={selectionBounds.height + 8}
                    />
                    <line
                      className="ink-sel__stem"
                      x1={selectionBounds.x + selectionBounds.width / 2}
                      y1={selectionBounds.y - 4}
                      x2={selectionBounds.x + selectionBounds.width / 2}
                      y2={selectionBounds.y - 24}
                    />
                    <circle
                      className="ink-sel__rotate"
                      cx={selectionBounds.x + selectionBounds.width / 2}
                      cy={selectionBounds.y - 24}
                      r={5}
                      tabIndex={0}
                      aria-label={t('drawingRotateHandle')}
                      data-testid="drawing-handle-rotate"
                      onPointerDown={startRotateHandle}
                    />
                    {(
                      [
                        ['nw', selectionBounds.x - 4, selectionBounds.y - 4],
                        ['n', selectionBounds.x + selectionBounds.width / 2, selectionBounds.y - 4],
                        ['ne', selectionBounds.x + selectionBounds.width + 4, selectionBounds.y - 4],
                        ['e', selectionBounds.x + selectionBounds.width + 4, selectionBounds.y + selectionBounds.height / 2],
                        ['se', selectionBounds.x + selectionBounds.width + 4, selectionBounds.y + selectionBounds.height + 4],
                        ['s', selectionBounds.x + selectionBounds.width / 2, selectionBounds.y + selectionBounds.height + 4],
                        ['sw', selectionBounds.x - 4, selectionBounds.y + selectionBounds.height + 4],
                        ['w', selectionBounds.x - 4, selectionBounds.y + selectionBounds.height / 2],
                      ] as Array<[HandleDir, number, number]>
                    ).map(([dir, hx, hy]) => (
                      <rect
                        key={dir}
                        className="ink-sel__handle"
                        data-dir={dir}
                        x={hx - 4}
                        y={hy - 4}
                        width={8}
                        height={8}
                        tabIndex={0}
                        aria-label={t('drawingScaleHandle')}
                        data-testid={`drawing-handle-${dir}`}
                        onPointerDown={(ev) => startScaleHandle(dir, ev)}
                      />
                    ))}
                  </g>
                ) : null}
              </svg>
            </div>

            <div className="drawing-board__toolbar ink-dock-wrap">
              <InkToolDock
                tool={tool}
                onToolChange={(nextTool) => {
                  setTool(nextTool);
                  if (nextTool !== 'select') setSelectedIds([]);
                }}
                selectMode={selectMode}
                onSelectModeChange={setSelectMode}
                stylus={stylus}
                stylePanelOpen={stylePanelOpen}
                onToggleStylePanel={() => setStylePanelOpen((v) => !v)}
                trailing={
                  <>
                    <InkPaperButton
                      active={paperDialogOpen}
                      onClick={() => {
                        setPaperDialogOpen((v) => !v);
                        setBackdropDialogOpen(false);
                      }}
                    />
                    <InkBackdropButton
                      active={backdropDialogOpen}
                      hasBackdrop={Boolean(backdrop && backdrop.visible)}
                      onClick={() => {
                        setBackdropDialogOpen((v) => !v);
                        setPaperDialogOpen(false);
                      }}
                    />
                    <button
                      type="button"
                      className={`m10a-iconbtn drawing-tool-btn ${darkBacking ? 'drawing-tool-btn--active' : ''}`.trim()}
                      aria-pressed={darkBacking}
                      aria-label={t('drawingDarkBacking')}
                      title={t('drawingDarkBacking')}
                      data-testid="drawing-dark-backing-toggle"
                      onClick={() => {
                        darkToggledByHandRef.current = true;
                        setDarkBacking((prev) => !prev);
                      }}
                    >
                      <Moon size={14} />
                      <span className="ink-dock__label">{t('drawingDarkBacking')}</span>
                    </button>
                  </>
                }
              />

              {paperDialogOpen ? (
                <DrawingPaperDialog
                  paper={paper}
                  spacing={paperSpacing}
                  onChange={(patch) => {
                    if (patch.paper !== undefined) setPaper(patch.paper);
                    if (patch.spacing !== undefined) setPaperSpacing(patch.spacing);
                    setDraftRestored(false);
                  }}
                  onClose={() => setPaperDialogOpen(false)}
                />
              ) : null}

              {backdropDialogOpen ? (
                <DrawingBackdropDialog
                  attachments={attachments}
                  backdrop={backdrop}
                  onPick={handlePickBackdrop}
                  onChange={(patch) => {
                    setBackdrop((prev) => (prev ? { ...prev, ...patch } : prev));
                    setDraftRestored(false);
                  }}
                  onClear={() => {
                    setBackdrop(null);
                    setDraftRestored(false);
                  }}
                  onClose={() => setBackdropDialogOpen(false)}
                />
              ) : null}
            </div>

            <DrawingSelectionBar
              count={selectedIds.length}
              canGroup={canGroup}
              canUngroup={canUngroup}
              onGroup={handleGroupSelection}
              onUngroup={handleUngroupSelection}
              onOrder={handleOrderSelection}
              onDuplicate={handleDuplicateSelection}
              onDelete={handleDeleteSelection}
            />

            <InkZoomPill
              zoom={zoom}
              onZoomIn={handleZoomIn}
              onZoomOut={handleZoomOut}
              onFit={handleZoomFit}
              onReset={handleZoomReset}
            />

            <InkStatusBadges stylus={stylus} />
          </div>
        </div>

        {svgDrawings.length > 0 || excalidrawSources.length > 0 ? (
          <div className="drawing-board__library">
            {svgDrawings.length > 0 ? (
              <div className="drawing-board__library-group">
                <span className="drawing-board__library-label">{t('drawingExistingLabel')}</span>
                <div className="drawing-board__library-chips">
                  {svgDrawings.map((item, idx) => (
                    <button
                      key={item.path}
                      type="button"
                      className="drawing-library-chip"
                      data-testid={`drawing-load-svg-${idx}`}
                      onClick={() =>
                        guardDiscardAndRun(() => {
                          void handleLoadExistingSvg(item.path);
                        })
                      }
                    >
                      <FileCode2 size={12} aria-hidden="true" />
                      <span>{item.name}</span>
                    </button>
                  ))}
                </div>
              </div>
            ) : null}

            {excalidrawSources.length > 0 ? (
              <div className="drawing-board__library-group">
                <span className="drawing-board__library-label">{t('drawingExcalidrawLabel')}</span>
                <div className="drawing-board__library-chips">
                  {excalidrawSources.map((item, idx) => (
                    <button
                      key={item.path}
                      type="button"
                      className="drawing-library-chip drawing-library-chip--accent"
                      disabled={importingPath === item.path}
                      data-testid={`drawing-import-excalidraw-${idx}`}
                      onClick={() =>
                        guardDiscardAndRun(() => {
                          void handleImportExcalidraw(item.path);
                        })
                      }
                    >
                      <Download size={12} aria-hidden="true" />
                      <span>{item.name}</span>
                    </button>
                  ))}
                </div>
              </div>
            ) : null}
          </div>
        ) : null}

        <div className="drawing-board__footer">
          <div className="drawing-board__save-inputs">
            <input
              type="text"
              className="b-field drawing-board__path-input"
              data-testid="drawing-filename-input"
              aria-label={t('drawingFilenameAria')}
              value={filePath}
              onChange={(e) => setFilePath(e.target.value)}
            />
            <SegmentedControl<DrawingFormat>
              ariaLabel={t('drawingSaveFormatAria')}
              testIdPrefix="drawing-format"
              value={format}
              onChange={handleFormatChange}
              options={[
                { value: 'svg', label: t('drawingFormatSvg') },
                { value: 'excalidraw', label: t('drawingFormatExcalidraw') },
              ]}
            />
            {insertTargetPageId ? (
              <label className="drawing-board__insert-check">
                <input
                  type="checkbox"
                  checked={insertIntoNote}
                  data-testid="drawing-insert-checkbox"
                  onChange={(e) => setInsertIntoNote(e.target.checked)}
                />
                <span>{t('drawingInsertIntoNote')}</span>
              </label>
            ) : null}
          </div>

          {discard.confirming ? (
            <DiscardConfirm
              discard={discard}
              busy={saving}
              testId="drawing-discard-confirm"
              keepTestId="drawing-discard-keep"
              confirmTestId="drawing-discard-btn"
              className="drawing-board__footer-actions"
            />
          ) : (
            <div className="drawing-board__footer-actions">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="drawing-close-btn"
                onClick={discard.requestClose}
              >
                {t('close')}
              </Button>
              <Button
                type="button"
                variant="primary"
                size="sm"
                loading={saving}
                icon={<Save size={14} />}
                data-testid="drawing-save-btn"
                onClick={() => void handleSave()}
              >
                {t('drawingSaveButton')}
              </Button>
            </div>
          )}
        </div>
      </div>
    </Modal>
  );
}
