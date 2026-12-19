import {
  Bookmark,
  ChevronsDownUp,
  ChevronsUpDown,
  Dices,
  FilePlus2,
  Fingerprint,
  FolderInput,
  FolderPlus,
  Link2,
  PencilLine,
  Trash2,
} from 'lucide-react';
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from 'react';
import { createPortal } from 'react-dom';
import { Badge, BrulionIcon, Button, Kbd, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { BookmarkItemDto, TreeFolder, TreePageRef } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { requestPageTitleFocus } from '@/views/PageView';
import { recordQaMenu } from './qaCoverage';

type TreeSortMode = 'name-asc' | 'name-desc' | 'modified-desc';

type TreeMenuTarget =
  | { kind: 'page'; page: TreePageRef; x: number; y: number }
  | { kind: 'folder'; folder: TreeFolder; x: number; y: number };

interface TreeMenuEntry {
  id: string;
  label: string;
  icon: ReactNode;
  danger?: boolean;
  /** Keeps the menu open after the click (the first click of a two-step action). */
  keepOpen?: boolean;
  run: () => void;
}

const MENU_EDGE_GAP = 8;

/** The right-click menu of a page or folder row: a popover at the pointer, kept inside the window. */
function TreeContextMenu({
  x,
  y,
  ariaLabel,
  entries,
  onClose,
}: {
  x: number;
  y: number;
  ariaLabel: string;
  entries: TreeMenuEntry[];
  onClose: () => void;
}) {
  const menuRef = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: x, top: y });

  useLayoutEffect(() => {
    const menu = menuRef.current;
    if (!menu) return;
    const rect = menu.getBoundingClientRect();
    const maxLeft = Math.max(MENU_EDGE_GAP, window.innerWidth - rect.width - MENU_EDGE_GAP);
    const maxTop = Math.max(MENU_EDGE_GAP, window.innerHeight - rect.height - MENU_EDGE_GAP);
    setPos({
      left: Math.min(Math.max(MENU_EDGE_GAP, x), maxLeft),
      top: Math.min(Math.max(MENU_EDGE_GAP, y), maxTop),
    });
    menu.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
  }, [x, y]);

  useEffect(() => {
    recordQaMenu('pagetree-context-menu');
    const onPointerDown = (event: MouseEvent | TouchEvent) => {
      if (menuRef.current && event.target instanceof Node && menuRef.current.contains(event.target)) {
        return;
      }
      onClose();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener('mousedown', onPointerDown, true);
    window.addEventListener('touchstart', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown, true);
    window.addEventListener('resize', onClose);
    window.addEventListener('blur', onClose);
    return () => {
      window.removeEventListener('mousedown', onPointerDown, true);
      window.removeEventListener('touchstart', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown, true);
      window.removeEventListener('resize', onClose);
      window.removeEventListener('blur', onClose);
    };
  }, [onClose]);

  const onMenuKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const keys = ['ArrowDown', 'ArrowUp', 'Home', 'End'];
    if (!keys.includes(event.key)) return;
    const items = Array.from(
      menuRef.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [],
    );
    if (items.length === 0) return;
    event.preventDefault();
    const index = items.indexOf(document.activeElement as HTMLElement);
    let next = index;
    if (event.key === 'ArrowDown') next = (index + 1) % items.length;
    else if (event.key === 'ArrowUp') next = (index - 1 + items.length) % items.length;
    else if (event.key === 'Home') next = 0;
    else next = items.length - 1;
    items[next]?.focus();
  };

  return createPortal(
    <div
      ref={menuRef}
      className="eo-popover tree-ctx-menu"
      role="menu"
      aria-label={ariaLabel}
      data-testid="pagetree-context-menu"
      style={{ left: pos.left, top: pos.top }}
      onKeyDown={onMenuKeyDown}
      onContextMenu={(event) => event.preventDefault()}
    >
      {entries.map((entry) => (
        <button
          key={entry.id}
          type="button"
          role="menuitem"
          data-testid={`pagetree-ctx-${entry.id}`}
          className={`eo-menu__item ${entry.danger ? 'eo-menu__item--danger' : ''}`.trim()}
          onClick={() => {
            entry.run();
            if (!entry.keepOpen) onClose();
          }}
        >
          <span className="eo-menu__icon" aria-hidden="true">
            {entry.icon}
          </span>
          <span className="eo-menu__text">{entry.label}</span>
        </button>
      ))}
    </div>,
    document.body,
  );
}

