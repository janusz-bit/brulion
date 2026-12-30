import {
  Bookmark,
  ChevronsDownUp,
  ChevronsUpDown,
  Copy,
  Database,
  Dices,
  ExternalLink,
  FilePlus2,
  Files,
  FileType,
  Fingerprint,
  FolderInput,
  FolderOpen,
  FolderPlus,
  LayoutDashboard,
  Link2,
  LocateFixed,
  Paperclip,
  PencilLine,
  PenTool,
  Trash2,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type DragEvent as ReactDragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from 'react';
import {
  Badge,
  BrulionIcon,
  Button,
  Kbd,
  Menu,
  SegmentedControl,
  Spinner,
  Tooltip,
  type MenuEntry,
  type MenuItemEntry,
  type SegmentedOption,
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
import {
  clampSidebarWidth,
  DEFAULT_SIDEBAR_WIDTH,
  MAX_SIDEBAR_WIDTH,
  MIN_SIDEBAR_WIDTH,
} from '@/styles/theme';
import { useLatestWins } from '@/utils/latestWins';
import { requestPageTitleFocus } from '@/views/PageView';
import {
  buildFolderTree,
  collectFolderIds,
  filterFolderTree,
  findAncestorFolderIds,
  foldForTreeFilter,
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
  isFolderDropCycle,
  isSameDropParent,
  parseTreeDragPayload,
  readFileAsBase64,
  TREE_DRAG_MIME,
  type TreeDragPayload,
} from './treeDragDrop';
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

type TreeTab = 'files' | 'bookmarks' | 'recent';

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
  const persistedSidebarWidth = useAppStore((s) => s.settings?.sidebarWidth);
  const showAllFileTypes = useAppStore((s) => s.settings?.showAllFileTypes ?? false);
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
  const movePage = useAppStore((s) => s.movePage);
  const moveFolder = useAppStore((s) => s.moveFolder);
  const deleteFolder = useAppStore((s) => s.deleteFolder);
  const uiLayout = useAppStore((s) => s.uiLayout);
  const isSidebarSectionVisible = (sectionId: string): boolean => {
    const found = uiLayout?.sidebarSections?.find((s) => s.id === sectionId);
    return found ? found.visible : true;
  };
  const showPagesSection = isSidebarSectionVisible('pages');
  const showFavoritesSection = isSidebarSectionVisible('favorites');
  const showBookmarksSection = isSidebarSectionVisible('bookmarks');
  const showRecentSection = isSidebarSectionVisible('recent');

  const tabOptions = useMemo<Array<SegmentedOption<TreeTab>>>(() => {
    const opts: Array<SegmentedOption<TreeTab>> = [];
    if (showPagesSection || showFavoritesSection) {
      opts.push({ value: 'files', label: t('treeTabFiles') });
    }
    if (showBookmarksSection) {
      opts.push({ value: 'bookmarks', label: t('treeTabBookmarks') });
    }
    if (showRecentSection) {
      opts.push({ value: 'recent', label: t('treeTabRecent') });
    }
    return opts;
  }, [showPagesSection, showFavoritesSection, showBookmarksSection, showRecentSection, t]);

  const [activeTab, setActiveTab] = useState<TreeTab>('files');
  const effectiveTab: TreeTab =
    tabOptions.length === 0
      ? 'bookmarks'
      : tabOptions.some((opt) => opt.value === activeTab)
        ? activeTab
        : tabOptions[0]!.value;

  const [filterQuery, setFilterQuery] = useState('');
  const [revealSeq, setRevealSeq] = useState(0);
  const [dragWidth, setDragWidth] = useState<number | null>(null);
  const [dragging, setDragging] = useState(false);
  const resizeCleanupRef = useRef<(() => void) | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const filterInputRef = useRef<HTMLInputElement | null>(null);

  const effectiveSidebarWidth =
    dragWidth ??
    (typeof persistedSidebarWidth === 'number' && Number.isFinite(persistedSidebarWidth)
      ? clampSidebarWidth(persistedSidebarWidth)
      : DEFAULT_SIDEBAR_WIDTH);

  const [folderExpanded, setFolderExpanded] = useState<Record<string, boolean>>({});
  const [sortMode, setSortMode] = useState<TreeSortMode>('name-asc');
  const [bookmarksState, setBookmarksState] = useState<BookmarksState>({
    status: 'loading',
    items: [],
  });
  const [bookmarksSaving, setBookmarksSaving] = useState(false);
  const [menuTarget, setMenuTarget] = useState<TreeMenuTarget | null>(null);
  const [deleteArmed, setDeleteArmed] = useState(false);
  const [draggingKey, setDraggingKey] = useState<string | null>(null);
  const [dropTargetFolderId, setDropTargetFolderId] = useState<string | null>(null);
  const [dropInvalidFolderId, setDropInvalidFolderId] = useState<string | null>(null);
  const dragItemRef = useRef<TreeDragPayload | null>(null);
  const folderMenuItems = useSlotItems('folderMenu');
  const { run: runContribution } = useContributionRunner();

  const bookmarks = bookmarksState.items;
  const bookmarksGuard = useLatestWins();
  const bookmarksHeadingRef = useRef<HTMLDivElement | null>(null);
  const bookmarksBaseRef = useRef<BookmarkItemDto[] | null>(null);
  const bookmarksProblemRef = useRef<string | null>(null);
  const bookmarksSavingRef = useRef(false);
  const bookmarksPendingReloadRef = useRef(false);
  const bookmarksVaultTokenRef = useRef(0);
  const canMutateBookmarks = bookmarksState.status === 'ready' && !bookmarksSaving && !lockLocked;

  useEffect(() => () => resizeCleanupRef.current?.(), []);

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

  const handleDeleteFolder = async (folder: TreeFolder) => {
    await deleteFolder(folder.id);
  };

  const handleToggleShowAllFileTypes = () => {
    const next = !showAllFileTypes;
    const liveStore = useAppStore.getState();
    if (liveStore.settings) {
      useAppStore.setState({
        settings: { ...liveStore.settings, showAllFileTypes: next },
      });
    }
    if (!client || lockLocked) return;
    void client
      .call('settings.set', { patch: { showAllFileTypes: next } })
      .then((updated) => {
        useAppStore.setState({ settings: updated });
        return refreshCoreData();
      })
      .catch((err) => {
        void diagLogEvent(
          'settings',
          'warning',
          `settings.set showAllFileTypes failed: ${normalizeRpcError(err).message}`,
        );
      });
  };

  const clearDragState = useCallback(() => {
    dragItemRef.current = null;
    setDraggingKey(null);
    setDropTargetFolderId(null);
    setDropInvalidFolderId(null);
  }, []);

  const handleTreeDragStart = useCallback(
    (event: ReactDragEvent<HTMLElement>, payload: TreeDragPayload) => {
      dragItemRef.current = payload;
      setDraggingKey(payload.kind === 'page' ? `page:${payload.id}` : `folder:${payload.id}`);
      if (event.dataTransfer) {
        event.dataTransfer.effectAllowed = 'move';
        event.dataTransfer.setData(TREE_DRAG_MIME, JSON.stringify(payload));
        event.dataTransfer.setData('text/plain', payload.kind === 'page' ? payload.id : payload.path);
      }
    },
    [],
  );

  const readActiveDragPayload = useCallback((event: ReactDragEvent<HTMLElement>): TreeDragPayload | null => {
    if (dragItemRef.current) return dragItemRef.current;
    const raw = event.dataTransfer?.getData(TREE_DRAG_MIME) ?? '';
    return parseTreeDragPayload(raw);
  }, []);

  const hasOsFiles = (event: ReactDragEvent<HTMLElement>): boolean => {
    const types = event.dataTransfer?.types;
    if (!types) return false;
    return Array.from(types).includes('Files');
  };

  const handleFolderDragOver = useCallback(
    (event: ReactDragEvent<HTMLElement>, targetFolder: TreeFolder, targetPath: string) => {
      const payload = readActiveDragPayload(event);
      const osDrop = !payload && hasOsFiles(event);
      if (!payload && !osDrop) return;
      if (targetFolder.systemKind === 'journals') return;

      event.preventDefault();
      if (payload?.kind === 'folder' && isFolderDropCycle(payload.path, targetPath)) {
        if (event.dataTransfer) event.dataTransfer.dropEffect = 'none';
        setDropTargetFolderId(null);
        setDropInvalidFolderId(targetFolder.id);
        return;
      }
      if (payload && isSameDropParent(payload, targetFolder.id, targetPath)) {
        if (event.dataTransfer) event.dataTransfer.dropEffect = 'none';
        setDropTargetFolderId(null);
        setDropInvalidFolderId(null);
        return;
      }
      if (event.dataTransfer) {
        event.dataTransfer.dropEffect = osDrop ? 'copy' : 'move';
      }
      setDropInvalidFolderId(null);
      setDropTargetFolderId(targetFolder.id);
    },
    [readActiveDragPayload],
  );

  const handleFolderDragLeave = useCallback(
    (event: ReactDragEvent<HTMLElement>, targetFolderId: string) => {
      const related = event.relatedTarget;
      if (related instanceof Node && event.currentTarget.contains(related)) return;
      setDropTargetFolderId((prev) => (prev === targetFolderId ? null : prev));
      setDropInvalidFolderId((prev) => (prev === targetFolderId ? null : prev));
    },
    [],
  );

  const importDroppedOsFiles = useCallback(
    async (files: FileList, targetFolderId: string, targetPath: string) => {
      if (!client) return;
      if (lockLocked) {
        pushToast({
          id: `tree-drop-locked-${Date.now()}`,
          message: t('treeDropLocked'),
          tone: 'danger',
        });
        return;
      }
      let importedCount = 0;
      for (const file of Array.from(files)) {
        try {
          const base64Data = await readFileAsBase64(file);
          await client.call('page.saveAttachment', {
            filename: file.name,
            base64Data,
            folderId: targetPath || targetFolderId,
          });
          importedCount += 1;
          pushToast({
            id: `tree-drop-ok-${Date.now()}-${importedCount}`,
            message: t('treeDropImported', { name: file.name }),
            tone: 'success',
          });
        } catch (err) {
          pushToast({
            id: `tree-drop-err-${Date.now()}-${file.name}`,
            message: `${t('treeDropImportFailed', { name: file.name })} ${normalizeRpcError(err).message}`,
            tone: 'danger',
          });
        }
      }
      if (importedCount > 0) {
        setFolderExpanded((prev) => ({ ...prev, [targetFolderId]: true }));
        await refreshCoreData();
      }
    },
    [client, lockLocked, pushToast, refreshCoreData, t],
  );

  const handleFolderDrop = useCallback(
    (event: ReactDragEvent<HTMLElement>, targetFolder: TreeFolder, targetPath: string) => {
      const payload = readActiveDragPayload(event);
      const osFiles = event.dataTransfer?.files;
      clearDragState();
      if (targetFolder.systemKind === 'journals') return;

      if (payload) {
        event.preventDefault();
        if (payload.kind === 'folder') {
          if (isFolderDropCycle(payload.path, targetPath)) {
            pushToast({
              id: `tree-drop-cycle-${Date.now()}`,
              message: t('treeDropCycleRefused'),
              tone: 'danger',
            });
            return;
          }
          if (isSameDropParent(payload, targetFolder.id, targetPath)) return;
          setFolderExpanded((prev) => ({ ...prev, [targetFolder.id]: true }));
          void moveFolder(payload.id, targetPath || targetFolder.id);
          return;
        }
        if (isSameDropParent(payload, targetFolder.id, targetPath)) return;
        setFolderExpanded((prev) => ({ ...prev, [targetFolder.id]: true }));
        void movePage(payload.id, targetPath || targetFolder.id).then((moved) => {
          if (moved) {
            pushToast({
              id: `tree-drop-move-${Date.now()}`,
              message: t('treeDropMoved', { name: payload.title }),
              tone: 'neutral',
            });
          }
        });
        return;
      }

      if (osFiles && osFiles.length > 0) {
        event.preventDefault();
        void importDroppedOsFiles(osFiles, targetFolder.id, targetPath);
      }
    },
    [clearDragState, importDroppedOsFiles, moveFolder, movePage, pushToast, readActiveDragPayload, t],
  );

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
                  id: 'rename-folder',
                  label: t('treeCtxRenameFolder'),
                  icon: <PencilLine size={15} />,
                  run: () =>
                    setFolderModal({
                      mode: 'rename-folder',
                      folderId: menuTarget.folder.id,
                      folderName: menuTarget.folder.name,
                    }),
                },
                {
                  id: 'move-folder',
                  label: t('treeCtxMoveFolder'),
                  icon: <FolderInput size={15} />,
                  run: () =>
                    setFolderModal({
                      mode: 'move-folder',
                      folderId: menuTarget.folder.id,
                      folderName: menuTarget.folder.name,
                    }),
                },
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
          ...(treeFolderPath(menuTarget.folder)
            ? [
                {
                  id: 'delete-folder',
                  label: deleteArmed ? t('treeCtxDeleteFolderConfirm') : t('treeCtxDeleteFolder'),
                  icon: <Trash2 size={15} />,
                  danger: true,
                  keepOpen: !deleteArmed,
                  run: () => {
                    if (deleteArmed) void handleDeleteFolder(menuTarget.folder);
                    else setDeleteArmed(true);
                  },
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

  const foldedFilterQuery = useMemo(() => foldForTreeFilter(filterQuery), [filterQuery]);
  const isFiltering = foldedFilterQuery.length > 0;

  const filteredTree = useMemo(
    () => (isFiltering ? filterFolderTree(folderTree, filterQuery) : null),
    [isFiltering, folderTree, filterQuery],
  );
  const visibleFolderTree = filteredTree ? filteredTree.nodes : folderTree;

  const visibleFavorites = useMemo(() => {
    const favorites = tree?.favorites ?? [];
    if (!isFiltering) return favorites;
    return favorites.filter(
      (page) =>
        foldForTreeFilter(page.title).includes(foldedFilterQuery) ||
        foldForTreeFilter(page.id).includes(foldedFilterQuery),
    );
  }, [tree?.favorites, isFiltering, foldedFilterQuery]);

  const applyTreeWidthCss = useCallback((width: number) => {
    if (typeof document !== 'undefined') {
      document.documentElement.style.setProperty('--brulion-tree-width', `${width}px`);
    }
  }, []);

  const commitSidebarWidth = useCallback(
    (rawWidth: number) => {
      const clamped = clampSidebarWidth(rawWidth);
      applyTreeWidthCss(clamped);
      const liveStore = useAppStore.getState();
      if (liveStore.settings) {
        useAppStore.setState({
          settings: { ...liveStore.settings, sidebarWidth: clamped },
        });
      }
      if (!client || lockLocked) return;
      void client
        .call('settings.set', { patch: { sidebarWidth: clamped } })
        .then((next) => {
          useAppStore.setState({ settings: next });
          applyTreeWidthCss(clampSidebarWidth(next.sidebarWidth));
        })
        .catch((err) => {
          // Keep optimistic width in DOM for this session and record why persistence failed.
          void diagLogEvent(
            'settings',
            'warning',
            `settings.set sidebarWidth failed: ${normalizeRpcError(err).message}`,
          );
        });
    },
    [applyTreeWidthCss, client, lockLocked],
  );

  const handleResizePointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    resizeCleanupRef.current?.();
    const startX = e.clientX;
    const startW = effectiveSidebarWidth;
    let latestW = startW;
    setDragging(true);
    setDragWidth(startW);
    const onMove = (moveEv: PointerEvent) => {
      if (!Number.isFinite(moveEv.clientX)) return;
      latestW = clampSidebarWidth(startW + (moveEv.clientX - startX));
      setDragWidth(latestW);
      applyTreeWidthCss(latestW);
    };
    const cleanup = () => {
      setDragging(false);
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
      if (resizeCleanupRef.current === cleanup) {
        resizeCleanupRef.current = null;
      }
    };
    const onUp = () => {
      cleanup();
      setDragWidth(null);
      commitSidebarWidth(latestW);
    };
    resizeCleanupRef.current = cleanup;
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
  };

  const handleResizeKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      commitSidebarWidth(effectiveSidebarWidth + 8);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      commitSidebarWidth(effectiveSidebarWidth - 8);
    } else if (e.key === 'Home') {
      e.preventDefault();
      commitSidebarWidth(MIN_SIDEBAR_WIDTH);
    } else if (e.key === 'End') {
      e.preventDefault();
      commitSidebarWidth(MAX_SIDEBAR_WIDTH);
    }
  };

  const handleRevealActiveFile = () => {
    if (!activeTreePageId) return;
    if (tabOptions.some((opt) => opt.value === 'files')) {
      setActiveTab('files');
    }
    if (isFiltering) {
      setFilterQuery('');
    }
    const ancestors = findAncestorFolderIds(folderTree, activeTreePageId);
    if (ancestors.size > 0) {
      setFolderExpanded((prev) => {
        const next = { ...prev };
        for (const id of ancestors) {
          next[id] = true;
        }
        return next;
      });
    }
    setRevealSeq((n) => n + 1);
  };

  useEffect(() => {
    if (revealSeq === 0 || !activeTreePageId || effectiveTab !== 'files') return;
    const container = scrollRef.current;
    if (!container) return;
    const rows = container.querySelectorAll<HTMLElement>('[data-page-id]');
    for (const row of rows) {
      if (row.dataset.pageId === activeTreePageId) {
        row.scrollIntoView?.({ block: 'nearest' });
        break;
      }
    }
  }, [revealSeq, activeTreePageId, effectiveTab, folderExpanded, filterQuery]);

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

  const handleTreeFileClick = (event: ReactMouseEvent, page: TreePageRef) => {
    if (page.fileKind === 'canvas') {
      void navigate({ destination: 'canvas', canvasId: page.id });
      return;
    }
    if (page.fileKind === 'base') {
      void navigate({ destination: 'bases', baseId: page.id });
      return;
    }
    if (page.fileKind === 'pdf') {
      void navigate({ destination: 'pdf', filePath: page.id });
      return;
    }
    if (page.fileKind === 'attachment') {
      void navigate({ destination: 'attachments', filePath: page.id });
      return;
    }
    handlePageRowClick(event, page.id);
  };

  const renderTreeFileIcon = (page: TreePageRef) => {
    if (page.encrypted) {
      return (
        <BrulionIcon
          name="lock"
          size={14}
          strokeWidth={1.85}
          style={{ flexShrink: 0, color: 'var(--brulion-accent)' }}
          aria-label={t('encTreeEncryptedAria')}
        />
      );
    }
    switch (page.fileKind) {
      case 'canvas':
        return (
          <LayoutDashboard
            size={14}
            strokeWidth={1.85}
            style={{ flexShrink: 0 }}
            aria-label={t('treeFileKindCanvas')}
          />
        );
      case 'base':
        return (
          <Database
            size={14}
            strokeWidth={1.85}
            style={{ flexShrink: 0 }}
            aria-label={t('treeFileKindBase')}
          />
        );
      case 'pdf':
        return (
          <FileType
            size={14}
            strokeWidth={1.85}
            style={{ flexShrink: 0 }}
            aria-label={t('treeFileKindPdf')}
          />
        );
      case 'excalidraw':
        return (
          <PenTool
            size={14}
            strokeWidth={1.85}
            style={{ flexShrink: 0 }}
            aria-label={t('treeFileKindExcalidraw')}
          />
        );
      case 'attachment':
        return (
          <Paperclip
            size={14}
            strokeWidth={1.85}
            style={{ flexShrink: 0 }}
            aria-label={t('treeFileKindAttachment')}
          />
        );
      default:
        return <BrulionIcon name="file-text" size={15} strokeWidth={1.85} style={{ flexShrink: 0 }} />;
    }
  };

  const renderPageRow = (page: TreePageRef) => {
    const active = activeDestination === 'page' && activePageId === page.id;
    const isDragging = draggingKey === `page:${page.id}`;
    return (
      <button
        key={page.id}
        type="button"
        draggable
        data-page-id={page.id}
        data-file-kind={page.fileKind ?? 'note'}
        data-dragging={isDragging ? 'true' : undefined}
        className={`shell-tree__row ${active ? 'shell-tree__row--active' : ''}`.trim()}
        onClick={(event) => handleTreeFileClick(event, page)}
        onContextMenu={(event) => openPageMenu(event, page)}
        onDragStart={(event) =>
          handleTreeDragStart(event, {
            kind: 'page',
            id: page.id,
            folderId: page.folderId,
            title: page.title,
          })
        }
        onDragEnd={clearDragState}
      >
        {renderTreeFileIcon(page)}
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
    <aside
      className="shell-tree"
      aria-label={t('pages')}
      data-testid="page-tree"
      data-sidebar-width={effectiveSidebarWidth}
    >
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
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
            <BrulionIcon name="search" size={14} />
            <span className="shell-tree__row-title">{t('quickOpen')}</span>
          </span>
          <Kbd>Ctrl+O</Kbd>
        </button>
        <Button
          variant="icon"
          className="shell-tree__reveal-btn"
          data-testid="pagetree-reveal-active-btn"
          aria-label={t('treeRevealActive')}
          title={t('treeRevealActive')}
          disabled={!activeTreePageId}
          onClick={handleRevealActiveFile}
          icon={<LocateFixed size={14} />}
        />
      </div>

      {tabOptions.length > 0 ? (
        <div className="shell-tree__tabs">
          <SegmentedControl
            options={tabOptions}
            value={effectiveTab}
            onChange={setActiveTab}
            ariaLabel={t('treeTabsAria')}
            block
            testIdPrefix="pagetree-tab"
            data-testid="pagetree-tabs"
          />
        </div>
      ) : null}

      {effectiveTab === 'files' && (showPagesSection || showFavoritesSection) ? (
        <div className="shell-tree__filter">
          <BrulionIcon name="search" size={13} className="shell-tree__filter-icon" />
          <input
            ref={filterInputRef}
            type="text"
            className="shell-tree__filter-input"
            data-testid="pagetree-filter-input"
            aria-label={t('treeFilterAria')}
            placeholder={t('treeFilterPlaceholder')}
            value={filterQuery}
            onChange={(e) => setFilterQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === 'Escape' && filterQuery.length > 0) {
                e.preventDefault();
                e.stopPropagation();
                setFilterQuery('');
              }
            }}
          />
          {filterQuery.length > 0 ? (
            <Button
              variant="icon"
              size="sm"
              className="shell-tree__filter-clear"
              data-testid="pagetree-filter-clear-btn"
              aria-label={t('treeFilterClear')}
              onClick={() => {
                setFilterQuery('');
                filterInputRef.current?.focus();
              }}
              icon={<BrulionIcon name="x" size={12} />}
            />
          ) : null}
        </div>
      ) : null}

      <div
        ref={scrollRef}
        className="shell-tree__scroll"
        role="tabpanel"
        aria-label={
          effectiveTab === 'bookmarks'
            ? t('treeTabBookmarks')
            : effectiveTab === 'recent'
              ? t('treeTabRecent')
              : t('treeTabFiles')
        }
      >
        {effectiveTab === 'bookmarks' && showBookmarksSection ? (
          <div className="shell-tree__section" data-testid="pagetree-bookmarks">
            <div className="shell-tree__section-head">
              <div
                ref={bookmarksHeadingRef}
                tabIndex={-1}
                className="shell-tree__section-title"
              >
                {bookmarksState.status === 'ready'
                  ? `${t('bookmarksTitle')} (${bookmarks.length})`
                  : t('bookmarksTitle')}
              </div>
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
            {bookmarksState.status === 'error' ? (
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
                  focusWhenRead={bookmarksHeadingRef}
                  testId="bookmarks-file-retry-btn"
                />
              </div>
            ) : bookmarksState.status === 'loading' ? (
              <div className="shell-tree__empty-hint">{t('loading')}</div>
            ) : bookmarks.length === 0 ? (
              <div className="shell-tree__empty-hint">{t('bookmarksEmpty')}</div>
            ) : (
              bookmarks.map((item) => renderBookmarkItem(item))
            )}
          </div>
        ) : null}

        {effectiveTab === 'recent' && showRecentSection ? (
          <div className="shell-tree__section" data-testid="pagetree-recent">
            <div className="shell-tree__section-title">{t('recent')}</div>
            {tree && tree.recent.length > 0 ? (
              tree.recent.map(renderPageRow)
            ) : (
              <div className="shell-tree__empty-hint">{t('treeFilterEmpty')}</div>
            )}
          </div>
        ) : null}

        {effectiveTab === 'files' && showFavoritesSection && visibleFavorites.length > 0 ? (
          <div className="shell-tree__section" data-testid="pagetree-favorites">
            <div className="shell-tree__section-title">{t('favorites')}</div>
            {visibleFavorites.map((page) => {
              const active = activeDestination === 'page' && activePageId === page.id;
              return (
                <button
                  key={`fav-${page.id}`}
                  type="button"
                  data-page-id={page.id}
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

        {effectiveTab === 'files' && showPagesSection && tree ? (
          <div className="shell-tree__section" data-testid="pagetree-files">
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
                <Tooltip label={t('treeShowAllFiles')}>
                  <Button
                    variant="icon"
                    size="sm"
                    className={`shell-tree__mini-btn ${showAllFileTypes ? 'shell-tree__mini-btn--active' : ''}`.trim()}
                    data-testid="pagetree-all-files-toggle"
                    aria-pressed={showAllFileTypes}
                    aria-label={t('treeShowAllFiles')}
                    onClick={handleToggleShowAllFileTypes}
                    icon={<Files size={12} />}
                  />
                </Tooltip>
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
            {isFiltering && visibleFolderTree.length === 0 ? (
              <div className="shell-tree__empty-hint" data-testid="pagetree-filter-empty">
                {t('treeFilterEmpty')}
              </div>
            ) : (() => {
              const renderFolderNode = (node: FolderTreeNode): ReactNode => {
                const isExpanded =
                  (filteredTree ? filteredTree.expandedIds.has(node.id) : false) ||
                  (!isFiltering &&
                    isFolderNodeExpanded(
                      node,
                      folderExpanded,
                      activePageAncestors,
                      DESKTOP_EXPANSION_DEFAULTS,
                    ));
                const hasContent = node.children.length > 0 || node.pages.length > 0;
                const folderPath = treeFolderPath(node.folder);
                const canDragFolder = Boolean(folderPath) && node.folder.systemKind !== 'journals';
                const isDropTarget = dropTargetFolderId === node.id;
                const isDropInvalid = dropInvalidFolderId === node.id;
                const isDraggingFolder = draggingKey === `folder:${node.id}`;
                return (
                  <div
                    key={node.id}
                    className="shell-tree__folder"
                    data-folder-id={node.id}
                    data-depth={node.depth}
                  >
                    <button
                      type="button"
                      draggable={canDragFolder}
                      data-dragging={isDraggingFolder ? 'true' : undefined}
                      data-drop-target={isDropTarget ? 'true' : undefined}
                      data-drop-invalid={isDropInvalid ? 'true' : undefined}
                      className="shell-tree__folder-head"
                      aria-expanded={isExpanded}
                      title={node.fullPath}
                      onClick={() => toggleFolder(node.id, isExpanded)}
                      onContextMenu={(event) => openFolderMenu(event, node.folder)}
                      onDragStart={
                        canDragFolder
                          ? (event) =>
                              handleTreeDragStart(event, {
                                kind: 'folder',
                                id: node.id,
                                path: folderPath,
                                name: node.leafName,
                              })
                          : undefined
                      }
                      onDragEnd={canDragFolder ? clearDragState : undefined}
                      onDragOver={(event) => handleFolderDragOver(event, node.folder, folderPath)}
                      onDragLeave={(event) => handleFolderDragLeave(event, node.id)}
                      onDrop={(event) => handleFolderDrop(event, node.folder, folderPath)}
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
              return visibleFolderTree.map((node) => renderFolderNode(node));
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

      <div
        className="shell-tree__resizer"
        role="separator"
        aria-orientation="vertical"
        aria-label={t('treeResizeAria')}
        aria-valuemin={MIN_SIDEBAR_WIDTH}
        aria-valuemax={MAX_SIDEBAR_WIDTH}
        aria-valuenow={effectiveSidebarWidth}
        tabIndex={0}
        data-dragging={dragging ? 'true' : 'false'}
        data-testid="page-tree-resizer"
        onPointerDown={handleResizePointerDown}
        onKeyDown={handleResizeKeyDown}
      />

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
