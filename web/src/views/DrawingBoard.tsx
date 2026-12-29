import { Redo2, Save, Trash2, Undo2 } from 'lucide-react';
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
} from 'react';
import { Button, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  pdfRenderPage,
  type AttachmentItem,
  type DrawingElementDto,
  type DrawingElementKind,
  type DrawingPointDto,
} from '@/rpc';
import { draftSave } from '@/shell/draftFlush';
import { drawingSaveError, isDrawingBaseGone } from '@/shell/drawingErrors';
import {
  drawingPathIn,
  drawingSaveTarget,
  toProtocolOpacity,
  type DrawingFileVersion,
  type DrawingFormat,
} from '@/shell/drawingFile';
import {
  endDrawingSave,
  isDrawingSaveRunning,
  onDrawingSaveEnd,
  startDrawingSave,
  watchDrawingSaves,
  type DrawingSaveEnd,
} from '@/shell/drawingSaves';
import {
  deleteDrawingDraft,
  drawingBackdropKey,
  getDrawingDraft,
  isDrawingWorkDirty,
  putDrawingDraft,
  sketchDraftId,
  targetAfterSave,
  type DrawingBaselineSnapshot,
} from '@/shell/sessionDrafts';
import { keepGestureInDraft, type BoardWork } from '@/shell/gestureDraft';
import {
  clearedStep,
  dropFirstStep,
  shownSketch,
  sketchOfStep,
  sketchBaseGone,
  sketchWasSaved,
  startSketches,
  turnToSketch,
} from '@/shell/sketches';
import { useAppStore } from '@/store/appStore';
import {
  buildPressureStrokePath,
  combinedBounds,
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
  pressureOf,
  type InkBackdrop,
  type InkDash,
  type InkPaper,
  type InkSelectMode,
  type InkStyle,
  type InkStylusState,
  type InkTool,
} from '@/views/m10a/ink/InkControls';
import { panToHold, pointUnder, type Point, type View } from '@/views/m10a/ink/canvasView';
import {
  isPressAlone,
  stepsAfter,
  useDrawnState,
  type Transform,
} from '@/views/m10a/ink/drawnState';
import { useGesture, useGesturePointer, type GestureEnd } from '@/views/m10a/ink/gesturePointer';
import type { Box } from '@/views/m10a/ink/selectionBarPlace';
import { inkOf, LINE_HEIGHT, seenOn, textLines } from '@/views/m10a/ink/sheetInk';

const SKETCH_WIDTH = 960;
const SKETCH_HEIGHT = 560;
const MIN_ZOOM = 0.25;
const MAX_ZOOM = 6;
const DEFAULT_PAPER_SPACING = 24;
const NO_ELEMENTS: DrawingElementDto[] = [];
const TEXT_SIZE = 18;
/** What a pointer that goes less than this draws is a click, not a shape. */
const LEAST_SHAPE = 2;

/** A sketch as it is saved or, for a new one, begun. Its backing always follows the theme. */
function sketchBaseline(
  elements: DrawingElementDto[],
  paper: InkPaper,
  paperSpacing: number,
  backdrop: InkBackdrop | null,
): DrawingBaselineSnapshot {
  return {
    width: SKETCH_WIDTH,
    height: SKETCH_HEIGHT,
    elements,
    paper,
    paperSpacing,
    backdropKey: drawingBackdropKey(backdrop),
    darkBacking: null,
  };
}

function sketchPath(format: DrawingFormat, typed: string, from: DrawingFileVersion | null): string {
  return drawingPathIn(format, typed, from?.path ?? null, 'sketch');
}

function buildArrowHead(x1: number, y1: number, x2: number, y2: number): string {
  const angle = Math.atan2(y2 - y1, x2 - x1);
  const len = 12;
  const a1 = angle - Math.PI / 6;
  const a2 = angle + Math.PI / 6;
  return `${x2.toFixed(1)},${y2.toFixed(1)} ${(x2 - len * Math.cos(a1)).toFixed(1)},${(y2 - len * Math.sin(a1)).toFixed(1)} ${(x2 - len * Math.cos(a2)).toFixed(1)},${(y2 - len * Math.sin(a2)).toFixed(1)}`;
}

/** The highest number in the ids of a sketch's strokes (`stroke-7`), so that the next one is new. */
function lastStrokeNumber(history: DrawingElementDto[][]): number {
  const numbers = history.flat().map(({ id }) => Number(/^stroke-(\d+)$/.exec(id)?.[1] ?? 0));
  return numbers.reduce((a, b) => Math.max(a, b), 0);
}

function translateEl(el: DrawingElementDto, dx: number, dy: number): DrawingElementDto {
  return {
    ...el,
    x: el.x + dx,
    y: el.y + dy,
    points: el.points.map((pt) => ({ ...pt, x: pt.x + dx, y: pt.y + dy })),
    svgPath: undefined,
  };
}

