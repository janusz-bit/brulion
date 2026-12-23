import {
  Download,
  FileCode2,
  FolderOpen,
  Moon,
  Redo2,
  Save,
  Trash2,
  TriangleAlert,
  Undo2,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type WheelEvent as ReactWheelEvent,
} from 'react';
import { Badge, Button, Chip, Modal, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  normalizeRpcError,
  openExternalPath,
  RpcCallError,
  pdfRenderPage,
  type AttachmentItem,
  type DrawingElementDto,
  type DrawingPointDto,
  type DrawingSceneDto,
} from '@/rpc';
import { diagLogEvent } from '@/rpc/nativeBridge';
import { moveDrawingBoard, noteIsSecret, useAppStore } from '@/store/appStore';
import { resolveTokenColorForSvg } from '@/styles/theme';
import { findVaultAttachment, joinVaultPath, resolveNoteAssetUrl } from './assetUrls';
import {
  drawingReadReason,
  drawingSaveError,
  isDrawingBaseGone,
  isDrawingFileThere,
} from './drawingErrors';
import { drawingSaveTarget, newDrawingName } from './drawingFile';
import {
  endDrawingSave,
  isDrawingSaveRunning,
  onDrawingSaveEnd,
  startDrawingSave,
  watchDrawingSaves,
  type DrawingSaveEnd,
} from './drawingSaves';
import {
  allocateDrawingDraftId,
  areDrawingBaselinesEqual,
  deleteDrawingDraft,
  drawingBackdropKey,
  getDrawingDraft,
  isDrawingWorkDirty,
  listDrawingDrafts,
  putDrawingDraft,
  type DrawingBaselineSnapshot,
  type DrawingDraft,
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

function makeDrawingBaseline(
  width: number,
  height: number,
  elements: DrawingElementDto[],
  paper: InkPaper,
  paperSpacing: number,
  backdrop: InkBackdrop | null,
  darkBacking: boolean | null,
): DrawingBaselineSnapshot {
  const backdropKey = drawingBackdropKey(backdrop);
  return { width, height, elements, paper, paperSpacing, backdropKey, darkBacking };
}

/** A new, empty board: its backing follows the app theme until something is drawn or saved. */
function blankBaseline(): DrawingBaselineSnapshot {
  return makeDrawingBaseline(CANVAS_WIDTH, CANVAS_HEIGHT, EMPTY_DRAWING_ELEMENTS, 'blank', 24, null, null);
}

/** A drawing file as the board shows it: its backdrop, and the baseline it gives. */
function sceneOnDisk(scene: DrawingSceneDto): {
  baseline: DrawingBaselineSnapshot;
  backdrop: InkBackdrop | null;
} {
  const backdrop: InkBackdrop | null = scene.backdropPath
    ? {
        path: scene.backdropPath,
        url: '',
        kind: scene.backdropPath.toLowerCase().endsWith('.pdf') ? 'pdf' : 'image',
        page: scene.backdropPage || 1,
        pageCount: 1,
        opacity: scene.backdropOpacity ?? 0.5,
        visible: true,
      }
    : null;
  const baseline = makeDrawingBaseline(
    scene.width || CANVAS_WIDTH,
    scene.height || CANVAS_HEIGHT,
    normalizeLoadedElements(scene.elements),
    (scene.paperPattern as InkPaper) || 'blank',
    scene.paperSpacing || 24,
    backdrop,
    scene.darkBacking,
  );
  return { baseline, backdrop };
}

/** A drawing file that could not be opened or imported, and why (the shell's error code). */
interface FileFailure {
  path: string;
  /** The board was opened on this file: what is drawn on it goes into a new one. */
  own: boolean;
  importing: boolean;
  code: string | undefined;
  message: string;
}

function fileFailure(path: string, err: unknown, how: 'own' | 'picked' | 'imported'): FileFailure {
  const { code, message } = normalizeRpcError(err);
  return { path, own: how === 'own', importing: how === 'imported', code, message };
}

/** The board is open and still on draft `draftId`. */
function isShowing(draftId: string | null): boolean {
  const store = useAppStore.getState();
  return store.drawingBoardOpen && store.drawingDraftId === draftId;
}

/**
 * Turns the board from draft `fromId` to a drawing file, on a draft of its own; the note it was
 * opened for stays, so the file can go into it. Answers false, and changes nothing, once the
 * board closed or moved on.
 */
function showFile(fromId: string | null, path: string): boolean {
  if (!isShowing(fromId)) return false;
  useAppStore.setState({ drawingDraftId: allocateDrawingDraftId(), activeDrawingPath: path });
  return true;
}

/** An element that says none is opaque, a highlighter too: a save would write another one over it. */
function normalizeLoadedOpacity(opacity: number | undefined): number {
  if (typeof opacity !== 'number' || !Number.isFinite(opacity)) return 1;
  const unit = opacity > 1 ? opacity / 100 : opacity;
  return Math.max(0.05, Math.min(1, unit));
}

function normalizeLoadedElements(items: DrawingElementDto[]): DrawingElementDto[] {
  return items.map((el) => ({
    ...el,
    opacity: normalizeLoadedOpacity(el.opacity),
  }));
}

function toProtocolOpacity(opacity: number | undefined): number {
  return Math.round(normalizeLoadedOpacity(opacity) * 100);
}

function defaultDrawingPath(format: DrawingFormat = 'svg'): string {
  return `${newDrawingName('drawing')}${format === 'excalidraw' ? '.excalidraw.md' : '.svg'}`;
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
  const rotation = ((el.rotation ?? 0) * 180) / Math.PI;
  const transform = Math.abs(rotation) > 0.05 ? `rotate(${rotation.toFixed(1)} ${cx.toFixed(1)} ${cy.toFixed(1)})` : undefined;
  const opacity = normalizeLoadedOpacity(el.opacity);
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
  const platform = useAppStore((s) => s.platform);
  const pushToast = useAppStore((s) => s.pushToast);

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
  const [insertIntoNote, setInsertIntoNote] = useState(false);
  const [textDraft, setTextDraft] = useState('');
  const [saveError, setSaveError] = useState('');
  const [fileError, setFileError] = useState<FileFailure | null>(null);
  const [importingPath, setImportingPath] = useState<string | null>(null);

  const [history, setHistory] = useState<DrawingElementDto[][]>([EMPTY_DRAWING_ELEMENTS]);
  const [historyIndex, setHistoryIndex] = useState(0);
  // The draft the work on the board belongs to; the store's `drawingDraftId` names the one to show.
  const [boardId, setBoardId] = useState<string | null>(null);
  const saving = useSyncExternalStore(watchDrawingSaves, () => isDrawingSaveRunning(boardId));
  const [baseline, setBaseline] = useState<DrawingBaselineSnapshot>(blankBaseline);
  const [diskPath, setDiskPath] = useState<string | null>(null);
  const [diskBaseline, setDiskBaseline] = useState<DrawingBaselineSnapshot | null>(null);
  const [diskHash, setDiskHash] = useState<string | null>(null);
  const [draftRestored, setDraftRestored] = useState(false);
  // A draft whose file was changed elsewhere since: the board shows the file, a chip brings it back.
  const [staleDraftId, setStaleDraftId] = useState<string | null>(null);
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
  const boardIdRef = useRef(boardId);
  boardIdRef.current = boardId;
  // What the board is on, as the effects below see it: the file (the store's `activeDrawingPath`
  // names the one to show), its version, and whether it is still being read.
  const boardFileRef = useRef({
    path: null as string | null,
    hash: null as string | null,
    reading: false,
    startedNew: false,
  });

  const elements = history[historyIndex] ?? EMPTY_DRAWING_ELEMENTS;
  const dirty = useMemo(
    () =>
      isDrawingWorkDirty(
        { elements, textDraft, paper, paperSpacing, backdrop, darkBacking },
        baseline,
      ),
    [elements, textDraft, paper, paperSpacing, backdrop, darkBacking, baseline],
  );
  const dirtyRef = useRef(dirty);
  dirtyRef.current = dirty;
  // Strokes that go into a note whose secret is open: a lock of that note takes them.
  const secret = useAppStore(
    (s) => insertIntoNote && insertTargetPageId !== null && noteIsSecret(s, insertTargetPageId),
  );

  // Discard is one act: the draft goes and the board starts over on a new id, before any await.
  const discardWork = useCallback(() => {
    deleteDrawingDraft(boardIdRef.current);
    useAppStore.setState({ drawingDraftId: allocateDrawingDraftId() });
  }, []);

  const discardAndClose = useCallback(() => {
    deleteDrawingDraft(boardIdRef.current);
    closeDrawingBoard();
  }, [closeDrawingBoard]);

  const discard = useDiscardConfirm({
    dirty,
    open,
    busy: saving,
    fallbackFocusRef: stageRef,
    onDiscard: discardAndClose,
  });
  const resetDiscard = discard.reset;

  const guardDiscardAndRun = useCallback(
    (action: () => void) => {
      discard.guardAction(() => {
        if (dirtyRef.current) discardWork();
        action();
      });
    },
    [discard, discardWork],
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

  // The board's theme at the moment a board starts. Read through a ref so a theme flip while
  // open never starts the board over (it would wipe unsaved strokes).
  const darkRef = useRef(dark);
  darkRef.current = dark;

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

  // A board opened for a note puts its drawing into it, unless the user unticks that; the tick
  // stays as the user left it when the board turns to another file. A draft brings its own (below).
  useEffect(() => {
    if (open) setInsertIntoNote(Boolean(insertTargetPageId));
  }, [open, insertTargetPageId]);

  // The board shows the draft the store names: its entry when it has unsaved work, otherwise the
  // clean state of its target (the file on disk, or an empty page). A read that answers after the
  // board closed (`AppShell` unmounts it) or turned to another draft is for nobody.
  useEffect(() => {
    if (!open) {
      setBoardId(null);
      setStaleDraftId(null);
      return;
    }
    const onBoard = storeDraftId !== null && storeDraftId === boardIdRef.current;
    // Its work was saved there: the board is on that file now, with all that is on it.
    if (onBoard && activeDrawingPath === boardFileRef.current.path) return;
    // A board without a draft id, or whose file changed under its id, starts a draft of its own.
    if (!storeDraftId || onBoard) {
      useAppStore.setState({ drawingDraftId: allocateDrawingDraftId() });
      return;
    }
    let shown = true;
    const stopShowing = () => {
      shown = false;
    };
    // The board's own file is there and cannot be read: it is left alone, and what is on the board
    // (new strokes, or a draft from when the file was whole) is unsaved work for a file of its own.
    const leaveFile = (path: string, err: unknown) => {
      if (!shown) return;
      boardFileRef.current.reading = false;
      setFileError(fileFailure(path, err, 'own'));
      setFormat('svg');
      setFilePath((prev) => (prev === path ? defaultDrawingPath('svg') : prev));
      setBaseline(blankBaseline());
      setDiskPath(null);
      setDiskBaseline(null);
      setDiskHash(null);
    };
    const store = useAppStore.getState();
    const named = getDrawingDraft(storeDraftId);
    const draft = named?.vaultPath === store.vaultPath ? named : null;

    resetDiscard();
    setDraftElement(null);
    setSelectedIds([]);
    setMarquee(null);
    setLassoPoints(null);
    setSaveError('');
    setFileError(null);
    dragStartRef.current = null;
    setBoardId(storeDraftId);
    boardFileRef.current = {
      path: store.activeDrawingPath,
      hash: draft?.diskHash ?? null,
      reading: !draft && store.activeDrawingPath !== null,
      startedNew: draft ? draft.startedNew : store.activeDrawingPath === null,
    };

    if (draft) {
      darkToggledByHandRef.current = true;
      setDraftRestored(true);
      setInsertIntoNote(draft.insertTargetPageId !== null && draft.insertIntoNote);
      setFilePath(draft.filePath);
      setFormat(draft.format);
      setWidth(draft.width);
      setHeight(draft.height);
      setDarkBacking(draft.darkBacking);
      setPaper(draft.paper);
      setPaperSpacing(draft.paperSpacing);
      setBackdrop(draft.backdrop);
      setHistory(draft.history);
      setHistoryIndex(draft.historyIndex);
      setTextDraft(draft.textDraft);
      setZoom(draft.zoom);
      setPan(draft.pan);
      setBaseline(draft.baseline);
      setDiskPath(draft.diskPath);
      setDiskBaseline(draft.diskBaseline);
      setDiskHash(draft.diskHash);
      const path = draft.diskPath ?? draft.activeDrawingPath;
      if (path) {
        void readDrawing(path).then((scene) => {
          // A missing file is not a changed one, and a draft started over a file that could not
          // be read is not of that file: it stays on the board.
          if (!shown || !scene || !draft.diskPath) return;
          // Written by a save of this draft, which ended since or tells the board when it does.
          if (scene.hash === boardFileRef.current.hash || isDrawingSaveRunning(draft.draftId)) return;
          const onDisk = sceneOnDisk(scene).baseline;
          if (areDrawingBaselinesEqual(onDisk, draft.diskBaseline ?? draft.baseline)) return;
          // The file was changed elsewhere since: the draft stays as it is, the board shows the file.
          if (showFile(draft.draftId, path)) setStaleDraftId(draft.draftId);
        }, (err: unknown) => leaveFile(path, err));
      }
      return stopShowing;
    }

    const path = store.activeDrawingPath;
    darkToggledByHandRef.current = false;
    setDraftRestored(false);
    setFilePath(path ?? defaultDrawingPath('svg'));
    setFormat(path?.toLowerCase().includes('.excalidraw') ? 'excalidraw' : 'svg');
    setWidth(CANVAS_WIDTH);
    setHeight(CANVAS_HEIGHT);
    setDarkBacking(darkRef.current);
    setPaper('blank');
    setPaperSpacing(24);
    setBackdrop(null);
    setHistory([EMPTY_DRAWING_ELEMENTS]);
    setHistoryIndex(0);
    setTextDraft('');
    setZoom(1);
    setPan({ x: 0, y: 0 });
    setBaseline(blankBaseline());
    setDiskPath(path);
    setDiskBaseline(null);
    setDiskHash(null);
    if (!path) return stopShowing;
    void readDrawing(path).then((scene) => {
      if (!shown) return;
      boardFileRef.current.reading = false;
      if (!scene) return;
      const { baseline: loaded, backdrop: loadedBackdrop } = sceneOnDisk(scene);
      setWidth(loaded.width);
      setHeight(loaded.height);
      setDarkBacking(scene.darkBacking);
      setPaper(loaded.paper);
      setPaperSpacing(loaded.paperSpacing);
      setBackdrop(loadedBackdrop);
      // Strokes drawn while the file was read go on top of it.
      setHistory((prev) =>
        prev.length <= 1 && (prev[0]?.length ?? 0) === 0
          ? [loaded.elements]
          : [loaded.elements, ...prev.slice(1).map((step) => [...loaded.elements, ...step])],
      );
      setBaseline(loaded);
      setDiskBaseline(loaded);
      setDiskHash(scene.hash);
    }, (err: unknown) => leaveFile(path, err));
    return stopShowing;
  }, [open, storeDraftId, activeDrawingPath, readDrawing, resetDiscard]);

  // How a save ended, also one begun before this board was put aside and opened again.
  useEffect(
    () =>
      onDrawingSaveEnd((draftId, end) => {
        if (!isShowing(draftId)) return false;
        if ('error' in end) {
          setSaveError(end.error);
          if (end.baseGone) setDiskHash(null);
          return true;
        }
        // A board still reading its file shows what it reads.
        if (boardFileRef.current.reading) return true;
        const { saved } = end;
        boardFileRef.current = {
          ...boardFileRef.current,
          path: saved.diskPath,
          hash: saved.diskHash,
        };
        setFilePath(saved.diskPath);
        setDiskPath(saved.diskPath);
        setBaseline(saved.baseline);
        setDiskBaseline(saved.diskBaseline);
        setDiskHash(saved.diskHash);
        setDraftRestored(false);
        setSaveError('');
        setFileError(null);
        resetDiscard();
        return true;
      }),
    [resetDiscard],
  );

  // The board's entry in the session's drafts: written on every change that leaves the work
  // unsaved, gone once it is clean. Before paint, so a lock or a close right after sees it.
  useLayoutEffect(() => {
    if (!open || !boardId || boardId !== storeDraftId) return;
    if (boardFileRef.current.path !== activeDrawingPath) return;
    if (!dirty) {
      deleteDrawingDraft(boardId);
      return;
    }
    putDrawingDraft({
      draftId: boardId,
      vaultPath,
      activeDrawingPath,
      startedNew: boardFileRef.current.startedNew,
      insertTargetPageId,
      insertIntoNote,
      secret,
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
      textDraft,
      zoom,
      pan,
      baseline,
      diskPath,
      diskBaseline,
      diskHash,
    });
  }, [
    open,
    boardId,
    storeDraftId,
    dirty,
    vaultPath,
    activeDrawingPath,
    insertTargetPageId,
    insertIntoNote,
    secret,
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
    textDraft,
    zoom,
    pan,
    baseline,
    diskPath,
    diskBaseline,
    diskHash,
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

  /**
   * The canvas hears a gesture to its end, also when it is let go over the floating tools or outside
   * the window. Without it the stroke stayed open: drawn, but neither counted nor saved.
   */
  const captureGesture = (pointerId: number) => {
    try {
      svgRef.current?.setPointerCapture(pointerId);
    } catch (err) {
      // A pointer made by script (the remote control) is not active, so it cannot be captured.
      void diagLogEvent('app', 'debug', `drawing: pointer not captured: ${String(err)}`);
    }
  };

  const handlePointerDown = (e: ReactPointerEvent<SVGSVGElement>) => {
    discard.noteWorkFocus(stageRef.current);
    if (stylus.stylusOnly && e.pointerType === 'touch') {
      return;
    }
    trackStylus(e);
    // The eraser takes the click on an element, which a captured pointer would take away from it.
    if (tool !== 'eraser') captureGesture(e.pointerId);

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
        let turn = curAngle - tr.startAngle;
        const step = Math.PI / 12;
        if (e.shiftKey) turn = Math.round(turn / step) * step;
        replaceCurrentElements(
          tr.snapshot.map((el) =>
            idSet.has(el.id) ? { ...el, rotation: (el.rotation ?? 0) + turn } : el,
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
    pushElements(
      elements.map((el) => (idSet.has(el.id) ? { ...el, groupId: gid, groupIds: [gid] } : el)),
    );
  };

  const handleUngroupSelection = () => {
    const idSet = new Set(selectedIds);
    pushElements(
      elements.map((el) =>
        idSet.has(el.id) ? { ...el, groupId: undefined, groupIds: undefined } : el,
      ),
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
          {
            ...el,
            id: `el-${Date.now()}-dup-${idx}`,
            groupId: undefined,
            groupIds: undefined,
          },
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
    const fromId = useAppStore.getState().drawingDraftId;
    try {
      if (!(await readDrawing(path))) throw new RpcCallError(path, 'not_found');
      showFile(fromId, path);
    } catch (err) {
      if (isShowing(fromId)) setFileError(fileFailure(path, err, 'picked'));
    }
  };

  const handleImportExcalidraw = async (sourcePath: string) => {
    const fromId = useAppStore.getState().drawingDraftId;
    setImportingPath(sourcePath);
    try {
      const res = await importExcalidraw(sourcePath);
      if (res) showFile(fromId, res.path);
    } catch (err) {
      if (isShowing(fromId)) setFileError(fileFailure(sourcePath, err, 'imported'));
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
    if (saving || !boardId) return;
    const draftId = boardId;
    const normalizedPath = filePath.trim() || defaultDrawingPath(format);
    const safePath = normalizedPath.startsWith('assets/')
      ? normalizedPath
      : `assets/${normalizedPath.replace(/^\/+/, '')}`;
    const finalPath = withFormatExtension(safePath, format);
    setSaveError('');
    startDrawingSave(draftId);
    let end: DrawingSaveEnd | null = null;
    try {
      const portableElements = elements.map((el) => ({
        ...el,
        strokeColor: resolveTokenColorForSvg(el.strokeColor),
        ...(el.fillColor ? { fillColor: resolveTokenColorForSvg(el.fillColor) } : {}),
        opacity: toProtocolOpacity(el.opacity),
      }));
      const from = diskPath && diskHash ? { path: diskPath, hash: diskHash } : null;
      const res = await saveDrawing({
        ...drawingSaveTarget(finalPath, from),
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
        // What was saved is what the board held when Save was pressed; strokes drawn since stay
        // unsaved, on the board or in its draft if the board was closed meanwhile.
        const saved = {
          baseline: makeDrawingBaseline(width, height, elements, paper, paperSpacing, backdrop, darkBacking),
          diskBaseline: makeDrawingBaseline(
            width,
            height,
            normalizeLoadedElements(portableElements),
            paper,
            paperSpacing,
            backdrop ? { ...backdrop, visible: true } : null,
            darkBacking,
          ),
          diskPath: res.path,
          diskHash: res.hash,
        };
        end = { saved };
      }
    } catch (err) {
      end = { error: drawingSaveError(t, err), baseGone: isDrawingBaseGone(err) };
    }
    const shown = endDrawingSave(draftId, end);
    if (end && 'saved' in end) {
      moveDrawingBoard(draftId, end.saved.diskPath);
    } else if (end && !shown) {
      // The board was closed meanwhile; its work is a draft, and nobody would know why.
      pushToast({ id: `drawing-save-err-${Date.now()}`, message: end.error, tone: 'danger' });
    }
  };

  const canRevealFile = isTauriRuntime() && platform !== 'android' && platform !== 'ios';
  const handleRevealFile = async (path: string) => {
    const file = joinVaultPath(vaultPath, path);
    if (file && (await openExternalPath(file))) return;
    pushToast({
      id: `drawing-reveal-err-${Date.now()}`,
      message: t('mediaImageRevealFailed'),
      tone: 'danger',
    });
  };

  const svgDrawings = drawingsList.filter((d) => !d.isExcalidraw);
  const excalidrawSources = drawingsList.filter((d) => d.isExcalidraw);
  const canGroup = selectedIds.length >= 2;
  const canUngroup = selectedElements.some((el) => Boolean(el.groupId));

  const startScaleHandle = (dir: HandleDir, e: ReactPointerEvent<SVGRectElement>) => {
    e.stopPropagation();
    if (!selectionBounds || !svgRef.current) return;
    captureGesture(e.pointerId);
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
    captureGesture(e.pointerId);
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

  const otherDrafts = open
    ? listDrawingDrafts(vaultPath).filter(
        (d) => d.draftId !== boardId && d.draftId !== staleDraftId,
      )
    : [];
  const staleDraft = staleDraftId && staleDraftId !== boardId ? getDrawingDraft(staleDraftId) : null;

  const draftTargetLabel = (draft: DrawingDraft): string | null => {
    const pathLabel = draft.activeDrawingPath ?? draft.diskPath;
    if (pathLabel) {
      const parts = pathLabel.split(/[\\/]/);
      return parts[parts.length - 1] || pathLabel;
    }
    const pid = draft.insertTargetPageId;
    if (!pid) return null;
    if (activePage?.id === pid && activePage.title) return activePage.title;
    const title =
      pagesMeta.find((p) => p.id === pid)?.title ??
      tree?.folders.flatMap((f) => f.pages).find((p) => p.id === pid)?.title;
    return title || pid.replace(/\.md$/i, '');
  };

  // Chips of one target tell their drafts apart by the time of the last change, and by a number
  // when two changed within the same second.
  const timeFormat = useMemo(
    () =>
      new Intl.DateTimeFormat(language, { hour: '2-digit', minute: '2-digit', second: '2-digit' }),
    [language],
  );
  const baseLabels = otherDrafts.map(draftTargetLabel);
  const timedLabels = otherDrafts.map((draft, i) => {
    const base = baseLabels[i] ?? null;
    if (baseLabels.filter((other) => other === base).length < 2) return base;
    const at = timeFormat.format(new Date(draft.changedAtMs));
    return base ? `${base}, ${at}` : at;
  });
  const otherDraftLabels = timedLabels.map((label, i) =>
    label && timedLabels.indexOf(label) !== timedLabels.lastIndexOf(label)
      ? `${label} #${timedLabels.slice(0, i + 1).filter((other) => other === label).length}`
      : label,
  );

  // Restoring is opening the board on a draft's id, on its own note.
  const handleRestoreDraft = async (draft: DrawingDraft) => {
    if (
      draft.insertTargetPageId &&
      (activeDestination !== 'page' || activePageId !== draft.insertTargetPageId)
    ) {
      await openPage(draft.insertTargetPageId);
      // The page may have taken its time: the board opens only if the user is still there.
      const now = useAppStore.getState();
      if (
        now.lockStatus.locked ||
        now.vaultPath !== draft.vaultPath ||
        now.activeDestination !== 'page' ||
        now.activePageId !== draft.insertTargetPageId ||
        !getDrawingDraft(draft.draftId)
      ) {
        return;
      }
    }
    openDrawingBoard({ draftId: draft.draftId });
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
            {staleDraft ? (
              <Chip
                kind="overdue"
                data-testid="drawing-stash-disk-changed"
                onClick={() =>
                  guardDiscardAndRun(() => {
                    // Brought back beside the file as it is now. Its `diskHash` stays that of the
                    // version it was made from, so a save does not replace the change.
                    putDrawingDraft({ ...staleDraft, baseline, diskBaseline: diskBaseline ?? baseline });
                    setStaleDraftId(null);
                    openDrawingBoard({ draftId: staleDraft.draftId });
                  })
                }
              >
                {t('drawingStashDiskChanged')}
              </Chip>
            ) : null}
            {otherDrafts.map((draft, idx) => {
              const label = otherDraftLabels[idx] ?? null;
              return (
                <Chip
                  key={draft.draftId}
                  kind="reminder"
                  data-testid={idx === 0 ? 'drawing-stash-restore' : `drawing-stash-restore-${idx}`}
                  onClick={() =>
                    guardDiscardAndRun(() => {
                      void handleRestoreDraft(draft);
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

        {fileError ? (
          <div
            className="m10a-banner m10a-banner--danger"
            role="alert"
            data-testid="drawing-file-error"
          >
            <TriangleAlert size={16} aria-hidden="true" />
            <span>
              {t(fileError.importing ? 'drawingImportFailed' : 'drawingReadFailed', {
                name: fileError.path.split('/').pop() ?? fileError.path,
                reason: drawingReadReason(t, fileError.code, fileError.message),
              })}
              {fileError.own ? ` ${t('drawingReadFailedOwn')}` : ''}
            </span>
            {canRevealFile && isDrawingFileThere(fileError.code) ? (
              <div className="m10a-banner__actions">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<FolderOpen size={14} />}
                  data-testid="drawing-file-reveal"
                  onClick={() => void handleRevealFile(fileError.path)}
                >
                  {t('mediaImageReveal')}
                </Button>
              </div>
            ) : null}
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
