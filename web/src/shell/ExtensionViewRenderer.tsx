import {
  AlertCircle,
  Check,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  ImageOff,
  Minus,
  MoreHorizontal,
  Play,
  Plus,
  RotateCcw,
  Timer,
} from 'lucide-react';
import { useEffect, useId, useState, type KeyboardEvent, type ReactNode } from 'react';
import { Badge, Button, EmptyState, Kbd } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  resolveVaultAssetUrl,
  type ExtMenuItemDto,
  type ExtNodeDto,
  type ExtTimerDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ErrorBoundary, ViewErrorBoundary } from './ErrorBoundary';
import { InlineMarkdown } from './InlineMarkdown';
import { MAX_WRAP_DEPTH } from './slotResolver';
import { isPrivateHost, parseWebPictureUrl } from './webPictures';

export interface ExtBuiltinSlotNode {
  type: 'builtinSlot';
  slot: string;
  fallback?: string;
}

export type RenderableExtNode = ExtNodeDto | ExtBuiltinSlotNode;

export interface ExtensionViewRendererProps {
  node: RenderableExtNode;
  activeViewId?: string;
  vaultPath?: string;
  disabled?: boolean;
  activeTimer?: ExtTimerDto;
  /** Plugin ID for DOM isolation boundary (`data-plugin`). */
  pluginId?: string;
  /** Plugin runtime generation for hot-reload tracking (`data-plugin-gen`). */
  pluginGen?: number;
  /** Slot identifier when rendered inside a declarative plugin slot (`data-slot`). */
  slotId?: string;
  /** Renders the wrapped built-in subtree when the plugin tree contains a `builtinSlot` node. */
  renderBuiltinSlot?: (slot: string, fallback: string) => ReactNode;
  /** Current wrap nesting depth (`<= MAX_WRAP_DEPTH`). */
  wrapDepth?: number;
  /** Fallback React subtree rendered instead of an error panel if rendering throws. */
  fallbackOnError?: ReactNode;
  onAction: (
    actionId: string,
    payload?: Record<string, unknown>,
    formState?: Record<string, unknown>,
  ) => void;
  onOpenView: (viewId: string, params?: Record<string, unknown>) => void;
  onRunCommand: (commandId: string) => void;
  onOpenPage: (page: string) => void;
  onOpenJournal?: (date: string) => void;
}

function formatNumberDisplay(value: number): string {
  if (!Number.isFinite(value)) return '0';
  const rounded = Math.round(value * 100) / 100;
  return Number.isInteger(rounded) ? String(rounded) : String(rounded);
}

function stepValue(value: number, step: number, dir: -1 | 1): number {
  const safeStep = Number.isFinite(step) && step > 0 ? step : 1;
  const safeVal = Number.isFinite(value) ? value : 0;
  let steps = safeVal / safeStep;
  const nearest = Math.round(steps);
  if (Math.abs(steps - nearest) < 1e-6) {
    steps = nearest;
  }
  const next = dir < 0 ? (Math.ceil(steps) - 1) * safeStep : (Math.floor(steps) + 1) * safeStep;
  return Math.max(0, Math.round(next * 1000) / 1000);
}

function toneClass(tone: string): string {
  switch (tone) {
    case 'success':
      return 'ext-tone--success';
    case 'danger':
      return 'ext-tone--danger';
    case 'accent':
      return 'ext-tone--accent';
    case 'warning':
      return 'ext-tone--warning';
    case 'info':
      return 'ext-tone--info';
    default:
      return '';
  }
}

function badgeKindForTone(tone: string): 'neutral' | 'danger' | 'accent' | 'success' {
  if (tone === 'danger') return 'danger';
  if (tone === 'success') return 'success';
  if (tone === 'accent' || tone === 'info') return 'accent';
  return 'neutral';
}

function buttonVariantFor(
  primary: boolean,
  tone: string,
): 'primary' | 'secondary' | 'danger' | 'ghost' {
  if (tone === 'danger') return 'danger';
  if (primary) return 'primary';
  return 'secondary';
}

const KNOWN_NODE_TYPES = new Set<RenderableExtNode['type']>([
  'stack',
  'card',
  'row',
  'grid',
  'header',
  'tabs',
  'pager',
  'heading',
  'text',
  'markdown',
  'stats',
  'button',
  'openView',
  'runCommand',
  'link',
  'menu',
  'checkbox',
  'stepper',
  'input',
  'select',
  'slider',
  'date',
  'toggle',
  'progress',
  'table',
  'heatmap',
  'chart',
  'month',
  'pictures',
  'timer',
  'badge',
  'list',
  'alert',
  'divider',
  'empty',
  'builtinSlot',
]);

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

/**
 * Defensively normalizes incoming extension view nodes so legacy `"kind"` / `"action"`
 * sandbox shapes or unknown plugin nodes render cleanly instead of producing a blank pane.
 */
