import {
  Bookmark,
  ChevronsDownUp,
  ChevronsUpDown,
  Copy,
  Dices,
  ExternalLink,
  FilePlus2,
  Fingerprint,
  FolderInput,
  FolderOpen,
  FolderPlus,
  Link2,
  PencilLine,
  Trash2,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from 'react';
import {
  Badge,
  BrulionIcon,
  Button,
  Kbd,
  Menu,
  Spinner,
  type MenuEntry,
  type MenuItemEntry,
} from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  diagLogEvent,
  isDesktopTauri,
  normalizeRpcError,
  type BookmarkItemDto,
  type TreeFolder,
  type TreePageRef,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import { requestPageTitleFocus } from '@/views/PageView';
import {
  buildFolderTree,
  collectFolderIds,
  findAncestorFolderIds,
  isFolderNodeExpanded,
  toggleFolderExpanded,
  type FolderExpansionDefaults,
  type FolderTreeNode,
  type TreeSortMode,
} from './folderTree';
import { copyPageLink } from './pageActions';
import { ReadAgainButton } from './ReadAgainButton';
import {
  contributionMenuEntries,
  treeFolderPath,
  useContributionRunner,
  useSlotItems,
} from './ShellContributionItems';
import {
  copyRelativePathWithToast,
  openVaultFileWithToast,
  revealVaultPathWithToast,
} from './uiPaletteActions';

const DESKTOP_EXPANSION_DEFAULTS: FolderExpansionDefaults = {
  defaultExpandSystemPages: true,
  defaultExpandTopLevelUserFolders: true,
  defaultExpandTemplates: false,
};

type TreeMenuTarget =
  | { kind: 'page'; page: TreePageRef; x: number; y: number; returnFocusTo: HTMLElement | null }
  | { kind: 'folder'; folder: TreeFolder; x: number; y: number; returnFocusTo: HTMLElement | null };

type BookmarksState =
  | { status: 'loading'; items: BookmarkItemDto[] }
  | { status: 'ready'; items: BookmarkItemDto[] }
  | { status: 'error'; items: BookmarkItemDto[]; message: string; code?: string };

export function PageTree() {
  const { t } = useI18n();
  const language = useAppStore((s) => s.language);
  const platform = useAppStore((s) => s.platform);
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const vaultName = useAppStore((s) => s.vaultName);
  const lockLocked = useAppStore((s) => s.lockStatus.locked);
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

  const [folderExpanded, setFolderExpanded] = useState<Record<string, boolean>>({});
  const [sortMode, setSortMode] = useState<TreeSortMode>('name-asc');
  const [bookmarksOpen, setBookmarksOpen] = useState(true);
  const [bookmarksState, setBookmarksState] = useState<BookmarksState>({
    status: 'loading',
    items: [],
  });
  const [bookmarksSaving, setBookmarksSaving] = useState(false);
  const [menuTarget, setMenuTarget] = useState<TreeMenuTarget | null>(null);
  const [deleteArmed, setDeleteArmed] = useState(false);
  const folderMenuItems = useSlotItems('folderMenu');
  const { run: runContribution } = useContributionRunner();

  const bookmarks = bookmarksState.items;
  const bookmarksGuard = useLatestWins();
  const bookmarksToggleRef = useRef<HTMLButtonElement | null>(null);
  const bookmarksBaseRef = useRef<BookmarkItemDto[] | null>(null);
  const bookmarksProblemRef = useRef<string | null>(null);
  const bookmarksSavingRef = useRef(false);
  const bookmarksPendingReloadRef = useRef(false);
  const bookmarksVaultTokenRef = useRef(0);
  const canMutateBookmarks = bookmarksState.status === 'ready' && !bookmarksSaving && !lockLocked;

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
    setMenuTarget({
      kind: 'page',
      page,
      x: event.clientX,
      y: event.clientY,
      returnFocusTo: event.currentTarget instanceof HTMLElement ? event.currentTarget : null,
    });
  };

  const openFolderMenu = (event: ReactMouseEvent, folder: TreeFolder) => {
    // Journal pages are made by the journal itself, so that folder keeps the browser's menu.
    if (folder.systemKind === 'journals') return;
    event.preventDefault();
    setDeleteArmed(false);
    setMenuTarget({
      kind: 'folder',
      folder,
      x: event.clientX,
      y: event.clientY,
      returnFocusTo: event.currentTarget instanceof HTMLElement ? event.currentTarget : null,
    });
  };

  const handleRenamePage = async (page: TreePageRef) => {
    await openPage(page.id);
    requestPageTitleFocus(page.id);
  };

  const handleCopyPageLink = (page: TreePageRef) => copyPageLink(page, { t, pushToast });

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

  const desktopOs = isDesktopTauri(platform);
  const ownMenuEntries: MenuItemEntry[] = !menuTarget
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
            id: 'copy-path',
            label: t('acpSecretCopyPathBtn'),
            icon: <Copy size={15} />,
            run: () => void copyRelativePathWithToast(menuTarget.page.id),
          },
          ...(desktopOs
            ? [
                {
                  id: 'reveal-in-folder',
                  label: t('mediaImageReveal'),
                  icon: <FolderOpen size={15} />,
                  run: () => void revealVaultPathWithToast(menuTarget.page.id),
                },
                {
                  id: 'open-external',
                  label: t('osOpenInDefaultApp'),
                  icon: <ExternalLink size={15} />,
                  run: () => void openVaultFileWithToast(menuTarget.page.id),
                },
              ]
            : []),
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
              const targetFolderId = menuTarget.folder.id;
              setFolderExpanded((prev) => ({ ...prev, [targetFolderId]: true }));
              void createPage(undefined, targetFolderId).catch((err: unknown) =>
                pushToast({ id: `tree-new-err-${Date.now()}`, message: String(err), tone: 'danger' }),
              );
            },
          },
          {
            id: 'new-subfolder',
            label: t('treeCtxNewSubfolder'),
            icon: <FolderPlus size={15} />,
            run: () => {
              const targetFolderId = menuTarget.folder.id;
              setFolderExpanded((prev) => ({ ...prev, [targetFolderId]: true }));
              setFolderModal({ mode: 'create-folder', parentFolderId: targetFolderId });
            },
          },
          ...(treeFolderPath(menuTarget.folder)
            ? [
                {
                  id: 'copy-path',
                  label: t('acpSecretCopyPathBtn'),
                  icon: <Copy size={15} />,
                  run: () => void copyRelativePathWithToast(treeFolderPath(menuTarget.folder)),
                },
              ]
            : []),
          ...(desktopOs
            ? [
                {
                  id: 'reveal-in-folder',
                  label: treeFolderPath(menuTarget.folder)
                    ? t('mediaImageReveal')
                    : t('osOpenNotebookFolder'),
                  icon: <FolderOpen size={15} />,
                  run: () => void revealVaultPathWithToast(treeFolderPath(menuTarget.folder)),
                },
              ]
            : []),
        ];

  // The extensions' items: a command gets the row (`ctx.path`, and `ctx.folder` or `ctx.page`).
  const menuEntries: MenuEntry[] = !menuTarget
    ? []
    : [
        ...ownMenuEntries,
        ...contributionMenuEntries(folderMenuItems, t('extSlotMenuGroup'), (item) => {
          void runContribution(
            item,
            menuTarget.kind === 'page'
              ? { path: menuTarget.page.id, folder: false }
              : { path: treeFolderPath(menuTarget.folder), folder: true },
          );
        }),
      ];

  const loadBookmarks = useCallback(
    async (options?: { reset?: boolean }) => {
      if (!client || lockLocked) {
        bookmarksGuard.invalidate();
        bookmarksBaseRef.current = null;
        bookmarksProblemRef.current = null;
        setBookmarksState({ status: 'loading', items: [] });
        return;
      }
      const ticket = bookmarksGuard.begin();
      const expectedToken = bookmarksVaultTokenRef.current;
      if (options?.reset) {
        bookmarksBaseRef.current = null;
        bookmarksProblemRef.current = null;
        setBookmarksState({ status: 'loading', items: [] });
      }
      try {
        const res = await client.call('bookmarks.list', {});
        if (!ticket.isCurrent() || bookmarksVaultTokenRef.current !== expectedToken) return;
        bookmarksBaseRef.current = res.items;
        bookmarksProblemRef.current = null;
        setBookmarksState({ status: 'ready', items: res.items });
      } catch (rawErr) {
        if (!ticket.isCurrent() || bookmarksVaultTokenRef.current !== expectedToken) return;
        const err = normalizeRpcError(rawErr);
        if (err.code === 'locked') {
          bookmarksBaseRef.current = null;
          bookmarksProblemRef.current = null;
          setBookmarksState({ status: 'loading', items: [] });
          return;
        }
        bookmarksBaseRef.current = null;
        bookmarksProblemRef.current = err.message;
        setBookmarksState({ status: 'error', items: [], message: err.message, code: err.code });
        void diagLogEvent(
          'bookmarks',
          'warning',
          `bookmarks.list failed (${err.code ?? 'unknown'}): ${err.message}`,
        );
      }
    },
    [client, lockLocked, bookmarksGuard],
  );

  useEffect(() => {
    bookmarksVaultTokenRef.current += 1;
    bookmarksPendingReloadRef.current = false;
    bookmarksSavingRef.current = false;
    setBookmarksSaving(false);
    void loadBookmarks({ reset: true });
    return () => {
      bookmarksVaultTokenRef.current += 1;
      bookmarksGuard.invalidate();
    };
  }, [client, vaultPath, lockLocked, loadBookmarks, bookmarksGuard]);

  useEffect(() => {
    if (!client || typeof client.on !== 'function' || lockLocked) return;
    return client.on('vault.changed', (event) => {
      if (event.vaultPath && vaultPath && event.vaultPath !== vaultPath) return;
      if (event.reason !== 'opened' && event.reason !== 'created' && event.reason !== 'pages') {
        return;
      }
      if (bookmarksSavingRef.current) {
        bookmarksPendingReloadRef.current = true;
        return;
      }
      void loadBookmarks({ reset: false });
    });
  }, [client, vaultPath, lockLocked, loadBookmarks]);

  const persistBookmarks = async (next: BookmarkItemDto[]) => {
    if (!client || lockLocked || bookmarksState.status !== 'ready' || bookmarksSavingRef.current) {
      return;
    }
    const baseItems = bookmarksBaseRef.current;
    if (!baseItems) return;
    const expectedToken = bookmarksVaultTokenRef.current;
    const ticket = bookmarksGuard.begin();
    bookmarksSavingRef.current = true;
    setBookmarksSaving(true);
    try {
      const saved = await client.call('bookmarks.save', { items: next, baseItems });
      if (!ticket.isCurrent() || bookmarksVaultTokenRef.current !== expectedToken) return;
      bookmarksBaseRef.current = saved.items;
      bookmarksProblemRef.current = null;
      setBookmarksState({ status: 'ready', items: saved.items });
    } catch (rawErr) {
      if (!ticket.isCurrent() || bookmarksVaultTokenRef.current !== expectedToken) return;
      const err = normalizeRpcError(rawErr);
      if (err.code === 'locked') {
        bookmarksBaseRef.current = null;
        bookmarksProblemRef.current = null;
        setBookmarksState({ status: 'loading', items: [] });
        return;
      }
      if (err.code === 'store_unreadable') {
        bookmarksBaseRef.current = null;
        bookmarksProblemRef.current = err.message;
        setBookmarksState({ status: 'error', items: [], message: err.message, code: err.code });
      }
      pushToast({ id: `bm-err-${Date.now()}`, message: err.message, tone: 'danger' });
    } finally {
      if (bookmarksVaultTokenRef.current === expectedToken) {
        bookmarksSavingRef.current = false;
        setBookmarksSaving(false);
        if (bookmarksPendingReloadRef.current) {
          bookmarksPendingReloadRef.current = false;
          void loadBookmarks({ reset: false });
        }
      }
    }
  };

  const handleBookmarkCurrent = () => {
    if (!canMutateBookmarks || !activePage) return;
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
    if (!canMutateBookmarks) return;
    const group: BookmarkItemDto = {
      id: `bmg-${Date.now()}`,
      kind: 'group',
      title: `${t('bookmarksAddGroup')} ${bookmarks.filter((b) => b.kind === 'group').length + 1}`,
      items: [],
    };
    void persistBookmarks([...bookmarks, group]);
  };

  const handleRemoveBookmark = (id: string) => {
    if (!canMutateBookmarks) return;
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

  const localizeFolder = useMemo(
    () => (folder: TreeFolder) => {
      if (folder.systemKind === 'journals') return t('folderJournals');
      if (folder.systemKind === 'templates') return t('folderTemplates');
      return folder.name;
    },
    [t],
  );

  const folderTree = useMemo(
    () =>
      tree
        ? buildFolderTree(tree.folders, {
            localizeFolder,
            sortMode,
            sortLocale: language,
          })
        : [],
    [tree, localizeFolder, sortMode, language],
  );

  const activeTreePageId = activeDestination === 'page' ? activePageId : null;
  const activePageAncestors = useMemo(
    () => findAncestorFolderIds(folderTree, activeTreePageId),
    [folderTree, activeTreePageId],
  );

  const prevActivePageIdRef = useRef<string | null>(activeTreePageId);
  useEffect(() => {
    if (activeTreePageId && activeTreePageId !== prevActivePageIdRef.current) {
      prevActivePageIdRef.current = activeTreePageId;
      const ancestors = findAncestorFolderIds(folderTree, activeTreePageId);
      if (ancestors.size > 0) {
        setFolderExpanded((prev) => {
          let changed = false;
          const next = { ...prev };
          for (const id of ancestors) {
            if (next[id] === false) {
              delete next[id];
              changed = true;
            }
          }
          return changed ? next : prev;
        });
      }
    } else if (!activeTreePageId) {
      prevActivePageIdRef.current = null;
    }
  }, [activeTreePageId, folderTree]);

  const toggleFolder = (folderId: string, currentlyExpanded: boolean) => {
    setFolderExpanded((prev) => toggleFolderExpanded(prev, folderId, currentlyExpanded));
  };

  const allFolderIds = useMemo(() => collectFolderIds(folderTree), [folderTree]);

  const allCollapsed = useMemo(() => {
    if (allFolderIds.length === 0) return false;
    const isNodeTreeCollapsed = (nodes: readonly FolderTreeNode[]): boolean =>
      nodes.every(
        (node) =>
          !isFolderNodeExpanded(
            node,
            folderExpanded,
            activePageAncestors,
            DESKTOP_EXPANSION_DEFAULTS,
          ) && isNodeTreeCollapsed(node.children),
      );
    return isNodeTreeCollapsed(folderTree);
  }, [allFolderIds.length, folderTree, folderExpanded, activePageAncestors]);

  const toggleAllFolders = () => {
    if (allFolderIds.length === 0) return;
    const nextExpanded = allCollapsed;
    const map: Record<string, boolean> = {};
    for (const id of allFolderIds) {
      map[id] = nextExpanded;
    }
    setFolderExpanded(map);
  };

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
              void runSearch(item.query).catch((err) => {
                void diagLogEvent('search', 'warning', `search.query failed: ${normalizeRpcError(err).message}`);
              });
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
          disabled={!canMutateBookmarks}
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
              ref={bookmarksToggleRef}
              type="button"
              className="shell-tree__section-title shell-tree__section-toggle"
              onClick={() => setBookmarksOpen((v) => !v)}
            >
              {bookmarksState.status === 'ready'
                ? `${t('bookmarksTitle')} (${bookmarks.length})`
                : t('bookmarksTitle')}
            </button>
            <div className="shell-tree__section-actions">
              {activePage ? (
                <button
                  type="button"
                  className="shell-tree__mini-btn"
                  data-testid="bookmarks-add-current-btn"
                  title={t('bookmarksAddCurrent')}
                  aria-label={t('bookmarksAddCurrent')}
                  disabled={!canMutateBookmarks}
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
                disabled={!canMutateBookmarks}
                onClick={handleAddBookmarkGroup}
              >
                <FolderPlus size={12} />
              </button>
            </div>
          </div>
          {bookmarksOpen ? (
            bookmarksState.status === 'error' ? (
              <div
                className="sp-inline-error"
                role="alert"
                data-testid="bookmarks-file-problem"
                style={{ flexDirection: 'column', alignItems: 'flex-start', padding: '4px 8px' }}
              >
                <span>{bookmarksState.message}</span>
                <ReadAgainButton
                  read={() => loadBookmarks({ reset: false })}
                  isUnread={() => bookmarksProblemRef.current !== null}
                  focusWhenRead={bookmarksToggleRef}
                  testId="bookmarks-file-retry-btn"
                />
              </div>
            ) : bookmarksState.status === 'loading' ? (
              <div className="shell-tree__empty-hint">{t('loading')}</div>
            ) : bookmarks.length === 0 ? (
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
              const renderFolderNode = (node: FolderTreeNode): ReactNode => {
                const isExpanded = isFolderNodeExpanded(
                  node,
                  folderExpanded,
                  activePageAncestors,
                  DESKTOP_EXPANSION_DEFAULTS,
                );
                const hasContent = node.children.length > 0 || node.pages.length > 0;
                return (
                  <div
                    key={node.id}
                    className="shell-tree__folder"
                    data-folder-id={node.id}
                    data-depth={node.depth}
                  >
                    <button
                      type="button"
                      className="shell-tree__folder-head"
                      aria-expanded={isExpanded}
                      title={node.fullPath}
                      onClick={() => toggleFolder(node.id, isExpanded)}
                      onContextMenu={(event) => openFolderMenu(event, node.folder)}
                    >
                      <span className="shell-tree__folder-label">
                        {isExpanded ? (
                          <BrulionIcon
                            name="chevron-down"
                            size={14}
                            className="shell-tree__folder-chevron"
                          />
                        ) : (
                          <BrulionIcon
                            name="chevron-right-bold"
                            size={13}
                            className="shell-tree__folder-chevron"
                          />
                        )}
                        {node.folder.systemKind === 'journals' ? (
                          <BrulionIcon
                            name="calendar-days"
                            size={14}
                            strokeWidth={1.85}
                            className="shell-tree__folder-icon shell-tree__folder-icon--journal"
                          />
                        ) : isExpanded ? (
                          <BrulionIcon
                            name="folder-open"
                            size={14}
                            strokeWidth={1.85}
                            className="shell-tree__folder-icon"
                          />
                        ) : (
                          <BrulionIcon
                            name="folder"
                            size={14}
                            strokeWidth={1.85}
                            className="shell-tree__folder-icon"
                          />
                        )}
                        <span className="shell-tree__row-title">{node.leafName}</span>
                      </span>
                      <span className="voice-meta shell-tree__folder-count">
                        {node.totalPageCount}
                      </span>
                    </button>
                    {isExpanded && hasContent ? (
                      <div
                        className={`shell-tree__folder-children ${node.depth >= 2 ? 'shell-tree__folder-children--deep' : ''}`.trim()}
                        role="group"
                        aria-label={node.leafName}
                      >
                        {node.children.map((child) => renderFolderNode(child))}
                        {node.pages.map(renderPageRow)}
                      </div>
                    ) : null}
                  </div>
                );
              };
              return folderTree.map((node) => renderFolderNode(node));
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

      <Menu
        open={menuTarget !== null}
        onClose={closeMenu}
        anchor={menuTarget ? { x: menuTarget.x, y: menuTarget.y } : null}
        returnFocusTo={menuTarget?.returnFocusTo ?? null}
        closeOnWindowChange
        phone="popover"
        aria-label={
          !menuTarget
            ? ''
            : menuTarget.kind === 'page'
              ? t('treeCtxPageMenuAria', { title: menuTarget.page.title })
              : t('treeCtxFolderMenuAria', { name: localizeFolder(menuTarget.folder) })
        }
        entries={menuEntries}
        itemTestIdPrefix="pagetree-ctx-"
        className="tree-ctx-menu"
        testId="pagetree-context-menu"
        qaName="pagetree-context-menu"
      />
    </aside>
  );
}
