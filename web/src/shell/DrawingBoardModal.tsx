import {
  ArrowUpRight,
  Circle,
  Download,
  Eraser,
  FileCode2,
  Minus,
  Moon,
  Pen,
  Redo2,
  Save,
  Square,
  Trash2,
  Type,
  Undo2,
} from 'lucide-react';
import {
  useEffect,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from 'react';
import { Badge, Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { DrawingElementDto, DrawingPointDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { resolveTokenColorForSvg } from '@/styles/theme';

type DrawingTool = 'freedraw' | 'rect' | 'ellipse' | 'line' | 'arrow' | 'text' | 'eraser';

const CANVAS_WIDTH = 800;
const CANVAS_HEIGHT = 480;

const STROKE_COLORS: Array<{ id: string; token: string }> = [
  { id: 'ink', token: 'var(--brulion-fg)' },
  { id: 'accent', token: 'var(--brulion-accent)' },
  { id: 'link', token: 'var(--brulion-link)' },
  { id: 'success', token: 'var(--brulion-success)' },
  { id: 'danger', token: 'var(--brulion-danger)' },
  { id: 'agent', token: 'var(--brulion-agent)' },
  { id: 'warning', token: 'var(--brulion-warning-text)' },
];

const STROKE_WIDTHS = [2, 4, 8];

function defaultDrawingPath(): string {
  const stamp = new Date().toISOString().replace(/[-:T]/g, '').slice(0, 14);
  return `assets/drawing-${stamp}.svg`;
}

function buildFreedrawPathD(points: DrawingPointDto[]): string {
  if (points.length === 0) return '';
  if (points.length === 1) {
    const p = points[0]!;
    return `M ${p.x.toFixed(1)} ${p.y.toFixed(1)} L ${(p.x + 0.5).toFixed(1)} ${(p.y + 0.5).toFixed(1)}`;
  }
  return points
    .map((pt, idx) => `${idx === 0 ? 'M' : 'L'} ${pt.x.toFixed(1)} ${pt.y.toFixed(1)}`)
    .join(' ');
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

function renderDrawingElement(
  el: DrawingElementDto,
  index: number,
  isEraser: boolean,
  onErase: (id: string) => void,
) {
  const commonProps = {
    key: el.id || `el-${index}`,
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
      const d = el.svgPath && el.svgPath.trim().length > 0 ? el.svgPath : buildFreedrawPathD(el.points);
      return (
        <path
          {...commonProps}
          d={d}
          fill="none"
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      );
    }
    case 'rect': {
      return (
        <rect
          {...commonProps}
          x={el.x}
          y={el.y}
          width={Math.max(2, el.width)}
          height={Math.max(2, el.height)}
          rx={4}
          fill={el.fillColor && el.fillColor !== 'none' ? el.fillColor : 'none'}
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
        />
      );
    }
    case 'ellipse': {
      const rx = Math.max(2, Math.abs(el.width) / 2);
      const ry = Math.max(2, Math.abs(el.height) / 2);
      const cx = el.x + el.width / 2;
      const cy = el.y + el.height / 2;
      return (
        <ellipse
          {...commonProps}
          cx={cx}
          cy={cy}
          rx={rx}
          ry={ry}
          fill={el.fillColor && el.fillColor !== 'none' ? el.fillColor : 'none'}
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
        />
      );
    }
    case 'line': {
      const { x1, y1, x2, y2 } = resolveLineEndpoints(el);
      return (
        <line
          {...commonProps}
          x1={x1}
          y1={y1}
          x2={x2}
          y2={y2}
          stroke={el.strokeColor}
          strokeWidth={el.strokeWidth}
          strokeLinecap="round"
        />
      );
    }
    case 'arrow': {
      const { x1, y1, x2, y2 } = resolveLineEndpoints(el);
      return (
        <g {...commonProps}>
          <line
            x1={x1}
            y1={y1}
            x2={x2}
            y2={y2}
            stroke={el.strokeColor}
            strokeWidth={el.strokeWidth}
            strokeLinecap="round"
          />
          <polygon points={buildArrowHeadPoints(x1, y1, x2, y2)} fill={el.strokeColor} />
        </g>
      );
    }
    case 'text': {
      return (
        <text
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
  const { t } = useI18n();
  const open = useAppStore((s) => s.drawingBoardOpen);
  const closeDrawingBoard = useAppStore((s) => s.closeDrawingBoard);
  const activeDrawingPath = useAppStore((s) => s.activeDrawingPath);
  const insertTargetPageId = useAppStore((s) => s.drawingInsertTargetPageId);
  const drawingsList = useAppStore((s) => s.drawingsList);
  const dark = useAppStore((s) => s.dark);
  const readDrawing = useAppStore((s) => s.readDrawing);
  const saveDrawing = useAppStore((s) => s.saveDrawing);
  const importExcalidraw = useAppStore((s) => s.importExcalidraw);

  const [tool, setTool] = useState<DrawingTool>('freedraw');
  const [strokeColor, setStrokeColor] = useState(STROKE_COLORS[1]!.token);
  const [strokeWidth, setStrokeWidth] = useState(3);
  const [darkBacking, setDarkBacking] = useState(dark);
  const [width, setWidth] = useState(CANVAS_WIDTH);
  const [height, setHeight] = useState(CANVAS_HEIGHT);
  const [filePath, setFilePath] = useState(defaultDrawingPath);
  const [insertIntoNote, setInsertIntoNote] = useState(Boolean(insertTargetPageId));
  const [textDraft, setTextDraft] = useState('');
  const [saving, setSaving] = useState(false);
  const [importingPath, setImportingPath] = useState<string | null>(null);

  const [history, setHistory] = useState<DrawingElementDto[][]>([[]]);
  const [historyIndex, setHistoryIndex] = useState(0);
  const [draftElement, setDraftElement] = useState<DrawingElementDto | null>(null);
  const dragStartRef = useRef<DrawingPointDto | null>(null);
  const svgRef = useRef<SVGSVGElement>(null);

  const elements = history[historyIndex] ?? [];

  const pushElements = (next: DrawingElementDto[]) => {
    setHistory((prev) => [...prev.slice(0, historyIndex + 1), next]);
    setHistoryIndex((idx) => idx + 1);
  };

  useEffect(() => {
    if (!open) return;
    setInsertIntoNote(Boolean(insertTargetPageId));
    setDraftElement(null);
    dragStartRef.current = null;

    if (activeDrawingPath) {
      setFilePath(activeDrawingPath);
      void readDrawing(activeDrawingPath).then((scene) => {
        if (!scene) return;
        setWidth(scene.width || CANVAS_WIDTH);
        setHeight(scene.height || CANVAS_HEIGHT);
        setDarkBacking(scene.darkBacking);
        setHistory([scene.elements]);
        setHistoryIndex(0);
      });
    } else {
      setFilePath(defaultDrawingPath());
      setWidth(CANVAS_WIDTH);
      setHeight(CANVAS_HEIGHT);
      setDarkBacking(dark);
      setHistory([[]]);
      setHistoryIndex(0);
    }
  }, [open, activeDrawingPath, insertTargetPageId, dark, readDrawing]);

  const toCanvasPoint = (e: ReactPointerEvent<SVGSVGElement>): DrawingPointDto => {
    const svg = svgRef.current;
    if (!svg) return { x: 100, y: 100, pressure: 0.5 };
    const rect = svg.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) {
      return {
        x: Math.round(e.clientX || 120),
        y: Math.round(e.clientY || 120),
        pressure: 0.5,
      };
    }
    const x = ((e.clientX - rect.left) / rect.width) * width;
    const y = ((e.clientY - rect.top) / rect.height) * height;
    return {
      x: Math.max(0, Math.min(width, Math.round(x))),
      y: Math.max(0, Math.min(height, Math.round(y))),
      pressure: 0.5,
    };
  };

  const handleEraseElement = (id: string) => {
    const next = elements.filter((el) => el.id !== id);
    if (next.length !== elements.length) {
      pushElements(next);
    }
  };

  const handlePointerDown = (e: ReactPointerEvent<SVGSVGElement>) => {
    if (tool === 'eraser') return;
    const pt = toCanvasPoint(e);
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
          strokeColor,
          strokeWidth,
          text: label,
        },
      ]);
      setTextDraft('');
      return;
    }

    dragStartRef.current = pt;
    if (tool === 'freedraw') {
      setDraftElement({
        id,
        kind: 'freedraw',
        x: pt.x,
        y: pt.y,
        width: 0,
        height: 0,
        points: [pt],
        strokeColor,
        strokeWidth,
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
        strokeColor,
        strokeWidth,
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
        strokeColor,
        strokeWidth,
      });
    }
  };

  const handlePointerMove = (e: ReactPointerEvent<SVGSVGElement>) => {
    const start = dragStartRef.current;
    if (!start || !draftElement) return;
    const pt = toCanvasPoint(e);

    if (draftElement.kind === 'freedraw') {
      const nextPts = [...draftElement.points, pt];
      setDraftElement({
        ...draftElement,
        points: nextPts,
      });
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
    if (!draftElement) return;
    let committed = draftElement;
    // Give single clicks a clean default size so touch/keyboard users see immediate feedback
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

  const handleUndo = () => {
    if (historyIndex > 0) {
      setHistoryIndex((idx) => idx - 1);
    }
  };

  const handleRedo = () => {
    if (historyIndex < history.length - 1) {
      setHistoryIndex((idx) => idx + 1);
    }
  };

  const handleClear = () => {
    if (elements.length > 0) {
      pushElements([]);
    }
  };

  const handleLoadExistingSvg = async (path: string) => {
    const scene = await readDrawing(path);
    if (!scene) return;
    setFilePath(path);
    setWidth(scene.width || CANVAS_WIDTH);
    setHeight(scene.height || CANVAS_HEIGHT);
    setDarkBacking(scene.darkBacking);
    setHistory([scene.elements]);
    setHistoryIndex(0);
  };

  const handleImportExcalidraw = async (sourcePath: string) => {
    setImportingPath(sourcePath);
    try {
      const res = await importExcalidraw(sourcePath);
      if (!res) return;
      setFilePath(res.path);
      const scene = await readDrawing(res.path);
      if (!scene) return;
      setWidth(scene.width || CANVAS_WIDTH);
      setHeight(scene.height || CANVAS_HEIGHT);
      setDarkBacking(scene.darkBacking);
      setHistory([scene.elements]);
      setHistoryIndex(0);
    } finally {
      setImportingPath(null);
    }
  };

  const handleSave = async () => {
    if (saving) return;
    const normalizedPath = filePath.trim() || defaultDrawingPath();
    const safePath = normalizedPath.startsWith('assets/')
      ? normalizedPath
      : `assets/${normalizedPath.replace(/^\/+/, '')}`;
    const finalPath = safePath.endsWith('.svg') ? safePath : `${safePath}.svg`;
    setSaving(true);
    try {
      const portableElements = elements.map((el) => ({
        ...el,
        strokeColor: resolveTokenColorForSvg(el.strokeColor),
        ...(el.fillColor ? { fillColor: resolveTokenColorForSvg(el.fillColor) } : {}),
      }));
      const res = await saveDrawing({
        path: finalPath,
        width,
        height,
        darkBacking,
        elements: portableElements,
        ...(insertIntoNote && insertTargetPageId
          ? { insertIntoPageId: insertTargetPageId }
          : {}),
      });
      if (res) {
        setFilePath(res.path);
      }
    } finally {
      setSaving(false);
    }
  };

  const tools: Array<{ id: DrawingTool; label: string; icon: ReactNode }> = [
    { id: 'freedraw', label: t('drawingToolPen'), icon: <Pen size={14} /> },
    { id: 'rect', label: t('drawingToolRect'), icon: <Square size={14} /> },
    { id: 'ellipse', label: t('drawingToolEllipse'), icon: <Circle size={14} /> },
    { id: 'line', label: t('drawingToolLine'), icon: <Minus size={14} /> },
    { id: 'arrow', label: t('drawingToolArrow'), icon: <ArrowUpRight size={14} /> },
    { id: 'text', label: t('drawingToolText'), icon: <Type size={14} /> },
    { id: 'eraser', label: t('drawingToolEraser'), icon: <Eraser size={14} /> },
  ];

  const svgDrawings = drawingsList.filter((d) => !d.isExcalidraw);
  const excalidrawSources = drawingsList.filter((d) => d.isExcalidraw);

  return (
    <Modal
      open={open}
      onClose={closeDrawingBoard}
      ariaLabel={t('drawingBoardTitle')}
      className="b-modal--wide"
    >
      <div className="drawing-board" data-testid="drawing-board-modal">
        <div className="drawing-board__head">
          <div className="drawing-board__title-row">
            <h2 className="drawing-board__title">{t('drawingBoardTitle')}</h2>
            <Badge kind="neutral">
              {t('drawingElementsCount', { count: elements.length })}
            </Badge>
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

        <div className="drawing-board__toolbar">
          <div className="drawing-board__tools" role="toolbar" aria-label={t('drawingToolsAria')}>
            {tools.map((item) => (
              <button
                key={item.id}
                type="button"
                className={`drawing-tool-btn ${tool === item.id ? 'drawing-tool-btn--active' : ''}`.trim()}
                aria-pressed={tool === item.id}
                data-testid={`drawing-tool-${item.id}`}
                onClick={() => setTool(item.id)}
              >
                {item.icon}
                <span>{item.label}</span>
              </button>
            ))}
          </div>

          <div className="drawing-board__style-controls">
            <div className="drawing-board__colors" aria-label={t('drawingColorAria')}>
              {STROKE_COLORS.map((swatch) => (
                <button
                  key={swatch.id}
                  type="button"
                  className={`drawing-color-swatch ${strokeColor === swatch.token ? 'drawing-color-swatch--active' : ''}`.trim()}
                  style={{ background: swatch.token }}
                  aria-label={swatch.id}
                  aria-pressed={strokeColor === swatch.token}
                  onClick={() => setStrokeColor(swatch.token)}
                />
              ))}
            </div>

            <div className="drawing-board__widths">
              {STROKE_WIDTHS.map((w) => (
                <button
                  key={w}
                  type="button"
                  className={`drawing-width-btn voice-meta ${strokeWidth === w ? 'drawing-width-btn--active' : ''}`.trim()}
                  aria-pressed={strokeWidth === w}
                  onClick={() => setStrokeWidth(w)}
                >
                  {w}px
                </button>
              ))}
            </div>

            <button
              type="button"
              className={`drawing-tool-btn ${darkBacking ? 'drawing-tool-btn--active' : ''}`.trim()}
              aria-pressed={darkBacking}
              data-testid="drawing-dark-backing-toggle"
              onClick={() => setDarkBacking((prev) => !prev)}
            >
              <Moon size={13} />
              <span>{t('drawingDarkBacking')}</span>
            </button>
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

        <div
          className={`drawing-board__canvas-wrap ${darkBacking ? 'drawing-board__canvas-wrap--dark' : 'drawing-board__canvas-wrap--light'}`.trim()}
        >
          <svg
            ref={svgRef}
            className="drawing-board__svg"
            data-testid="drawing-svg-canvas"
            data-dark-backing={darkBacking ? 'true' : 'false'}
            viewBox={`0 0 ${width} ${height}`}
            onPointerDown={handlePointerDown}
            onPointerMove={handlePointerMove}
            onPointerUp={handlePointerUp}
          >
            {darkBacking ? (
              <rect
                x={0}
                y={0}
                width={width}
                height={height}
                fill="var(--brulion-preview-dark-bg)"
              />
            ) : (
              <rect
                x={0}
                y={0}
                width={width}
                height={height}
                fill="var(--brulion-preview-light-bg)"
              />
            )}
            {elements.map((el, idx) =>
              renderDrawingElement(el, idx, tool === 'eraser', handleEraseElement),
            )}
            {draftElement
              ? renderDrawingElement(draftElement, elements.length, false, () => {})
              : null}
          </svg>
        </div>

        {(svgDrawings.length > 0 || excalidrawSources.length > 0) ? (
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
                      onClick={() => void handleLoadExistingSvg(item.path)}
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
                      onClick={() => void handleImportExcalidraw(item.path)}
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

          <div className="drawing-board__footer-actions">
            <Button type="button" variant="ghost" size="sm" onClick={closeDrawingBoard}>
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
        </div>
      </div>
    </Modal>
  );
}
