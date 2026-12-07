import { Pencil, Square, Trash2, Undo2 } from 'lucide-react';
import { useCallback, useRef, useState } from 'react';
import { Button, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';

type DrawingTool = 'pen' | 'rect';

interface Point {
  x: number;
  y: number;
}

interface PenStroke {
  id: string;
  kind: 'pen';
  points: Point[];
  colorToken: string;
  strokeWidth: number;
}

interface RectShape {
  id: string;
  kind: 'rect';
  x: number;
  y: number;
  width: number;
  height: number;
  colorToken: string;
  strokeWidth: number;
}

type DrawingElement = PenStroke | RectShape;

const STROKE_COLORS: Array<{ id: string; token: string }> = [
  { id: 'ink', token: 'var(--brulion-fg)' },
  { id: 'coral', token: 'var(--brulion-accent)' },
  { id: 'link', token: 'var(--brulion-link)' },
  { id: 'success', token: 'var(--brulion-success)' },
  { id: 'agent', token: 'var(--brulion-agent)' },
  { id: 'warning', token: 'var(--brulion-warning-text)' },
];

const STROKE_WIDTHS = [2, 4, 6] as const;

function pointsToSvgPath(points: Point[]): string {
  const first = points[0];
  if (!first) return '';
  if (points.length === 1) {
    return `M ${first.x} ${first.y} L ${first.x + 1} ${first.y + 1}`;
  }
  return points
    .map((pt, idx) => `${idx === 0 ? 'M' : 'L'} ${pt.x} ${pt.y}`)
    .join(' ');
}

export function DrawingBoard() {
  const { t } = useI18n();
  const [tool, setTool] = useState<DrawingTool>('pen');
  const [colorToken, setColorToken] = useState<string>(STROKE_COLORS[0]!.token);
  const [strokeWidth, setStrokeWidth] = useState<number>(3);
  const [elements, setElements] = useState<DrawingElement[]>([]);
  const [draft, setDraft] = useState<DrawingElement | null>(null);
  const rectOriginRef = useRef<Point | null>(null);
  const seqRef = useRef(0);

  const nextStrokeId = () => {
    seqRef.current += 1;
    return `stroke-${seqRef.current}`;
  };

  const toLocalPoint = (event: React.PointerEvent<SVGSVGElement>): Point => {
    const rect = event.currentTarget.getBoundingClientRect();
    const rawX = Number.isFinite(event.clientX) ? event.clientX : 0;
    const rawY = Number.isFinite(event.clientY) ? event.clientY : 0;
    return {
      x: Math.round(rawX - rect.left),
      y: Math.round(rawY - rect.top),
    };
  };

  const handlePointerDown = (event: React.PointerEvent<SVGSVGElement>) => {
    const pt = toLocalPoint(event);
    if (tool === 'pen') {
      setDraft({
        id: nextStrokeId(),
        kind: 'pen',
        points: [pt],
        colorToken,
        strokeWidth,
      });
    } else {
      rectOriginRef.current = pt;
      setDraft({
        id: nextStrokeId(),
        kind: 'rect',
        x: pt.x,
        y: pt.y,
        width: 0,
        height: 0,
        colorToken,
        strokeWidth,
      });
    }
  };

  const handlePointerMove = (event: React.PointerEvent<SVGSVGElement>) => {
    if (!draft) return;
    const pt = toLocalPoint(event);
    if (draft.kind === 'pen') {
      setDraft({
        ...draft,
        points: [...draft.points, pt],
      });
    } else {
      const origin = rectOriginRef.current ?? pt;
      setDraft({
        ...draft,
        x: Math.min(origin.x, pt.x),
        y: Math.min(origin.y, pt.y),
        width: Math.abs(pt.x - origin.x),
        height: Math.abs(pt.y - origin.y),
      });
    }
  };

  const commitDraft = useCallback(() => {
    if (!draft) return;
    if (draft.kind === 'rect') {
      const normalized: RectShape =
        draft.width < 2 && draft.height < 2
          ? { ...draft, width: 48, height: 32 }
          : draft;
      setElements((prev) => [...prev, normalized]);
    } else {
      setElements((prev) => [...prev, draft]);
    }
    setDraft(null);
    rectOriginRef.current = null;
  }, [draft]);

  const handleUndo = useCallback(() => {
    setElements((prev) => prev.slice(0, -1));
  }, []);

  const handleClear = useCallback(() => {
    setElements([]);
    setDraft(null);
  }, []);

  const renderElement = (el: DrawingElement) => {
    if (el.kind === 'pen') {
      return (
        <path
          key={el.id}
          data-stroke-id={el.id}
          d={pointsToSvgPath(el.points)}
          fill="none"
          stroke={el.colorToken}
          strokeWidth={el.strokeWidth}
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      );
    }
    return (
      <rect
        key={el.id}
        data-stroke-id={el.id}
        x={el.x}
        y={el.y}
        width={el.width}
        height={el.height}
        rx={6}
        fill="none"
        stroke={el.colorToken}
        strokeWidth={el.strokeWidth}
      />
    );
  };

  return (
    <div
      className="drawing-board"
      data-testid="drawing-board"
      onKeyDown={(event) => {
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z') {
          event.preventDefault();
          handleUndo();
        }
      }}
    >
      <div className="canvas-toolbar">
        <div className="canvas-toolbar__group">
          <Button
            variant={tool === 'pen' ? 'primary' : 'secondary'}
            size="sm"
            aria-pressed={tool === 'pen'}
            icon={<Pencil size={14} />}
            onClick={() => setTool('pen')}
          >
            {t('drawingToolPen')}
          </Button>
          <Button
            variant={tool === 'rect' ? 'primary' : 'secondary'}
            size="sm"
            aria-pressed={tool === 'rect'}
            icon={<Square size={14} />}
            onClick={() => setTool('rect')}
          >
            {t('drawingToolRect')}
          </Button>
        </div>

        <div className="canvas-toolbar__group">
          <div className="drawing-swatches" role="group" aria-label={t('canvasCardColorAria')}>
            {STROKE_COLORS.map((swatch) => (
              <button
                key={swatch.id}
                type="button"
                className={`drawing-swatch ${colorToken === swatch.token ? 'drawing-swatch--active' : ''}`.trim()}
                aria-label={swatch.id}
                aria-pressed={colorToken === swatch.token}
                style={{ background: swatch.token }}
                onClick={() => setColorToken(swatch.token)}
              />
            ))}
          </div>

          <div className="drawing-widths" role="group" aria-label={t('drawingStrokeWidth')}>
            {STROKE_WIDTHS.map((w) => (
              <Chip
                key={w}
                kind="neutral"
                active={strokeWidth === w}
                onClick={() => setStrokeWidth(w)}
              >
                <span className="voice-meta">{w}px</span>
              </Chip>
            ))}
          </div>
        </div>

        <div className="canvas-toolbar__group">
          <span className="voice-meta view-count-summary" data-testid="drawing-stroke-count">
            {t('drawingStrokesCount', { count: elements.length })}
          </span>
          <Button
            variant="secondary"
            size="sm"
            disabled={elements.length === 0}
            icon={<Undo2 size={14} />}
            onClick={handleUndo}
          >
            {t('drawingUndo')}
          </Button>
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

      <div className="drawing-stage">
        <svg
          className="drawing-svg"
          data-testid="drawing-svg"
          role="img"
          aria-label={t('drawingAriaLabel')}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={commitDraft}
          onPointerLeave={commitDraft}
        >
          {elements.map(renderElement)}
          {draft ? renderElement(draft) : null}
        </svg>

        {elements.length === 0 && !draft ? (
          <div className="drawing-empty-hint" aria-hidden="true">
            {t('drawingEmptyHint')}
          </div>
        ) : null}
      </div>
    </div>
  );
}