export function PageTree() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const vaultName = useAppStore((s) => s.vaultName);
  const tree = useAppStore((s) => s.tree);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const activePageId = useAppStore((s) => s.activePageId);
  const activePage = useAppStore((s) => s.activePage);
  const agentThreads = useAppStore((s) => s.agentThreads);
  const createPage = useAppStore((s) => s.createPage);
  const openPage = useAppStore((s) => s.openPage);
  const pushToSidebarStack = useAppStore((s) => s.pushToSidebarStack);
  const openInSplitPane = useAppStore((s) => s.openInSplitPane);
  const navigate = useAppStore((s) => s.navigate);
  const runSearch = useAppStore((s) => s.runSearch);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const setSwitcherOpen = useAppStore((s) => s.setSwitcherOpen);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const setTemplatePickerOpen = useAppStore((s) => s.setTemplatePickerOpen);
  const setFolderModal = useAppStore((s) => s.setFolderModal);
  const deletePage = useAppStore((s) => s.deletePage);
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
  const [menuTarget, setMenuTarget] = useState<TreeMenuTarget | null>(null);
  const [deleteArmed, setDeleteArmed] = useState(false);

  const closeMenu = useMemo(
    () => () => {
      setMenuTarget(null);
      setDeleteArmed(false);
    },
    [],
  );

  const openPageMenu = (event: ReactMouseEvent, page: TreePageRef) => {
    event.preventDefault();
    setDeleteArmed(false);
    setMenuTarget({ kind: 'page', page, x: event.clientX, y: event.clientY });
  };

  const openFolderMenu = (event: ReactMouseEvent, folder: TreeFolder) => {
    // Journal pages are made by the journal itself, so that folder keeps the browser's menu.
    if (folder.systemKind === 'journals') return;
    event.preventDefault();
    setDeleteArmed(false);
    setMenuTarget({ kind: 'folder', folder, x: event.clientX, y: event.clientY });
  };

  const handleRenamePage = async (page: TreePageRef) => {
    await openPage(page.id);
    requestPageTitleFocus(page.id);
  };

  const handleCopyPageLink = async (page: TreePageRef) => {
    const link = `[[${page.title}]]`;
    try {
      await navigator.clipboard.writeText(link);
      pushToast({
        id: `tree-link-${Date.now()}`,
        message: t('treeCtxLinkCopied', { link }),
        tone: 'success',
      });
    } catch (err) {
      pushToast({ id: `tree-link-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleDeletePage = async (page: TreePageRef) => {
    try {
      await deletePage(page.id);
      pushToast({
        id: `tree-del-${Date.now()}`,
        message: t('treeCtxDeleted', { title: page.title }),
        tone: 'neutral',
      });
    } catch (err) {
      pushToast({ id: `tree-del-err-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const menuEntries: TreeMenuEntry[] = !menuTarget
    ? []
    : menuTarget.kind === 'page'
      ? [
          {
            id: 'rename',
            label: t('treeCtxRename'),
            icon: <PencilLine size={15} />,
            run: () => void handleRenamePage(menuTarget.page),
          },
          {
            id: 'move',
            label: t('treeCtxMoveTo'),
            icon: <FolderInput size={15} />,
            run: () => setFolderModal({ mode: 'move-page', pageId: menuTarget.page.id }),
          },
          {
            id: 'new-folder',
            label: t('treeCtxNewFolder'),
            icon: <FolderPlus size={15} />,
            run: () =>
              setFolderModal({ mode: 'create-folder', parentFolderId: menuTarget.page.folderId }),
          },
          {
            id: 'copy-link',
            label: t('treeCtxCopyLink'),
            icon: <Link2 size={15} />,
            run: () => void handleCopyPageLink(menuTarget.page),
          },
          {
            id: 'delete',
            label: deleteArmed ? t('treeCtxDeleteConfirm') : t('delete'),
            icon: <Trash2 size={15} />,
            danger: true,
            keepOpen: !deleteArmed,
            run: () => {
              if (deleteArmed) void handleDeletePage(menuTarget.page);
              else setDeleteArmed(true);
            },
          },
        ]
      : [
          {
            id: 'new-page',
            label: t('treeCtxNewPageInFolder'),
            icon: <FilePlus2 size={15} />,
            run: () => {
              void createPage(undefined, menuTarget.folder.id).catch((err: unknown) =>
                pushToast({ id: `tree-new-err-${Date.now()}`, message: String(err), tone: 'danger' }),
              );
            },
          },
          {
            id: 'new-subfolder',
            label: t('treeCtxNewSubfolder'),
            icon: <FolderPlus size={15} />,
            run: () =>
              setFolderModal({ mode: 'create-folder', parentFolderId: menuTarget.folder.id }),
          },
        ];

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
  }, [client, vaultPath]);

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

  const handlePageRowClick = (event: ReactMouseEvent, pageId: string) => {
    if (event.shiftKey) {
      event.preventDefault();
      void pushToSidebarStack(pageId);
      return;
    }
    if (event.altKey) {
      event.preventDefault();
      void openInSplitPane(pageId);
      return;
    }
    void openPage(pageId);
  };

  const renderPageRow = (page: TreePageRef) => {
    const active = activeDestination === 'page' && activePageId === page.id;
    return (
      <button
        key={page.id}
        type="button"
        className={`shell-tree__row ${active ? 'shell-tree__row--active' : ''}`.trim()}
        onClick={(event) => handlePageRowClick(event, page.id)}
        onContextMenu={(event) => openPageMenu(event, page)}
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
          onClick={(event) => {
            if (item.kind === 'search' && item.query) {
              void navigate({ destination: 'search' });
              void runSearch(item.query);
            } else if (item.path) {
              handlePageRowClick(event, item.path);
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
        <div className="shell-tree__head-actions">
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
                  onClick={(event) => handlePageRowClick(event, page.id)}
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
                  data-testid="pagetree-new-folder-btn"
                  title={t('treeNewFolder')}
                  aria-label={t('treeNewFolder')}
                  onClick={() => setFolderModal({ mode: 'create-folder' })}
                >
                  <FolderPlus size={12} />
                </button>
                <button
                  type="button"
                  className="shell-tree__mini-btn"
                  data-testid="pagetree-collapse-all-btn"
                  title={allCollapsed ? t('tagsTreeExpandAll') : t('tagsTreeCollapseAll')}
                  aria-label={allCollapsed ? t('tagsTreeExpandAll') : t('tagsTreeCollapseAll')}
                  onClick={toggleAllFolders}
                >
                  {allCollapsed ? <ChevronsUpDown size={12} /> : <ChevronsDownUp size={12} />}
                </button>
              </div>
            </div>
            {(() => {
              const collapsedPaths = new Set<string>();
              for (const f of sortedFolders) {
                if (collapsedFolders[f.id]) {
                  const normalized = f.name.replace(/\\/g, '/').replace(/^\/+|\/+$/g, '');
                  if (normalized) collapsedPaths.add(normalized);
                }
              }
              return sortedFolders.map((folder) => {
                const normalizedPath = folder.name.replace(/\\/g, '/').replace(/^\/+|\/+$/g, '');
                const rawSegments = normalizedPath.split('/').filter(Boolean);
                for (let i = 1; i < rawSegments.length; i += 1) {
                  if (collapsedPaths.has(rawSegments.slice(0, i).join('/'))) {
                    return null;
                  }
                }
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
                      onContextMenu={(event) => openFolderMenu(event, folder)}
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
              });
            })()}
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

      {menuTarget ? (
        <TreeContextMenu
          x={menuTarget.x}
          y={menuTarget.y}
          ariaLabel={
            menuTarget.kind === 'page'
              ? t('treeCtxPageMenuAria', { title: menuTarget.page.title })
              : t('treeCtxFolderMenuAria', { name: localizeFolder(menuTarget.folder) })
          }
          entries={menuEntries}
          onClose={closeMenu}
        />
      ) : null}
    </aside>
  );
}