function normalizeExtNode(raw: unknown): RenderableExtNode | null {
  if (!isPlainRecord(raw)) return null;

  const rawType = asString(raw.type).trim() || asString(raw.kind).trim();
  const mappedType =
    rawType === 'vbox'
      ? 'stack'
      : rawType === 'hbox'
        ? 'row'
        : rawType === 'stat'
          ? 'stats'
          : rawType;

  if (
    typeof raw.type === 'string' &&
    raw.type === mappedType &&
    KNOWN_NODE_TYPES.has(raw.type as RenderableExtNode['type'])
  ) {
    if (raw.type === 'builtinSlot') {
      const slot = asString(raw.slot).trim();
      if (!slot) return null;
      const fallback = asString(raw.fallback).trim();
      return {
        type: 'builtinSlot',
        slot,
        ...(fallback ? { fallback } : {}),
      };
    }
    if (
      raw.type === 'button' &&
      typeof raw.actionId !== 'string' &&
      typeof raw.action === 'string'
    ) {
      return {
        type: 'button',
        label: asString(raw.label),
        actionId: raw.action,
        payload: isPlainRecord(raw.payload) ? raw.payload : {},
        primary: Boolean(raw.primary),
        tone: asString(raw.tone),
        icon: asString(raw.icon),
        hint: asString(raw.hint),
        key: asString(raw.key),
      };
    }
    return raw as unknown as RenderableExtNode;
  }

  switch (mappedType) {
    case 'stack':
    case 'card':
      return {
        type: mappedType,
        children: Array.isArray(raw.children) ? (raw.children as ExtNodeDto[]) : [],
      };
    case 'row':
      return {
        type: 'row',
        bare: Boolean(raw.bare),
        children: Array.isArray(raw.children) ? (raw.children as ExtNodeDto[]) : [],
      };
    case 'grid':
      return {
        type: 'grid',
        columns: typeof raw.columns === 'number' ? raw.columns : 2,
        children: Array.isArray(raw.children) ? (raw.children as ExtNodeDto[]) : [],
      };
    case 'header':
      return {
        type: 'header',
        title: asString(raw.title),
        text: asString(raw.text),
        ...(raw.button ? { button: raw.button as ExtNodeDto } : {}),
      };
    case 'heading':
      return {
        type: 'heading',
        text: asString(raw.text) || asString(raw.title),
        level: typeof raw.level === 'number' ? raw.level : 2,
      };
    case 'text':
      return {
        type: 'text',
        text: asString(raw.text) || asString(raw.label),
        icon: asString(raw.icon),
        tone: asString(raw.tone),
        muted: Boolean(raw.muted),
      };
    case 'stats': {
      const items = Array.isArray(raw.items)
        ? raw.items.filter(isPlainRecord).map((item) => ({
            label: asString(item.label),
            value: item.value !== undefined && item.value !== null ? String(item.value) : '',
            tone: asString(item.tone),
          }))
        : rawType === 'stat'
          ? [
              {
                label: asString(raw.label),
                value: raw.value !== undefined && raw.value !== null ? String(raw.value) : '',
                tone: asString(raw.tone),
              },
            ]
          : [];
      return { type: 'stats', items };
    }
    case 'button':
      return {
        type: 'button',
        label: asString(raw.label),
        actionId: asString(raw.actionId) || asString(raw.action),
        payload: isPlainRecord(raw.payload) ? raw.payload : {},
        primary: Boolean(raw.primary),
        tone: asString(raw.tone),
        icon: asString(raw.icon),
        hint: asString(raw.hint),
        key: asString(raw.key),
      };
    case 'badge':
      return {
        type: 'badge',
        label: asString(raw.label) || asString(raw.text),
        tone: asString(raw.tone),
      };
    case 'list':
      return {
        type: 'list',
        items: Array.isArray(raw.items) ? raw.items.map((item) => String(item)) : [],
      };
    case 'alert':
      return {
        type: 'alert',
        title: asString(raw.title),
        text: asString(raw.text),
        tone: asString(raw.tone),
      };
    case 'divider':
      return { type: 'divider' };
    case 'empty':
      return {
        type: 'empty',
        title: asString(raw.title),
        text: asString(raw.text),
        icon: asString(raw.icon),
      };
    case 'builtinSlot': {
      const slot = asString(raw.slot).trim();
      if (!slot) return null;
      const fallback = asString(raw.fallback).trim();
      return {
        type: 'builtinSlot',
        slot,
        ...(fallback ? { fallback } : {}),
      };
    }
    default: {
      if (KNOWN_NODE_TYPES.has(mappedType as RenderableExtNode['type'])) {
        return { ...raw, type: mappedType } as unknown as RenderableExtNode;
      }
      if (Array.isArray(raw.children) && raw.children.length > 0) {
        return {
          type: 'stack',
          children: raw.children as ExtNodeDto[],
        };
      }
      const fallbackText = asString(raw.text) || asString(raw.title) || asString(raw.label);
      if (fallbackText) {
        return {
          type: 'text',
          text: fallbackText,
          icon: '',
          tone: '',
          muted: false,
        };
      }
      return {
        type: 'alert',
        title: '',
        text: rawType ? `Unsupported view node: ${rawType}` : 'Unsupported extension view node',
        tone: 'info',
      };
    }
  }
}

