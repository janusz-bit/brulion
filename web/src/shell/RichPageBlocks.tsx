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
  Table2,
} from 'lucide-react';
import { createElement, useMemo, useState, type ReactNode } from 'react';
import { Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type {
  PageRichBlocksResult,
  RichCalcBlock,
  RichChartBlock,
  RichDataviewBlock,
  RichDiagramBlock,
  RichInlineCalc,
  RichTableBlock,
  RichTransclusion,
} from '@/rpc';

import { BaseBlockRenderer } from '@/views/BasesView';
import { useAppStore } from '@/store/appStore';

export interface RichPageBlocksProps {
  richBlocks: PageRichBlocksResult | null;
  onOpenPage?: (pageId: string) => void;
  /** When true (Reading Mode), renders plain Markdown tables alongside formula tables. */
  showPlainTables?: boolean;
  /** Compact spacing for narrow/mobile viewports or Reading Mode. */
  compact?: boolean;
}

/** Returns true when `richBlocks` contains any visible evaluated rich content. */
export function hasRichBlocks(
  richBlocks: PageRichBlocksResult | null,
  showPlainTables = false,
): boolean {
  if (!richBlocks) return false;
  const hasTables = showPlainTables
    ? richBlocks.tables.length > 0
    : richBlocks.tables.some((table) => table.hasFormulas);
  return (
    richBlocks.calcBlocks.length > 0 ||
    richBlocks.inlineCalcs.length > 0 ||
    hasTables ||
    richBlocks.dataviews.length > 0 ||
    richBlocks.diagrams.length > 0 ||
    richBlocks.charts.length > 0 ||
    richBlocks.transclusions.length > 0 ||
    (richBlocks.bases?.length ?? 0) > 0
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

function SafeSvg({ svg, label }: { svg: string; label?: string }) {
  const tree = useMemo<ReactNode>(() => {
    if (typeof DOMParser === 'undefined') return null;
    const doc = new DOMParser().parseFromString(svg, 'image/svg+xml');
    const root = doc.documentElement;
    if (!root || root.localName.toLowerCase() !== 'svg') {
      return null;
    }
    return convertSvgNode(root, 'svg-root');
  }, [svg]);

  if (!tree) return null;
  return (
    <div className="rich-svg-frame" role="img" aria-label={label}>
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

function CalcBlockCard({ block }: { block: RichCalcBlock }) {
  const { t } = useI18n();
  return (
    <section className="rich-card" data-testid={`rich-calc-block-${block.index}`}>
      <header className="rich-card__head">
        <span className="rich-card__title">
          <Calculator size={14} />
          {t('richCalcTitle')}
        </span>
        <Chip>calc</Chip>
      </header>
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

function TableBlockCard({ table }: { table: RichTableBlock }) {
  const { t } = useI18n();
  return (
    <section className="rich-card" data-testid={`rich-table-block-${table.index}`}>
      <header className="rich-card__head">
        <span className="rich-card__title">
          <Table2 size={14} />
          {table.hasFormulas ? t('richTableTitle') : t('richTablePlainTitle')}
        </span>
        {table.hasFormulas ? <Chip kind="accent">fx</Chip> : null}
      </header>
      <div className="rich-table-wrap">
        <table className="rich-table">
          <thead>
            <tr>
              {table.headers.map((header, hIdx) => (
                <th key={hIdx}>{header}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {table.evaluatedCells.map((row, rIdx) => (
              <tr key={rIdx}>
                {row.map((cell, cIdx) => {
                  const rawFormula = table.rows[rIdx]?.[cIdx];
                  return (
                    <td
                      key={cIdx}
                      className={
                        cell.error
                          ? 'rich-table__cell--error'
                          : cell.isFormula
                            ? 'rich-table__cell--formula'
                            : undefined
                      }
                      title={cell.error ?? (cell.isFormula ? rawFormula : undefined)}
                    >
                      {cell.value}
                      {cell.isFormula ? (
                        <span className="rich-formula-dot" aria-hidden="true">
                          fx
                        </span>
                      ) : null}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function DataviewBlockCard({
  block,
  onOpenPage,
}: {
  block: RichDataviewBlock;
  onOpenPage?: (pageId: string) => void;
}) {
  const { t } = useI18n();
  return (
    <section className="rich-card" data-testid={`rich-dataview-block-${block.index}`}>
      <header className="rich-card__head">
        <span className="rich-card__title">
          <Database size={14} />
          {t('richDataviewTitle')} · {block.kind.toUpperCase()}
        </span>
        {block.kind !== 'error' ? (
          <Chip>{t('richBlocksCount', { count: block.total })}</Chip>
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

function DiagramBlockCard({ block }: { block: RichDiagramBlock }) {
  const { t } = useI18n();
  const [zoom, setZoom] = useState(1);
  return (
    <section className="rich-card" data-testid={`rich-diagram-block-${block.index}`}>
      <header className="rich-card__head">
        <span className="rich-card__title">
          <GitBranch size={14} />
          {t('richDiagramTitle')}
        </span>
        <div className="rich-diagram-controls">
          {block.svg ? (
            <>
              <button
                type="button"
                className="rich-diagram-zoom-btn"
                onClick={() => setZoom((z) => Math.max(0.5, +(z - 0.25).toFixed(2)))}
                aria-label="Zoom out diagram"
              >
                −
              </button>
              <button
                type="button"
                className="rich-diagram-zoom-btn"
                onClick={() => setZoom(1)}
                aria-label="Reset diagram zoom"
              >
                {Math.round(zoom * 100)}%
              </button>
              <button
                type="button"
                className="rich-diagram-zoom-btn"
                onClick={() => setZoom((z) => Math.min(3, +(z + 0.25).toFixed(2)))}
                aria-label="Zoom in diagram"
              >
                +
              </button>
            </>
          ) : null}
          <Chip>mermaid</Chip>
        </div>
      </header>
      {block.svg ? (
        <div className="rich-diagram-viewport">
          <div
            className="rich-diagram-canvas"
            style={{ transform: `scale(${zoom})`, transformOrigin: 'top left' }}
          >
            <SafeSvg svg={block.svg} label={t('richDiagramTitle')} />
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

function ChartBlockCard({ block }: { block: RichChartBlock }) {
  const { t } = useI18n();
  return (
    <section className="rich-card" data-testid={`rich-chart-block-${block.index}`}>
      <header className="rich-card__head">
        <span className="rich-card__title">
          <BarChart3 size={14} />
          {block.title ?? t('richChartTitle')}
        </span>
        <Chip>chart</Chip>
      </header>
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

function TransclusionCard({
  item,
  index,
  onOpenPage,
}: {
  item: RichTransclusion;
  index: number;
  onOpenPage?: (pageId: string) => void;
}) {
  const { t } = useI18n();
  return (
    <section className="rich-card rich-transclusion" data-testid={`rich-transclusion-${index}`}>
      <header className="rich-card__head">
        <span className="rich-card__title">
          {item.kind === 'block' ? <Link2 size={14} /> : <FileText size={14} />}
          {item.found && item.targetPageId && onOpenPage ? (
            <button
              type="button"
              className="inline-link"
              onClick={() => onOpenPage(item.targetPageId!)}
            >
              {item.targetTitle}
            </button>
          ) : (
            <span>{item.targetTitle}</span>
          )}
        </span>
        <Chip>
          {item.kind === 'block' ? t('richTransclusionBlock') : t('richTransclusionPage')}
        </Chip>
      </header>
      {item.found ? (
        <p className="rich-transclusion__snippet">{item.snippet || item.token}</p>
      ) : (
        <p className="rich-empty">{t('richTransclusionMissing')}</p>
      )}
    </section>
  );
}

export function RichPageBlocks({
  richBlocks,
  onOpenPage,
  showPlainTables = false,
  compact = false,
}: RichPageBlocksProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  if (!richBlocks || !hasRichBlocks(richBlocks, showPlainTables)) {
    return null;
  }

  const visibleTables = showPlainTables
    ? richBlocks.tables
    : richBlocks.tables.filter((table) => table.hasFormulas);

  const handleBaseCellSave = async (
    rowPageId: string,
    property: string,
    value: string,
    valueType?: string,
  ) => {
    if (!client) return;
    await client.call('bases.save', {
      rowPageId,
      property,
      value,
      ...(valueType ? { valueType } : {}),
    });
  };

  return (
    <div
      className={compact ? 'rich-blocks rich-blocks--compact' : 'rich-blocks'}
      data-testid="rich-page-blocks"
      aria-label={t('richBlocksHeading')}
    >
      <InlineCalcsStrip items={richBlocks.inlineCalcs} />
      {richBlocks.calcBlocks.map((block) => (
        <CalcBlockCard key={`calc-${block.index}`} block={block} />
      ))}
      {visibleTables.map((table) => (
        <TableBlockCard key={`table-${table.index}`} table={table} />
      ))}
      {richBlocks.charts.map((chart) => (
        <ChartBlockCard key={`chart-${chart.index}`} block={chart} />
      ))}
      {richBlocks.dataviews.map((dv) => (
        <DataviewBlockCard key={`dv-${dv.index}`} block={dv} onOpenPage={onOpenPage} />
      ))}
      {(richBlocks.bases ?? []).map((base) => (
        <BaseBlockRenderer
          key={`base-${base.index}`}
          block={base}
          onCellSave={handleBaseCellSave}
          onOpenPage={onOpenPage}
        />
      ))}
      {richBlocks.diagrams.map((diagram) => (
        <DiagramBlockCard key={`diagram-${diagram.index}`} block={diagram} />
      ))}
      {richBlocks.transclusions.map((item, idx) => (
        <TransclusionCard
          key={`trans-${item.kind}-${item.token}`}
          item={item}
          index={idx}
          onOpenPage={onOpenPage}
        />
      ))}
    </div>
  );
}
