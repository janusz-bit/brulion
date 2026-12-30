import {
  AlertTriangle,
  BarChart3,
  Calculator,
  CheckSquare,
  Database,
  FileText,
  GitBranch,
  Link2,
  Square,
} from 'lucide-react';
import { createElement, useEffect, useMemo, useState, type ReactNode } from 'react';
import { Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  diagLogEvent,
  normalizeRpcError,
  type PageRichBlocksResult,
  type RichCalcBlock,
  type RichChartBlock,
  type RichDataviewBlock,
  type RichDiagramBlock,
  type RichInlineCalc,
  type RichTransclusion,
} from '@/rpc';

import { InlineMarkdown } from './InlineMarkdown';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { XPostEmbedCard } from './XPostEmbedCard';
import { YouTubeEmbedCard } from './YouTubeEmbedCard';
import { MediaEmbedCard } from './MediaEmbedCard';
import { SocialEmbedCard } from './SocialEmbedCard';
import {
  BaseBlockRenderer,
  type BaseCellChange,
  type BaseCellSaveOutcome,
} from '@/views/BasesView';
import { useAppStore } from '@/store/appStore';

export interface RichPageBlocksProps {
  richBlocks: PageRichBlocksResult | null;
  pageId?: string;
  onOpenPage?: (pageId: string) => void;
  /** When true (Reading Mode), renders plain Markdown tables alongside formula tables. */
  showPlainTables?: boolean;
  /** Compact spacing for narrow/mobile viewports or Reading Mode. */
  compact?: boolean;
  /** Rich keys already rendered inline inside BlockOutliner (e.g. `calc:0`, `table:0`) so they are not duplicated. */
  excludeKeys?: ReadonlySet<string>;
  /** Optional custom reload callback (e.g. split pane) after mutating an embedded Base cell. */
  onRichBlocksReload?: () => void | Promise<void>;
}

/** Returns true when `richBlocks` contains any visible evaluated rich content. */
export function hasRichBlocks(
  richBlocks: PageRichBlocksResult | null,
  showPlainTables = false,
  excludeKeys?: ReadonlySet<string>,
): boolean {
  if (!richBlocks) return false;
  const ex = excludeKeys;
  const hasTables = (showPlainTables
    ? richBlocks.tables
    : richBlocks.tables.filter((table) => table.hasFormulas)
  ).some((table) => !ex?.has(`table:${table.index}`));
  return (
    richBlocks.calcBlocks.some((b) => !ex?.has(`calc:${b.index}`)) ||
    richBlocks.inlineCalcs.length > 0 ||
    hasTables ||
    richBlocks.dataviews.some((b) => !ex?.has(`dataview:${b.index}`)) ||
    richBlocks.diagrams.some((b) => !ex?.has(`diagram:${b.index}`)) ||
    richBlocks.charts.some((b) => !ex?.has(`chart:${b.index}`)) ||
    richBlocks.transclusions.some((_, i) => !ex?.has(`transclusion:${i}`)) ||
    (richBlocks.bases ?? []).some((b) => !ex?.has(`base:${b.index}`)) ||
    (richBlocks.xEmbeds ?? []).some((b) => !ex?.has(`xEmbed:${b.index}`)) ||
    (richBlocks.youtubeEmbeds ?? []).some((b) => !ex?.has(`youtubeEmbed:${b.index}`)) ||
    (richBlocks.mediaEmbeds ?? []).some((b) => !ex?.has(`mediaEmbed:${b.index}`)) ||
    (richBlocks.socialEmbeds ?? []).some((b) => !ex?.has(`socialEmbed:${b.index}`))
  );
}

const ALLOWED_SVG_TAGS = new Set([
  'svg',
  'title',
  'style',
  'g',
  'path',
  'rect',
  'text',
  'tspan',
  'line',
  'circle',
  'ellipse',
  'polygon',
  'polyline',
]);

