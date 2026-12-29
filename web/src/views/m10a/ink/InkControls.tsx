import {
  ArrowDown,
  ArrowUp,
  ArrowUpRight,
  BringToFront,
  Circle,
  Copy,
  Eraser,
  Eye,
  EyeOff,
  Grid3x3,
  Group,
  Hand,
  Highlighter,
  Image as ImageIcon,
  Lasso,
  Maximize,
  Minus,
  MousePointer2,
  Pen,
  PenTool,
  Scan,
  SendToBack,
  SlidersHorizontal,
  Square,
  SquareDashedMousePointer,
  Trash2,
  Type,
  Ungroup,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from 'react';
import { Button, Popover, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { AttachmentItem, DrawingElementDto, DrawingPointDto } from '@/rpc';
import '@/styles/views/InkControls.css';
import { coverOf, type View } from './canvasView';
import { useSelectionBarPlace, type Box } from './selectionBarPlace';
import { penWidth } from './sheetInk';

export type InkTool =
  | 'select'
  | 'hand'
  | 'freedraw'
  | 'highlighter'
  | 'rect'
  | 'ellipse'
  | 'line'
  | 'arrow'
  | 'text'
  | 'eraser';

export type InkSelectMode = 'box' | 'lasso';
export type InkDash = 'solid' | 'dashed' | 'dotted';
export type InkPaper = 'blank' | 'dots' | 'grid' | 'ruled' | 'isometric';

export interface InkStyle {
  strokeColor: string;
  fillColor: string | null;
  strokeWidth: number;
  dash: InkDash;
  opacity: number;
}

export interface InkStylusState {
  detected: boolean;
  pressure: number;
  pressureEnabled: boolean;
  stylusOnly: boolean;
}

export interface InkBackdrop {
  path: string;
  url: string;
  kind: 'image' | 'pdf';
  page: number;
  pageCount: number;
  opacity: number;
  visible: boolean;
}

export const INK_SWATCHES: Array<{ id: string; token: string }> = [
  { id: 'ink', token: 'var(--brulion-fg)' },
  { id: 'accent', token: 'var(--brulion-accent)' },
  { id: 'link', token: 'var(--brulion-link)' },
  { id: 'success', token: 'var(--brulion-success)' },
  { id: 'danger', token: 'var(--brulion-danger)' },
  { id: 'agent', token: 'var(--brulion-agent)' },
  { id: 'warning', token: 'var(--brulion-warning-text)' },
];

export const INK_WIDTH_PRESETS = [1, 2, 4, 8, 12] as const;

export function dashArrayFor(dash: InkDash | undefined, strokeWidth: number): string | undefined {
  if (dash === 'dashed') {
    const seg = Math.max(6, Math.round(strokeWidth * 3));
    return `${seg} ${Math.max(4, Math.round(strokeWidth * 2))}`;
  }
  if (dash === 'dotted') {
    return `${Math.max(1, Math.round(strokeWidth * 0.6))} ${Math.max(4, Math.round(strokeWidth * 2))}`;
  }
  return undefined;
}

/** How hard the pointer presses, from 0 to 1; a half when it cannot tell, or is not asked (`isUsed`). */
export function pressureOf({ pressure }: { pressure?: number }, isUsed: boolean): number {
  return isUsed && pressure && Number.isFinite(pressure) && pressure > 0 ? pressure : 0.5;
}

/**
 * Computes a calligraphic variable-width closed outline SVG path when stylus pressure varies
 * across points, falling back to a crisp centerline polyline when pressure is uniform.
 */
export function buildPressureStrokePath(
  points: DrawingPointDto[],
  baseWidth: number,
  usePressure: boolean,
): { d: string; filled: boolean } {
  if (points.length === 0) return { d: '', filled: false };
  if (points.length === 1) {
    const p = points[0]!;
    return {
      d: `M ${p.x.toFixed(1)} ${p.y.toFixed(1)} L ${(p.x + 0.5).toFixed(1)} ${(p.y + 0.5).toFixed(1)}`,
      filled: false,
    };
  }
  const hasPressureVariation =
    usePressure &&
    points.some((pt) => pt.pressure !== undefined && Math.abs((pt.pressure ?? 0.5) - 0.5) > 0.01);
  if (!hasPressureVariation || points.length < 3) {
    const d = points
      .map((pt, idx) => `${idx === 0 ? 'M' : 'L'} ${pt.x.toFixed(1)} ${pt.y.toFixed(1)}`)
      .join(' ');
    return { d, filled: false };
  }

  const left: Array<{ x: number; y: number }> = [];
  const right: Array<{ x: number; y: number }> = [];
  for (let i = 0; i < points.length; i += 1) {
    const p = points[i]!;
    const prev = points[Math.max(0, i - 1)]!;
    const next = points[Math.min(points.length - 1, i + 1)]!;
    const dx = next.x - prev.x;
    const dy = next.y - prev.y;
    const len = Math.hypot(dx, dy) || 1;
    const nx = -dy / len;
    const ny = dx / len;
    const halfW = penWidth(baseWidth, p.pressure ?? 0.5) / 2;
    left.push({ x: p.x + nx * halfW, y: p.y + ny * halfW });
    right.push({ x: p.x - nx * halfW, y: p.y - ny * halfW });
  }

  const head = left
    .map((pt, idx) => `${idx === 0 ? 'M' : 'L'} ${pt.x.toFixed(1)} ${pt.y.toFixed(1)}`)
    .join(' ');
  const tail = right
    .reverse()
    .map((pt) => `L ${pt.x.toFixed(1)} ${pt.y.toFixed(1)}`)
    .join(' ');
  return { d: `${head} ${tail} Z`, filled: true };
}

/** What an element takes up without its turn, to the unit: a flat line has no height. */
function extentOf(el: DrawingElementDto): Box {
  if ((el.kind === 'freedraw' || el.kind === 'line' || el.kind === 'arrow') && el.points.length > 0) {
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    for (const pt of el.points) {
      if (pt.x < minX) minX = pt.x;
      if (pt.y < minY) minY = pt.y;
      if (pt.x > maxX) maxX = pt.x;
      if (pt.y > maxY) maxY = pt.y;
    }
    return {
      x: minX,
      y: minY,
      width: maxX - minX,
      height: maxY - minY,
    };
  }
  const w = Math.abs(el.width);
  const h = Math.abs(el.height);
  return {
    x: el.width < 0 ? el.x + el.width : el.x,
    y: el.height < 0 ? el.y + el.height : el.y,
    width: w || 48,
    height: h || 24,
  };
}

/** The frame of an element: large enough to be pointed at, also around a flat line. */
export function getElementBounds(el: DrawingElementDto): Box {
  const { x, y, width, height } = extentOf(el);
  const isLine = el.kind === 'freedraw' || el.kind === 'line' || el.kind === 'arrow';
  const least = isLine && el.points.length > 0 ? 6 : 10;
  return { x, y, width: Math.max(least, width), height: Math.max(least, height) };
}

/** What an element takes up as it is seen, turned by its rotation. */
export function turnedBounds(el: DrawingElementDto): Box {
  return turned(el, getElementBounds(el));
}

/** Whether all of `el` is seen on a sheet of `width` and `height`. */
export function isOnSheet(el: DrawingElementDto, width: number, height: number): boolean {
  const { x, y, width: w, height: h } = turned(el, extentOf(el));
  return x >= 0 && y >= 0 && x + w <= width && y + h <= height;
}

function turned(el: DrawingElementDto, { x, y, width, height }: Box): Box {
  const [cos, sin] = [Math.cos(el.rotation ?? 0), Math.sin(el.rotation ?? 0)].map(Math.abs) as [
    number,
    number,
  ];
  const [w, h] = [width * cos + height * sin, width * sin + height * cos];
  return { x: x + (width - w) / 2, y: y + (height - h) / 2, width: w, height: h };
}

/** What `items` take up together (`null` for none), each as `boundsOf` says. */
export function combinedBounds(
  items: DrawingElementDto[],
  boundsOf: (el: DrawingElementDto) => Box = getElementBounds,
): Box | null {
  if (items.length === 0) return null;
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const el of items) {
    const b = boundsOf(el);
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

export function pointInPolygon(
  px: number,
  py: number,
  poly: Array<{ x: number; y: number }>,
): boolean {
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const xi = poly[i]!.x;
    const yi = poly[i]!.y;
    const xj = poly[j]!.x;
    const yj = poly[j]!.y;
    const intersect =
      yi > py !== yj > py && px < ((xj - xi) * (py - yi)) / (yj - yi || 0.0001) + xi;
    if (intersect) inside = !inside;
  }
  return inside;
}

/**
 * Renders paper pattern `<defs>` and `<path>` background inside an SVG without adding any `<rect>`
 * elements (preserving `drawing-svg-canvas` `<rect>` assertions in existing tests).
 */
export function InkPaperPatternSvg({
  pattern,
  spacing,
  view,
  idPrefix,
}: {
  pattern: InkPaper;
  spacing: number;
  view: View;
  idPrefix: string;
}) {
  if (pattern === 'blank') return null;
  const s = Math.max(8, Math.min(64, Math.round(spacing)));
  const patId = `${idPrefix}-paper-${pattern}-${s}`;
  const { x, y, width, height } = coverOf(view);
  const isoH = Math.round(s * 0.866);

  return (
    <g className="ink-paper-layer" aria-hidden="true">
      <defs>
        {pattern === 'dots' ? (
          <pattern id={patId} width={s} height={s} patternUnits="userSpaceOnUse">
            <circle cx={s / 2} cy={s / 2} r={1.2} fill="var(--brulion-border-control)" opacity={0.7} />
          </pattern>
        ) : pattern === 'grid' ? (
          <pattern id={patId} width={s} height={s} patternUnits="userSpaceOnUse">
            <path
              d={`M ${s} 0 L 0 0 0 ${s}`}
              fill="none"
              stroke="var(--brulion-border-subtle)"
              strokeWidth={1}
            />
          </pattern>
        ) : pattern === 'ruled' ? (
          <pattern id={patId} width={s} height={s} patternUnits="userSpaceOnUse">
            <path
              d={`M 0 ${s} L ${s} ${s}`}
              fill="none"
              stroke="var(--brulion-border-subtle)"
              strokeWidth={1}
            />
          </pattern>
        ) : (
          <pattern id={patId} width={s} height={isoH * 2} patternUnits="userSpaceOnUse">
            <path
              d={`M 0 ${isoH} L ${s / 2} 0 L ${s} ${isoH} L ${s / 2} ${isoH * 2} Z`}
              fill="none"
              stroke="var(--brulion-border-subtle)"
              strokeWidth={0.8}
            />
          </pattern>
        )}
      </defs>
      <path
        d={`M ${x} ${y} H ${x + width} V ${y + height} H ${x} Z`}
        fill={`url(#${patId})`}
        pointerEvents="none"
      />
    </g>
  );
}

export function InkToolDock({
  tool,
  onToolChange,
  selectMode,
  onSelectModeChange,
  stylus,
  onToggleStylePanel,
  stylePanelOpen,
  trailing,
  className = '',
}: {
  tool: InkTool;
  onToolChange: (t: InkTool) => void;
  selectMode: InkSelectMode;
  onSelectModeChange: (m: InkSelectMode) => void;
  stylus: InkStylusState;
  onToggleStylePanel?: () => void;
  stylePanelOpen?: boolean;
  trailing?: ReactNode;
  className?: string;
}) {
  const { t } = useI18n();

  const tools: Array<{ id: InkTool; label: string; shortcut: string; icon: ReactNode }> = [
    { id: 'select', label: t('drawingToolSelect'), shortcut: 'V', icon: <MousePointer2 size={15} /> },
    { id: 'hand', label: t('drawingToolHand'), shortcut: 'H', icon: <Hand size={15} /> },
    { id: 'freedraw', label: t('drawingToolPen'), shortcut: 'P', icon: <Pen size={15} /> },
    { id: 'highlighter', label: t('drawingToolHighlighter'), shortcut: 'M', icon: <Highlighter size={15} /> },
    { id: 'rect', label: t('drawingToolRect'), shortcut: 'R', icon: <Square size={15} /> },
    { id: 'ellipse', label: t('drawingToolEllipse'), shortcut: 'O', icon: <Circle size={15} /> },
    { id: 'line', label: t('drawingToolLine'), shortcut: 'L', icon: <Minus size={15} /> },
    { id: 'arrow', label: t('drawingToolArrow'), shortcut: 'A', icon: <ArrowUpRight size={15} /> },
    { id: 'text', label: t('drawingToolText'), shortcut: 'T', icon: <Type size={15} /> },
    { id: 'eraser', label: t('drawingToolEraser'), shortcut: 'E', icon: <Eraser size={15} /> },
  ];

  return (
    <div
      className={`ink-dock ${className}`.trim()}
      role="toolbar"
      aria-label={t('drawingToolsAria')}
      data-testid="drawing-tool-dock"
    >
      {onToggleStylePanel ? (
        <button
          type="button"
          className="m10a-iconbtn ink-dock__panel-btn"
          aria-label={stylePanelOpen ? t('drawingStylePanelHide') : t('drawingStylePanelShow')}
          aria-expanded={stylePanelOpen}
          title={stylePanelOpen ? t('drawingStylePanelHide') : t('drawingStylePanelShow')}
          data-testid="drawing-style-panel-toggle"
          onClick={onToggleStylePanel}
        >
          <SlidersHorizontal size={15} aria-hidden="true" />
        </button>
      ) : null}

      <div className="ink-dock__tools">
        {tools.map((item) => (
          <button
            key={item.id}
            type="button"
            className="m10a-iconbtn ink-dock__tool"
            aria-label={item.label}
            aria-pressed={tool === item.id}
            title={`${item.label} (${item.shortcut})`}
            data-testid={`drawing-tool-${item.id}`}
            onClick={() => onToolChange(item.id)}
          >
            {item.icon}
            <span className="ink-dock__label">{item.label}</span>
            {item.id === 'freedraw' && stylus.detected ? (
              <span className="ink-dock__pressure" aria-hidden="true" />
            ) : null}
          </button>
        ))}
      </div>

      {tool === 'select' ? (
        <div
          className="ink-dock__submode"
          role="radiogroup"
          aria-label={t('drawingSelectModeAria')}
        >
          <button
            type="button"
            role="radio"
            aria-checked={selectMode === 'box'}
            className="m10a-iconbtn"
            aria-label={t('drawingSelectBox')}
            title={t('drawingSelectBox')}
            data-testid="drawing-select-mode-box"
            onClick={() => onSelectModeChange('box')}
          >
            <SquareDashedMousePointer size={14} />
          </button>
          <button
            type="button"
            role="radio"
            aria-checked={selectMode === 'lasso'}
            className="m10a-iconbtn"
            aria-label={t('drawingSelectLasso')}
            title={t('drawingSelectLasso')}
            data-testid="drawing-select-mode-lasso"
            onClick={() => onSelectModeChange('lasso')}
          >
            <Lasso size={14} />
          </button>
        </div>
      ) : null}

      {trailing ? (
        <>
          <span className="ink-dock__sep" aria-hidden="true" />
          <div className="ink-dock__trailing">{trailing}</div>
        </>
      ) : null}
    </div>
  );
}

export function DrawingStylePanel({
  style,
  onStyleChange,
  stylus,
  onStylusChange,
  collapsed,
  openMobile = false,
}: {
  style: InkStyle;
  /**
   * `goesOn`: the slider is still held, so this is one choice with the change before. Answers whether
   * something of the drawing was changed.
   */
  onStyleChange: (patch: Partial<InkStyle>, goesOn?: boolean) => boolean;
  stylus: InkStylusState;
  onStylusChange: (patch: Partial<InkStylusState>) => void;
  collapsed: boolean;
  openMobile?: boolean;
}) {
  const { t } = useI18n();
  // A slider that is held says each value it passes: which of them are, and whether they changed
  // something since. (Two fingers hold two.)
  const held = useRef(new Map<EventTarget, boolean>());
  const slide = (slider: HTMLInputElement, patch: Partial<InkStyle>) => {
    const hasChanged = onStyleChange(patch, held.current.get(slider));
    if (hasChanged && held.current.has(slider)) held.current.set(slider, true);
  };
  const letGo = ({ currentTarget }: { currentTarget: EventTarget }) => {
    held.current.delete(currentTarget);
  };
  const slider = {
    className: 'm10a-slider',
    onPointerDown: ({ currentTarget }: { currentTarget: EventTarget }) => {
      held.current.set(currentTarget, false);
    },
    onPointerUp: letGo,
    onPointerCancel: letGo,
    onKeyDown: letGo,
    onBlur: letGo,
  };

  const colorName = (id: string) => {
    switch (id) {
      case 'ink':
        return t('drawingColorInk');
      case 'accent':
        return t('drawingColorCoral');
      case 'link':
        return t('drawingColorBlue');
      case 'success':
        return t('drawingColorGreen');
      case 'danger':
        return t('drawingColorRed');
      case 'agent':
        return t('drawingColorViolet');
      default:
        return t('drawingColorAmber');
    }
  };

  return (
    <aside
      className="ink-panel"
      aria-label={t('drawingStylePanelTitle')}
      data-testid="drawing-style-panel"
      data-collapsed={collapsed ? 'true' : undefined}
      data-open={openMobile ? 'true' : undefined}
    >
      <div className="ink-panel__sec">
        <span className="ink-panel__title">{t('drawingStrokeColorLabel')}</span>
        <div className="ink-swatches" role="group" aria-label={t('drawingColorAria')}>
          {INK_SWATCHES.map((sw) => (
            <button
              key={sw.id}
              type="button"
              className="m10a-swatch"
              data-color={sw.id}
              aria-label={colorName(sw.id)}
              aria-pressed={style.strokeColor === sw.token}
              data-testid={`drawing-stroke-swatch-${sw.id}`}
              onClick={() => onStyleChange({ strokeColor: sw.token })}
            />
          ))}
        </div>
      </div>

      <div className="ink-panel__sec">
        <span className="ink-panel__title">{t('drawingFillColorLabel')}</span>
        <div className="ink-swatches" role="group" aria-label={t('drawingFillColorLabel')}>
          <button
            type="button"
            className="m10a-swatch m10a-swatch--none"
            aria-label={t('drawingFillNone')}
            aria-pressed={!style.fillColor}
            data-testid="drawing-fill-none"
            onClick={() => onStyleChange({ fillColor: null })}
          />
          {INK_SWATCHES.map((sw) => (
            <button
              key={sw.id}
              type="button"
              className="m10a-swatch"
              data-color={sw.id}
              aria-label={`${t('drawingFillColorLabel')}: ${colorName(sw.id)}`}
              aria-pressed={style.fillColor === sw.token}
              data-testid={`drawing-fill-swatch-${sw.id}`}
              onClick={() => onStyleChange({ fillColor: sw.token })}
            />
          ))}
        </div>
      </div>

      <div className="ink-panel__sec">
        <span className="ink-panel__title">{t('drawingStrokeWidth')}</span>
        <div className="ink-widths" role="group" aria-label={t('drawingStrokeWidth')}>
          {INK_WIDTH_PRESETS.map((w) => (
            <button
              key={w}
              type="button"
              className="ink-width"
              aria-label={`${w}px`}
              aria-pressed={Math.round(style.strokeWidth) === w}
              data-testid={`drawing-width-${w}`}
              style={{ '--m10a-w': `${Math.min(w, 10)}px` } as CSSProperties}
              onClick={() => onStyleChange({ strokeWidth: w })}
            >
              <span className="ink-width__line" aria-hidden="true" />
            </button>
          ))}
        </div>
        <div className="m10a-row">
          <input
            type="range"
            min={1}
            max={24}
            step={1}
            value={style.strokeWidth}
            {...slider}
            aria-label={t('drawingStrokeWidth')}
            data-testid="drawing-width-slider"
            onChange={(e) => slide(e.currentTarget, { strokeWidth: Number(e.target.value) })}
          />
          <span className="m10a-value">{style.strokeWidth}px</span>
        </div>
      </div>

      <div className="ink-panel__sec">
        <span className="ink-panel__title">{t('drawingDashLabel')}</span>
        <SegmentedControl<InkDash>
          ariaLabel={t('drawingDashLabel')}
          testIdPrefix="drawing-dash"
          value={style.dash}
          onChange={(dash) => onStyleChange({ dash })}
          options={[
            { value: 'solid', label: t('drawingDashSolid') },
            { value: 'dashed', label: t('drawingDashDashed') },
            { value: 'dotted', label: t('drawingDashDotted') },
          ]}
        />
      </div>

      <div className="ink-panel__sec">
        <span className="ink-panel__title">{t('drawingOpacityLabel')}</span>
        {(() => {
          const unitOpacity = Number.isFinite(style.opacity)
            ? style.opacity > 1
              ? style.opacity / 100
              : style.opacity
            : 1;
          const opacityPct = Math.round(Math.max(0.05, Math.min(1, unitOpacity)) * 100);
          return (
            <div className="m10a-row">
              <input
                type="range"
                min={5}
                max={100}
                step={5}
                value={opacityPct}
                {...slider}
                aria-label={t('drawingOpacityLabel')}
                data-testid="drawing-opacity-slider"
                onChange={(e) => slide(e.currentTarget, { opacity: Number(e.target.value) / 100 })}
              />
              <span className="m10a-value">{opacityPct}%</span>
            </div>
          );
        })()}
      </div>

      <div className="ink-panel__sec">
        <span className="ink-panel__title">{t('drawingStylusLabel')}</span>
        <label className="ink-toggle-row">
          <input
            type="checkbox"
            checked={stylus.pressureEnabled}
            data-testid="drawing-pressure-toggle"
            onChange={(e) => onStylusChange({ pressureEnabled: e.target.checked })}
          />
          <span>{t('drawingPressureToggle')}</span>
        </label>
        <label className="ink-toggle-row">
          <input
            type="checkbox"
            checked={stylus.stylusOnly}
            data-testid="drawing-palm-toggle"
            onChange={(e) => onStylusChange({ stylusOnly: e.target.checked })}
          />
          <span>{t('drawingPalmRejection')}</span>
        </label>
        <p className="ink-panel__hint">{t('drawingPalmRejectionHint')}</p>
      </div>
    </aside>
  );
}

/** How long after a tap its click may come. */
const TAP_MS = 500;

/**
 * The actions for what is selected; none while it is moved. `bounds`: what it takes up of the
 * drawing, of which `canvas` shows `view`.
 */
export function DrawingSelectionBar({
  canvas,
  view,
  bounds,
  count,
  canGroup,
  canUngroup,
  onGroup,
  onUngroup,
  onOrder,
  onDuplicate,
  onDelete,
}: {
  canvas: RefObject<SVGSVGElement | null>;
  view: View;
  bounds: Box | null;
  count: number;
  canGroup: boolean;
  canUngroup: boolean;
  onGroup: () => void;
  onUngroup: () => void;
  onOrder: (op: 'forward' | 'backward' | 'front' | 'back') => void;
  onDuplicate: () => void;
  onDelete: () => void;
}) {
  const { t } = useI18n();
  const barRef = useRef<HTMLDivElement>(null);
  useSelectionBarPlace(barRef, canvas, view, bounds);
  // The click of a finger comes once it is up, to what is under it by then: this bar, which came with
  // the selection. So right after that only a press which began on the bar counts.
  const isPressed = useRef(false);
  const shownAt = useRef(0);
  const isShown = bounds !== null;
  useLayoutEffect(() => {
    isPressed.current = false;
    if (isShown) shownAt.current = performance.now();
  }, [isShown]);
  if (!bounds) return null;

  return (
    <div
      ref={barRef}
      className="m10a-pill ink-selbar"
      role="toolbar"
      aria-label={t('drawingSelectionBarAria')}
      onPointerDownCapture={() => {
        isPressed.current = true;
      }}
      onClickCapture={(event) => {
        // (A key's click has no `detail`.)
        const isOfTheTap = event.detail > 0 && performance.now() - shownAt.current < TAP_MS;
        if (isOfTheTap && !isPressed.current) event.stopPropagation();
        isPressed.current = false;
      }}
      data-testid="drawing-selection-bar"
    >
      <span className="ink-selbar__group">
        <span className="m10a-count" data-testid="drawing-selection-count">
          {count}
        </span>
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('drawingGroup')}
          title={t('drawingGroup')}
          disabled={!canGroup}
          data-testid="drawing-group-btn"
          onClick={onGroup}
        >
          <Group size={15} />
        </button>
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('drawingUngroup')}
          title={t('drawingUngroup')}
          disabled={!canUngroup}
          data-testid="drawing-ungroup-btn"
          onClick={onUngroup}
        >
          <Ungroup size={15} />
        </button>
        <span className="ink-selbar__sep" aria-hidden="true" />
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('drawingToFront')}
          title={t('drawingToFront')}
          data-testid="drawing-order-front"
          onClick={() => onOrder('front')}
        >
          <BringToFront size={15} />
        </button>
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('drawingBringForward')}
          title={t('drawingBringForward')}
          data-testid="drawing-order-forward"
          onClick={() => onOrder('forward')}
        >
          <ArrowUp size={15} />
        </button>
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('drawingSendBackward')}
          title={t('drawingSendBackward')}
          data-testid="drawing-order-backward"
          onClick={() => onOrder('backward')}
        >
          <ArrowDown size={15} />
        </button>
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('drawingToBack')}
          title={t('drawingToBack')}
          data-testid="drawing-order-back"
          onClick={() => onOrder('back')}
        >
          <SendToBack size={15} />
        </button>
      </span>
      <span className="ink-selbar__group">
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('duplicateAction')}
          title={t('duplicateAction')}
          data-testid="drawing-duplicate-btn"
          onClick={onDuplicate}
        >
          <Copy size={15} />
        </button>
        <button
          type="button"
          className="m10a-iconbtn m10a-iconbtn--danger"
          aria-label={t('delete')}
          title={t('delete')}
          data-testid="drawing-delete-selection-btn"
          onClick={onDelete}
        >
          <Trash2 size={15} />
        </button>
      </span>
    </div>
  );
}

