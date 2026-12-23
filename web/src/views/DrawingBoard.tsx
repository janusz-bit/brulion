import { Redo2, Save, Trash2, Undo2 } from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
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
  type DrawingPointDto,
} from '@/rpc';
import { drawingSaveError } from '@/shell/drawingErrors';
import { useAppStore } from '@/store/appStore';
import { resolveTokenColorForSvg } from '@/styles/theme';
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

type SketchFormat = 'svg' | 'excalidraw';

const SKETCH_WIDTH = 960;
const SKETCH_HEIGHT = 560;
const MIN_ZOOM = 0.25;
const MAX_ZOOM = 6;

function defaultSketchPath(fmt: SketchFormat): string {
  const stamp = new Date().toISOString().replace(/[-:T]/g, '').slice(0, 14);
  return fmt === 'excalidraw'
    ? `assets/sketch-${stamp}.excalidraw.md`
    : `assets/sketch-${stamp}.svg`;
}

function buildArrowHead(x1: number, y1: number, x2: number, y2: number): string {
  const angle = Math.atan2(y2 - y1, x2 - x1);
  const len = 12;
  const a1 = angle - Math.PI / 6;
  const a2 = angle + Math.PI / 6;
  return `${x2.toFixed(1)},${y2.toFixed(1)} ${(x2 - len * Math.cos(a1)).toFixed(1)},${(y2 - len * Math.sin(a1)).toFixed(1)} ${(x2 - len * Math.cos(a2)).toFixed(1)},${(y2 - len * Math.sin(a2)).toFixed(1)}`;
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

export function DrawingBoard() {
  const { t, tp } = useI18n();
  const client = useAppStore((s) => s.client);
  const dark = useAppStore((s) => s.dark);
  const saveDrawing = useAppStore((s) => s.saveDrawing);
  const pushToast = useAppStore((s) => s.pushToast);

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
  const [paper, setPaper] = useState<InkPaper>('blank');
  const [paperSpacing, setPaperSpacing] = useState(24);
  const [paperOpen, setPaperOpen] = useState(false);
  const [backdropOpen, setBackdropOpen] = useState(false);
  const [backdrop, setBackdrop] = useState<InkBackdrop | null>(null);
  const [attachments, setAttachments] = useState<AttachmentItem[]>([]);

  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [isPanning, setIsPanning] = useState(false);

  const [history, setHistory] = useState<DrawingElementDto[][]>([[]]);
  const [historyIdx, setHistoryIdx] = useState(0);
  const [draft, setDraft] = useState<DrawingElementDto | null>(null);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [marquee, setMarquee] = useState<{ x: number; y: number; width: number; height: number } | null>(null);
  const [lassoPoints, setLassoPoints] = useState<Array<{ x: number; y: number }> | null>(null);

  const [saveFormat, setSaveFormat] = useState<SketchFormat>('svg');
  const [savePath, setSavePath] = useState(() => defaultSketchPath('svg'));
  const [saving, setSaving] = useState(false);

  const rectOriginRef = useRef<DrawingPointDto | null>(null);
  const panOriginRef = useRef<{ clientX: number; clientY: number; panX: number; panY: number } | null>(null);
  const moveRef = useRef<{ start: DrawingPointDto; snapshot: DrawingElementDto[] } | null>(null);
  const savedDiskRef = useRef<{ path: string; hash: string | null } | null>(null);
  const seqRef = useRef(0);
  const svgRef = useRef<SVGSVGElement>(null);

  const elements = history[historyIdx] ?? [];

  useEffect(() => {
    if (!client) return;
    void client
      .call('attachments.list', {})
      .then((res) => setAttachments(res.items))
      .catch(() => {});
  }, [client]);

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
      setHistory((prev) => [...prev.slice(0, historyIdx + 1), next].slice(-100));
      setHistoryIdx((idx) => Math.min(idx + 1, 99));
    },
    [historyIdx],
  );

  const viewBoxW = SKETCH_WIDTH / zoom;
  const viewBoxH = SKETCH_HEIGHT / zoom;
  const viewBoxStr =
    zoom === 1 && pan.x === 0 && pan.y === 0
      ? undefined
      : `${pan.x} ${pan.y} ${viewBoxW} ${viewBoxH}`;

  const toLocalPoint = (event: ReactPointerEvent<SVGSVGElement>): DrawingPointDto => {
    const rect = event.currentTarget.getBoundingClientRect();
    const rawX = Number.isFinite(event.clientX) ? event.clientX : 0;
    const rawY = Number.isFinite(event.clientY) ? event.clientY : 0;
    const pressure =
      typeof event.pressure === 'number' && Number.isFinite(event.pressure) && event.pressure > 0
        ? event.pressure
        : 0.5;
    if (zoom === 1 && pan.x === 0 && pan.y === 0) {
      return {
        x: Math.round(rawX - rect.left),
        y: Math.round(rawY - rect.top),
        pressure,
      };
    }
    const w = rect.width || SKETCH_WIDTH;
    const h = rect.height || SKETCH_HEIGHT;
    return {
      x: Math.round(pan.x + ((rawX - rect.left) / w) * viewBoxW),
      y: Math.round(pan.y + ((rawY - rect.top) / h) * viewBoxH),
      pressure,
    };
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
                ...(patch.fillColor !== undefined ? { fillColor: patch.fillColor ?? 'none' } : {}),
                ...(patch.strokeWidth !== undefined ? { strokeWidth: patch.strokeWidth } : {}),
                ...(patch.dash !== undefined ? { strokeDash: patch.dash } : {}),
                ...(patch.opacity !== undefined ? { opacity: patch.opacity } : {}),
              }
            : el,
        ),
      );
    }
  };

  const handleErase = (id: string) => {
    pushElements(elements.filter((el) => el.id !== id));
    setSelectedIds((prev) => prev.filter((s) => s !== id));
  };

  const handlePointerDown = (event: ReactPointerEvent<SVGSVGElement>) => {
    if (stylus.stylusOnly && event.pointerType === 'touch') {
      return;
    }
    trackStylus(event);

    if (tool === 'hand' || event.button === 1) {
      setIsPanning(true);
      panOriginRef.current = {
        clientX: event.clientX,
        clientY: event.clientY,
        panX: pan.x,
        panY: pan.y,
      };
      return;
    }
    if (tool === 'eraser') return;

    const pt = toLocalPoint(event);
    if (tool === 'select') {
      for (let i = elements.length - 1; i >= 0; i -= 1) {
        const el = elements[i]!;
        const b = getElementBounds(el);
        if (pt.x >= b.x - 6 && pt.x <= b.x + b.width + 6 && pt.y >= b.y - 6 && pt.y <= b.y + b.height + 6) {
          setSelectedIds((prev) =>
            event.shiftKey
              ? prev.includes(el.id)
                ? prev.filter((s) => s !== el.id)
                : [...prev, el.id]
              : [el.id],
          );
          moveRef.current = { start: pt, snapshot: elements };
          return;
        }
      }
      if (!event.shiftKey) setSelectedIds([]);
      rectOriginRef.current = pt;
      if (selectMode === 'lasso') setLassoPoints([pt]);
      else setMarquee({ x: pt.x, y: pt.y, width: 0, height: 0 });
      return;
    }

    if (tool === 'text') {
      pushElements([
        ...elements,
        {
          id: nextStrokeId(),
          kind: 'text',
          x: pt.x,
          y: pt.y,
          width: 100,
          height: 20,
          points: [],
          strokeColor: style.strokeColor,
          strokeWidth: style.strokeWidth,
          opacity: style.opacity,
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
        strokeColor: style.strokeColor,
        strokeWidth: isHl ? Math.max(12, style.strokeWidth) : style.strokeWidth,
        strokeDash: isHl ? 'solid' : style.dash,
        opacity: isHl ? 0.4 : style.opacity,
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
        strokeColor: style.strokeColor,
        fillColor: style.fillColor ?? undefined,
        strokeWidth: style.strokeWidth,
        strokeDash: style.dash,
        opacity: style.opacity,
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
        strokeColor: style.strokeColor,
        strokeWidth: style.strokeWidth,
        strokeDash: style.dash,
        opacity: style.opacity,
      });
    }
  };

  const handlePointerMove = (event: ReactPointerEvent<SVGSVGElement>) => {
    if (stylus.stylusOnly && event.pointerType === 'touch') return;
    trackStylus(event);

    if (panOriginRef.current) {
      const dx = (event.clientX - panOriginRef.current.clientX) / zoom;
      const dy = (event.clientY - panOriginRef.current.clientY) / zoom;
      setPan({
        x: Math.round(panOriginRef.current.panX - dx),
        y: Math.round(panOriginRef.current.panY - dy),
      });
      return;
    }

    if (moveRef.current) {
      const pt = toLocalPoint(event);
      const dx = pt.x - moveRef.current.start.x;
      const dy = pt.y - moveRef.current.start.y;
      const idSet = new Set(selectedIds);
      setHistory((prev) => {
        const copy = [...prev];
        copy[historyIdx] = moveRef.current!.snapshot.map((el) =>
          idSet.has(el.id) ? translateEl(el, dx, dy) : el,
        );
        return copy;
      });
      return;
    }

    if (tool === 'select' && rectOriginRef.current) {
      const pt = toLocalPoint(event);
      if (selectMode === 'lasso') {
        setLassoPoints((prev) => (prev ? [...prev, pt] : [pt]));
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

    if (!draft) return;
    const pt = toLocalPoint(event);
    if (draft.kind === 'freedraw') {
      setDraft({ ...draft, points: [...draft.points, pt] });
    } else if (draft.kind === 'rect' || draft.kind === 'ellipse') {
      const origin = rectOriginRef.current ?? pt;
      setDraft({
        ...draft,
        x: Math.min(origin.x, pt.x),
        y: Math.min(origin.y, pt.y),
        width: Math.abs(pt.x - origin.x),
        height: Math.abs(pt.y - origin.y),
      });
    } else if (draft.kind === 'line' || draft.kind === 'arrow') {
      const origin = rectOriginRef.current ?? pt;
      setDraft({
        ...draft,
        x: origin.x,
        y: origin.y,
        width: pt.x - origin.x,
        height: pt.y - origin.y,
        points: [origin, pt],
      });
    }
  };

  const commitDraft = useCallback(() => {
    if (panOriginRef.current) {
      panOriginRef.current = null;
      setIsPanning(false);
      return;
    }
    if (moveRef.current) {
      const snap = moveRef.current.snapshot;
      moveRef.current = null;
      setHistory((prev) => [...prev.slice(0, historyIdx), snap, elements].slice(-100));
      setHistoryIdx((idx) => Math.min(idx + 1, 99));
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
        setSelectedIds(hits);
        setMarquee(null);
      } else if (lassoPoints && lassoPoints.length >= 3) {
        const hits = elements
          .filter((el) => {
            const b = getElementBounds(el);
            return pointInPolygon(b.x + b.width / 2, b.y + b.height / 2, lassoPoints);
          })
          .map((el) => el.id);
        setSelectedIds(hits);
        setLassoPoints(null);
      } else {
        setLassoPoints(null);
      }
      rectOriginRef.current = null;
      return;
    }
    if (!draft) return;
    if ((draft.kind === 'rect' || draft.kind === 'ellipse') && draft.width < 2 && draft.height < 2) {
      pushElements([...elements, { ...draft, width: 48, height: 32 }]);
    } else {
      pushElements([...elements, draft]);
    }
    setDraft(null);
    rectOriginRef.current = null;
  }, [draft, elements, historyIdx, lassoPoints, marquee, pushElements, tool]);

  const handleUndo = useCallback(() => {
    setHistoryIdx((idx) => (idx > 0 ? idx - 1 : idx));
    setSelectedIds([]);
  }, []);

  const handleRedo = useCallback(() => {
    setHistoryIdx((idx) => (idx < history.length - 1 ? idx + 1 : idx));
    setSelectedIds([]);
  }, [history.length]);

  const handleClear = useCallback(() => {
    if (elements.length > 0) {
      pushElements([]);
    }
    setDraft(null);
    setSelectedIds([]);
  }, [elements.length, pushElements]);

  const handleSaveToVault = async () => {
    if (saving) return;
    setSaving(true);
    try {
      const raw = savePath.trim() || defaultSketchPath(saveFormat);
      const prefixed = raw.startsWith('assets/') ? raw : `assets/${raw.replace(/^\/+/, '')}`;
      const base = prefixed
        .replace(/\.excalidraw\.md$/i, '')
        .replace(/\.svg$/i, '');
      const finalPath = saveFormat === 'excalidraw' ? `${base}.excalidraw.md` : `${base}.svg`;
      const portable = elements.map((el) => ({
        ...el,
        strokeColor: resolveTokenColorForSvg(el.strokeColor),
        ...(el.fillColor ? { fillColor: resolveTokenColorForSvg(el.fillColor) } : {}),
      }));
      const expectedHash =
        savedDiskRef.current && savedDiskRef.current.path === finalPath
          ? (savedDiskRef.current.hash ?? '')
          : '';
      const res = await saveDrawing({
        path: finalPath,
        width: SKETCH_WIDTH,
        height: SKETCH_HEIGHT,
        darkBacking: dark,
        elements: portable,
        paperPattern: paper,
        paperSpacing,
        expectedHash,
        ...(backdrop ? { backdropPath: backdrop.path, backdropPage: backdrop.page, backdropOpacity: backdrop.opacity } : {}),
      });
      if (res) {
        savedDiskRef.current = { path: res.path, hash: res.hash ?? null };
        setSavePath(res.path);
        pushToast({
          id: `sketch-saved-${Date.now()}`,
          message: t('drawingSavedToast', { path: res.path }),
          tone: 'success',
        });
      }
    } catch (err) {
      pushToast({
        id: `sketch-save-err-${Date.now()}`,
        message: drawingSaveError(t, err),
        tone: 'danger',
      });
    } finally {
      setSaving(false);
    }
  };

  const selectedElements = useMemo(() => {
    const s = new Set(selectedIds);
    return elements.filter((el) => s.has(el.id));
  }, [elements, selectedIds]);

  const renderElement = (el: DrawingElementDto) => {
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
        stylus.pressureEnabled && !el.highlighter,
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
    return (
      <text
        key={el.id}
        {...common}
        x={el.x}
        y={el.y}
        fill={el.strokeColor}
        fontSize={18}
        fontFamily="var(--brulion-font-ui)"
      >
        {el.text ?? ''}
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
          style={style}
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
            viewBox={viewBoxStr}
            onPointerDown={handlePointerDown}
            onPointerMove={handlePointerMove}
            onPointerUp={commitDraft}
            onPointerLeave={commitDraft}
          >
            <InkPaperPatternSvg
              pattern={paper}
              spacing={paperSpacing}
              width={SKETCH_WIDTH}
              height={SKETCH_HEIGHT}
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
          </svg>

          {(marquee || (lassoPoints && lassoPoints.length > 1)) ? (
            <svg className="ink-overlay" viewBox={viewBoxStr} aria-hidden="true">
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

          <DrawingSelectionBar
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
          onChange={(e) => setSavePath(e.target.value)}
        />
        <SegmentedControl<SketchFormat>
          ariaLabel={t('drawingSaveFormatAria')}
          testIdPrefix="drawing-sketch-format"
          value={saveFormat}
          onChange={(fmt) => {
            setSaveFormat(fmt);
            setSavePath((prev) => {
              const base = prev.replace(/\.excalidraw\.md$/i, '').replace(/\.svg$/i, '');
              return fmt === 'excalidraw' ? `${base}.excalidraw.md` : `${base}.svg`;
            });
          }}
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
          onClick={() => void handleSaveToVault()}
        >
          {t('drawingSaveToVault')}
        </Button>
      </div>
    </div>
  );
}