const SVG_ATTR_MAP: Record<string, string> = {
  viewbox: 'viewBox',
  width: 'width',
  height: 'height',
  role: 'role',
  class: 'className',
  'aria-label': 'aria-label',
  d: 'd',
  fill: 'fill',
  'fill-opacity': 'fillOpacity',
  stroke: 'stroke',
  'stroke-opacity': 'strokeOpacity',
  'stroke-width': 'strokeWidth',
  'stroke-dasharray': 'strokeDasharray',
  'stroke-linejoin': 'strokeLinejoin',
  'stroke-linecap': 'strokeLinecap',
  x: 'x',
  y: 'y',
  rx: 'rx',
  ry: 'ry',
  x1: 'x1',
  y1: 'y1',
  x2: 'x2',
  y2: 'y2',
  cx: 'cx',
  cy: 'cy',
  r: 'r',
  points: 'points',
  transform: 'transform',
  opacity: 'opacity',
  'font-family': 'fontFamily',
  'font-size': 'fontSize',
  'font-weight': 'fontWeight',
  'text-anchor': 'textAnchor',
  'dominant-baseline': 'dominantBaseline',
};

function convertSvgNode(node: Node, key: string): ReactNode {
  if (node.nodeType === Node.TEXT_NODE) {
    return node.textContent;
  }
  if (node.nodeType !== Node.ELEMENT_NODE) {
    return null;
  }
  const el = node as Element;
  const tag = el.localName.toLowerCase();
  if (!ALLOWED_SVG_TAGS.has(tag)) {
    return null;
  }

  const props: Record<string, unknown> = { key };
  for (const attr of Array.from(el.attributes)) {
    const lower = attr.name.toLowerCase();
    if (lower.startsWith('on') || lower === 'href' || lower === 'xlink:href') {
      continue;
    }
    const mapped = SVG_ATTR_MAP[lower];
    if (mapped) {
      props[mapped] = attr.value;
    }
  }

  if (tag === 'style') {
    const css = el.textContent ?? '';
    if (/url\s*\(|@import|expression\s*\(/i.test(css)) {
      return null;
    }
    return createElement('style', props, css);
  }

  const children: ReactNode[] = [];
  Array.from(el.childNodes).forEach((child, idx) => {
    const converted = convertSvgNode(child, `${key}-${idx}`);
    if (converted !== null && converted !== undefined) {
      children.push(converted);
    }
  });
  return createElement(tag, props, ...children);
}

function extractSvgNaturalWidth(root: Element): number | null {
  const widthAttr = root.getAttribute('width');
  if (widthAttr && !widthAttr.trim().endsWith('%')) {
    const parsed = Number.parseFloat(widthAttr);
    if (Number.isFinite(parsed) && parsed > 0) return parsed;
  }
  const viewBox = root.getAttribute('viewBox') ?? root.getAttribute('viewbox');
  if (viewBox) {
    const parts = viewBox.trim().split(/[\s,]+/).map(Number);
    if (parts.length === 4 && Number.isFinite(parts[2]) && parts[2]! > 0) {
      return parts[2]!;
    }
  }
  return null;
}

export function SafeSvg({
  svg,
  label,
  className,
}: {
  svg: string;
  label?: string;
  className?: string;
}) {
  const { tree, naturalWidth } = useMemo<{ tree: ReactNode; naturalWidth: number | null }>(() => {
    if (typeof DOMParser === 'undefined') return { tree: null, naturalWidth: null };
    const doc = new DOMParser().parseFromString(svg, 'image/svg+xml');
    const root = doc.documentElement;
    if (!root || root.localName.toLowerCase() !== 'svg') {
      return { tree: null, naturalWidth: null };
    }
    return {
      tree: convertSvgNode(root, 'svg-root'),
      naturalWidth: extractSvgNaturalWidth(root),
    };
  }, [svg]);

  if (!tree) return null;
  const frameClass = className ? `rich-svg-frame ${className}` : 'rich-svg-frame';
  return (
    <div
      className={frameClass}
      data-wide={naturalWidth !== null && naturalWidth > 420 ? 'true' : undefined}
      role="img"
      aria-label={label}
    >
      {tree}
    </div>
  );
}

function InlineCalcsStrip({ items }: { items: RichInlineCalc[] }) {
  const { t } = useI18n();
  if (items.length === 0) return null;
  return (
    <section className="rich-card" data-testid="rich-inline-calcs">
      <header className="rich-card__head">
        <span className="rich-card__title">
          <Calculator size={14} />
          {t('richInlineCalcTitle')}
        </span>
        <Chip>{items.length}</Chip>
      </header>
      <div className="rich-inline-list">
        {items.map((item, idx) => (
          <div key={`${item.line}-${idx}`} className="rich-inline-pill">
            <code className="rich-inline-pill__expr">{item.expression}</code>
            <span className="rich-inline-pill__eq" aria-hidden="true">
              =
            </span>
            {item.error ? (
              <span className="rich-error-inline" title={item.error}>
                {item.error}
              </span>
            ) : (
              <span className="rich-inline-pill__val">{item.result ?? '—'}</span>
            )}
          </div>
        ))}
      </div>
    </section>
  );
}

export function CalcBlockCard({
  block,
  embedded = false,
}: {
  block: RichCalcBlock;
  embedded?: boolean;
}) {
  const { t } = useI18n();
  return (
    <section
      className={embedded ? 'rich-card rich-card--embedded' : 'rich-card'}
      data-testid={`rich-calc-block-${block.index}`}
    >
      {!embedded ? (
        <header className="rich-card__head">
          <span className="rich-card__title">
            <Calculator size={14} />
            {t('richCalcTitle')}
          </span>
          <Chip>calc</Chip>
        </header>
      ) : null}
      <div className="rich-calc-rows">
        {block.lines.map((line) => (
          <div key={line.line} className="rich-calc-row">
            <code className="rich-calc-row__expr">{line.expression}</code>
            {line.error ? (
              <span className="rich-error-inline" title={line.error}>
                {line.error}
              </span>
            ) : line.result ? (
              <span className="rich-calc-row__res">{line.result}</span>
            ) : (
              <span className="rich-calc-row__muted">—</span>
            )}
          </div>
        ))}
      </div>
    </section>
  );
}

export function DataviewBlockCard({
  block,
  onOpenPage,
  title,
}: {
  block: RichDataviewBlock;
  onOpenPage?: (pageId: string) => void;
  title?: string;
}) {
  const { t, tp } = useI18n();
  return (
    <section className="rich-card" data-testid={`rich-dataview-block-${block.index}`}>
      <header className="rich-card__head">
        <span className="rich-card__title">
          <Database size={14} />
          {title ?? t('richDataviewTitle')} · {block.kind.toUpperCase()}
        </span>
        {block.kind !== 'error' ? (
          <Chip>{tp('richBlocksCount', block.total)}</Chip>
        ) : (
          <Chip kind="overdue">ERR</Chip>
        )}
      </header>

      {block.kind === 'error' ? (
        <div className="rich-error-banner" role="alert">
          <AlertTriangle size={14} />
          <span>{block.error}</span>
        </div>
      ) : block.kind === 'table' ? (
        block.rows.length === 0 ? (
          <p className="rich-empty">{t('richDataviewEmpty')}</p>
        ) : (
          <div className="rich-table-wrap">
            <table className="rich-table">
              <thead>
                <tr>
                  {block.columns.map((col, idx) => (
                    <th key={idx}>{col}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {block.rows.map((row, rIdx) => (
                  <tr key={rIdx}>
                    {row.map((cell, cIdx) => (
                      <td key={cIdx}>
                        {cell.pageId && onOpenPage ? (
                          <button
                            type="button"
                            className="inline-link"
                            onClick={() => onOpenPage(cell.pageId!)}
                          >
                            {cell.text}
                          </button>
                        ) : (
                          cell.text
                        )}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )
      ) : block.items.length === 0 ? (
        <p className="rich-empty">{t('richDataviewEmpty')}</p>
      ) : (
        <ul className="rich-dv-list">
          {block.items.map((item, idx) => (
            <li key={idx} className="rich-dv-item">
              {block.kind === 'task' ? (
                <span className="rich-dv-item__check" aria-hidden="true">
                  {item.done ? <CheckSquare size={14} /> : <Square size={14} />}
                </span>
              ) : null}
              {item.date ? <Chip kind="due">{item.date}</Chip> : null}
              {item.pageId && onOpenPage ? (
                <button
                  type="button"
                  className={
                    item.done ? 'inline-link rich-dv-item__done' : 'inline-link'
                  }
                  onClick={() => onOpenPage(item.pageId!)}
                >
                  {item.text}
                </button>
              ) : (
                <span className={item.done ? 'rich-dv-item__done' : undefined}>{item.text}</span>
              )}
              {item.groupLabel && block.kind !== 'calendar' ? (
                <span className="rich-dv-item__group">{item.groupLabel}</span>
              ) : null}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

export function DiagramBlockCard({
  block,
  embedded = false,
}: {
  block: RichDiagramBlock;
  embedded?: boolean;
}) {
  const { t } = useI18n();
  const [zoom, setZoom] = useState(1);
  const zoomControls = block.svg ? (
    <div className="rich-diagram-controls">
      <button
        type="button"
        className="rich-diagram-zoom-btn"
        onClick={() => setZoom((z) => Math.max(0.5, +(z - 0.25).toFixed(2)))}
        aria-label={t('a11yDiagramZoomOut')}
      >
        −
      </button>
      <button
        type="button"
        className="rich-diagram-zoom-btn"
        onClick={() => setZoom(1)}
        aria-label={t('a11yDiagramZoomReset')}
      >
        {Math.round(zoom * 100)}%
      </button>
      <button
        type="button"
        className="rich-diagram-zoom-btn"
        onClick={() => setZoom((z) => Math.min(3, +(z + 0.25).toFixed(2)))}
        aria-label={t('a11yDiagramZoomIn')}
      >
        +
      </button>
    </div>
  ) : null;
  return (
    <section
      className={embedded ? 'rich-card rich-card--embedded' : 'rich-card'}
      data-testid={`rich-diagram-block-${block.index}`}
    >
      {!embedded ? (
        <header className="rich-card__head">
          <span className="rich-card__title">
            <GitBranch size={14} />
            {t('richDiagramTitle')}
          </span>
          <div className="rich-diagram-controls">
            {zoomControls}
            <Chip>mermaid</Chip>
          </div>
        </header>
      ) : zoomControls ? (
        <div className="rich-diagram-embedded-bar">{zoomControls}</div>
      ) : null}
      {block.svg ? (
        <div className="rich-diagram-viewport">
          <div
            className="rich-diagram-canvas"
            style={
              zoom !== 1 ? { transform: `scale(${zoom})`, transformOrigin: 'top left' } : undefined
            }
          >
            <SafeSvg svg={block.svg} label={t('richDiagramTitle')} className="rich-diagram-svg" />
          </div>
        </div>
      ) : (
        <div className="rich-error-banner" role="alert">
          <AlertTriangle size={14} />
          <span>{block.error ?? t('richDiagramTitle')}</span>
        </div>
      )}
    </section>
  );
}

export function ChartBlockCard({
  block,
  embedded = false,
}: {
  block: RichChartBlock;
  embedded?: boolean;
}) {
  const { t } = useI18n();
  return (
    <section
      className={embedded ? 'rich-card rich-card--embedded' : 'rich-card'}
      data-testid={`rich-chart-block-${block.index}`}
    >
      {!embedded ? (
        <header className="rich-card__head">
          <span className="rich-card__title">
            <BarChart3 size={14} />
            {block.title ?? t('richChartTitle')}
          </span>
          <Chip>chart</Chip>
        </header>
      ) : null}
      {block.svg ? (
        <SafeSvg svg={block.svg} label={block.description ?? block.title ?? t('richChartTitle')} />
      ) : (
        <div className="rich-error-banner" role="alert">
          <AlertTriangle size={14} />
          <span>{block.error ?? t('richChartTitle')}</span>
        </div>
      )}
    </section>
  );
}

function renderTransclusionMarkdown(
  raw: string,
  onOpenLink?: (target: string) => void,
  onClickTag?: (tag: string) => void,
): ReactNode {
  const normalized = raw.replace(/\r\n?/g, '\n').trim();
  if (!normalized) return null;

  const lines = normalized.split('\n');
  const nodes: ReactNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i]!;
    const trimmed = line.trim();
    if (!trimmed) {
      i += 1;
      continue;
    }

    // Headings (# .. ####)
    const headingMatch = /^(#{1,4})\s+(.+)$/.exec(trimmed);
    if (headingMatch) {
      const level = headingMatch[1]!.length as 1 | 2 | 3 | 4;
      const Tag = `h${level}` as 'h1' | 'h2' | 'h3' | 'h4';
      nodes.push(
        <Tag key={`tr-h-${i}`} className={`rich-transclusion__h rich-transclusion__h--h${level}`}>
          <InlineMarkdown
            text={headingMatch[2]!}
            onOpenLink={onOpenLink}
            onClickTag={onClickTag}
          />
        </Tag>,
      );
      i += 1;
      continue;
    }

    // Horizontal rule
    if (/^(?:---+|\*\*\*+|___+)$/.test(trimmed)) {
      nodes.push(<hr key={`tr-hr-${i}`} className="rich-transclusion__hr" />);
      i += 1;
      continue;
    }

    // Blockquote
    if (trimmed.startsWith('>')) {
      const quoteLines: string[] = [];
      const startIdx = i;
      while (i < lines.length && lines[i]!.trim().startsWith('>')) {
        quoteLines.push(lines[i]!.trim().replace(/^>+\s?/, ''));
        i += 1;
      }
      nodes.push(
        <blockquote key={`tr-q-${startIdx}`} className="rich-transclusion__quote">
          {quoteLines.map((ql, qi) => (
            <p key={qi} className="rich-transclusion__p">
              <InlineMarkdown text={ql} onOpenLink={onOpenLink} onClickTag={onClickTag} />
            </p>
          ))}
        </blockquote>,
      );
      continue;
    }

    // Unordered or task list items (preserving nested indentation)
    if (/^(\s*)[-*+]\s+/.test(line)) {
      const startIdx = i;
      const items: ReactNode[] = [];
      while (i < lines.length) {
        const cur = lines[i]!;
        const taskM = /^(\s*)[-*+]\s+\[([ xX/-])\]\s+(.*)$/.exec(cur);
        const bulletM = !taskM ? /^(\s*)[-*+]\s+(.*)$/.exec(cur) : null;
        if (!taskM && !bulletM) break;
        const spaces = (taskM?.[1] ?? bulletM?.[1] ?? '').replace(/\t/g, '  ').length;
        const indentLevel = Math.min(4, Math.floor(spaces / 2));
        if (taskM) {
          const done = taskM[2] === 'x' || taskM[2] === 'X';
          items.push(
            <li
              key={`tr-li-${i}`}
              className={`rich-transclusion__li rich-transclusion__li--task${done ? ' rich-transclusion__li--done' : ''}`}
              style={indentLevel > 0 ? { marginLeft: (indentLevel - 1) * 16 } : undefined}
            >
              <span className="rich-transclusion__check" aria-hidden="true">
                {done ? <CheckSquare size={13} /> : <Square size={13} />}
              </span>
              <span>
                <InlineMarkdown
                  text={taskM[3]!}
                  onOpenLink={onOpenLink}
                  onClickTag={onClickTag}
                />
              </span>
            </li>,
          );
        } else if (bulletM) {
          items.push(
            <li
              key={`tr-li-${i}`}
              className="rich-transclusion__li"
              style={indentLevel > 0 ? { marginLeft: indentLevel * 16 } : undefined}
            >
              <InlineMarkdown
                text={bulletM[2]!}
                onOpenLink={onOpenLink}
                onClickTag={onClickTag}
              />
            </li>,
          );
        }
        i += 1;
      }
      nodes.push(
        <ul key={`tr-ul-${startIdx}`} className="rich-transclusion__list">
          {items}
        </ul>,
      );
      continue;
    }

    // Ordered list items
    if (/^(\s*)\d+[.)]\s+/.test(line)) {
      const startIdx = i;
      const items: ReactNode[] = [];
      while (i < lines.length) {
        const cur = lines[i]!;
        const ordM = /^(\s*)\d+[.)]\s+(.*)$/.exec(cur);
        if (!ordM) break;
        const spaces = (ordM[1] ?? '').replace(/\t/g, '  ').length;
        const indentLevel = Math.min(4, Math.floor(spaces / 2));
        items.push(
          <li
            key={`tr-oli-${i}`}
            className="rich-transclusion__li"
            style={indentLevel > 0 ? { marginLeft: indentLevel * 16 } : undefined}
          >
            <InlineMarkdown text={ordM[2]!} onOpenLink={onOpenLink} onClickTag={onClickTag} />
          </li>,
        );
        i += 1;
      }
      nodes.push(
        <ol key={`tr-ol-${startIdx}`} className="rich-transclusion__olist">
          {items}
        </ol>,
      );
      continue;
    }

    // Regular paragraph line (handles both multi-line paragraphs and legacy single-line snippets)
    nodes.push(
      <p key={`tr-p-${i}`} className="rich-transclusion__p">
        <InlineMarkdown text={trimmed} onOpenLink={onOpenLink} onClickTag={onClickTag} />
      </p>,
    );
    i += 1;
  }

  return nodes;
}

export function TransclusionCard({
  item,
  index,
  onOpenPage,
  onOpenLink,
  onClickTag,
  embedded = false,
}: {
  item: RichTransclusion;
  index: number;
  onOpenPage?: (pageId: string) => void;
  onOpenLink?: (target: string) => void;
  onClickTag?: (tag: string) => void;
  embedded?: boolean;
}) {
  const { t } = useI18n();
  const handleWikiLink = onOpenLink ?? onOpenPage;
  const body = item.found ? (
    <div className="rich-transclusion__snippet">
      {renderTransclusionMarkdown(item.snippet || item.token, handleWikiLink, onClickTag)}
    </div>
  ) : (
    <p className="rich-empty">{t('richTransclusionMissing')}</p>
  );

  if (embedded) {
    return (
      <div
        className="rich-transclusion__embedded"
        data-testid={`rich-transclusion-${index}`}
      >
        {body}
      </div>
    );
  }

  return (
    <section
      className="rich-transclusion rich-transclusion--embed"
      data-testid={`rich-transclusion-${index}`}
    >
      <header className="rich-transclusion__head">
        <span className="rich-transclusion__title-wrap">
          {item.kind === 'block' ? <Link2 size={13} aria-hidden="true" /> : <FileText size={13} aria-hidden="true" />}
          {item.found && item.targetPageId && onOpenPage ? (
            <button
              type="button"
              className="inline-link rich-transclusion__title"
              onClick={() => onOpenPage(item.targetPageId!)}
            >
              {item.targetTitle}
            </button>
          ) : (
            <span className="rich-transclusion__title">{item.targetTitle}</span>
          )}
        </span>
        {item.found && item.targetPageId && onOpenPage ? (
          <button
            type="button"
            className="rbv-icon-btn rich-transclusion__open"
            aria-label={`${t('canvasOpenLinkedPage')}: ${item.targetTitle}`}
            title={t('canvasOpenLinkedPage')}
            onClick={() => onOpenPage(item.targetPageId!)}
          >
            ↗
          </button>
        ) : null}
      </header>
      {body}
    </section>
  );
}

export function RichPageBlocks({
  richBlocks,
  pageId,
  onOpenPage,
  showPlainTables = false,
  compact = false,
  excludeKeys,
  onRichBlocksReload,
}: RichPageBlocksProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const loadPageRichBlocks = useAppStore((s) => s.loadPageRichBlocks);
  const resolvedPageId = pageId ?? richBlocks?.pageId;
  const hasVisibleBases = Boolean(
    richBlocks?.bases?.some((base) => !excludeKeys?.has(`base:${base.index}`)),
  );

  useEffect(() => {
    if (!hasVisibleBases || !client) return;
    let timer: number | null = null;
    const unsubscribe = client.on('vault.changed', (event) => {
      if (
        event.reason !== 'pages' &&
        event.reason !== 'created' &&
        event.reason !== 'deleted' &&
        event.reason !== 'opened' &&
        event.reason !== 'tasks' &&
        event.reason !== 'journal'
      ) {
        return;
      }
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        timer = null;
        const reload = async () => {
          if (onRichBlocksReload) {
            await onRichBlocksReload();
          } else if (resolvedPageId) {
            await loadPageRichBlocks(resolvedPageId);
          }
        };
        void reload().catch((err: unknown) => {
          void diagLogEvent('bases', 'warning', normalizeRpcError(err).message);
        });
      }, 60);
    });
    return () => {
      if (timer !== null) window.clearTimeout(timer);
      unsubscribe();
    };
  }, [hasVisibleBases, client, onRichBlocksReload, resolvedPageId, loadPageRichBlocks]);

  if (!richBlocks || !hasRichBlocks(richBlocks, showPlainTables, excludeKeys)) {
    return null;
  }

  const visibleTables = (showPlainTables
    ? richBlocks.tables
    : richBlocks.tables.filter((table) => table.hasFormulas)
  ).filter((table) => !excludeKeys?.has(`table:${table.index}`));

  const handleBaseCellSave = async (
    rowPageId: string,
    property: string,
    value: string,
    valueType?: string,
    expectedValue?: string,
  ) => {
    if (!client) return;
    await client.call('bases.save', {
      rowPageId,
      property,
      value,
      ...(valueType ? { valueType } : {}),
      ...(expectedValue !== undefined ? { expectedValue } : {}),
    });
    if (onRichBlocksReload) {
      await onRichBlocksReload();
    } else if (resolvedPageId) {
      await loadPageRichBlocks(resolvedPageId);
    }
  };

  const handleBaseCellsSave = async (changes: BaseCellChange[]): Promise<BaseCellSaveOutcome[]> => {
    if (!client || changes.length === 0) return changes.map(() => ({ ok: false }));
    let outcomes: BaseCellSaveOutcome[];
    try {
      const saved = await client.call('bases.saveCells', {
        cells: changes.map((change) => ({
          rowPageId: change.rowPageId,
          property: change.property,
          value: change.value,
          ...(change.valueType ? { valueType: change.valueType } : {}),
          ...(change.expectedValue !== undefined ? { expectedValue: change.expectedValue } : {}),
        })),
      });
      outcomes = changes.map((_, idx) => {
        const res = saved.results[idx];
        return res ? { ok: res.ok, code: res.code, error: res.error } : { ok: false };
      });
    } catch (err) {
      const rpcErr = normalizeRpcError(err);
      return changes.map(() => ({ ok: false, code: rpcErr.code, error: rpcErr.message }));
    }
    if (outcomes.some((o) => o.ok)) {
      try {
        if (onRichBlocksReload) {
          await onRichBlocksReload();
        } else if (resolvedPageId) {
          await loadPageRichBlocks(resolvedPageId);
        }
      } catch (err) {
        void diagLogEvent('bases', 'warning', normalizeRpcError(err).message);
      }
    }
    return outcomes;
  };

  return (
    <div
      className={compact ? 'rich-blocks rich-blocks--compact' : 'rich-blocks'}
      data-testid="rich-page-blocks"
      aria-label={t('richBlocksHeading')}
    >
      <InlineCalcsStrip items={richBlocks.inlineCalcs} />
      {richBlocks.calcBlocks
        .filter((block) => !excludeKeys?.has(`calc:${block.index}`))
        .map((block) => (
          <CalcBlockCard key={`calc-${block.index}`} block={block} />
        ))}
      {visibleTables.map((table) => (
        <InteractiveTableBlock
          key={`table-${table.index}`}
          table={table}
          pageId={resolvedPageId}
        />
      ))}
      {richBlocks.charts
        .filter((chart) => !excludeKeys?.has(`chart:${chart.index}`))
        .map((chart) => (
          <ChartBlockCard key={`chart-${chart.index}`} block={chart} />
        ))}
      {richBlocks.dataviews
        .filter((dv) => !excludeKeys?.has(`dataview:${dv.index}`))
        .map((dv) => (
          <DataviewBlockCard key={`dv-${dv.index}`} block={dv} onOpenPage={onOpenPage} />
        ))}
      {(richBlocks.bases ?? [])
        .filter((base) => !excludeKeys?.has(`base:${base.index}`))
        .map((base) => (
          <BaseBlockRenderer
            key={`base-${base.index}`}
            block={base}
            onCellSave={handleBaseCellSave}
            onCellsSave={handleBaseCellsSave}
            onOpenPage={onOpenPage}
          />
        ))}
      {richBlocks.diagrams
        .filter((diagram) => !excludeKeys?.has(`diagram:${diagram.index}`))
        .map((diagram) => (
          <DiagramBlockCard key={`diagram-${diagram.index}`} block={diagram} />
        ))}
      {richBlocks.transclusions
        .map((item, idx) => ({ item, idx }))
        .filter(({ idx }) => !excludeKeys?.has(`transclusion:${idx}`))
        .map(({ item, idx }) => (
          <TransclusionCard
            key={`trans-${item.kind}-${item.token}`}
            item={item}
            index={idx}
            onOpenPage={onOpenPage}
          />
        ))}
      {(richBlocks.xEmbeds ?? [])
        .filter((embed) => !excludeKeys?.has(`xEmbed:${embed.index}`))
        .map((embed) => (
          <div key={`xembed-${embed.index}`} data-testid={`rich-x-embed-block-${embed.index}`}>
            <XPostEmbedCard embed={embed} compact={compact} />
          </div>
        ))}
      {(richBlocks.youtubeEmbeds ?? [])
        .filter((embed) => !excludeKeys?.has(`youtubeEmbed:${embed.index}`))
        .map((embed) => (
          <div
            key={`ytembed-${embed.index}`}
            data-testid={`rich-youtube-embed-block-${embed.index}`}
          >
            <YouTubeEmbedCard embed={embed} compact={compact} />
          </div>
        ))}
      {(richBlocks.mediaEmbeds ?? [])
        .filter((embed) => !excludeKeys?.has(`mediaEmbed:${embed.index}`))
        .map((embed) => (
          <div
            key={`mediaembed-${embed.index}`}
            data-testid={`rich-media-embed-block-${embed.index}`}
          >
            <MediaEmbedCard embed={embed} compact={compact} />
          </div>
        ))}
      {(richBlocks.socialEmbeds ?? [])
        .filter((embed) => !excludeKeys?.has(`socialEmbed:${embed.index}`))
        .map((embed) => (
          <div
            key={`socialembed-${embed.index}`}
            data-testid={`rich-social-embed-block-${embed.index}`}
          >
            <SocialEmbedCard embed={embed} compact={compact} />
          </div>
        ))}
    </div>
  );
}
