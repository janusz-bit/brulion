import {
  ArrowLeft,
  ArrowRight,
  Calendar as CalendarIcon,
  Check,
  Code2,
  FileText,
  Kanban,
  LayoutGrid,
  List,
  Plus,
  Save,
  Table2,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { BaseFileSummaryDto, RichBaseBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export interface BaseBlockRendererProps {
  block: RichBaseBlock;
  onSelectView?: (viewIndex: number) => void;
  onCellSave?: (rowPageId: string, property: string, value: string, valueType?: string) => Promise<void>;
  onOpenPage?: (pageId: string) => void;
}

export function BaseBlockRenderer({
  block,
  onSelectView,
  onCellSave,
  onOpenPage,
}: BaseBlockRendererProps) {
  const { t } = useI18n();
  const [editingCell, setEditingCell] = useState<{
    rowIdx: number;
    colIdx: number;
    draft: string;
  } | null>(null);
  const [sortCol, setSortCol] = useState<number | null>(null);
  const [sortDesc, setSortDesc] = useState(false);

  const sortedRows = useMemo(() => {
    if (sortCol === null) return block.rows;
    return [...block.rows].sort((a, b) => {
      const av = a.cells[sortCol]?.text ?? '';
      const bv = b.cells[sortCol]?.text ?? '';
      const cmp = av.localeCompare(bv, undefined, { numeric: true, sensitivity: 'base' });
      return sortDesc ? -cmp : cmp;
    });
  }, [block.rows, sortCol, sortDesc]);

  const commitCell = async (rowPageId: string, property: string, value: string, valueType: string) => {
    setEditingCell(null);
    if (onCellSave) {
      await onCellSave(rowPageId, property, value, valueType);
    }
  };

  const renderKindIcon = (kind: string) => {
    switch (kind) {
      case 'board':
        return <Kanban size={13} aria-hidden="true" />;
      case 'gallery':
        return <LayoutGrid size={13} aria-hidden="true" />;
      case 'list':
        return <List size={13} aria-hidden="true" />;
      case 'calendar':
        return <CalendarIcon size={13} aria-hidden="true" />;
      default:
        return <Table2 size={13} aria-hidden="true" />;
    }
  };

  const hasSummaries = block.columns.some((c) => Boolean(c.summaryText));

  return (
    <div className="base-card" data-testid={`base-block-${block.index}`}>
      <div className="base-card__header">
        <div className="base-card__title-wrap">
          {renderKindIcon(block.kind)}
          <span className="base-card__title">{block.title}</span>
          <span className="voice-meta">{block.total}</span>
        </div>

        {block.views.length > 1 ? (
          <div className="base-card__tabs" role="tablist">
            {block.views.map((v) => (
              <button
                key={v.index}
                type="button"
                role="tab"
                aria-selected={v.index === block.activeView}
                className={`base-card__tab ${v.index === block.activeView ? 'base-card__tab--active' : ''}`.trim()}
                onClick={() => onSelectView?.(v.index)}
              >
                {renderKindIcon(v.kind)}
                <span>{v.name}</span>
              </button>
            ))}
          </div>
        ) : null}
      </div>

      {block.notice ? <div className="base-card__notice">{block.notice}</div> : null}
      {block.problems && block.problems.length > 0 ? (
        <div className="base-card__problems" role="alert">
          {block.problems.map((p, i) => (
            <div key={i}>{p}</div>
          ))}
        </div>
      ) : null}

      {block.kind === 'board' && block.groups.length > 0 ? (
        <div className="base-board" data-testid="base-board-view">
          {block.groups.map((grp, gIdx) => (
            <div key={grp.key || gIdx} className="base-board__col">
              <div className="base-board__col-header">
                <span className="base-board__col-title">{grp.label}</span>
                <span className="voice-meta">{grp.rows.length}</span>
              </div>
              <div className="base-board__cards">
                {grp.rows.map((rIdx) => {
                  const row = block.rows[rIdx];
                  if (!row) return null;
                  const prevGroup = gIdx > 0 ? block.groups[gIdx - 1] : null;
                  const nextGroup = gIdx + 1 < block.groups.length ? block.groups[gIdx + 1] : null;
                  return (
                    <div key={`${row.path}-${rIdx}`} className="base-board__card">
                      <button
                        type="button"
                        className="base-board__card-title"
                        onClick={() => onOpenPage?.(row.path)}
                      >
                        <FileText size={12} aria-hidden="true" />
                        <span>{row.title}</span>
                      </button>
                      <div className="base-board__card-meta">
                        {block.columns.slice(1, 4).map((col, ci) => {
                          const cell = row.cells[ci + 1];
                          if (!cell || cell.empty) return null;
                          return (
                            <span key={col.id} className="base-board__pill">
                              {col.label}: {cell.text}
                            </span>
                          );
                        })}
                      </div>
                      {block.groupProperty && onCellSave ? (
                        <div className="base-board__move-row">
                          {prevGroup?.droppable ? (
                            <button
                              type="button"
                              className="base-board__move-btn"
                              title={prevGroup.label}
                              onClick={() =>
                                void onCellSave(row.path, block.groupProperty!, prevGroup.value)
                              }
                            >
                              <ArrowLeft size={12} /> {prevGroup.label}
                            </button>
                          ) : null}
                          {nextGroup?.droppable ? (
                            <button
                              type="button"
                              className="base-board__move-btn"
                              title={nextGroup.label}
                              onClick={() =>
                                void onCellSave(row.path, block.groupProperty!, nextGroup.value)
                              }
                            >
                              {nextGroup.label} <ArrowRight size={12} />
                            </button>
                          ) : null}
                        </div>
                      ) : null}
                    </div>
                  );
                })}
              </div>
            </div>
          ))}
        </div>
      ) : block.kind === 'gallery' ? (
        <div className="base-gallery" data-testid="base-gallery-view">
          {sortedRows.map((row, rIdx) => (
            <div key={`${row.path}-${rIdx}`} className="base-gallery__card">
              <button
                type="button"
                className="base-gallery__title"
                onClick={() => onOpenPage?.(row.path)}
              >
                <FileText size={14} aria-hidden="true" />
                <span>{row.title}</span>
              </button>
              <div className="base-gallery__props">
                {block.columns.slice(1).map((col, ci) => {
                  const cell = row.cells[ci + 1];
                  if (!cell || cell.empty) return null;
                  return (
                    <div key={col.id} className="base-gallery__prop">
                      <span className="voice-meta">{col.label}</span>
                      <span>{cell.text}</span>
                    </div>
                  );
                })}
              </div>
            </div>
          ))}
        </div>
      ) : block.kind === 'list' ? (
        <ul className="base-list" data-testid="base-list-view">
          {sortedRows.map((row, rIdx) => (
            <li key={`${row.path}-${rIdx}`} className="base-list__item">
              <button
                type="button"
                className="base-list__link"
                onClick={() => onOpenPage?.(row.path)}
              >
                {row.title}
              </button>
              <span className="voice-meta">
                {row.cells
                  .slice(1)
                  .filter((c) => !c.empty)
                  .map((c) => c.text)
                  .join(' · ')}
              </span>
            </li>
          ))}
        </ul>
      ) : block.kind === 'calendar' ? (
        <div className="base-calendar" data-testid="base-calendar-view">
          {sortedRows.map((row, rIdx) => (
            <div key={`${row.path}-${rIdx}`} className="base-calendar__row">
              <Chip kind="scheduled">{row.date ?? '—'}</Chip>
              <button
                type="button"
                className="base-list__link"
                onClick={() => onOpenPage?.(row.path)}
              >
                {row.title}
              </button>
            </div>
          ))}
        </div>
      ) : (
        <div className="base-table-wrap" data-testid="base-table-view">
          <table className="base-table">
            <thead>
              <tr>
                {block.columns.map((col, ci) => (
                  <th key={col.id}>
                    <button
                      type="button"
                      className="base-table__sort"
                      onClick={() => {
                        if (sortCol === ci) {
                          setSortDesc((d) => !d);
                        } else {
                          setSortCol(ci);
                          setSortDesc(false);
                        }
                      }}
                    >
                      <span>{col.label}</span>
                      {sortCol === ci ? <span>{sortDesc ? ' ↓' : ' ↑'}</span> : null}
                    </button>
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {sortedRows.map((row, rIdx) => (
                <tr key={`${row.path}-${rIdx}`}>
                  {block.columns.map((col, ci) => {
                    const cell = row.cells[ci];
                    const isEditing = editingCell?.rowIdx === rIdx && editingCell?.colIdx === ci;
                    return (
                      <td key={col.id}>
                        {isEditing ? (
                          <input
                            type="text"
                            className="base-table__input"
                            autoFocus
                            value={editingCell.draft}
                            onChange={(e) =>
                              setEditingCell({ rowIdx: rIdx, colIdx: ci, draft: e.target.value })
                            }
                            onBlur={() =>
                              void commitCell(
                                row.path,
                                col.property || col.id,
                                editingCell.draft,
                                col.typeName,
                              )
                            }
                            onKeyDown={(e) => {
                              if (e.key === 'Enter') {
                                void commitCell(
                                  row.path,
                                  col.property || col.id,
                                  editingCell.draft,
                                  col.typeName,
                                );
                              } else if (e.key === 'Escape') {
                                setEditingCell(null);
                              }
                            }}
                          />
                        ) : cell?.pageId && ci === 0 ? (
                          <button
                            type="button"
                            className="base-list__link"
                            onClick={() => onOpenPage?.(cell.pageId!)}
                          >
                            {cell.text || row.title}
                          </button>
                        ) : col.editable && onCellSave ? (
                          <button
                            type="button"
                            className="base-table__cell-btn"
                            title={t('basesEditCellHint')}
                            onClick={() =>
                              setEditingCell({
                                rowIdx: rIdx,
                                colIdx: ci,
                                draft: cell?.text ?? '',
                              })
                            }
                          >
                            {cell?.text || <span className="voice-meta">—</span>}
                          </button>
                        ) : (
                          <span>{cell?.text ?? ''}</span>
                        )}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
            {hasSummaries ? (
              <tfoot>
                <tr>
                  {block.columns.map((col) => (
                    <td key={col.id} className="base-table__summary">
                      {col.summaryText ? (
                        <span>
                          {col.summaryLabel ? `${col.summaryLabel}: ` : ''}
                          {col.summaryText}
                        </span>
                      ) : null}
                    </td>
                  ))}
                </tr>
              </tfoot>
            ) : null}
          </table>
        </div>
      )}
    </div>
  );
}

const DEFAULT_NEW_BASE_YAML = `views:
  - type: table
    name: Table
    order:
      - file.name
      - note.status
      - file.tags
  - type: kanban
    name: Board
    groupBy: status
  - type: cards
    name: Cards
`;

export function BasesView() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const openPage = useAppStore((s) => s.openPage);

  const [bases, setBases] = useState<BaseFileSummaryDto[]>([]);
  const [activePath, setActivePath] = useState<string | undefined>(undefined);
  const [yaml, setYaml] = useState<string>(DEFAULT_NEW_BASE_YAML);
  const [evaluated, setEvaluated] = useState<RichBaseBlock | null>(null);
  const [viewIndex, setViewIndex] = useState(0);
  const [showYaml, setShowYaml] = useState(false);
  const [newName, setNewName] = useState('');
  const [creating, setCreating] = useState(false);
  const [savedNotice, setSavedNotice] = useState(false);

  const loadListAndEval = useCallback(
    async (targetPath?: string, nextViewIndex = 0) => {
      if (!client) return;
      const listRes = await client.call('bases.list', {});
      setBases(listRes.bases);
      const chosen = targetPath ?? listRes.bases[0]?.path;
      setActivePath(chosen);
      const evalRes = await client.call('bases.evaluate', {
        ...(chosen ? { path: chosen } : {}),
        viewIndex: nextViewIndex,
      });
      setYaml(evalRes.yaml);
      setEvaluated(evalRes.result);
      setViewIndex(evalRes.result.activeView);
    },
    [client],
  );

  useEffect(() => {
    void loadListAndEval();
  }, [loadListAndEval]);

  const handleSelectView = async (idx: number) => {
    setViewIndex(idx);
    if (!client) return;
    const res = await client.call('bases.evaluate', {
      ...(activePath ? { path: activePath } : {}),
      yaml,
      viewIndex: idx,
    });
    setEvaluated(res.result);
  };

  const handleSaveYaml = async () => {
    if (!client) return;
    const path = activePath ?? 'Database.base';
    await client.call('bases.save', { path, yaml });
    setSavedNotice(true);
    window.setTimeout(() => setSavedNotice(false), 1800);
    await loadListAndEval(path, viewIndex);
  };

  const handleCreateBase = async () => {
    if (!client || !newName.trim()) return;
    const clean = newName.trim().endsWith('.base') ? newName.trim() : `${newName.trim()}.base`;
    await client.call('bases.save', { path: clean, yaml: DEFAULT_NEW_BASE_YAML });
    setNewName('');
    setCreating(false);
    await loadListAndEval(clean, 0);
  };

  const handleCellSave = async (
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
    const res = await client.call('bases.evaluate', {
      ...(activePath ? { path: activePath } : {}),
      yaml,
      viewIndex,
    });
    setEvaluated(res.result);
  };

  return (
    <div className="view-container view-container--wide bases-view" data-testid="bases-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navBases')}</h1>
          <p className="view-subtitle">{t('basesSubtitle')}</p>
        </div>
        <div className="bases-toolbar">
          <select
            className="bases-select"
            aria-label={t('basesSelectAria')}
            value={activePath ?? ''}
            onChange={(e) => void loadListAndEval(e.target.value || undefined, 0)}
          >
            {bases.length === 0 ? <option value="">{t('basesAllNotesDefault')}</option> : null}
            {bases.map((b) => (
              <option key={b.path} value={b.path}>
                {b.name} ({b.viewCount})
              </option>
            ))}
          </select>
          <Button
            variant="secondary"
            size="sm"
            icon={<Plus size={14} />}
            onClick={() => setCreating((c) => !c)}
          >
            {t('basesNewBtn')}
          </Button>
          <Button
            variant={showYaml ? 'primary' : 'secondary'}
            size="sm"
            icon={<Code2 size={14} />}
            onClick={() => setShowYaml((s) => !s)}
          >
            YAML
          </Button>
          {showYaml ? (
            <Button
              variant="primary"
              size="sm"
              icon={savedNotice ? <Check size={14} /> : <Save size={14} />}
              onClick={() => void handleSaveYaml()}
            >
              {t('save')}
            </Button>
          ) : null}
        </div>
      </header>

      {creating ? (
        <div className="bases-create-bar">
          <input
            type="text"
            className="bases-input"
            placeholder={t('basesNewPlaceholder')}
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleCreateBase();
            }}
          />
          <Button variant="primary" size="sm" onClick={() => void handleCreateBase()}>
            {t('create')}
          </Button>
        </div>
      ) : null}

      {showYaml ? (
        <div className="bases-yaml-pane">
          <textarea
            className="bases-yaml-editor"
            aria-label="Base YAML"
            value={yaml}
            onChange={(e) => setYaml(e.target.value)}
            rows={10}
          />
        </div>
      ) : null}

      {evaluated ? (
        <BaseBlockRenderer
          block={evaluated}
          onSelectView={(idx) => void handleSelectView(idx)}
          onCellSave={handleCellSave}
          onOpenPage={(pid) => void openPage(pid)}
        />
      ) : null}
    </div>
  );
}
