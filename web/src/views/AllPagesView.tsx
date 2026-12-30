import {
  ArrowDown,
  ArrowUp,
  CheckSquare,
  Copy,
  ExternalLink,
  FilePlus2,
  FileText,
  FolderOpen,
  FolderPlus,
  Lock,
  Plus,
  Star,
  Tag,
  Trash2,
  Unlink,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent as ReactMouseEvent } from 'react';
import { Badge, Button, EmptyState, Menu, Modal, Popover, type MenuEntry } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isDesktopTauri, type PageMetaEntry, type TreeFolder } from '@/rpc';
import {
  copyRelativePathWithToast,
  openVaultFileWithToast,
  revealVaultPathWithToast,
} from '@/shell/uiPaletteActions';
import { useVirtualList } from '@/shell/useVirtualList';
import { useAppStore } from '@/store/appStore';

type AllPagesFilter = 'all' | 'favorites' | 'orphans' | 'encrypted' | 'with-tasks';
type AllPagesSort = 'name' | 'modified' | 'links' | 'words';

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

export function formatAllPagesTimestamp(updatedMs: number, fallbackUpdatedAt: string): string {
  let d: Date | null = null;
  if (Number.isFinite(updatedMs) && updatedMs > 0) {
    d = new Date(updatedMs);
  } else if (
    fallbackUpdatedAt &&
    /^\d{4}-\d{2}-\d{2}[T\s]\d{2}:\d{2}/.test(fallbackUpdatedAt.trim())
  ) {
    const parsed = Date.parse(fallbackUpdatedAt.trim());
    if (Number.isFinite(parsed)) {
      d = new Date(parsed);
    }
  }
  if (d && Number.isFinite(d.getTime())) {
    return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
  }
  return fallbackUpdatedAt;
}

