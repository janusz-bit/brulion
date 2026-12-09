import { Bookmark, ChevronsDownUp, ChevronsUpDown, Dices, Fingerprint, FolderPlus, Trash2 } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Badge, BrulionIcon, Button, Kbd, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { BookmarkItemDto, TreeFolder, TreePageRef } from '@/rpc';
import { useAppStore } from '@/store/appStore';

type TreeSortMode = 'name-asc' | 'name-desc' | 'modified-desc';

export function PageTree() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const vaultName = useAppStore((s) => s.vaultName);
  const tree = useAppStore((s) => s.tree);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const activePageId = useAppStore((s) => s.activePageId);
  const activePage = useAppStore((s) => s.activePage);
  const agentThreads = useAppStore((s) => s.agentThreads);
  const createPage = useAppStore((s) => s.createPage);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const runSearch = useAppStore((s) => s.runSearch);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const setSwitcherOpen = useAppStore((s) => s.setSwitcherOpen);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const setTemplatePickerOpen = useAppStore((s) => s.setTemplatePickerOpen);
  const uiLayout = useAppStore((s) => s.uiLayout);
  const isSidebarSectionVisible = (sectionId: string): boolean => {
    const found = uiLayout?.sidebarSections?.find((s) => s.id === sectionId);
    return found ? found.visible : true;
  };

  const [collapsedFolders, setCollapsedFolders] = useState<Record<string, boolean>>({
    'folder-journals': true,
  });
  const [sortMode, setSortMode] = useState<TreeSortMode>('name-asc');
  const [bookmarksOpen, setBookmarksOpen] = useState(true);
  const [bookmarks, setBookmarks] = useState<BookmarkItemDto[]>([]);

  useEffect(() => {
    if (!client) return;
    let cancelled = false;
    void client
      .call('bookmarks.list', {})
      .then((res) => {
        if (!cancelled) setBookmarks(res.items);
      })
      .catch(() => {
        // Ignore if transport doesn't have bookmarks yet.
      });
    return () => {
      cancelled = true;
    };
  }, [client, vaultName]);

  const persistBookmarks = async (next: BookmarkItemDto[]) => {
    setBookmarks(next);
    if (!client) return;
    try {
      const saved = await client.call('bookmarks.save', { items: next });
      setBookmarks(saved.items);
    } catch (err) {
      pushToast({ id: `bm-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleBookmarkCurrent = () => {
    if (!activePage) return;
    if (bookmarks.some((b) => b.kind === 'file' && b.path === activePage.id)) return;
    const item: BookmarkItemDto = {
      id: `bm-${Date.now()}`,
      kind: 'file',
      title: activePage.title,
      path: activePage.id,
    };
    void persistBookmarks([...bookmarks, item]);
  };

  const handleAddBookmarkGroup = () => {
    const group: BookmarkItemDto = {
      id: `bmg-${Date.now()}`,
      kind: 'group',
      title: `${t('bookmarksAddGroup')} ${bookmarks.filter((b) => b.kind === 'group').length + 1}`,
      items: [],
    };
    void persistBookmarks([...bookmarks, group]);
  };

  const handleRemoveBookmark = (id: string) => {
    const prune = (items: BookmarkItemDto[]): BookmarkItemDto[] =>
      items
        .filter((item) => item.id !== id)
        .map((item) => (item.items ? { ...item, items: prune(item.items) } : item));
    void persistBookmarks(prune(bookmarks));
  };

  const handleCreateUniqueNote = async () => {
    if (!client) return;
    try {
      const created = await client.call('page.createUnique', {});
      await refreshCoreData();
      await openPage(created.id);
    } catch (err) {
      pushToast({ id: `uniq-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleRandomNote = async () => {
    if (!client) return;
    try {
      const res = await client.call('page.random', {});
      if (res.pageId) {
        await openPage(res.pageId);
      }
    } catch (err) {
      pushToast({ id: `rand-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const toggleFolder = (folderId: string) => {
    setCollapsedFolders((prev) => ({ ...prev, [folderId]: !prev[folderId] }));
  };

  const allCollapsed = useMemo(() => {
    if (!tree || tree.folders.length === 0) return false;
    return tree.folders.every((f) => Boolean(collapsedFolders[f.id]));
  }, [tree, collapsedFolders]);

  const toggleAllFolders = () => {
    if (!tree) return;
    const nextState = !allCollapsed;
    const map: Record<string, boolean> = {};
    for (const folder of tree.folders) {
      map[folder.id] = nextState;
    }
    setCollapsedFolders(map);
  };

  const localizeFolder = (folder: TreeFolder) => {
    if (folder.systemKind === 'journals') return t('folderJournals');
    if (folder.systemKind === 'templates') return t('folderTemplates');
    return folder.name;
  };

  const sortedFolders = useMemo(() => {
    if (!tree) return [];
    const sortPages = (pages: TreePageRef[]) => {
      const copy = [...pages];
      if (sortMode === 'name-asc') {
        copy.sort((a, b) => a.title.localeCompare(b.title));
      } else if (sortMode === 'name-desc') {
        copy.sort((a, b) => b.title.localeCompare(a.title));
      } else {
        copy.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
      }
      return copy;
    };
    return tree.folders.map((folder) => ({
      ...folder,
      pages: sortPages(folder.pages),
    }));
  }, [tree, sortMode]);

  const renderPageRow = (page: TreePageRef) => {
    const active = activeDestination === 'page' && activePageId === page.id;
    return (
      <button
        key={page.id}
        type="button"
        className={`shell-tree__row ${active ? 'shell-tree__row--active' : ''}`.trim()}
        onClick={() => void openPage(page.id)}
      >
        {page.encrypted ? (
          <BrulionIcon
            name="lock"
            size={14}
            strokeWidth={1.85}
            style={{ flexShrink: 0, color: 'var(--brulion-accent)' }}
            aria-label={t('encTreeEncryptedAria')}
          />
        ) : (
          <BrulionIcon name="file-text" size={15} strokeWidth={1.85} style={{ flexShrink: 0 }} />
        )}
        <span className="shell-tree__row-title">{page.title}</span>
        {page.overdueTasks > 0 ? (
          <Badge kind="danger">{page.overdueTasks}</Badge>
        ) : page.openTasks > 0 ? (
          <Badge kind="neutral">{page.openTasks}</Badge>
        ) : null}
      </button>
    );
  };

  const renderBookmarkItem = (item: BookmarkItemDto, depth = 0) => (
    <div key={item.id} style={{ paddingLeft: depth * 10 }}>
      <div className="shell-tree__bookmark-row">
        <button
          type="button"
          className="shell-tree__row"
          onClick={() => {
            if (item.kind === 'search' && item.query) {
              void navigate({ destination: 'search' });
              void runSearch(item.query);
            } else if (item.path) {
              void openPage(item.path);
            }
          }}
        >
          <Bookmark size={13} style={{ flexShrink: 0, color: 'var(--brulion-accent)' }} />
          <span className="shell-tree__row-title">{item.title}</span>
        </button>
        <button
          type="button"
          className="shell-tree__bookmark-del"
          aria-label={t('delete')}
          onClick={() => handleRemoveBookmark(item.id)}
        >
          <Trash2 size={12} />
        </button>
      </div>
      {item.items?.map((child) => renderBookmarkItem(child, depth + 1))}
    </div>
  );

  const liveAgents = agentThreads.filter((th) => th.state === 'waiting' || th.state === 'working');

  return (
    <aside className="shell-tree" aria-label={t('pages')} data-testid="page-tree">
      <div className="shell-tree__head">
        <button
          type="button"
          className="shell-tree__vault shell-tree__vault-btn"
          data-testid="pagetree-vault-btn"
          aria-label={t('vaultSwitcherOpenAria')}
          title={t('vaultSwitcherOpenAria')}
          onClick={() => setVaultSwitcherOpen(true)}
        >
          <span className="shell-tree__vault-name">{vaultName}</span>
          <BrulionIcon name="chevrons-up-down" size={14} className="shell-tree__vault-chevron" />
        </button>
        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 2 }}>
          <Button
            variant="icon"
            data-testid="pagetree-unique-note-btn"
            aria-label={t('uniqueNoteBtn')}
            title={t('uniqueNoteBtn')}
            onClick={() => void handleCreateUniqueNote()}
            icon={<Fingerprint size={14} />}
          />
          <Button
            variant="icon"
            data-testid="pagetree-random-note-btn"
            aria-label={t('randomNoteBtn')}
            title={t('randomNoteBtn')}
            onClick={() => void handleRandomNote()}
            icon={<Dices size={14} />}
          />
          <Button
            variant="icon"
            data-testid="pagetree-new-from-template-btn"
            aria-label={t('lifecycleTemplatesNewFromButton')}
            title={t('lifecycleTemplatesNewFromButton')}
            onClick={() => setTemplatePickerOpen(true)}
            icon={<BrulionIcon name="pencil" size={15} strokeWidth={1.85} />}
          />
          <Button
            variant="icon"
            aria-label={t('newPage')}
            title={`${t('newPage')} (Ctrl+N)`}
            onClick={() => void createPage()}
            icon={<BrulionIcon name="plus" size={16} strokeWidth={2} />}
          />
        </div>
      </div>

      <div className="shell-tree__search">
        <button
          type="button"
          className="shell-tree__search-btn"
          onClick={() => setSwitcherOpen(true)}
        >
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
            <BrulionIcon name="search" size={14} />
            <span>{t('quickOpen')}</span>
          </span>
          <Kbd>Ctrl+O</Kbd>
        </button>
      </div>

      <div className="shell-tree__scroll">
        <div className="shell-tree__section" data-testid="pagetree-bookmarks">
          <div className="shell-tree__section-head">
            <button
              type="button"
              className="shell-tree__section-title shell-tree__section-toggle"
              onClick={() => setBookmarksOpen((v) => !v)}
            >
              {t('bookmarksTitle')} ({bookmarks.length})
            </button>
            <div className="shell-tree__section-actions">
              {activePage ? (
                <button
                  type="button"
                  className="shell-tree__mini-btn"
                  data-testid="bookmarks-add-current-btn"
                  title={t('bookmarksAddCurrent')}
                  aria-label={t('bookmarksAddCurrent')}
                  onClick={handleBookmarkCurrent}
                >
                  <Bookmark size={12} />
                </button>
              ) : null}
              <button
                type="button"
                className="shell-tree__mini-btn"
                data-testid="bookmarks-add-group-btn"
                title={t('bookmarksAddGroup')}
                aria-label={t('bookmarksAddGroup')}
                onClick={handleAddBookmarkGroup}
              >
                <FolderPlus size={12} />
              </button>
            </div>
          </div>
          {bookmarksOpen ? (
            bookmarks.length === 0 ? (
              <div className="shell-tree__empty-hint">{t('bookmarksEmpty')}</div>
            ) : (
              bookmarks.map((item) => renderBookmarkItem(item))
            )
          ) : null}
        </div>

        {isSidebarSectionVisible('favorites') && tree && tree.favorites.length > 0 ? (
          <div className="shell-tree__section">
            <div className="shell-tree__section-title">{t('favorites')}</div>
            {tree.favorites.map((page) => {
              const active = activeDestination === 'page' && activePageId === page.id;
              return (
                <button
                  key={`fav-${page.id}`}
                  type="button"
                  className={`shell-tree__row ${active ? 'shell-tree__row--active' : ''}`.trim()}
                  onClick={() => void openPage(page.id)}
                >
                  <BrulionIcon name="star" size={14} strokeWidth={1.85} style={{ flexShrink: 0 }} />
                  <span className="shell-tree__row-title">{page.title}</span>
                  {page.encrypted ? (
                    <BrulionIcon
                      name="lock"
                      size={12}
                      strokeWidth={1.85}
                      style={{ flexShrink: 0, color: 'var(--brulion-accent)' }}
                      aria-label={t('encTreeEncryptedAria')}
                    />
                  ) : null}
                </button>
              );
            })}
          </div>
        ) : null}

        {isSidebarSectionVisible('recent') && tree && tree.recent.length > 0 ? (
          <div className="shell-tree__section">
            <div className="shell-tree__section-title">{t('recent')}</div>
            {tree.recent.slice(0, 3).map(renderPageRow)}
          </div>
        ) : null}

        {isSidebarSectionVisible('pages') && tree ? (
          <div className="shell-tree__section">
            <div className="shell-tree__section-head">
              <div className="shell-tree__section-title">{t('pages')}</div>
              <div className="shell-tree__section-actions">
                <select
                  className="shell-tree__sort-select"
                  aria-label={t('searchSortNameAsc')}
                  data-testid="pagetree-sort-select"
                  value={sortMode}
                  onChange={(e) => setSortMode(e.target.value as TreeSortMode)}
                >
                  <option value="name-asc">{t('searchSortNameAsc')}</option>
                  <option value="name-desc">{t('searchSortNameDesc')}</option>
                  <option value="modified-desc">{t('searchSortModifiedDesc')}</option>
                </select>
                <button
                  type="button"
                  className="shell-tree__mini-btn"
                  data-testid="pagetree-collapse-all-btn"
                  aria-label={allCollapsed ? 'Expand all' : 'Collapse all'}
                  onClick={toggleAllFolders}
                >
                  {allCollapsed ? <ChevronsUpDown size={12} /> : <ChevronsDownUp size={12} />}
                </button>
              </div>
            </div>
            {sortedFolders.map((folder) => {
              const isCollapsed = Boolean(collapsedFolders[folder.id]);
              const displayName = localizeFolder(folder);
              const segments = displayName.split('/').filter(Boolean);
              const nestDepth = Math.max(0, segments.length - 1);
              const leafLabel = segments.length > 1 ? segments[segments.length - 1] : displayName;
              return (
                <div key={folder.id} style={{ paddingLeft: nestDepth * 10 }}>
                  <button
                    type="button"
                    className="shell-tree__folder-head"
                    aria-expanded={!isCollapsed}
                    title={displayName}
                    onClick={() => toggleFolder(folder.id)}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                      {isCollapsed ? (
                        <BrulionIcon name="chevron-right-bold" size={13} />
                      ) : (
                        <BrulionIcon name="chevron-down" size={14} />
                      )}
                      {isCollapsed ? (
                        <BrulionIcon name="folder" size={14} strokeWidth={1.85} />
                      ) : (
                        <BrulionIcon name="folder-open" size={14} strokeWidth={1.85} />
                      )}
                      <span>{leafLabel}</span>
                    </span>
                    <span className="voice-meta">{folder.pageCount}</span>
                  </button>
                  {!isCollapsed ? (
                    <div style={{ paddingLeft: 10 }}>{folder.pages.map(renderPageRow)}</div>
                  ) : null}
                </div>
              );
            })}
          </div>
        ) : null}
      </div>

      {liveAgents.length > 0 ? (
        <div className="shell-tree__agents">
          <div className="shell-tree__section-title">{t('agentsSection')}</div>
          {liveAgents.map((thread) => (
            <button
              key={thread.id}
              type="button"
              className="shell-tree__agent-row"
              onClick={() => void navigate({ destination: 'agents', threadId: thread.id })}
            >
              <span style={{ color: 'var(--brulion-agent)', display: 'inline-flex' }}>
                {thread.state === 'working' ? (
                  <Spinner size={13} />
                ) : (
                  <BrulionIcon name="sparkles" size={15} />
                )}
              </span>
              <span className="shell-tree__row-title" style={{ fontSize: 13 }}>
                {thread.title}
              </span>
              {thread.state === 'waiting' ? (
                <Badge kind="agent">{t('agentsWaitingChip')}</Badge>
              ) : null}
            </button>
          ))}
        </div>
      ) : null}
    </aside>
  );
}