/** What was drawn, as it goes into the sketch: a click makes a shape of its own size. */
function finishedStroke(drawn: DrawingElementDto): DrawingElementDto {
  const isShape = drawn.kind === 'rect' || drawn.kind === 'ellipse';
  return isShape && isPressAlone(drawn, LEAST_SHAPE) ? { ...drawn, width: 48, height: 32 } : drawn;
}

/** The sketch board of the Canvas view: each notebook has its sketch. */
export function DrawingBoard() {
  const vaultPath = useAppStore((s) => s.vaultPath);
  return <SketchBoard key={vaultPath} vaultPath={vaultPath} />;
}

function SketchBoard({ vaultPath }: { vaultPath: string }) {
  const { t, tp } = useI18n();
  const client = useAppStore((s) => s.client);
  const dark = useAppStore((s) => s.dark);
  const saveDrawing = useAppStore((s) => s.saveDrawing);
  const pushToast = useAppStore((s) => s.pushToast);

  // What was drawn and not saved when the view was left (docs/TAURI.md, "Work that is in no file yet").
  const draftId = sketchDraftId(vaultPath);
  const [left] = useState(() => {
    const draft = getDrawingDraft(draftId);
    if (!draft) startSketches(draftId);
    return draft;
  });

  const [tool, setTool] = useState<InkTool>('freedraw');
  const [selectMode, setSelectMode] = useState<InkSelectMode>('box');
  const [style, setStyle] = useState<InkStyle>({
    strokeColor: INK_SWATCHES[0]!.token,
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
  const [stylePanelOpen, setStylePanelOpen] = useState(false);
  const [paper, setPaper] = useState<InkPaper>(left?.paper ?? 'blank');
  const [paperSpacing, setPaperSpacing] = useState(left?.paperSpacing ?? DEFAULT_PAPER_SPACING);
  const [paperOpen, setPaperOpen] = useState(false);
  const [backdropOpen, setBackdropOpen] = useState(false);
  const [backdrop, setBackdrop] = useState<InkBackdrop | null>(left?.backdrop ?? null);
  const [attachments, setAttachments] = useState<AttachmentItem[]>([]);

  const [zoom, setZoom] = useState(left?.zoom ?? 1);
  const [pan, setPan] = useState(left?.pan ?? { x: 0, y: 0 });
  const [isPanning, setIsPanning] = useState(false);

  const [history, setHistory] = useState<DrawingElementDto[][]>(left?.history ?? [[]]);
  const [historyIdx, setHistoryIdx] = useState(left?.historyIndex ?? 0);
  const [draft, draftNow, setDraft] = useDrawnState<DrawingElementDto | null>(null);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  // From the press on: the selection's bar must not come under the pointer that moves it.
  const [isMoving, setIsMoving] = useState(false);
  const [marquee, marqueeNow, setMarquee] = useDrawnState<Box | null>(null);
  const [lassoPoints, lassoNow, setLassoPoints] = useDrawnState<Point[] | null>(null);

  const [{ filePath: savePath, format: saveFormat }, setTarget] = useState(() => ({
    filePath: left?.filePath ?? sketchPath('svg', '', null),
    format: left?.format ?? ('svg' as DrawingFormat),
  }));
  const [savedFile, setSavedFile] = useState<DrawingFileVersion | null>(
    left?.diskPath && left.diskHash ? { path: left.diskPath, hash: left.diskHash } : null,
  );
  const [baseline, setBaseline] = useState(
    () => left?.baseline ?? sketchBaseline([], 'blank', DEFAULT_PAPER_SPACING, null),
  );
  const saving = useSyncExternalStore(watchDrawingSaves, () => isDrawingSaveRunning(draftId));

  // "Clear", "Undo" and "Redo" lead from one sketch to another: its file, name and baseline with it.
  const firstStepRef = useRef(history[0]);
  useLayoutEffect(() => {
    const first = firstStepRef.current;
    if (first && first !== history[0]) dropFirstStep(draftId, first);
    firstStepRef.current = history[0];
    const sketch = sketchOfStep(draftId, history, historyIdx);
    if (sketch === shownSketch(draftId)) return;
    const target = { filePath: savePath, format: saveFormat };
    const its = turnToSketch(draftId, sketch, {
      savedFile,
      baseline,
      target,
      paper,
      paperSpacing,
      backdrop,
    });
    setSavedFile(its?.savedFile ?? null);
    setBaseline(its?.baseline ?? sketchBaseline([], 'blank', DEFAULT_PAPER_SPACING, null));
    setTarget(its?.target ?? { filePath: sketchPath(saveFormat, '', null), format: saveFormat });
    // (The next one begins on the paper of the one before.)
    if (its) {
      setPaper(its.paper);
      setPaperSpacing(its.paperSpacing);
      setBackdrop(its.backdrop);
    }
  }, [
    draftId,
    history,
    historyIdx,
    savedFile,
    baseline,
    savePath,
    saveFormat,
    paper,
    paperSpacing,
    backdrop,
  ]);

  const rectOriginRef = useRef<DrawingPointDto | null>(null);
  // The point of the sketch that the hand holds.
  const heldRef = useRef<Point | null>(null);
  const moveRef = useRef<(Transform & { ids: Set<string>; start: DrawingPointDto }) | null>(null);
  const gesturePointer = useGesturePointer();
  const [lastNumber] = useState(() => (left ? lastStrokeNumber(left.history) : 0));
  const seqRef = useRef(lastNumber);
  const svgRef = useRef<SVGSVGElement>(null);

  const elements = history[historyIdx] ?? NO_ELEMENTS;

  // A sketch without a stroke is none: it cannot be saved, and nobody asks about it.
  const isUnsaved =
    elements.length > 0 &&
    isDrawingWorkDirty(
      { elements, textDraft: '', paper, paperSpacing, backdrop, darkBacking: dark },
      baseline,
    );
  const workRef = useRef<BoardWork | null>(null);
  // Before paint, so a quit right after a stroke sees it.
  useLayoutEffect(() => {
    const work = {
      draftId,
      vaultPath,
      sketch: true,
      activeDrawingPath: savedFile?.path ?? null,
      startedNew: true,
      insertTargetPageId: null,
      insertChoice: null,
      secret: false,
      filePath: savePath,
      format: saveFormat,
      width: SKETCH_WIDTH,
      height: SKETCH_HEIGHT,
      darkBacking: dark,
      paper,
      paperSpacing,
      backdrop,
      history,
      historyIndex: historyIdx,
      textDraft: '',
      zoom,
      pan,
      baseline,
      diskPath: savedFile?.path ?? null,
      diskBaseline: baseline,
      diskHash: savedFile?.hash ?? null,
    };
    workRef.current = work;
    if (isUnsaved) putDrawingDraft(work);
    else deleteDrawingDraft(draftId);
  }, [
    isUnsaved,
    draftId,
    vaultPath,
    savedFile,
    savePath,
    saveFormat,
    dark,
    paper,
    paperSpacing,
    backdrop,
    history,
    historyIdx,
    zoom,
    pan,
    baseline,
  ]);

  // The view is left under the pointer: what that one is at stays in the sketch, as it stands.
  useLayoutEffect(
    () => () => {
      const work = workRef.current;
      const drawn = draftNow.current;
      const move = moveRef.current;
      if (!gesturePointer.drop() || !work) return;
      const isDrawn = drawn && !isPressAlone(drawn, LEAST_SHAPE);
      keepGestureInDraft(work, isDrawn ? finishedStroke(drawn) : null, move);
    },
    [draftNow, gesturePointer],
  );

  // How a save ended, also one begun before the view was left and opened again.
  useEffect(
    () =>
      onDrawingSaveEnd((id, end) => {
        if (id !== draftId) return false;
        if ('error' in end) {
          if (end.baseGone) setSavedFile(null);
          return true;
        }
        const { saved } = end;
        setTarget((prev) => targetAfterSave(prev, saved));
        setSavedFile({ path: saved.diskPath, hash: saved.diskHash });
        setBaseline(saved.baseline);
        return true;
      }),
    [draftId],
  );

  // (A locked shell refuses it: the pictures of a notebook with a PIN are asked for after the unlock.)
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  useEffect(() => {
    if (!client || isLocked) return;
    void client
      .call('attachments.list', {})
      .then((res) => setAttachments(res.items))
      .catch(() => {});
  }, [client, isLocked]);

  useEffect(() => {
    if (!backdrop || backdrop.kind !== 'pdf' || !isTauriRuntime()) return;
    let cancelled = false;
    void pdfRenderPage(backdrop.path, backdrop.page, 1.25)
      .then((res) => {
        if (cancelled) return;
        setBackdrop((prev) =>
          prev && prev.path === backdrop.path
            ? { ...prev, url: res.imageDataUrl ?? prev.url, pageCount: Math.max(1, res.totalPages) }
            : prev,
        );
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [backdrop?.path, backdrop?.page, backdrop?.kind]);

  const nextStrokeId = () => {
    seqRef.current += 1;
    return `stroke-${seqRef.current}`;
  };

  const pushElements = useCallback(
    (next: DrawingElementDto[]) => {
      // (The elements are the pointer's until it is done with them.)
      if (gesturePointer.isOn) return;
      setHistory((prev) => [...prev.slice(0, historyIdx + 1), next].slice(-100));
      setHistoryIdx((idx) => Math.min(idx + 1, 99));
    },
    [historyIdx, gesturePointer],
  );

  // A unit is a pixel as a sketch begins, whatever the size of its canvas; the zoom goes on from there.
  const view: View = { ...pan, scale: zoom };
  const shown = `scale(${zoom}) translate(${-pan.x} ${-pan.y})`;

  const canvasBox = (): Box => svgRef.current!.getBoundingClientRect();
  const toLocalPoint = (event: ReactPointerEvent): DrawingPointDto => {
    const pressure = pressureOf(event, stylus.pressureEnabled && tool !== 'highlighter');
    return { ...pointUnder(canvasBox(), view, event), pressure };
  };

  const trackStylus = (event: ReactPointerEvent<SVGSVGElement>) => {
    if (event.pointerType === 'pen') {
      const p =
        typeof event.pressure === 'number' && Number.isFinite(event.pressure) && event.pressure > 0
          ? event.pressure
          : 0.5;
      setStylus((prev) => ({ ...prev, detected: true, pressure: p }));
    }
  };

  const replaceCurrentElements = (next: DrawingElementDto[]) =>
    setHistory((prev) => prev.map((step, i) => (i === historyIdx ? next : step)));

  const handleStyleChange = (patch: Partial<InkStyle>, goesOn = false) => {
    setStyle((prev) => ({ ...prev, ...patch }));
    if (selectedIds.length === 0 || gesturePointer.isOn) return false;
    const next = elements.map((el) =>
      selectedIds.includes(el.id) ? { ...el, ...inkOf(patch, el, dark) } : el,
    );
    if (goesOn) replaceCurrentElements(next);
    else pushElements(next);
    return true;
  };

  const handleErase = (id: string) => {
    pushElements(elements.filter((el) => el.id !== id));
    setSelectedIds((prev) => prev.filter((s) => s !== id));
  };

  // (A press that gave way may begin its gesture long after.)
  const elementsNow = useRef(elements);
  elementsNow.current = elements;

  /** Takes back what the pointer is at. */
  const abandonGesture = () => {
    const move = moveRef.current;
    if (move?.hasMoved) replaceCurrentElements(move.snapshot);
    moveRef.current = null;
    setIsMoving(false);
    heldRef.current = null;
    setIsPanning(false);
    rectOriginRef.current = null;
    setDraft(null);
    setMarquee(null);
    setLassoPoints(null);
  };

  const handlePointerDown = (event: ReactPointerEvent<SVGSVGElement>) => {
    if (stylus.stylusOnly && event.pointerType === 'touch') {
      return;
    }
    trackStylus(event);
    const isHand = tool === 'hand' || event.button === 1;
    if (tool === 'eraser' && !isHand) return;
    // (Without what a palm moved, when a pen takes its place.)
    const onBoard = moveRef.current?.snapshot ?? elementsNow.current;
    if (!gesturePointer.begin(event, abandonGesture, () => handlePointerDown(event))) return;

    if (isHand) {
      setIsPanning(true);
      heldRef.current = pointUnder(canvasBox(), view, event);
      return;
    }
    const pt = toLocalPoint(event);
    if (tool === 'select') {
      for (let i = onBoard.length - 1; i >= 0; i -= 1) {
        const el = onBoard[i]!;
        const b = getElementBounds(el);
        if (pt.x >= b.x - 6 && pt.x <= b.x + b.width + 6 && pt.y >= b.y - 6 && pt.y <= b.y + b.height + 6) {
          const isIn = selectedIds.includes(el.id);
          const others = selectedIds.filter((s) => s !== el.id);
          const ids = !event.shiftKey ? [el.id] : isIn ? others : [...others, el.id];
          setSelectedIds(ids);
          moveRef.current = { ids: new Set(ids), start: pt, snapshot: onBoard };
          setIsMoving(true);
          return;
        }
      }
      if (!event.shiftKey) setSelectedIds([]);
      rectOriginRef.current = pt;
      if (selectMode === 'lasso') setLassoPoints([pt]);
      else setMarquee({ x: pt.x, y: pt.y, width: 0, height: 0 });
      return;
    }

    const { strokeColor, strokeWidth, dash, opacity, fillColor } = style;
    const ink = (kind: DrawingElementKind) => ({
      strokeColor,
      strokeWidth,
      ...inkOf({ strokeColor, strokeWidth, opacity }, { kind }, dark),
    });

    if (tool === 'text') {
      const height = TEXT_SIZE * LINE_HEIGHT;
      gesturePointer.drop();
      pushElements([
        ...onBoard,
        {
          id: nextStrokeId(),
          kind: 'text',
          x: pt.x,
          // (The pointer is at the middle of the line.)
          y: pt.y - height / 2,
          width: 100,
          height,
          fontSize: TEXT_SIZE,
          points: [],
          ...ink('text'),
          text: t('drawingDefaultText'),
        },
      ]);
      return;
    }

    if (tool === 'freedraw' || tool === 'highlighter') {
      const isHl = tool === 'highlighter';
      setDraft({
        id: nextStrokeId(),
        kind: 'freedraw',
        x: pt.x,
        y: pt.y,
        width: 0,
        height: 0,
        points: [pt],
        strokeColor,
        strokeWidth,
        ...inkOf(
          isHl
            ? { strokeColor, strokeWidth: Math.max(12, strokeWidth), dash: 'solid', opacity: 0.4 }
            : { strokeColor, strokeWidth, dash, opacity },
          { kind: 'freedraw', highlighter: isHl },
          dark,
        ),
        highlighter: isHl,
      });
    } else if (tool === 'rect' || tool === 'ellipse') {
      rectOriginRef.current = pt;
      setDraft({
        id: nextStrokeId(),
        kind: tool,
        x: pt.x,
        y: pt.y,
        width: 0,
        height: 0,
        points: [],
        ...ink(tool),
        ...(fillColor ? inkOf({ fillColor }, { kind: tool }, dark) : {}),
        strokeDash: dash,
      });
    } else if (tool === 'line' || tool === 'arrow') {
      rectOriginRef.current = pt;
      setDraft({
        id: nextStrokeId(),
        kind: tool,
        x: pt.x,
        y: pt.y,
        width: 0,
        height: 0,
        points: [pt, pt],
        ...ink(tool),
        strokeDash: dash,
      });
    }
  };

  const handlePointerMove = (event: ReactPointerEvent<SVGSVGElement>) => {
    if (!gesturePointer.follow(event) || (stylus.stylusOnly && event.pointerType === 'touch')) return;
    trackStylus(event);

    if (heldRef.current) {
      setPan(panToHold(canvasBox(), view, heldRef.current, event));
      return;
    }

    if (moveRef.current) {
      const { ids, start, snapshot } = moveRef.current;
      const pt = toLocalPoint(event);
      const dx = pt.x - start.x;
      const dy = pt.y - start.y;
      if (!moveRef.current.hasMoved && dx === 0 && dy === 0) return;
      moveRef.current.hasMoved = true;
      setHistory((prev) => {
        const copy = [...prev];
        copy[historyIdx] = snapshot.map((el) =>
          ids.has(el.id) ? translateEl(el, dx, dy) : el,
        );
        return copy;
      });
      return;
    }

    if ((lassoNow.current || marqueeNow.current) && rectOriginRef.current) {
      const pt = toLocalPoint(event);
      if (lassoNow.current) {
        setLassoPoints([...lassoNow.current, pt]);
      } else {
        const origin = rectOriginRef.current;
        setMarquee({
          x: Math.min(origin.x, pt.x),
          y: Math.min(origin.y, pt.y),
          width: Math.abs(pt.x - origin.x),
          height: Math.abs(pt.y - origin.y),
        });
      }
      return;
    }

    const drawn = draftNow.current;
    if (!drawn) return;
    const pt = toLocalPoint(event);
    if (drawn.kind === 'freedraw') {
      setDraft({ ...drawn, points: [...drawn.points, pt] });
    } else if (drawn.kind === 'rect' || drawn.kind === 'ellipse') {
      const origin = rectOriginRef.current ?? pt;
      setDraft({
        ...drawn,
        x: Math.min(origin.x, pt.x),
        y: Math.min(origin.y, pt.y),
        width: Math.abs(pt.x - origin.x),
        height: Math.abs(pt.y - origin.y),
      });
    } else if (drawn.kind === 'line' || drawn.kind === 'arrow') {
      const origin = rectOriginRef.current ?? pt;
      setDraft({
        ...drawn,
        x: origin.x,
        y: origin.y,
        width: pt.x - origin.x,
        height: pt.y - origin.y,
        points: [origin, pt],
      });
    }
  };

  /** Ends what the pointer is at, as it stands. (A press alone draws only when it is a click.) */
  const finishGesture = (end: GestureEnd) => {
    if (heldRef.current) {
      heldRef.current = null;
      setIsPanning(false);
      return;
    }
    if (moveRef.current) {
      const move = moveRef.current;
      moveRef.current = null;
      setIsMoving(false);
      if (!move.hasMoved) return;
      setHistory((prev) => stepsAfter(move, prev, historyIdx));
      setHistoryIdx((idx) => Math.min(idx + 1, 99));
      return;
    }
    const drawn = draftNow.current;
    rectOriginRef.current = null;
    if (drawn) {
      if (end === 'lifted' || !isPressAlone(drawn, LEAST_SHAPE)) {
        pushElements([...elements, finishedStroke(drawn)]);
      }
      setDraft(null);
      return;
    }
    const [marquee, lasso] = [marqueeNow.current, lassoNow.current];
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
      setSelectedIds(hits);
      setMarquee(null);
    } else if (lasso && lasso.length >= 3) {
      const hits = elements
        .filter((el) => {
          const b = getElementBounds(el);
          return pointInPolygon(b.x + b.width / 2, b.y + b.height / 2, lasso);
        })
        .map((el) => el.id);
      setSelectedIds(hits);
      setLassoPoints(null);
    } else {
      setLassoPoints(null);
    }
  };
  const gesture = useGesture(gesturePointer, finishGesture, abandonGesture);

  const handleUndo = useCallback(() => {
    if (gesturePointer.isOn) return;
    setHistoryIdx((idx) => (idx > 0 ? idx - 1 : idx));
    setSelectedIds([]);
  }, [gesturePointer]);

  const handleRedo = useCallback(() => {
    if (gesturePointer.isOn) return;
    setHistoryIdx((idx) => (idx < history.length - 1 ? idx + 1 : idx));
    setSelectedIds([]);
  }, [history.length, gesturePointer]);

  const handleClear = useCallback(() => {
    if (gesturePointer.isOn) return;
    if (elements.length > 0) {
      pushElements(clearedStep());
    }
    setDraft(null);
    setSelectedIds([]);
  }, [elements.length, pushElements, gesturePointer]);

  const handleSaveToVault = async () => {
    if (saving) return;
    startDrawingSave(draftId);
    const sketch = shownSketch(draftId);
    let end: DrawingSaveEnd | null = null;
    try {
      const portable = elements.map((el) => ({
        ...el,
        opacity: toProtocolOpacity(el.opacity),
      }));
      const res = await saveDrawing({
        ...drawingSaveTarget(sketchPath(saveFormat, savePath, savedFile), savedFile),
        ...(vaultPath ? { vaultPath } : {}),
        width: SKETCH_WIDTH,
        height: SKETCH_HEIGHT,
        darkBacking: dark,
        elements: portable,
        paperPattern: paper,
        paperSpacing,
        ...(backdrop ? { backdropPath: backdrop.path, backdropPage: backdrop.page, backdropOpacity: backdrop.opacity } : {}),
      });
      if (res) {
        // What was saved is what the board held when the button was pressed.
        const saved = sketchBaseline(elements, paper, paperSpacing, backdrop);
        end = {
          saved: {
            target: { filePath: savePath, format: saveFormat },
            baseline: saved,
            diskPath: res.path,
            diskBaseline: saved,
            diskHash: res.hash,
          },
        };
        pushToast({
          id: `sketch-saved-${Date.now()}`,
          message: t('drawingSavedToast', { path: res.path }),
          tone: 'success',
        });
      }
    } catch (err) {
      end = { error: drawingSaveError(t, err), baseGone: isDrawingBaseGone(err) };
      pushToast({ id: `sketch-save-err-${Date.now()}`, message: end.error, tone: 'danger' });
    }
    const isShown = sketch === shownSketch(draftId);
    if (end && 'saved' in end && !isShown) {
      // Another sketch is on the board, and in the draft, by now. This one may come back.
      const { saved } = end;
      sketchWasSaved(sketch, {
        savedFile: { path: saved.diskPath, hash: saved.diskHash },
        baseline: saved.baseline,
        // (Its name may be another one since the save began.)
        targetFor: (now) => targetAfterSave(now, saved),
      });
    } else if (end && 'error' in end && end.baseGone && !isShown) {
      sketchBaseGone(sketch);
    }
    endDrawingSave(draftId, isShown ? end : null);
  };

  const selectedElements = useMemo(() => {
    const s = new Set(selectedIds);
    return elements.filter((el) => s.has(el.id));
  }, [elements, selectedIds]);

  const renderElement = (held: DrawingElementDto) => {
    const el = seenOn(held, dark);
    const isEraser = tool === 'eraser';
    const dashArray = dashArrayFor(el.strokeDash as InkDash | undefined, el.strokeWidth);
    const opacity = el.opacity ?? (el.highlighter ? 0.4 : 1);
    const common = {
      'data-stroke-id': el.id,
      className: el.highlighter ? 'ink-highlighter' : undefined,
      opacity,
      onClick: isEraser
        ? (ev: ReactMouseEvent) => {
            ev.stopPropagation();
            handleErase(el.id);
          }
        : undefined,
    };

    if (el.kind === 'freedraw') {
      const { d, filled } = buildPressureStrokePath(
        el.points,
        el.strokeWidth,
        !el.highlighter,
      );
      if (filled) {
        return <path key={el.id} {...common} d={d} fill={el.strokeColor} stroke="none" />;
      }
      return (
        <path
          key={el.id}
          {...common}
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
    if (el.kind === 'rect') {
      return (
        <rect
          key={el.id}
          {...common}
          x={el.x}
          y={el.y}
          width={el.width}
          height={el.height}
          rx={6}
          fill={el.fillColor && el.fillColor !== 'none' ? el.fillColor : 'none'}
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
          strokeDasharray={dashArray}
        />
      );
    }
    if (el.kind === 'ellipse') {
      return (
        <ellipse
          key={el.id}
          {...common}
          cx={el.x + el.width / 2}
          cy={el.y + el.height / 2}
          rx={Math.max(2, Math.abs(el.width) / 2)}
          ry={Math.max(2, Math.abs(el.height) / 2)}
          fill={el.fillColor && el.fillColor !== 'none' ? el.fillColor : 'none'}
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
          strokeDasharray={dashArray}
        />
      );
    }
    if (el.kind === 'line' || el.kind === 'arrow') {
      const p1 = el.points[0] ?? { x: el.x, y: el.y };
      const p2 = el.points[el.points.length - 1] ?? { x: el.x + el.width, y: el.y + el.height };
      if (el.kind === 'line') {
        return (
          <line
            key={el.id}
            {...common}
            x1={p1.x}
            y1={p1.y}
            x2={p2.x}
            y2={p2.y}
            stroke={el.strokeColor}
            strokeWidth={el.strokeWidth}
            strokeDasharray={dashArray}
            strokeLinecap="round"
          />
        );
      }
      return (
        <g key={el.id} {...common}>
          <line
            x1={p1.x}
            y1={p1.y}
            x2={p2.x}
            y2={p2.y}
            stroke={el.strokeColor}
            strokeWidth={el.strokeWidth}
            strokeDasharray={dashArray}
            strokeLinecap="round"
          />
          <polygon points={buildArrowHead(p1.x, p1.y, p2.x, p2.y)} fill={el.strokeColor} />
        </g>
      );
    }
    const size = el.fontSize ?? TEXT_SIZE;
    return (
      <text
        key={el.id}
        {...common}
        fill={el.strokeColor}
        fontSize={size}
        fontFamily="var(--brulion-font-ui)"
      >
        {textLines(el, size).map(([line, y]) => (
          <tspan key={y} x={el.x} y={y}>
            {line}
          </tspan>
        ))}
      </text>
    );
  };

  return (
    <div
      role="presentation"
      className="drawing-board drawing-board--m10a drawing-board--sketch"
      data-testid="drawing-board"
      onKeyDown={(event) => {
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z') {
          event.preventDefault();
          if (event.shiftKey) handleRedo();
          else handleUndo();
        }
      }}
    >
      <div className="canvas-toolbar ink-toolbar" data-testid="drawing-toolbar">
        <InkToolDock
          className="ink-dock--inline"
          tool={tool}
          onToolChange={(next) => {
            setTool(next);
            if (next !== 'select') setSelectedIds([]);
          }}
          selectMode={selectMode}
          onSelectModeChange={setSelectMode}
          stylus={stylus}
          stylePanelOpen={stylePanelOpen}
          onToggleStylePanel={() => setStylePanelOpen((v) => !v)}
          trailing={
            <>
              <InkPaperButton
                active={paperOpen}
                onClick={() => {
                  setPaperOpen((v) => !v);
                  setBackdropOpen(false);
                }}
              />
              <InkBackdropButton
                active={backdropOpen}
                hasBackdrop={Boolean(backdrop && backdrop.visible)}
                onClick={() => {
                  setBackdropOpen((v) => !v);
                  setPaperOpen(false);
                }}
              />
            </>
          }
        />

        <div className="canvas-toolbar__group ink-toolbar__history">
          <span className="voice-meta view-count-summary" data-testid="drawing-stroke-count">
            {tp('drawingStrokesCount', elements.length)}
          </span>
          <Button
            variant="secondary"
            size="sm"
            disabled={historyIdx === 0}
            icon={<Undo2 size={14} />}
            onClick={handleUndo}
          >
            {t('drawingUndo')}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            disabled={historyIdx >= history.length - 1}
            icon={<Redo2 size={14} />}
            aria-label={t('editorRedo')}
            onClick={handleRedo}
          />
          <Button
            variant="danger"
            size="sm"
            disabled={elements.length === 0}
            icon={<Trash2 size={14} />}
            onClick={handleClear}
          >
            {t('drawingClear')}
          </Button>
        </div>
      </div>

      <div className="ink-workspace">
        <DrawingStylePanel
          style={
            selectedElements[0]
              ? { ...style, opacity: selectedElements[0].opacity ?? 1 }
              : style
          }
          onStyleChange={handleStyleChange}
          stylus={stylus}
          onStylusChange={(patch) => setStylus((prev) => ({ ...prev, ...patch }))}
          collapsed={!stylePanelOpen}
          openMobile={stylePanelOpen}
        />

        <div
          className="drawing-stage ink-stage"
          data-tool={tool}
          data-panning={isPanning ? 'true' : undefined}
        >
          <svg
            ref={svgRef}
            className="drawing-svg"
            data-testid="drawing-svg"
            role="img"
            aria-label={t('drawingAriaLabel')}
            onPointerDown={handlePointerDown}
            onPointerMove={handlePointerMove}
            onPointerUp={gesture.lifted}
            // (A palm, a call, a swipe from the edge: what a touch drew or moved is taken back.)
            onPointerCancel={gesture.cancelled}
            onLostPointerCapture={gesture.lost}
            onPointerLeave={gesture.lost}
          >
            <g transform={shown}>
              <InkPaperPatternSvg
                pattern={paper}
                spacing={paperSpacing}
                view={view}
                idPrefix="sketch-ink"
              />
              {backdrop && backdrop.visible && backdrop.url ? (
                <image
                  href={backdrop.url}
                  x={0}
                  y={0}
                  width={SKETCH_WIDTH}
                  height={SKETCH_HEIGHT}
                  opacity={backdrop.opacity}
                  preserveAspectRatio="xMidYMid meet"
                  pointerEvents="none"
                />
              ) : null}
              {elements.map(renderElement)}
              {draft ? renderElement(draft) : null}
            </g>
          </svg>

          {(marquee || (lassoPoints && lassoPoints.length > 1)) ? (
            <svg className="ink-overlay" aria-hidden="true">
              <g transform={shown}>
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
              </g>
            </svg>
          ) : null}

          {paperOpen ? (
            <DrawingPaperDialog
              paper={paper}
              spacing={paperSpacing}
              onChange={(patch) => {
                if (patch.paper !== undefined) setPaper(patch.paper);
                if (patch.spacing !== undefined) setPaperSpacing(patch.spacing);
              }}
              onClose={() => setPaperOpen(false)}
            />
          ) : null}

          {backdropOpen ? (
            <DrawingBackdropDialog
              attachments={attachments}
              backdrop={backdrop}
              onPick={(item) =>
                setBackdrop({
                  path: item.path,
                  url: item.previewUrl ?? '',
                  kind: item.kind === 'pdf' ? 'pdf' : 'image',
                  page: 1,
                  pageCount: item.pageCount ?? 1,
                  opacity: 0.5,
                  visible: true,
                })
              }
              onChange={(patch) => setBackdrop((prev) => (prev ? { ...prev, ...patch } : prev))}
              onClear={() => setBackdrop(null)}
              onClose={() => setBackdropOpen(false)}
            />
          ) : null}

          <InkZoomPill
            zoom={zoom}
            onZoomIn={() => setZoom((z) => Math.min(MAX_ZOOM, Number((z * 1.25).toFixed(2))))}
            onZoomOut={() => setZoom((z) => Math.max(MIN_ZOOM, Number((z / 1.25).toFixed(2))))}
            onFit={() => {
              setZoom(1);
              setPan({ x: 0, y: 0 });
            }}
            onReset={() => {
              setZoom(1);
              setPan({ x: 0, y: 0 });
            }}
          />
          <InkStatusBadges stylus={stylus} />

          <DrawingSelectionBar
            canvas={svgRef}
            view={view}
            bounds={isMoving ? null : combinedBounds(selectedElements)}
            count={selectedIds.length}
            canGroup={selectedIds.length >= 2}
            canUngroup={selectedElements.some((el) => Boolean(el.groupId))}
            onGroup={() => {
              const gid = `grp-${Date.now()}`;
              const idSet = new Set(selectedIds);
              pushElements(elements.map((el) => (idSet.has(el.id) ? { ...el, groupId: gid } : el)));
            }}
            onUngroup={() => {
              const idSet = new Set(selectedIds);
              pushElements(elements.map((el) => (idSet.has(el.id) ? { ...el, groupId: undefined } : el)));
            }}
            onOrder={(op) => {
              const idSet = new Set(selectedIds);
              const picked = elements.filter((e) => idSet.has(e.id));
              const rest = elements.filter((e) => !idSet.has(e.id));
              pushElements(op === 'front' || op === 'forward' ? [...rest, ...picked] : [...picked, ...rest]);
            }}
            onDuplicate={() => {
              const idSet = new Set(selectedIds);
              const dupes = elements
                .filter((e) => idSet.has(e.id))
                .map((e) => translateEl({ ...e, id: nextStrokeId(), groupId: undefined }, 18, 18));
              pushElements([...elements, ...dupes]);
              setSelectedIds(dupes.map((d) => d.id));
            }}
            onDelete={() => {
              const idSet = new Set(selectedIds);
              pushElements(elements.filter((e) => !idSet.has(e.id)));
              setSelectedIds([]);
            }}
          />

          {elements.length === 0 && !draft ? (
            <div className="drawing-empty-hint" aria-hidden="true">
              {t('drawingEmptyHint')}
            </div>
          ) : null}
        </div>
      </div>

      <div className="ink-save">
        <input
          type="text"
          className="b-field ink-save__path"
          value={savePath}
          aria-label={t('drawingFilenameAria')}
          data-testid="drawing-sketch-path-input"
          onChange={(e) => {
            const typed = e.target.value;
            setTarget((prev) => ({ ...prev, filePath: typed }));
          }}
        />
        <SegmentedControl<DrawingFormat>
          ariaLabel={t('drawingSaveFormatAria')}
          testIdPrefix="drawing-sketch-format"
          value={saveFormat}
          onChange={(format) =>
            setTarget((prev) => ({
              filePath: sketchPath(format, prev.filePath, savedFile),
              format,
            }))
          }
          options={[
            { value: 'svg', label: t('drawingFormatSvg') },
            { value: 'excalidraw', label: t('drawingFormatExcalidraw') },
          ]}
        />
        <Button
          type="button"
          variant="secondary"
          size="sm"
          loading={saving}
          disabled={elements.length === 0}
          icon={<Save size={14} />}
          data-testid="drawing-sketch-save-btn"
          onClick={() => draftSave(handleSaveToVault())}
        >
          {t('drawingSaveToVault')}
        </Button>
      </div>
    </div>
  );
}