function SafeMarkdownBlock({
  text,
  size,
  center,
  muted,
  onOpenPage,
}: {
  text: string;
  size: string;
  center: boolean;
  muted: boolean;
  onOpenPage: (page: string) => void;
}) {
  const lines = text.split('\n');
  const sizeClass =
    size === 'large'
      ? 'ext-md--large'
      : size === 'small'
        ? 'ext-md--small'
        : 'ext-md--normal';
  return (
    <div
      className={`ext-md ${sizeClass} ${center ? 'ext-md--center' : ''} ${muted ? 'ext-md--muted' : ''}`.trim()}
    >
      {lines.map((line, index) => {
        const trimmed = line.trim();
        if (!trimmed) {
          return <div key={index} className="ext-md__spacer" />;
        }
        const headingMatch = /^(#{1,3})\s+(.+)$/.exec(trimmed);
        if (headingMatch) {
          const level = headingMatch[1]?.length ?? 2;
          const body = headingMatch[2] ?? '';
          if (level === 1) {
            return (
              <h3 key={index} className="ext-md__h1">
                <InlineMarkdown text={body} onOpenLink={onOpenPage} />
              </h3>
            );
          }
          return (
            <h4 key={index} className="ext-md__h2">
              <InlineMarkdown text={body} onOpenLink={onOpenPage} />
            </h4>
          );
        }
        const bulletMatch = /^[-*]\s+(.+)$/.exec(trimmed);
        if (bulletMatch) {
          return (
            <div key={index} className="ext-md__bullet">
              <span aria-hidden="true">•</span>
              <span>
                <InlineMarkdown text={bulletMatch[1] ?? ''} onOpenLink={onOpenPage} />
              </span>
            </div>
          );
        }
        return (
          <p key={index} className="ext-md__p">
            <InlineMarkdown text={line} onOpenLink={onOpenPage} />
          </p>
        );
      })}
    </div>
  );
}

const CHART_PALETTE = [
  'var(--brulion-accent)',
  'var(--brulion-success)',
  'var(--brulion-info)',
  'var(--brulion-danger)',
];

function DeclarativeSvgChart({
  kind,
  title,
  labels,
  series,
}: {
  kind: string;
  title: string;
  labels: string[];
  series: Array<{ name: string; values: Array<number | null> }>;
}) {
  const { t } = useI18n();
  const allNums = series.flatMap((s) =>
    s.values.filter((v): v is number => typeof v === 'number' && Number.isFinite(v)),
  );
  const minVal = allNums.length > 0 ? Math.min(0, ...allNums) : 0;
  const maxVal = allNums.length > 0 ? Math.max(...allNums) : 1;
  const span = maxVal - minVal || 1;
  const width = 460;
  const height = 160;
  const padX = 28;
  const padY = 18;
  const plotW = width - padX * 2;
  const plotH = height - padY * 2;
  const count = Math.max(labels.length, 1);

  return (
    <div className="ext-chart">
      {title ? <div className="ext-chart__title">{title}</div> : null}
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="ext-chart__svg"
        role="img"
        aria-label={title || t('richChartTitle')}
      >
        <line
          x1={padX}
          y1={padY + plotH}
          x2={padX + plotW}
          y2={padY + plotH}
          stroke="var(--brulion-border)"
          strokeWidth={1}
        />
        {kind === 'bar'
          ? series.map((s, si) => {
              const color = CHART_PALETTE[si % CHART_PALETTE.length];
              const groupW = plotW / count;
              const barW = Math.max(4, (groupW * 0.72) / Math.max(series.length, 1));
              return s.values.map((val, idx) => {
                if (val === null || !Number.isFinite(val)) return null;
                const ratio = (val - minVal) / span;
                const barH = Math.max(2, ratio * plotH);
                const x = padX + idx * groupW + groupW * 0.14 + si * barW;
                const y = padY + plotH - barH;
                return (
                  <rect
                    key={`${si}-${idx}`}
                    x={x}
                    y={y}
                    width={barW - 1}
                    height={barH}
                    rx={2}
                    fill={color}
                  />
                );
              });
            })
          : series.map((s, si) => {
              const color = CHART_PALETTE[si % CHART_PALETTE.length];
              const points: Array<{ x: number; y: number }> = [];
              s.values.forEach((val, idx) => {
                if (val === null || !Number.isFinite(val)) return;
                const x =
                  count === 1 ? padX + plotW / 2 : padX + (idx / (count - 1)) * plotW;
                const y = padY + plotH - ((val - minVal) / span) * plotH;
                points.push({ x, y });
              });
              const poly = points.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' ');
              return (
                <g key={si}>
                  {points.length > 1 ? (
                    <polyline
                      fill="none"
                      stroke={color}
                      strokeWidth={2}
                      points={poly}
                    />
                  ) : null}
                  {points.map((p, pi) => (
                    <circle key={pi} cx={p.x} cy={p.y} r={3} fill={color} />
                  ))}
                </g>
              );
            })}
      </svg>
      {labels.length > 0 ? (
        <div className="ext-chart__labels">
          <span>{labels[0]}</span>
          {labels.length > 2 ? <span>{labels[Math.floor(labels.length / 2)]}</span> : null}
          {labels.length > 1 ? <span>{labels[labels.length - 1]}</span> : null}
        </div>
      ) : null}
      {series.some((s) => s.name) ? (
        <div className="ext-chart__legend">
          {series.map((s, idx) =>
            s.name ? (
              <span key={idx} className="ext-chart__legend-item">
                <span
                  className="ext-chart__swatch"
                  style={{ background: CHART_PALETTE[idx % CHART_PALETTE.length] }}
                />
                {s.name}
              </span>
            ) : null,
          )}
        </div>
      ) : null}
    </div>
  );
}

/** What a `pictures` item's `src` names: a picture on the internet or a file of the notebook. */
type ExtPictureSource =
  | { kind: 'web'; url: string; host: string; hostname: string }
  | { kind: 'notebook'; path: string };

/**
 * Tells a `pictures` item's `src` by the address itself, never by the node's `web` / `host` (the
 * tree is the extension's to get wrong): an `http://` / `https://` address, parsed, is a picture
 * from the web — fetched only once the user allows its host; anything else with a scheme
 * (`javascript:`, `data:`, `blob:`, `file:`…) is no picture; the rest is a path of the notebook.
 */
function extPictureSource(rawSrc: string): ExtPictureSource | null {
  const src = rawSrc.trim();
  if (!src) return null;
  if (!/^[a-z][a-z0-9+.-]*:/i.test(src)) return { kind: 'notebook', path: src };
  const url = parseWebPictureUrl(src);
  if (!url) return null;
  return { kind: 'web', url: url.href, host: url.host, hostname: url.hostname };
}