let lastPaperButtonEl: HTMLElement | null = null;
let lastBackdropButtonEl: HTMLElement | null = null;

function resolveAnchorElement(
  explicitRef: RefObject<HTMLElement | null> | undefined,
  lastEl: HTMLElement | null,
  testId: string,
): HTMLElement | null {
  if (explicitRef?.current?.isConnected) return explicitRef.current;
  if (lastEl?.isConnected) return lastEl;
  return typeof document !== 'undefined'
    ? document.querySelector<HTMLElement>(`[data-testid="${testId}"]`)
    : null;
}

export function DrawingPaperDialog({
  paper,
  spacing,
  anchorRef,
  onChange,
  onClose,
}: {
  paper: InkPaper;
  spacing: number;
  anchorRef?: RefObject<HTMLElement | null>;
  onChange: (patch: { paper?: InkPaper; spacing?: number }) => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const triggerEl = resolveAnchorElement(anchorRef, lastPaperButtonEl, 'drawing-paper-btn');
  const triggerRefObj = useRef<HTMLElement | null>(triggerEl);
  triggerRefObj.current = triggerEl;
  const patterns: Array<{ id: InkPaper; label: string }> = [
    { id: 'blank', label: t('drawingPaperBlank') },
    { id: 'dots', label: t('drawingPaperDots') },
    { id: 'grid', label: t('drawingPaperGrid') },
    { id: 'ruled', label: t('drawingPaperRuled') },
    { id: 'isometric', label: t('drawingPaperIsometric') },
  ];

  return (
    <Popover
      open
      onClose={onClose}
      anchor={triggerEl ? { element: triggerEl } : { x: 16, y: 80 }}
      triggerRef={triggerRefObj}
      returnFocusTo={triggerEl}
      placement="bottom-start"
      look="m10a"
      className="ink-paper-dialog"
      aria-label={t('drawingPaperBtn')}
      testId="drawing-paper-dialog"
    >
      <div className="ink-paper-grid" role="radiogroup" aria-label={t('drawingPaperBtn')}>
        {patterns.map((pat) => (
          <button
            key={pat.id}
            type="button"
            role="radio"
            aria-checked={paper === pat.id}
            className="m10a-tile ink-paper-opt"
            data-testid={`drawing-paper-${pat.id}`}
            onClick={() => onChange({ paper: pat.id })}
          >
            <span className="ink-paper-opt__preview" data-pattern={pat.id} aria-hidden="true" />
            <span className="ink-paper-opt__label">{pat.label}</span>
          </button>
        ))}
      </div>
      <div className="m10a-row">
        <span className="m10a-row__label">{t('drawingGridSpacing')}</span>
        <input
          type="range"
          min={8}
          max={64}
          step={4}
          value={spacing}
          disabled={paper === 'blank'}
          className="m10a-slider"
          data-testid="drawing-grid-spacing-slider"
          onChange={(e) => onChange({ spacing: Number(e.target.value) })}
        />
        <span className="m10a-value">{spacing}px</span>
      </div>
      <div className="ink-popover-foot">
        <Button variant="ghost" size="sm" onClick={onClose}>
          {t('close')}
        </Button>
      </div>
    </Popover>
  );
}

export function DrawingBackdropDialog({
  attachments,
  backdrop,
  anchorRef,
  onPick,
  onChange,
  onClear,
  onClose,
}: {
  attachments: AttachmentItem[];
  backdrop: InkBackdrop | null;
  anchorRef?: RefObject<HTMLElement | null>;
  onPick: (item: AttachmentItem) => void;
  onChange: (patch: Partial<InkBackdrop>) => void;
  onClear: () => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [query, setQuery] = useState('');
  const triggerEl = resolveAnchorElement(anchorRef, lastBackdropButtonEl, 'drawing-backdrop-btn');
  const triggerRefObj = useRef<HTMLElement | null>(triggerEl);
  triggerRefObj.current = triggerEl;

  const eligible = useMemo(() => {
    const q = query.trim().toLowerCase();
    return attachments
      .filter((a) => a.kind === 'image' || a.kind === 'pdf')
      .filter((a) => !q || a.name.toLowerCase().includes(q) || a.path.toLowerCase().includes(q))
      .slice(0, 30);
  }, [attachments, query]);

  return (
    <Popover
      open
      onClose={onClose}
      anchor={triggerEl ? { element: triggerEl } : { x: 16, y: 80 }}
      triggerRef={triggerRefObj}
      returnFocusTo={triggerEl}
      placement="bottom-end"
      look="m10a"
      className="ink-backdrop-dialog"
      aria-label={t('drawingBackdropTitle')}
      testId="drawing-backdrop-dialog"
    >
      <input
        type="search"
        className="ink-backdrop-search"
        value={query}
        placeholder={t('drawingBackdropSearch')}
        aria-label={t('drawingBackdropSearch')}
        data-testid="drawing-backdrop-search"
        onChange={(e) => setQuery(e.target.value)}
      />

      {eligible.length === 0 ? (
        <p className="ink-panel__hint">{t('drawingBackdropEmpty')}</p>
      ) : (
        <div className="m10a-list ink-backdrop-list">
          {eligible.map((item, idx) => (
            <button
              key={item.id}
              type="button"
              className={`m10a-list__item ${backdrop?.path === item.path ? 'm10a-list__item--active' : ''}`.trim()}
              data-testid={`drawing-backdrop-item-${idx}`}
              onClick={() => onPick(item)}
            >
              <ImageIcon size={15} aria-hidden="true" />
              <span className="ink-backdrop-list__name">{item.name}</span>
              <span className="ink-backdrop-list__path">{item.kind.toUpperCase()}</span>
            </button>
          ))}
        </div>
      )}

      {backdrop ? (
        <div className="ink-backdrop-controls">
          {backdrop.kind === 'pdf' ? (
            <div className="m10a-row">
              <span className="m10a-row__label">{t('drawingBackdropPage')}</span>
              <input
                type="number"
                min={1}
                max={Math.max(1, backdrop.pageCount)}
                value={backdrop.page}
                className="ink-stepper"
                data-testid="drawing-backdrop-page-input"
                onChange={(e) =>
                  onChange({
                    page: Math.max(1, Math.min(backdrop.pageCount || 999, Number(e.target.value) || 1)),
                  })
                }
              />
            </div>
          ) : null}

          <div className="m10a-row">
            <span className="m10a-row__label">{t('drawingBackdropOpacity')}</span>
            <input
              type="range"
              min={10}
              max={100}
              step={5}
              value={Math.round(backdrop.opacity * 100)}
              className="m10a-slider"
              data-testid="drawing-backdrop-opacity-slider"
              onChange={(e) => onChange({ opacity: Number(e.target.value) / 100 })}
            />
            <span className="m10a-value">{Math.round(backdrop.opacity * 100)}%</span>
          </div>

          <div className="ink-popover-foot">
            <Button
              variant="ghost"
              size="sm"
              icon={backdrop.visible ? <Eye size={14} /> : <EyeOff size={14} />}
              data-testid="drawing-backdrop-visible-toggle"
              onClick={() => onChange({ visible: !backdrop.visible })}
            >
              {backdrop.visible ? t('drawingBackdropHide') : t('drawingBackdropShow')}
            </Button>
            <Button
              variant="danger"
              size="sm"
              data-testid="drawing-backdrop-clear-btn"
              onClick={onClear}
            >
              {t('drawingBackdropClear')}
            </Button>
          </div>
        </div>
      ) : null}

      <div className="ink-popover-foot">
        <Button variant="ghost" size="sm" onClick={onClose}>
          {t('close')}
        </Button>
      </div>
    </Popover>
  );
}

export function InkZoomPill({
  zoom,
  onZoomIn,
  onZoomOut,
  onFit,
  onReset,
}: {
  zoom: number;
  onZoomIn: () => void;
  onZoomOut: () => void;
  onFit: () => void;
  onReset: () => void;
}) {
  const { t } = useI18n();
  return (
    <div
      className="m10a-pill ink-zoom"
      role="group"
      aria-label={t('drawingZoomAria')}
      data-testid="drawing-zoom-pill"
    >
      <button
        type="button"
        className="m10a-iconbtn"
        aria-label={t('canvasZoomOut')}
        data-testid="drawing-zoom-out"
        onClick={onZoomOut}
      >
        <ZoomOut size={14} />
      </button>
      <button
        type="button"
        className="ink-zoom__val"
        title={t('drawingZoomReset')}
        data-testid="drawing-zoom-value"
        onClick={onReset}
      >
        {Math.round(zoom * 100)}%
      </button>
      <button
        type="button"
        className="m10a-iconbtn"
        aria-label={t('canvasZoomIn')}
        data-testid="drawing-zoom-in"
        onClick={onZoomIn}
      >
        <ZoomIn size={14} />
      </button>
      <button
        type="button"
        className="m10a-iconbtn ink-zoom__extra"
        aria-label={t('canvasZoomFit')}
        title={t('canvasZoomFit')}
        data-testid="drawing-zoom-fit"
        onClick={onFit}
      >
        <Scan size={14} />
      </button>
      <button
        type="button"
        className="m10a-iconbtn ink-zoom__extra"
        aria-label={t('drawingZoomReset')}
        title={t('drawingZoomReset')}
        data-testid="drawing-zoom-reset"
        onClick={onReset}
      >
        <Maximize size={14} />
      </button>
    </div>
  );
}

export function InkStatusBadges({ stylus }: { stylus: InkStylusState }) {
  const { t } = useI18n();
  if (!stylus.detected && !stylus.stylusOnly) return null;
  return (
    <div className="ink-status">
      {stylus.detected ? (
        <span className="m10a-pill ink-status__badge" data-testid="drawing-stylus-badge">
          <PenTool size={13} aria-hidden="true" />
          <span>{t('drawingStylusBadge', { percent: Math.round(stylus.pressure * 100) })}</span>
          <span
            className="ink-pressure"
            style={{ '--m10a-pressure': String(stylus.pressure) } as CSSProperties}
            aria-hidden="true"
          />
        </span>
      ) : null}
      {stylus.stylusOnly ? (
        <span className="m10a-pill ink-status__badge" data-testid="drawing-palm-badge">
          <Hand size={13} aria-hidden="true" />
          <span>{t('drawingStylusOnlyBadge')}</span>
        </span>
      ) : null}
    </div>
  );
}

export function InkPaperButton({
  active,
  onClick,
}: {
  active: boolean;
  onClick: () => void;
}) {
  const { t } = useI18n();
  return (
    <button
      type="button"
      className="m10a-iconbtn"
      aria-label={t('drawingPaperBtn')}
      aria-expanded={active}
      title={t('drawingPaperBtn')}
      data-testid="drawing-paper-btn"
      onClick={(e) => {
        lastPaperButtonEl = e.currentTarget;
        onClick();
      }}
    >
      <Grid3x3 size={15} aria-hidden="true" />
    </button>
  );
}

export function InkBackdropButton({
  active,
  hasBackdrop,
  onClick,
}: {
  active: boolean;
  hasBackdrop: boolean;
  onClick: () => void;
}) {
  const { t } = useI18n();
  return (
    <button
      type="button"
      className="m10a-iconbtn"
      aria-label={t('drawingBackdropBtn')}
      aria-expanded={active}
      aria-pressed={hasBackdrop}
      title={t('drawingBackdropBtn')}
      data-testid="drawing-backdrop-btn"
      onClick={(e) => {
        lastBackdropButtonEl = e.currentTarget;
        onClick();
      }}
    >
      <ImageIcon size={15} aria-hidden="true" />
    </button>
  );
}