export function AllPagesView() {
  const { t, tp } = useI18n();
  const language = useAppStore((s) => s.language);
  const platform = useAppStore((s) => s.platform);
  const tree = useAppStore((s) => s.tree);
  const pagesMeta = useAppStore((s) => s.pagesMeta);
  const openPage = useAppStore((s) => s.openPage);
  const createPage = useAppStore((s) => s.createPage);
  const setFolderModal = useAppStore((s) => s.setFolderModal);
  const setTemplatePickerOpen = useAppStore((s) => s.setTemplatePickerOpen);
  const loadPagesMeta = useAppStore((s) => s.loadPagesMeta);
  const runPagesBulkAction = useAppStore((s) => s.runPagesBulkAction);
  const pushToast = useAppStore((s) => s.pushToast);

  const [query, setQuery] = useState('');
  const [sortBy, setSortBy] = useState<AllPagesSort>('name');
  const [sortAsc, setSortAsc] = useState(true);
  const [filter, setFilter] = useState<AllPagesFilter>('all');
  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());
  // Select mode shows the row checkboxes without a hover, which touch screens never produce.
  const [selectMode, setSelectMode] = useState(false);
  const [bulkTagOpen, setBulkTagOpen] = useState(false);
  const [bulkTagDraft, setBulkTagDraft] = useState('');
  const [bulkDeleteConfirmOpen, setBulkDeleteConfirmOpen] = useState(false);
  const [focusedPageId, setFocusedPageId] = useState<string | null>(null);
  const [rowMenu, setRowMenu] = useState<{
    id: string;
    title: string;
    x: number;
    y: number;
    returnFocusTo: HTMLElement | null;
  } | null>(null);

  const openRowMenu = (
    event: ReactMouseEvent<HTMLElement>,
    page: { id: string; title: string },
  ) => {
    event.preventDefault();
    setRowMenu({
      id: page.id,
      title: page.title,
      x: event.clientX,
      y: event.clientY,
      returnFocusTo: event.currentTarget,
    });
  };

  const rowMenuEntries: MenuEntry[] = !rowMenu
    ? []
    : [
        {
          id: 'copy-path',
          label: t('acpSecretCopyPathBtn'),
          icon: <Copy size={15} />,
          run: () => void copyRelativePathWithToast(rowMenu.id),
        },
        ...(isDesktopTauri(platform)
          ? [
              {
                id: 'reveal-in-folder',
                label: t('mediaImageReveal'),
                icon: <FolderOpen size={15} />,
                run: () => void revealVaultPathWithToast(rowMenu.id),
              },
              {
                id: 'open-external',
                label: t('osOpenInDefaultApp'),
                icon: <ExternalLink size={15} />,
                run: () => void openVaultFileWithToast(rowMenu.id),
              },
            ]
          : []),
      ];

  const searchInputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const bulkTagBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    void loadPagesMeta();
  }, [loadPagesMeta, tree]);

  const localizeFolder = (folder: TreeFolder) => {
    if (folder.systemKind === 'journals') return t('folderJournals');
    if (folder.systemKind === 'templates') return t('folderTemplates');
    return folder.name;
  };

  const rows = useMemo(() => {
    const metaById = new Map<string, PageMetaEntry>(pagesMeta.map((m) => [m.id, m]));
    const fromTree =
      tree?.folders.flatMap((folder) =>
        folder.pages.map((page) => {
          const meta = metaById.get(page.id);
          return {
            id: page.id,
            title: page.title,
            folderName: localizeFolder(folder),
            updatedAt: meta?.updatedAt ?? page.updatedAt,
            updatedMs: meta?.updatedMs ?? 0,
            wordCount: meta?.wordCount ?? 0,
            linkCount: (meta?.backlinkCount ?? 0) + (meta?.outgoingLinkCount ?? 0),
            isOrphan: meta?.isOrphan ?? false,
            encrypted: meta?.encrypted ?? Boolean(page.encrypted),
            favorite: meta?.favorite ?? Boolean(page.favorite),
            openTasks: meta?.openTasks ?? page.openTasks,
            overdueTasks: page.overdueTasks,
          };
        }),
      ) ?? [];

    if (fromTree.length > 0) return fromTree;
    return pagesMeta.map((m) => ({
      id: m.id,
      title: m.title,
      folderName: m.folderName,
      updatedAt: m.updatedAt,
      updatedMs: m.updatedMs,
      wordCount: m.wordCount,
      linkCount: m.backlinkCount + m.outgoingLinkCount,
      isOrphan: m.isOrphan,
      encrypted: m.encrypted,
      favorite: m.favorite,
      openTasks: m.openTasks,
      overdueTasks: 0,
    }));
  }, [tree, pagesMeta, t]);

  const counts = useMemo(
    () => ({
      all: rows.length,
      favorites: rows.filter((r) => r.favorite).length,
      orphans: rows.filter((r) => r.isOrphan).length,
      encrypted: rows.filter((r) => r.encrypted).length,
      'with-tasks': rows.filter((r) => r.openTasks > 0).length,
    }),
    [rows],
  );

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    const list = rows.filter((page) => {
      if (filter === 'favorites' && !page.favorite) return false;
      if (filter === 'orphans' && !page.isOrphan) return false;
      if (filter === 'encrypted' && !page.encrypted) return false;
      if (filter === 'with-tasks' && page.openTasks <= 0) return false;
      if (needle) {
        return (
          page.title.toLowerCase().includes(needle) ||
          page.folderName.toLowerCase().includes(needle) ||
          page.id.toLowerCase().includes(needle)
        );
      }
      return true;
    });
    const sortLocale = language === 'pl' ? 'pl' : language === 'de' ? 'de' : 'en';
    const sorted = [...list].sort((a, b) => {
      let cmp = 0;
      if (sortBy === 'modified') cmp = a.updatedMs - b.updatedMs;
      else if (sortBy === 'links') cmp = a.linkCount - b.linkCount;
      else if (sortBy === 'words') cmp = a.wordCount - b.wordCount;
      else cmp = a.title.localeCompare(b.title, sortLocale, { numeric: true, sensitivity: 'base' });
      return sortAsc ? cmp : -cmp;
    });
    return sorted;
  }, [rows, filter, query, sortBy, sortAsc, language]);

  // The selection is only ever what can be seen: a filter or a search that hides a selected
  // page takes it out of the selection, so a bulk delete never touches pages out of sight.
  useEffect(() => {
    setSelectedIds((prev) => {
      if (prev.size === 0) return prev;
      const visibleIds = new Set(filtered.map((p) => p.id));
      let changed = false;
      const next = new Set<string>();
      for (const id of prev) {
        if (visibleIds.has(id)) next.add(id);
        else changed = true;
      }
      return changed ? next : prev;
    });
  }, [filtered]);

  useEffect(() => {
    const onKey = (ev: globalThis.KeyboardEvent) => {
      const target = ev.target as HTMLElement | null;
      const inInput =
        target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT');
      if (ev.key === '/' && !inInput) {
        ev.preventDefault();
        searchInputRef.current?.focus();
      } else if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === 'a' && !inInput) {
        ev.preventDefault();
        setSelectedIds(new Set(filtered.map((p) => p.id)));
      } else if (ev.key === 'Escape') {
        if (bulkTagOpen) {
          setBulkTagOpen(false);
        } else if (selectedIds.size > 0) {
          setSelectedIds(new Set());
        } else if (selectMode) {
          setSelectMode(false);
        } else if (query) {
          setQuery('');
        }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [filtered, bulkTagOpen, selectedIds.size, selectMode, query]);

  const toggleSelectMode = () => {
    // Leaving the mode ends the selection with it: nothing stays selected out of sight.
    if (selectMode) setSelectedIds(new Set());
    setSelectMode((v) => !v);
  };

  const toggleSelect = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const handleBulkAddTag = async () => {
    const clean = bulkTagDraft.trim().replace(/^#/, '');
    if (!clean || selectedIds.size === 0) return;
    const ids = Array.from(selectedIds);
    try {
      const res = await runPagesBulkAction({ action: 'addTag', pageIds: ids, tag: clean });
      if (res) {
        setBulkTagDraft('');
        setBulkTagOpen(false);
        setSelectedIds(new Set());
        pushToast({
          id: `ap-bulk-tag-${Date.now()}`,
          message: tp('allPagesBulkTagged', res.affected),
          tone: 'success',
        });
      }
    } catch (err) {
      pushToast({
        id: `ap-bulk-tag-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleBulkFavorite = async () => {
    if (selectedIds.size === 0) return;
    const ids = Array.from(selectedIds);
    try {
      const res = await runPagesBulkAction({ action: 'favorite', pageIds: ids });
      if (res) {
        setSelectedIds(new Set());
        pushToast({
          id: `ap-bulk-fav-${Date.now()}`,
          message: tp('allPagesBulkFavorited', res.affected),
          tone: 'success',
        });
      }
    } catch (err) {
      pushToast({
        id: `ap-bulk-fav-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleBulkDeleteConfirm = async () => {
    if (selectedIds.size === 0) return;
    const ids = Array.from(selectedIds);
    setBulkDeleteConfirmOpen(false);
    try {
      const res = await runPagesBulkAction({ action: 'delete', pageIds: ids });
      if (res) {
        setSelectedIds(new Set());
        pushToast({
          id: `ap-bulk-del-${Date.now()}`,
          message: tp('allPagesBulkDeleted', res.affected),
          tone: 'neutral',
        });
      }
    } catch (err) {
      pushToast({
        id: `ap-bulk-del-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const pinnedPageIndices = useMemo(() => {
    if (!focusedPageId) return [];
    const idx = filtered.findIndex((p) => p.id === focusedPageId);
    return idx >= 0 ? [idx] : [];
  }, [filtered, focusedPageId]);

  const virtualPages = useVirtualList(listRef, {
    count: filtered.length,
    getKey: useCallback((idx: number) => filtered[idx]?.id ?? String(idx), [filtered]),
    estimatedItemHeight: 44,
    overscan: 16,
    pinnedIndices: pinnedPageIndices,
  });

  const filterChips: Array<{ id: AllPagesFilter; label: string }> = [
    { id: 'all', label: t('allPagesFilterAll') },
    { id: 'favorites', label: t('allPagesFilterFavorites') },
    { id: 'orphans', label: t('allPagesFilterOrphans') },
    { id: 'encrypted', label: t('allPagesFilterEncrypted') },
    { id: 'with-tasks', label: t('allPagesFilterWithTasks') },
  ];

  return (
    <div className="view-container" data-testid="all-pages-view">
      <div className="view-header">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <h1 className="view-title">{t('navAllPages')}</h1>
          <Badge>{filtered.length}</Badge>
        </div>
        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <Button
            variant="secondary"
            data-testid="allpages-new-folder-btn"
            icon={<FolderPlus size={15} />}
            onClick={() => setFolderModal({ mode: 'create-folder' })}
          >
            {t('treeNewFolder')}
          </Button>
          <Button
            variant="secondary"
            data-testid="allpages-new-from-template-btn"
            icon={<FilePlus2 size={15} />}
            onClick={() => setTemplatePickerOpen(true)}
          >
            {t('lifecycleTemplatesNewFromButton')}
          </Button>
          <Button variant="primary" icon={<Plus size={15} />} onClick={() => void createPage()}>
            {t('newPage')}
          </Button>
        </div>
      </div>

      <div className="ap-controls">
        <input
          ref={searchInputRef}
          type="search"
          className="b-field b-field--page b-field--capsule ap-search"
          data-testid="allpages-search-input"
          placeholder={t('allPagesSearchPlaceholder')}
          aria-label={t('allPagesSearchPlaceholder')}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <div className="ap-sort">
          <select
            className="bases-select"
            data-testid="allpages-sort-select"
            aria-label={t('allPagesSortAria')}
            value={sortBy}
            onChange={(e) => setSortBy(e.target.value as AllPagesSort)}
          >
            <option value="name">{t('allPagesSortName')}</option>
            <option value="modified">{t('allPagesSortModified')}</option>
            <option value="links">{t('allPagesSortLinks')}</option>
            <option value="words">{t('allPagesSortWords')}</option>
          </select>
          <button
            type="button"
            className="rbv-icon-btn"
            data-testid="allpages-sort-direction"
            aria-pressed={!sortAsc}
            aria-label={sortAsc ? t('allPagesSortAscending') : t('allPagesSortDescending')}
            title={sortAsc ? t('allPagesSortAscending') : t('allPagesSortDescending')}
            onClick={() => setSortAsc((v) => !v)}
          >
            {sortAsc ? <ArrowUp size={14} aria-hidden="true" /> : <ArrowDown size={14} aria-hidden="true" />}
          </button>
        </div>
        <Button
          type="button"
          variant={selectMode ? 'primary' : 'secondary'}
          size="sm"
          className="ap-select-toggle"
          data-testid="allpages-select-toggle"
          aria-pressed={selectMode}
          icon={<CheckSquare size={14} aria-hidden="true" />}
          onClick={toggleSelectMode}
        >
          {selectMode ? t('allPagesSelectModeDone') : t('allPagesSelectMode')}
        </Button>
      </div>

      <div
        className="filter-row"
        role="group"
        aria-label={t('allPagesFilterAria')}
      >
        {filterChips.map((chip) => {
          const active = filter === chip.id;
          return (
            <button
              key={chip.id}
              type="button"
              aria-pressed={active}
              aria-label={chip.label}
              className={`b-chip b-chip--interactive${active ? ' b-chip--active' : ''}`}
              data-testid={`allpages-filter-${chip.id}`}
              onClick={() => setFilter(chip.id)}
            >
              <span>{chip.label}</span>
              <span aria-hidden="true" style={{ color: 'var(--brulion-fg-faint)' }}>
                {counts[chip.id]}
              </span>
            </button>
          );
        })}
      </div>

      {filtered.length === 0 ? (
        <div data-testid="allpages-empty">
          <EmptyState message={t('allPagesEmpty')} />
        </div>
      ) : (
        <div
          ref={listRef}
          className="sheet-list ap-list"
          role="listbox"
          aria-multiselectable="true"
          data-selecting={selectMode || selectedIds.size > 0 ? 'true' : 'false'}
        >
          {virtualPages.segments.map((segment) => {
            if (segment.kind === 'spacer') {
              return (
                <div
                  key={segment.key}
                  className="virtual-spacer"
                  role="presentation"
                  aria-hidden="true"
                  style={{ height: `${segment.height}px` }}
                />
              );
            }
            const rows = [];
            for (let idx = segment.start; idx < segment.end; idx += 1) {
              const page = filtered[idx]!;
              const selected = selectedIds.has(page.id);
              const sortMetric =
                sortBy === 'links'
                  ? tp('allPagesMetaLinks', page.linkCount)
                  : sortBy === 'words'
                    ? tp('allPagesMetaWords', page.wordCount)
                    : formatAllPagesTimestamp(page.updatedMs, page.updatedAt);
              rows.push(
                <div
                  key={page.id}
                  role="option"
                  aria-selected={selected}
                  tabIndex={-1}
                  className="sheet-row sheet-row--interactive ap-row"
                  data-virtual-index={virtualPages.virtualized ? idx : undefined}
                  data-testid={`allpages-row-${page.id}`}
                  onFocus={() => setFocusedPageId(page.id)}
                  onBlur={() => setFocusedPageId((prev) => (prev === page.id ? null : prev))}
                  onContextMenu={(event) => openRowMenu(event, page)}
                >
                  <label className="ap-row__check-wrap">
                    <input
                      type="checkbox"
                      className="ap-row__check"
                      data-testid={`allpages-row-check-${page.id}`}
                      aria-label={t('allPagesSelectRow', { title: page.title })}
                      checked={selected}
                      onChange={() => toggleSelect(page.id)}
                    />
                  </label>
                  <button
                    type="button"
                    className="ap-row__main"
                    onClick={() => void openPage(page.id)}
                  >
                    {page.favorite ? (
                      <Star size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                    ) : (
                      <FileText size={16} style={{ color: 'var(--brulion-fg-muted)', flexShrink: 0 }} />
                    )}
                    <span className="ap-row__title">{page.title}</span>
                    {page.folderName ? (
                      <span className="ap-row__folder">{page.folderName}</span>
                    ) : null}
                  </button>
                  <span className="ap-row__meta">
                    <span className="ap-row__badges">
                      {page.encrypted ? <Lock size={13} aria-hidden="true" /> : null}
                      {page.isOrphan ? <Unlink size={13} aria-hidden="true" /> : null}
                    </span>
                    {page.overdueTasks > 0 ? (
                      <Badge kind="danger">{page.overdueTasks}</Badge>
                    ) : page.openTasks > 0 ? (
                      <Badge>{page.openTasks}</Badge>
                    ) : null}
                    <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}>
                      {sortMetric}
                    </span>
                  </span>
                </div>,
              );
            }
            return rows;
          })}
        </div>
      )}

      {selectedIds.size > 0 ? (
        <div
          className="ap-bulk"
          role="toolbar"
          aria-label={t('allPagesBulkAria')}
          data-testid="allpages-bulk-bar"
        >
          <span className="voice-meta" data-testid="allpages-bulk-count">
            {t('allPagesBulkCount', { count: selectedIds.size })}
          </span>

          <div className="ap-bulk__tag-wrap">
            <Button
              ref={bulkTagBtnRef}
              type="button"
              variant="ghost"
              size="sm"
              data-testid="allpages-bulk-tag"
              aria-expanded={bulkTagOpen}
              icon={<Tag size={14} />}
              onClick={() => setBulkTagOpen((v) => !v)}
            >
              {t('allPagesBulkAddTag')}
            </Button>
            <Popover
              open={bulkTagOpen}
              onClose={() => setBulkTagOpen(false)}
              anchor={{ ref: bulkTagBtnRef }}
              triggerRef={bulkTagBtnRef}
              placement="top-start"
              look="m10a"
              className="rbv-popover ap-bulk__tag-popover"
              aria-label={t('allPagesBulkAddTag')}
              testId="allpages-bulk-tag-popover"
            >
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  void handleBulkAddTag();
                }}
              >
                <input
                  type="text"
                  className="b-field"
                  data-testid="allpages-bulk-tag-input"
                  placeholder={t('allPagesBulkTagPlaceholder')}
                  aria-label={t('allPagesBulkTagPlaceholder')}
                  value={bulkTagDraft}
                  onChange={(e) => setBulkTagDraft(e.target.value)}
                />
                <Button type="submit" variant="secondary" size="sm">
                  {t('save')}
                </Button>
              </form>
            </Popover>
          </div>

          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="allpages-bulk-favorite"
            icon={<Star size={14} />}
            onClick={() => void handleBulkFavorite()}
          >
            {t('allPagesBulkFavorite')}
          </Button>

          <Button
            type="button"
            variant="danger"
            size="sm"
            data-testid="allpages-bulk-delete"
            icon={<Trash2 size={14} />}
            onClick={() => setBulkDeleteConfirmOpen(true)}
          >
            {t('allPagesBulkDelete')}
          </Button>

          <button
            type="button"
            className="rbv-icon-btn"
            data-testid="allpages-bulk-clear"
            aria-label={t('allPagesBulkClear')}
            onClick={() => setSelectedIds(new Set())}
          >
            <X size={14} aria-hidden="true" />
          </button>
        </div>
      ) : null}

      <Modal
        open={bulkDeleteConfirmOpen}
        onClose={() => setBulkDeleteConfirmOpen(false)}
        ariaLabel={tp('allPagesBulkDeleteTitle', selectedIds.size)}
      >
        <div className="tg-rename">
          <h2 className="view-title" style={{ margin: 0, fontSize: 'var(--brulion-text-title)' }}>
            {tp('allPagesBulkDeleteTitle', selectedIds.size)}
          </h2>
          <p className="tg-rename__impact">{t('allPagesBulkDeleteBody')}</p>
          <div className="tg-rename__foot">
            <Button
              type="button"
              variant="ghost"
              onClick={() => setBulkDeleteConfirmOpen(false)}
            >
              {t('tagsRenameCancel')}
            </Button>
            <Button
              type="button"
              variant="danger"
              data-testid="allpages-bulk-delete-confirm"
              onClick={() => void handleBulkDeleteConfirm()}
            >
              {t('allPagesBulkDelete')}
            </Button>
          </div>
        </div>
      </Modal>

      <Menu
        open={rowMenu !== null}
        onClose={() => setRowMenu(null)}
        anchor={rowMenu ? { x: rowMenu.x, y: rowMenu.y } : null}
        returnFocusTo={rowMenu?.returnFocusTo ?? null}
        closeOnWindowChange
        phone="popover"
        aria-label={rowMenu ? t('treeCtxPageMenuAria', { title: rowMenu.title }) : ''}
        entries={rowMenuEntries}
        itemTestIdPrefix="allpages-ctx-"
        className="tree-ctx-menu"
        testId="allpages-context-menu"
        qaName="allpages-context-menu"
      />
    </div>
  );
}