interface ExtPicturesNodeProps {
  label: string;
  /** The node's `items` as they came: texts or `{ src, alt?, caption? }`. */
  items: unknown;
  vaultPath: string;
  /** Whether Settings → Editor → "Show pictures from the web" is currently on. */
  webPicturesShown: boolean;
  /** May this host's pictures be fetched: public host with setting on, or explicitly allowed here. */
  hostAllowed: (host: string, hostname: string) => boolean;
  /** "Show the pictures": the user allows the hosts that wait in this node. */
  onAllowHosts: (hosts: string[]) => void;
}

/**
 * A `pictures` node. The notebook's pictures show at once; one from the web is not fetched until
 * its host is allowed — loading it tells its server the device's IP address — and private-network
 * hosts always wait even when "Show pictures from the web" is on.
 */
function ExtPicturesNode({
  label,
  items,
  vaultPath,
  webPicturesShown,
  hostAllowed,
  onAllowHosts,
}: ExtPicturesNodeProps) {
  const { t } = useI18n();
  const figures = (Array.isArray(items) ? items : []).flatMap((raw: unknown) => {
    const item = typeof raw === 'string' ? { src: raw } : isPlainRecord(raw) ? raw : null;
    if (!item) return [];
    const source = extPictureSource(asString(item.src));
    if (!source) return [];
    const caption = asString(item.caption);
    const alt = asString(item.alt) || caption;
    if (source.kind === 'web') {
      const privateHost = isPrivateHost(source.hostname);
      const waiting = !hostAllowed(source.host, source.hostname);
      return [{ url: source.url, host: source.host, web: true, privateHost, waiting, alt, caption }];
    }
    const url = resolveVaultAssetUrl(vaultPath, source.path);
    return url ? [{ url, host: '', web: false, privateHost: false, waiting: false, alt, caption }] : [];
  });
  const waitingHosts = [...new Set(figures.filter((f) => f.waiting).map((f) => f.host))];

  return (
    <div className="ext-pictures" data-testid="ext-pictures">
      {label ? <div className="ext-pictures__label">{label}</div> : null}
      <div className="ext-pictures__grid">
        {figures.map((figure, idx) => (
          <figure key={idx} className="ext-picture">
            {figure.waiting ? (
              <div
                className="ext-picture__waiting"
                data-testid="ext-picture-waiting"
                data-private-host={figure.privateHost ? 'true' : 'false'}
              >
                <ImageOff size={16} aria-hidden="true" />
                <span>
                  {t(
                    figure.privateHost ? 'mediaImageWebPrivateFrom' : 'extensionsLivePictureFrom',
                    { host: figure.host },
                  )}
                </span>
              </div>
            ) : (
              <img
                src={figure.url}
                alt={figure.alt}
                loading="lazy"
                {...(figure.web ? { referrerPolicy: 'no-referrer' as const } : {})}
              />
            )}
            {figure.caption ? <figcaption>{figure.caption}</figcaption> : null}
          </figure>
        ))}
      </div>
      {waitingHosts.length > 0 ? (
        <div className="ext-pictures__web-off" data-testid="ext-pictures-web-off">
          {!webPicturesShown ? <span>{t('gymMediaWebOff')}</span> : null}
          <Button
            type="button"
            size="sm"
            data-testid="ext-pictures-show"
            onClick={() => onAllowHosts(waitingHosts)}
          >
            {t('extensionsLiveShowPictures')}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

/**
 * An extension's view, drawn from the tree the extension returned. The tree is the extension's
 * to get wrong: one that cannot be drawn shows the inline error in the view's place (the host
 * view's header, with "Reload" and the built-in view, stays), and the next tree is tried anew.
 */
export function ExtensionViewRenderer(props: ExtensionViewRendererProps) {
  if (props.fallbackOnError !== undefined) {
    return (
      <ErrorBoundary
        scope="extension-view"
        name={props.slotId ? `${props.slotId}:${props.pluginId ?? ''}` : props.activeViewId}
        resetKey={props.node}
        fallback={() => props.fallbackOnError}
      >
        <ExtensionViewTree {...props} />
      </ErrorBoundary>
    );
  }
  return (
    <ViewErrorBoundary scope="extension-view" name={props.activeViewId} resetKey={props.node}>
      <ExtensionViewTree {...props} />
    </ViewErrorBoundary>
  );
}

function ExtensionViewTree({
  node,
  activeViewId = '',
  vaultPath = '',
  disabled = false,
  activeTimer,
  pluginId,
  pluginGen,
  slotId,
  renderBuiltinSlot,
  wrapDepth = 0,
  onAction,
  onOpenView,
  onRunCommand,
  onOpenPage,
  onOpenJournal,
}: ExtensionViewRendererProps) {
  const { t } = useI18n();
  const baseId = useId();
  const [formValues, setFormValues] = useState<Record<string, string>>({});
  const [openMenuKey, setOpenMenuKey] = useState<string | null>(null);
  // Settings → Editor → "Show pictures from the web"; not known yet counts as off. Without it the
  // hosts the user allowed with "Show the pictures" are remembered per view, while this view is
  // on the screen: the view drawn anew (another exercise) does not ask again, a new host does.
  const webPicturesShown = useAppStore((s) => s.settings?.webPicturesShown === true);
  const [allowedPictureHosts, setAllowedPictureHosts] = useState<Record<string, string[]>>({});
  const pictureHostAllowed = (host: string, hostname: string) =>
    (webPicturesShown && !isPrivateHost(hostname)) ||
    (allowedPictureHosts[activeViewId] ?? []).includes(host);
  const allowPictureHosts = (hosts: string[]) =>
    setAllowedPictureHosts((prev) => ({
      ...prev,
      [activeViewId]: [...new Set([...(prev[activeViewId] ?? []), ...hosts])],
    }));

  useEffect(() => {
    setOpenMenuKey(null);
  }, [node]);

  const setFieldValue = (key: string, value: string) => {
    setFormValues((prev) => ({ ...prev, [key]: value }));
  };

  const triggerMenuItem = (item: ExtMenuItemDto) => {
    setOpenMenuKey(null);
    const target = item.target;
    switch (target.kind) {
      case 'action':
        onAction(target.actionId, target.payload, formValues);
        break;
      case 'view':
        onOpenView(target.viewId || activeViewId, target.params);
        break;
      case 'command':
        onRunCommand(target.commandId);
        break;
      case 'page':
        onOpenPage(target.page);
        break;
      case 'journal':
        onOpenJournal?.(target.date);
        break;
    }
  };

  const renderMenuPopover = (menuKey: string, label: string, items: ExtMenuItemDto[]) => {
    if (items.length === 0) return null;
    const isOpen = openMenuKey === menuKey;
    return (
      <div className="ext-menu">
        <Button
          variant="ghost"
          size="sm"
          disabled={disabled}
          aria-expanded={isOpen}
          aria-label={label || t('extensionsLiveMenuMore')}
          icon={<MoreHorizontal size={14} />}
          onClick={() => setOpenMenuKey(isOpen ? null : menuKey)}
        >
          {label || null}
        </Button>
        {isOpen ? (
          <div className="ext-menu__popover" role="menu">
            {items.map((item, idx) => (
              <button
                key={`${menuKey}-item-${idx}`}
                type="button"
                role="menuitem"
                className="ext-menu__item"
                disabled={disabled}
                onClick={() => triggerMenuItem(item)}
              >
                {item.label}
              </button>
            ))}
          </div>
        ) : null}
      </div>
    );
  };

  const renderNode = (rawNode: RenderableExtNode, pathKey: string): ReactNode => {
    const current = normalizeExtNode(rawNode);
    if (!current) return null;
    switch (current.type) {
      case 'stack':
        return (
          <div key={pathKey} className="ext-stack">
            {current.children.map((child, idx) => renderNode(child, `${pathKey}.${idx}`))}
          </div>
        );

      case 'card':
        return (
          <div key={pathKey} className="ext-card">
            {current.children.map((child, idx) => renderNode(child, `${pathKey}.${idx}`))}
          </div>
        );

      case 'row':
        return (
          <div
            key={pathKey}
            className={`ext-row ${current.bare ? 'ext-row--bare' : ''}`.trim()}
          >
            {current.children.map((child, idx) => renderNode(child, `${pathKey}.${idx}`))}
          </div>
        );

      case 'grid':
        return (
          <div
            key={pathKey}
            className="ext-grid"
            style={{
              gridTemplateColumns: `repeat(${Math.max(1, Math.min(current.columns || 2, 6))}, minmax(0, 1fr))`,
            }}
          >
            {current.children.map((child, idx) => renderNode(child, `${pathKey}.${idx}`))}
          </div>
        );

      case 'header':
        return (
          <div key={pathKey} className="ext-header">
            <div className="ext-header__titles">
              <h2 className="ext-header__title">{current.title}</h2>
              {current.text ? <p className="ext-header__subtitle">{current.text}</p> : null}
            </div>
            {current.button ? (
              <div className="ext-header__action">
                {renderNode(current.button, `${pathKey}.btn`)}
              </div>
            ) : null}
          </div>
        );

      case 'tabs': {
        const hasExplicitSelected = current.items.some((item) => item.selected);
        return (
          <div
            key={pathKey}
            className="ext-tabs"
            role="tablist"
            aria-label={current.label || t('extensionsLiveSelectView')}
          >
            {current.items.map((item, idx) => {
              const selected = hasExplicitSelected
                ? item.selected
                : item.viewId === (current.selected || activeViewId);
              return (
                <button
                  key={`${pathKey}-tab-${idx}`}
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  disabled={disabled}
                  className={`ext-tabs__btn ${selected ? 'ext-tabs__btn--active' : ''}`.trim()}
                  onClick={() => onOpenView(item.viewId, item.params)}
                >
                  {item.label}
                </button>
              );
            })}
          </div>
        );
      }

      case 'pager':
        return (
          <div key={pathKey} className="ext-pager">
            <div className="ext-pager__nav">
              {current.previous ? (
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={disabled}
                  aria-label={current.previous.label || t('extPagerPrevious')}
                  icon={<ChevronLeft size={14} />}
                  onClick={() =>
                    onOpenView(current.previous!.viewId || activeViewId, current.previous!.params)
                  }
                >
                  {current.previous.label}
                </Button>
              ) : null}
              <span className="ext-pager__title">{current.title}</span>
              {current.next ? (
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={disabled}
                  aria-label={current.next.label || t('extPagerNext')}
                  onClick={() =>
                    onOpenView(current.next!.viewId || activeViewId, current.next!.params)
                  }
                >
                  {current.next.label}
                  <ChevronRight size={14} />
                </Button>
              ) : null}
            </div>
            {current.reset ? (
              <Button
                variant="secondary"
                size="sm"
                disabled={disabled}
                icon={<RotateCcw size={13} />}
                onClick={() =>
                  onOpenView(current.reset!.viewId || activeViewId, current.reset!.params)
                }
              >
                {current.reset.label}
              </Button>
            ) : null}
          </div>
        );

      case 'heading':
        return (
          <h3 key={pathKey} className="ext-heading">
            {current.text}
          </h3>
        );

      case 'text':
        return (
          <span
            key={pathKey}
            className={`ext-text ${current.muted ? 'ext-text--muted' : ''} ${toneClass(current.tone)}`.trim()}
          >
            {current.text}
          </span>
        );

      case 'markdown':
        return (
          <SafeMarkdownBlock
            key={pathKey}
            text={current.text}
            size={current.size}
            center={current.center}
            muted={current.muted}
            onOpenPage={onOpenPage}
          />
        );

      case 'stats':
        return (
          <div key={pathKey} className="ext-stats">
            {current.items.map((stat, idx) => (
              <div
                key={`${pathKey}-stat-${idx}`}
                className={`ext-stat ${toneClass(stat.tone)}`.trim()}
              >
                <span className="ext-stat__label">{stat.label}</span>
                <span className="ext-stat__value">{stat.value}</span>
              </div>
            ))}
          </div>
        );

      case 'button':
        return (
          <Button
            key={pathKey}
            variant={buttonVariantFor(current.primary, current.tone)}
            size="sm"
            disabled={disabled || !current.actionId}
            className={`ext-action-btn ${toneClass(current.tone)}`.trim()}
            onClick={() => onAction(current.actionId, current.payload, formValues)}
          >
            <span>{current.label}</span>
            {current.hint ? <span className="ext-action-btn__hint">{current.hint}</span> : null}
            {current.key ? <Kbd>{current.key}</Kbd> : null}
          </Button>
        );

      case 'openView':
        if (current.styled) {
          return (
            <Button
              key={pathKey}
              variant={buttonVariantFor(current.primary, current.tone)}
              size="sm"
              disabled={disabled}
              onClick={() => onOpenView(current.viewId, current.params)}
            >
              {current.label}
            </Button>
          );
        }
        return (
          <button
            key={pathKey}
            type="button"
            className={`ext-open-link ${toneClass(current.tone)}`.trim()}
            disabled={disabled}
            onClick={() => onOpenView(current.viewId, current.params)}
          >
            {current.label}
          </button>
        );

      case 'runCommand':
        return (
          <Button
            key={pathKey}
            variant="secondary"
            size="sm"
            disabled={disabled}
            icon={<Play size={12} />}
            onClick={() => onRunCommand(current.commandId)}
          >
            {current.label}
          </Button>
        );

      case 'link':
        return (
          <button
            key={pathKey}
            type="button"
            className="ext-page-link"
            disabled={disabled}
            onClick={() => onOpenPage(current.page)}
          >
            <span>{current.label || current.page}</span>
            <ExternalLink size={12} aria-hidden="true" />
          </button>
        );

      case 'menu':
        return (
          <span key={pathKey}>
            {renderMenuPopover(pathKey, current.label, current.items)}
          </span>
        );

      case 'checkbox': {
        const isDone = current.state === 'done' || current.checked;
        const isSkipped = current.state === 'skipped';
        return (
          <div key={pathKey} className="ext-check-wrap">
            <button
              type="button"
              role="checkbox"
              aria-checked={isDone}
              aria-label={current.label || current.actionId}
              disabled={disabled || !current.actionId}
              className={`ext-check ${isDone ? 'ext-check--done' : ''} ${isSkipped ? 'ext-check--skipped' : ''}`.trim()}
              onClick={() => onAction(current.actionId, current.payload, formValues)}
            >
              <span className="ext-check__box" aria-hidden="true">
                {isDone ? <Check size={12} /> : isSkipped ? <Minus size={12} /> : null}
              </span>
              {current.label ? <span className="ext-check__label">{current.label}</span> : null}
            </button>
            {current.menu.length > 0
              ? renderMenuPopover(`${pathKey}-menu`, '', current.menu)
              : null}
          </div>
        );
      }

      case 'stepper':
        return (
          <div key={pathKey} className="ext-stepper">
            <Button
              variant="ghost"
              size="sm"
              disabled={disabled || !current.actionId}
              aria-label={t('extensionsLiveDecrement')}
              icon={<Minus size={12} />}
              onClick={() =>
                onAction(
                  current.actionId,
                  { ...current.payload, value: stepValue(current.value, current.step, -1) },
                  formValues,
                )
              }
            />
            <span className="ext-stepper__val">
              {formatNumberDisplay(current.value)}
              {current.unit ? ` ${current.unit}` : ''}
            </span>
            <Button
              variant="ghost"
              size="sm"
              disabled={disabled || !current.actionId}
              aria-label={t('extensionsLiveIncrement')}
              icon={<Plus size={12} />}
              onClick={() =>
                onAction(
                  current.actionId,
                  { ...current.payload, value: stepValue(current.value, current.step, 1) },
                  formValues,
                )
              }
            />
          </div>
        );

      case 'input': {
        const fieldKey = `${pathKey}:${current.actionId}`;
        const inputId = `${baseId}-${pathKey}`;
        const currentValue = fieldKey in formValues ? (formValues[fieldKey] ?? '') : current.value;
        const submitInput = () => {
          if (!current.actionId || disabled) return;
          onAction(
            current.actionId,
            { ...current.payload, value: currentValue },
            { ...formValues, [fieldKey]: currentValue },
          );
          if (!current.keep) {
            setFieldValue(fieldKey, '');
          }
        };
        const handleKeyDown = (event: KeyboardEvent<HTMLInputElement | HTMLTextAreaElement>) => {
          if (current.multiline) {
            if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
              event.preventDefault();
              submitInput();
            }
          } else if (event.key === 'Enter') {
            event.preventDefault();
            submitInput();
          }
        };
        return (
          <div key={pathKey} className="ext-field">
            {current.label ? (
              <label htmlFor={inputId} className="ext-field__label">
                {current.label}
              </label>
            ) : null}
            <div className="ext-field__control">
              {current.multiline ? (
                <textarea
                  id={inputId}
                  className="ext-textarea"
                  rows={3}
                  value={currentValue}
                  placeholder={current.placeholder}
                  disabled={disabled}
                  onChange={(e) => setFieldValue(fieldKey, e.target.value)}
                  onKeyDown={handleKeyDown}
                />
              ) : (
                <input
                  id={inputId}
                  type="text"
                  className="ext-input"
                  value={currentValue}
                  placeholder={current.placeholder}
                  disabled={disabled}
                  onChange={(e) => setFieldValue(fieldKey, e.target.value)}
                  onKeyDown={handleKeyDown}
                />
              )}
              {current.actionId ? (
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={disabled}
                  onClick={submitInput}
                >
                  {current.submit || t('extensionsLiveSubmitBtn')}
                </Button>
              ) : null}
            </div>
          </div>
        );
      }

      case 'select': {
        const selectId = `${baseId}-${pathKey}`;
        const selectedIdx = current.selected >= 0 ? current.selected : 0;
        return (
          <div key={pathKey} className="ext-field ext-field--inline">
            {current.label ? (
              <label htmlFor={selectId} className="ext-field__label">
                {current.label}
              </label>
            ) : null}
            <select
              id={selectId}
              className="ext-select"
              value={String(selectedIdx)}
              disabled={disabled || !current.actionId}
              onChange={(e) => {
                const chosen = current.options[Number(e.target.value)];
                if (chosen && current.actionId) {
                  onAction(
                    current.actionId,
                    { ...current.payload, value: chosen.value },
                    formValues,
                  );
                }
              }}
            >
              {current.options.map((opt, idx) => (
                <option key={`${pathKey}-opt-${idx}`} value={String(idx)}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>
        );
      }

      case 'slider': {
        const fieldKey = `${pathKey}:${current.actionId}`;
        const sliderId = `${baseId}-${pathKey}`;
        const val =
          fieldKey in formValues ? Number(formValues[fieldKey]) : current.value;
        const safeVal = Number.isFinite(val) ? val : current.min;
        return (
          <div key={pathKey} className="ext-field">
            <div className="ext-slider__top">
              {current.label ? (
                <label htmlFor={sliderId} className="ext-field__label">
                  {current.label}
                </label>
              ) : null}
              <span className="ext-slider__val">
                {formatNumberDisplay(safeVal)}
                {current.unit ? ` ${current.unit}` : ''}
              </span>
            </div>
            <input
              id={sliderId}
              type="range"
              className="ext-slider"
              min={current.min}
              max={current.max}
              step={current.step}
              value={safeVal}
              disabled={disabled || !current.actionId}
              onChange={(e) => {
                const next = Number(e.target.value);
                setFieldValue(fieldKey, String(next));
                if (current.actionId) {
                  onAction(
                    current.actionId,
                    { ...current.payload, value: next },
                    formValues,
                  );
                }
              }}
            />
          </div>
        );
      }

      case 'date': {
        const dateId = `${baseId}-${pathKey}`;
        return (
          <div key={pathKey} className="ext-field ext-field--inline">
            {current.label ? (
              <label htmlFor={dateId} className="ext-field__label">
                {current.label}
              </label>
            ) : null}
            <input
              id={dateId}
              type="date"
              className="ext-input"
              value={current.value}
              disabled={disabled || !current.actionId}
              onChange={(e) => {
                if (current.actionId) {
                  onAction(
                    current.actionId,
                    { ...current.payload, value: e.target.value },
                    formValues,
                  );
                }
              }}
            />
          </div>
        );
      }

      case 'toggle':
        return (
          <button
            key={pathKey}
            type="button"
            role="switch"
            aria-checked={current.on}
            disabled={disabled || !current.actionId}
            className={`b-switch ${current.on ? 'b-switch--on' : ''}`.trim()}
            onClick={() =>
              onAction(
                current.actionId,
                { ...current.payload, value: !current.on },
                formValues,
              )
            }
          >
            <span className="b-switch__track" aria-hidden="true">
              <span className="b-switch__thumb" />
            </span>
            {current.label ? <span className="b-switch__label">{current.label}</span> : null}
          </button>
        );

      case 'progress': {
        const pct = Math.max(
          0,
          Math.min(100, current.max > 0 ? (current.value / current.max) * 100 : 0),
        );
        return (
          <div key={pathKey} className="ext-progress">
            {current.label ? <div className="ext-progress__label">{current.label}</div> : null}
            <div
              className="ext-progress__track"
              role="progressbar"
              aria-valuenow={current.value}
              aria-valuemin={0}
              aria-valuemax={current.max}
            >
              <div
                className={`ext-progress__fill ${toneClass(current.tone)}`.trim()}
                style={{ width: `${pct.toFixed(1)}%` }}
              />
            </div>
          </div>
        );
      }

      case 'table':
        return (
          <div key={pathKey} className="ext-table-wrap">
            <table className="ext-table">
              {current.columns.length > 0 ? (
                <thead>
                  <tr>
                    {current.columns.map((col, idx) => (
                      <th key={`${pathKey}-col-${idx}`}>{col}</th>
                    ))}
                  </tr>
                </thead>
              ) : null}
              <tbody>
                {current.rows.map((row, rIdx) => (
                  <tr key={`${pathKey}-row-${rIdx}`}>
                    {row.map((cell, cIdx) => (
                      <td key={`${pathKey}-cell-${rIdx}-${cIdx}`}>{cell}</td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );

      case 'heatmap':
        return (
          <div key={pathKey} className="ext-heatmap-wrap">
            {current.label ? <div className="ext-heatmap__label">{current.label}</div> : null}
            <table className="ext-heatmap">
              <thead>
                <tr>
                  <th aria-label={t('extHeatmapRowHeader')} />
                  {current.columns.map((col, idx) => (
                    <th key={`${pathKey}-hc-${idx}`}>{col}</th>
                  ))}
                  {current.notes ? <th aria-label={t('extHeatmapNotesHeader')} /> : null}
                </tr>
              </thead>
              <tbody>
                {current.rows.map((row, rIdx) => (
                  <tr key={`${pathKey}-hr-${rIdx}`}>
                    <th scope="row" className="ext-heatmap__row-label">
                      {row.label}
                    </th>
                    {row.cells.map((cell, cIdx) => (
                      <td
                        key={`${pathKey}-hcell-${rIdx}-${cIdx}`}
                        title={cell.text}
                        className={`ext-heatmap__cell ext-heatmap__cell--l${Math.max(0, Math.min(4, cell.level))}`}
                      >
                        <span className="sr-only">{cell.text}</span>
                      </td>
                    ))}
                    {current.notes ? (
                      <td className="ext-heatmap__note">{row.note}</td>
                    ) : null}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );

      case 'chart':
        return (
          <DeclarativeSvgChart
            key={pathKey}
            kind={current.kind}
            title={current.title}
            labels={current.labels}
            series={current.series}
          />
        );

      case 'month':
        return (
          <div key={pathKey} className="ext-month">
            {current.label ? <div className="ext-month__label">{current.label}</div> : null}
            <div className="ext-month__grid">
              {current.days.map((day) => {
                const interactive = Boolean(day.actionId) && !disabled;
                return (
                  <button
                    key={day.date}
                    type="button"
                    disabled={!interactive}
                    title={`${day.date} (${day.state})`}
                    className={`ext-month__day ext-month__day--${day.state}`}
                    onClick={() => {
                      if (day.actionId) {
                        onAction(day.actionId, day.payload ?? {}, formValues);
                      }
                    }}
                  >
                    {day.day}
                  </button>
                );
              })}
            </div>
          </div>
        );

      case 'pictures':
        return (
          <ExtPicturesNode
            key={pathKey}
            label={current.label}
            items={current.items}
            vaultPath={vaultPath}
            webPicturesShown={webPicturesShown}
            hostAllowed={pictureHostAllowed}
            onAllowHosts={allowPictureHosts}
          />
        );

      case 'timer':
        if (!activeTimer || activeTimer.seconds <= 0) {
          return null;
        }
        return (
          <div key={pathKey} className="ext-timer-banner" role="status">
            <Timer size={14} aria-hidden="true" />
            <span>
              {t('extensionsLiveTimerLabel', {
                label: activeTimer.label || current.stopLabel || 'Timer',
                seconds: activeTimer.seconds,
              })}
            </span>
          </div>
        );

      case 'badge':
        return (
          <Badge key={pathKey} kind={badgeKindForTone(current.tone)}>
            {current.label}
          </Badge>
        );

      case 'list':
        return (
          <ul key={pathKey} className="ext-list">
            {current.items.map((item, idx) => (
              <li key={`${pathKey}-li-${idx}`}>
                <InlineMarkdown text={item} onOpenLink={onOpenPage} />
              </li>
            ))}
          </ul>
        );

      case 'alert':
        return (
          <div
            key={pathKey}
            role="alert"
            className={`ext-alert ${toneClass(current.tone)}`.trim()}
          >
            <AlertCircle size={15} aria-hidden="true" />
            <div>
              {current.title ? <div className="ext-alert__title">{current.title}</div> : null}
              <div className="ext-alert__text">{current.text}</div>
            </div>
          </div>
        );

      case 'divider':
        return <hr key={pathKey} className="ext-divider" />;

      case 'empty':
        return (
          <EmptyState
            key={pathKey}
            message={current.title ? `${current.title} — ${current.text}` : current.text}
          />
        );

      case 'builtinSlot': {
        const canRenderSlot = Boolean(renderBuiltinSlot) && wrapDepth < MAX_WRAP_DEPTH;
        if (canRenderSlot && renderBuiltinSlot) {
          return (
            <div
              key={pathKey}
              className="ext-builtin-slot"
              data-builtin-slot={current.slot}
              data-testid={`ext-builtin-slot-${current.slot}`}
            >
              {renderBuiltinSlot(current.slot, current.fallback ?? '')}
            </div>
          );
        }
        return (
          <div
            key={pathKey}
            className="ext-builtin-slot ext-builtin-slot--unavailable"
            data-builtin-slot={current.slot}
            data-testid={`ext-builtin-slot-${current.slot}`}
          >
            <span className="ext-text ext-text--muted">
              {current.fallback || t('extBuiltinSlotUnavailable', { slot: current.slot })}
            </span>
          </div>
        );
      }
    }
  };

  const rendered = renderNode(node, 'root');
  return (
    <div
      className="ext-view-renderer"
      data-testid="extension-view-renderer"
      data-plugin={pluginId || undefined}
      data-plugin-gen={pluginId ? String(pluginGen ?? 0) : undefined}
      data-slot={slotId || undefined}
    >
      {rendered ?? <EmptyState message={t('extensionsLiveEmptyNoViews')} />}
    </div>
  );
}
