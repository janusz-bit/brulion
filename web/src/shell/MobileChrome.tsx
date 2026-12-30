import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Database } from 'lucide-react';
import { BRULION_ICONS, BrulionIcon, Button, Menu, Modal, type BrulionIconName } from '@/components';
import type { TranslationKey } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import type { DestinationKind, TreeFolder } from '@/rpc';
import {
  canonicalExtensionId,
  getPluginDestinations,
  isDestinationEnabled,
  isExtensionEnabled,
} from '@/shell/destinations';
import { useOverlay } from '@/shell/overlayStack';
import { isLocalSyncProvider, useAppStore, type SettingsSectionId } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { ViewErrorBoundary } from './ErrorBoundary';
import {
  buildFolderTree,
  findAncestorFolderIds,
  isFolderNodeExpanded,
  toggleFolderExpanded,
  type FolderExpansionDefaults,
  type FolderTreeNode,
} from './folderTree';
import { Inspector } from './Inspector';
import { useItemContextMenu } from './itemContextMenu';
import { recordQaSurface } from './qaCoverage';
import {
  ContributionIcon,
  contributionKey,
  contributionMenuEntries,
  ExtensionSlot,
  treeFolderPath,
  useContributionRunner,
  useSlotItems,
} from './ShellContributionItems';
import { useViewport } from './useViewport';

/** The narrowest a button of the bottom navigation is (docs/EXTENSIONS.md "bottomNav"). */
const BOTTOM_NAV_BUTTON_MIN_WIDTH = 48;
/** The bottom navigation's room beside its buttons: the bar's margins and padding. */
const BOTTOM_NAV_CHROME_WIDTH = 32;

/** A row of the drawer's folder tree, as an item of `folderMenu` gets it. */
interface TreeRowTarget {
  path: string;
  folder: boolean;
  label: string;
}

const MOBILE_EXPANSION_DEFAULTS: FolderExpansionDefaults = {
  defaultExpandSystemPages: true,
  defaultExpandTopLevelUserFolders: false,
  defaultExpandTemplates: false,
};

const SETTINGS_SECTION_LABEL_KEY: Record<SettingsSectionId, TranslationKey> = {
  appearance: 'settingsSectionAppearance',
  editor: 'settingsSectionEditor',
  layout: 'settingsSectionLayout',
  shortcuts: 'settingsSectionShortcuts',
  language: 'settingsSectionLanguage',
  vault: 'settingsSectionVault',
  sync: 'settingsSectionSync',
  ai: 'settingsSectionAi',
  media: 'settingsSectionMedia',
  security: 'settingsSectionSecurity',
  reminders: 'settingsSectionReminders',
  backups: 'settingsSectionBackups',
  system: 'settingsSectionSystem',
  about: 'settingsSectionAbout',
  integrations: 'settingsSectionIntegrations',
  automation: 'settingsSectionAutomation',
  io: 'settingsSectionIo',
  publish: 'settingsSectionPublish',
  extensions: 'settingsSectionExtensions',
  android: 'settingsSectionAndroid',
};

function getVaultInitial(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) return 'B';
  return Array.from(trimmed)[0]?.toUpperCase() ?? 'B';
}

export function MobileChrome({ title }: { title: string }) {
  const { t, tp } = useI18n();
  const language = useAppStore((s) => s.language);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const activeExtensionId = useAppStore((s) => s.activeExtensionId);
  const activeExtensionViewId = useAppStore((s) => s.activeExtensionViewId);
  const platform = useAppStore((s) => s.platform);
  const activePageId = useAppStore((s) => s.activePageId);
  const activePage = useAppStore((s) => s.activePage);
  const historyBack = useAppStore((s) => s.historyBack);
  const vaultName = useAppStore((s) => s.vaultName);
  const dark = useAppStore((s) => s.dark);
  const tree = useAppStore((s) => s.tree);
  const waitingAgents = useAppStore((s) => s.waitingAgentsCount);
  const flashcardsDueCount = useAppStore((s) => s.flashcardsDueCount);
  const extensions = useAppStore((s) => s.extensions);
  const extensionOverlay = useAppStore((s) => s.extensionOverlay);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const syncStatus = useAppStore((s) => s.syncStatus);
  const conflicts = useAppStore((s) => s.conflicts);
  const setConflictModalOpen = useAppStore((s) => s.setConflictModalOpen);
  const unreadNotifications = useAppStore((s) => s.notificationsUnreadCount);
  const notificationsOpen = useAppStore((s) => s.notificationsOpen);
  const mobileDrawerOpen = useAppStore((s) => s.mobileDrawerOpen);
  const mobileInspectorOpen = useAppStore((s) => s.mobileInspectorOpen);
  const setMobileDrawerOpen = useAppStore((s) => s.setMobileDrawerOpen);
  const setMobileInspectorOpen = useAppStore((s) => s.setMobileInspectorOpen);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const setNotificationsOpen = useAppStore((s) => s.setNotificationsOpen);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const setSwitcherOpen = useAppStore((s) => s.setSwitcherOpen);
  const navigate = useAppStore((s) => s.navigate);
  const goBack = useAppStore((s) => s.goBack);
  const openPage = useAppStore((s) => s.openPage);
  const createPage = useAppStore((s) => s.createPage);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const settingsMobileSection = useAppStore((s) => s.settingsMobileSection);
  const settingsSearchOpen = useAppStore((s) => s.settingsSearchOpen);
  const setSettingsMobileSection = useAppStore((s) => s.setSettingsMobileSection);
  const setSettingsSearchOpen = useAppStore((s) => s.setSettingsSearchOpen);
  const setGlobalReplaceOpen = useAppStore((s) => s.setGlobalReplaceOpen);
  const setAppearance = useAppStore((s) => s.setAppearance);
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const toggleDocsVault = useAppStore((s) => s.toggleDocsVault);
  const uiLayout = useAppStore((s) => s.uiLayout);

  const viewport = useViewport();
  const toolbarItems = useSlotItems('toolbar');
  const bottomNavItems = useSlotItems('bottomNav');
  const folderMenuItems = useSlotItems('folderMenu');
  const { busyKey: contributionBusyKey, run: runContribution } = useContributionRunner();
  // The drawer's tree has a row menu only for the extensions' items (`folderMenu`).
  const treeRowMenu = useItemContextMenu<TreeRowTarget>(() => folderMenuItems.length > 0);
  const [overflowOpen, setOverflowOpen] = useState(false);
  const [pagesExpanded, setPagesExpanded] = useState(true);
  const [expandedFolders, setExpandedFolders] = useState<Record<string, boolean>>({});
  const overflowRef = useRef<HTMLDivElement>(null);
  const drawerRef = useRef<HTMLDivElement>(null);
  const inspectorDrawerRef = useRef<HTMLDivElement>(null);

  useAndroidBackHandler(overflowOpen, BACK_PRIORITY.POPOVER, () => {
    setOverflowOpen(false);
  });

  const vaultInitial = getVaultInitial(vaultName);

  // Per docs/REDESIGN.md & v0.38.3 ShellBottomNav: default 4-destination capsule pill,
  // customizable via Settings -> Layout (`uiLayout.bottomNavTabs`).
  const allPillEntries: Record<
    string,
    {
      id: DestinationKind;
      label: string;
      icon: React.ReactNode;
      dot?: boolean;
    }
  > = {
    journals: { id: 'journal', label: t('navJournal'), icon: <BrulionIcon name="book-open" size={19} /> },
    journal: { id: 'journal', label: t('navJournal'), icon: <BrulionIcon name="book-open" size={19} /> },
    calendar: { id: 'calendar', label: t('navCalendar'), icon: <BrulionIcon name="calendar" size={19} /> },
    tasks: { id: 'tasks', label: t('navTasks'), icon: <BrulionIcon name="list-todo" size={19} /> },
    search: { id: 'search', label: t('navSearch'), icon: <BrulionIcon name="search" size={19} /> },
    allPages: { id: 'allPages', label: t('navAllPages'), icon: <BrulionIcon name="files" size={19} /> },
    habits: { id: 'habits', label: t('navHabits'), icon: <BrulionIcon name="flame" size={19} /> },
    gym: { id: 'gym', label: t('navGym'), icon: <BrulionIcon name="dumbbell" size={19} /> },
    flashcards: { id: 'flashcards', label: t('navFlashcards'), icon: <BrulionIcon name="layers" size={19} /> },
    tags: { id: 'tags', label: t('navTags'), icon: <BrulionIcon name="tags" size={19} /> },
    graph: { id: 'graph', label: t('navGraph'), icon: <BrulionIcon name="waypoints" size={19} /> },
    agents: {
      id: 'agents',
      label: t('navAgents'),
      icon: <BrulionIcon name="sparkles" size={19} />,
      dot: waitingAgents > 0,
    },
  };

  const defaultPillItems = [
    allPillEntries.journal!,
    allPillEntries.tasks!,
    allPillEntries.search!,
    allPillEntries.agents!,
  ].filter((entry) => isDestinationEnabled(entry.id, extensions, platform));

  const defaultBottomKey = uiLayout ? uiLayout.bottomNavTabs.join(',') : '';
  const isDefaultBottomNav =
    !uiLayout ||
    defaultBottomKey === '' ||
    defaultBottomKey === 'journals,calendar,tasks,search' ||
    defaultBottomKey === 'journals,calendar,tasks,search,allPages';

  const customBottom =
    uiLayout && !isDefaultBottomNav && uiLayout.bottomNavTabs.length > 0
      ? uiLayout.bottomNavTabs
          .map((id) => allPillEntries[id])
          .filter(
            (entry): entry is NonNullable<typeof entry> =>
              entry !== undefined && isDestinationEnabled(entry.id, extensions, platform),
          )
      : [];

  const pillItems = customBottom.length > 0 ? customBottom : defaultPillItems;
  // The extensions' buttons come after the views and never take one's place: as many as fit at
  // their narrowest.
  const bottomNavRoom = Math.max(
    0,
    Math.floor((viewport.width - BOTTOM_NAV_CHROME_WIDTH) / BOTTOM_NAV_BUTTON_MIN_WIDTH) -
      pillItems.length,
  );
  const shownBottomNavItems = bottomNavItems.slice(0, bottomNavRoom);
  const activePillDestinationSet = new Set<DestinationKind>(pillItems.map((p) => p.id));
  if (activePillDestinationSet.has('agents')) {
    activePillDestinationSet.add('projects');
  }

  const isRootPillTab = activePillDestinationSet.has(activeDestination);
  const isSettingsScreen = activeDestination === 'settings';
  const isAgentsScreen = activeDestination === 'agents' || activeDestination === 'projects';
  const isSettingsDetail = isSettingsScreen && settingsMobileSection !== null;
  const settingsDetailTitle = isSettingsDetail
    ? t(SETTINGS_SECTION_LABEL_KEY[settingsMobileSection])
    : null;
  const showBackButton = isSettingsDetail || (!isRootPillTab && historyBack.length > 0);
  const pageFolderCrumb =
    activeDestination === 'page' && activePage?.folderName ? activePage.folderName : null;

  useEffect(() => {
    if (mobileDrawerOpen) {
      recordQaSurface('mobile-drawer');
      drawerRef.current?.focus();
    }
  }, [mobileDrawerOpen]);

  useEffect(() => {
    if (mobileInspectorOpen) {
      recordQaSurface('mobile-inspector');
      inspectorDrawerRef.current?.focus();
    }
  }, [mobileInspectorOpen]);

  useEffect(() => {
    if (overflowOpen) {
      recordQaSurface('mobile-overflow-menu');
    }
  }, [overflowOpen]);

  // The drawers live in the store and this chrome only in the phone shell: a window that grows out
  // of it closes them, or they would open by themselves once it is narrow again.
  useEffect(
    () => () => {
      setMobileDrawerOpen(false);
      setMobileInspectorOpen(false);
    },
    [setMobileDrawerOpen, setMobileInspectorOpen],
  );

  useOverlay(overflowOpen, {
    blocking: false,
    onEscape: () => setOverflowOpen(false),
  });

  useEffect(() => {
    if (!overflowOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (overflowRef.current && !overflowRef.current.contains(event.target as Node)) {
        setOverflowOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    return () => document.removeEventListener('mousedown', onPointerDown);
  }, [overflowOpen]);

  // Close overflow menu on route change
  useEffect(() => {
    setOverflowOpen(false);
  }, [activeDestination, activePageId]);

  const localizeFolder = useMemo(
    () => (folder: TreeFolder) => {
      if (folder.systemKind === 'journals') return t('folderJournals');
      if (folder.systemKind === 'templates') return t('folderTemplates');
      return folder.name;
    },
    [t],
  );

  const mobileFolderTree = useMemo(
    () =>
      tree
        ? buildFolderTree(tree.folders, {
            localizeFolder,
            sortMode: 'name-asc',
            sortLocale: language,
          })
        : [],
    [tree, localizeFolder, language],
  );

  const activeTreePageId = activeDestination === 'page' ? activePageId : null;
  const activePageAncestors = useMemo(
    () => findAncestorFolderIds(mobileFolderTree, activeTreePageId),
    [mobileFolderTree, activeTreePageId],
  );

  const prevActivePageIdRef = useRef<string | null>(activeTreePageId);
  useEffect(() => {
    if (activeTreePageId && activeTreePageId !== prevActivePageIdRef.current) {
      prevActivePageIdRef.current = activeTreePageId;
      const ancestors = findAncestorFolderIds(mobileFolderTree, activeTreePageId);
      if (ancestors.size > 0) {
        setExpandedFolders((prev) => {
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
  }, [activeTreePageId, mobileFolderTree]);

  const toggleFolder = (folderId: string, currentlyExpanded: boolean) => {
    setExpandedFolders((prev) => toggleFolderExpanded(prev, folderId, currentlyExpanded));
  };

  const removedDefaultPillPlaces: Array<{
    id: DestinationKind;
    label: string;
    icon: React.ReactNode;
    trailingCount?: number;
  }> = defaultPillItems
    .filter((entry) => !activePillDestinationSet.has(entry.id))
    .map((entry) => ({
      id: entry.id,
      label: entry.label,
      icon: entry.icon,
      trailingCount: entry.id === 'agents' && waitingAgents > 0 ? waitingAgents : undefined,
    }));

  const flashcardsEnabled = isExtensionEnabled(extensions, 'fiszki');

  // Grouped places not held by the pill — filtered by enabled extensions.
  const baseDrawerPlaceGroups: Array<
    Array<{
      id: DestinationKind;
      label: string;
      icon: React.ReactNode;
      trailingCount?: number;
    }>
  > = (
    [
      [
        { id: 'calendar', label: t('navCalendar'), icon: <BrulionIcon name="calendar" size={20} /> },
        { id: 'habits', label: t('navHabits'), icon: <BrulionIcon name="flame" size={20} /> },
        {
          id: 'flashcards',
          label: t('navFlashcards'),
          icon: <BrulionIcon name="layers" size={20} />,
          trailingCount: flashcardsEnabled && flashcardsDueCount > 0 ? flashcardsDueCount : undefined,
        },
        { id: 'gym', label: t('navGym'), icon: <BrulionIcon name="dumbbell" size={20} /> },
      ],
      [
        { id: 'allPages', label: t('navAllPages'), icon: <BrulionIcon name="files" size={20} /> },
        { id: 'tags', label: t('navTags'), icon: <BrulionIcon name="tags" size={20} /> },
        { id: 'graph', label: t('navGraph'), icon: <BrulionIcon name="waypoints" size={20} /> },
        { id: 'canvas', label: t('navCanvas'), icon: <BrulionIcon name="layout-grid" size={20} /> },
        { id: 'bases', label: t('navBases'), icon: <Database size={20} strokeWidth={1.85} aria-hidden="true" /> },
      ],
      [
        {
          id: 'attachments',
          label: t('navAttachments'),
          icon: <BrulionIcon name="paperclip" size={20} />,
        },
        { id: 'extensions', label: t('navExtensions'), icon: <BrulionIcon name="puzzle" size={20} /> },
      ],
    ] as Array<
      Array<{
        id: DestinationKind;
        label: string;
        icon: React.ReactNode;
        trailingCount?: number;
      }>
    >
  )
    .map((group) => group.filter((item) => isDestinationEnabled(item.id, extensions, platform)))
    .filter((group) => group.length > 0);

  const pluginDestinations = getPluginDestinations({
    overlay: extensionOverlay,
    extensions,
    restrictedMode,
  });

  // The pill stays on every root screen, Agents and Projects included (their composer clears it and
  // hides it with the soft keyboard: "one bar at the bottom"), so the drawer lists only the
  // destinations the pill does not hold.
  const leadingDrawerPlaces = removedDefaultPillPlaces;

  const drawerPlaceGroups =
    leadingDrawerPlaces.length > 0
      ? [leadingDrawerPlaces, ...baseDrawerPlaceGroups]
      : baseDrawerPlaceGroups;

  const totalConflicts = Math.max(0, syncStatus.conflictCount, conflicts.length);
  const hasConflicts = totalConflicts > 0;
  const isLocalProvider = isLocalSyncProvider(syncStatus.provider);

  const drawerSyncLabel =
    syncStatus.state === 'syncing'
      ? t('syncSyncing')
      : syncStatus.state === 'offline'
        ? t('syncOffline')
        : syncStatus.state === 'local' || (syncStatus.state === 'conflict' && isLocalProvider)
          ? t('syncLocal')
          : t('syncSynced');

  const totalPagesCount =
    tree?.totalPages ?? tree?.folders.reduce((sum, f) => sum + f.pages.length, 0) ?? 0;

  return (
    <>
      <header
        className={`mobile-appbar ${isSettingsScreen ? 'mobile-appbar--settings' : ''}`.trim()}
        data-testid="mobile-appbar"
      >
        {showBackButton ? (
          <Button
            variant="icon"
            className="mobile-appbar__back-btn"
            data-testid="mobile-back-btn"
            aria-label={t('back')}
            onClick={() => {
              if (isSettingsDetail) {
                setSettingsMobileSection(null);
              } else {
                void goBack();
              }
            }}
            icon={<BrulionIcon name="arrow-left" size={20} />}
          />
        ) : (
          <button
            type="button"
            className="mobile-appbar__avatar-btn"
            data-testid="mobile-avatar-btn"
            aria-label={t('openMenu')}
            title={vaultName}
            onClick={() => setMobileDrawerOpen(true)}
          >
            <span
              className={`mobile-vault-avatar ${mobileDrawerOpen ? 'mobile-vault-avatar--active' : ''}`.trim()}
              aria-hidden="true"
            >
              {vaultInitial}
            </span>
          </button>
        )}

        <div className="mobile-appbar__heading">
          {settingsDetailTitle ? (
            <div className="mobile-appbar__breadcrumb" data-testid="mobile-appbar-breadcrumb">
              <button
                type="button"
                className="mobile-appbar__crumb"
                data-testid="mobile-settings-back-crumb"
                onClick={() => setSettingsMobileSection(null)}
              >
                {t('navSettings')}
              </button>
              <BrulionIcon name="chevron-right" size={13} className="mobile-appbar__crumb-sep" />
              <span className="mobile-appbar__title">{settingsDetailTitle}</span>
            </div>
          ) : pageFolderCrumb ? (
            <div className="mobile-appbar__breadcrumb" data-testid="mobile-appbar-breadcrumb">
              <button
                type="button"
                className="mobile-appbar__crumb"
                onClick={() => void navigate({ destination: 'allPages' })}
              >
                {pageFolderCrumb}
              </button>
              <BrulionIcon name="chevron-right" size={13} className="mobile-appbar__crumb-sep" />
              <span className="mobile-appbar__title">{title}</span>
            </div>
          ) : (
            <div className="mobile-appbar__title">{title}</div>
          )}
        </div>

        <div className="mobile-appbar__actions" ref={overflowRef}>
          {isSettingsScreen && !isSettingsDetail ? (
            <button
              type="button"
              className={`b-btn b-btn--icon mobile-appbar__search-btn ${settingsSearchOpen ? 'mobile-appbar__search-btn--active' : ''}`.trim()}
              data-testid="mobile-settings-search-btn"
              aria-label={t('settingsSearchPlaceholder')}
              aria-expanded={settingsSearchOpen}
              onClick={() => setSettingsSearchOpen(!settingsSearchOpen)}
            >
              <BrulionIcon name="search" size={20} />
            </button>
          ) : null}

          {unreadNotifications > 0 ? (
            <button
              type="button"
              className="b-btn b-btn--icon mobile-appbar__notif-btn"
              data-testid="mobile-notifications-btn"
              aria-label={t('notificationsOpenAria')}
              aria-expanded={notificationsOpen}
              onClick={() => setNotificationsOpen(!notificationsOpen)}
            >
              <BrulionIcon name="bell" size={19} />
              <span
                className="mobile-appbar__notif-badge voice-meta"
                data-testid="mobile-notifications-badge"
              >
                {unreadNotifications > 9 ? '9+' : unreadNotifications}
              </span>
            </button>
          ) : null}

          {!isSettingsScreen && !isAgentsScreen ? (
            <button
              type="button"
              className="b-btn b-btn--icon mobile-appbar__inspector-btn"
              data-testid="mobile-inspector-btn"
              aria-label={t('openInspector')}
              aria-expanded={mobileInspectorOpen}
              onClick={() => setMobileInspectorOpen(!mobileInspectorOpen)}
            >
              <BrulionIcon name="panel-right" size={18} />
            </button>
          ) : null}

          <Button
            variant="icon"
            className="mobile-appbar__more-btn"
            data-testid="mobile-overflow-btn"
            aria-label={t('moreActions')}
            aria-expanded={overflowOpen}
            onClick={() => setOverflowOpen((prev) => !prev)}
            icon={<BrulionIcon name="ellipsis-vertical" size={19} />}
          />

          {overflowOpen ? (
            <div
              className="mobile-overflow-menu"
              role="menu"
              aria-label={t('mobileOverflowMenuAria')}
              data-testid="mobile-overflow-menu"
            >
              {toolbarItems.length > 0 ? (
                // The top bar's buttons of extensions, at the top of the More menu on phones.
                <div className="mobile-overflow-menu__card" data-testid="ext-contrib-toolbar">
                  {toolbarItems.map((item) => (
                    <button
                      key={contributionKey(item)}
                      type="button"
                      role="menuitem"
                      className="mobile-overflow-menu__item"
                      aria-busy={contributionBusyKey === contributionKey(item)}
                      data-testid={`ext-contrib-toolbar-${item.id}`}
                      onClick={() => {
                        setOverflowOpen(false);
                        void runContribution(item);
                      }}
                    >
                      <ContributionIcon name={item.icon} size={18} />
                      <span className="mobile-overflow-menu__label">{item.label}</span>
                    </button>
                  ))}
                </div>
              ) : null}
              <div className="mobile-overflow-menu__card">
                {showBackButton ? (
                  <button
                    type="button"
                    role="menuitem"
                    className="mobile-overflow-menu__item"
                    onClick={() => {
                      setOverflowOpen(false);
                      setMobileDrawerOpen(true);
                    }}
                  >
                    <BrulionIcon name="menu" size={18} />
                    <span className="mobile-overflow-menu__label">{t('openMenu')}</span>
                    <BrulionIcon
                      name="chevron-right"
                      size={15}
                      className="mobile-overflow-menu__chevron"
                    />
                  </button>
                ) : null}

                {!isAgentsScreen ? (
                  <button
                    type="button"
                    role="menuitem"
                    className="mobile-overflow-menu__item"
                    onClick={() => {
                      setOverflowOpen(false);
                      setMobileInspectorOpen(true);
                    }}
                  >
                    <BrulionIcon name="panel-right" size={18} />
                    <span className="mobile-overflow-menu__label">{t('openInspector')}</span>
                    <BrulionIcon
                      name="chevron-right"
                      size={15}
                      className="mobile-overflow-menu__chevron"
                    />
                  </button>
                ) : null}

                <button
                  type="button"
                  role="menuitem"
                  className="mobile-overflow-menu__item"
                  data-testid="mobile-overflow-notifications-btn"
                  onClick={() => {
                    setOverflowOpen(false);
                    setNotificationsOpen(true);
                  }}
                >
                  <BrulionIcon name="bell" size={18} />
                  <span className="mobile-overflow-menu__label">{t('notificationsTitle')}</span>
                  {unreadNotifications > 0 ? (
                    <span className="mobile-overflow-menu__count voice-meta">
                      {unreadNotifications}
                    </span>
                  ) : null}
                  <BrulionIcon
                    name="chevron-right"
                    size={15}
                    className="mobile-overflow-menu__chevron"
                  />
                </button>
              </div>

              <div className="mobile-overflow-menu__card">
                <button
                  type="button"
                  role="menuitem"
                  className="mobile-overflow-menu__item"
                  onClick={() => {
                    setOverflowOpen(false);
                    void createPage();
                  }}
                >
                  <BrulionIcon name="square-pen" size={18} />
                  <span className="mobile-overflow-menu__label">{t('newPage')}</span>
                </button>

                <button
                  type="button"
                  role="menuitem"
                  className="mobile-overflow-menu__item"
                  data-testid="mobile-overflow-switcher-btn"
                  onClick={() => {
                    setOverflowOpen(false);
                    setSwitcherOpen(true);
                  }}
                >
                  <BrulionIcon name="search" size={18} />
                  <span className="mobile-overflow-menu__label">{t('shortcutSwitcher')}</span>
                </button>

                <button
                  type="button"
                  role="menuitem"
                  className="mobile-overflow-menu__item"
                  data-testid="mobile-overflow-palette-btn"
                  onClick={() => {
                    setOverflowOpen(false);
                    setPaletteOpen(true);
                  }}
                >
                  <BrulionIcon name="command" size={18} />
                  <span className="mobile-overflow-menu__label">{t('shortcutPalette')}</span>
                </button>

                {activeDestination === 'journal' ? (
                  <button
                    type="button"
                    role="menuitem"
                    className="mobile-overflow-menu__item"
                    onClick={() => {
                      setOverflowOpen(false);
                      void navigate({ destination: 'calendar' });
                    }}
                  >
                    <BrulionIcon name="calendar-days" size={18} />
                    <span className="mobile-overflow-menu__label">{t('goToDay')}</span>
                    <BrulionIcon
                      name="chevron-right"
                      size={15}
                      className="mobile-overflow-menu__chevron"
                    />
                  </button>
                ) : null}

                {activeDestination === 'search' ? (
                  <button
                    type="button"
                    role="menuitem"
                    className="mobile-overflow-menu__item"
                    data-testid="mobile-overflow-replace-btn"
                    onClick={() => {
                      setOverflowOpen(false);
                      setGlobalReplaceOpen(true);
                    }}
                  >
                    <BrulionIcon name="arrow-left-right" size={18} />
                    <span className="mobile-overflow-menu__label">
                      {t('replaceOpenFromSearch')}
                    </span>
                  </button>
                ) : null}
              </div>

              <div className="mobile-overflow-menu__card">
                <button
                  type="button"
                  role="menuitem"
                  className="mobile-overflow-menu__item"
                  data-testid="mobile-overflow-docs-btn"
                  onClick={() => {
                    setOverflowOpen(false);
                    void toggleDocsVault();
                  }}
                >
                  <BrulionIcon name="circle-help" size={18} />
                  <span className="mobile-overflow-menu__label">
                    {isDocsVault ? t('docsBannerBackBtn') : t('docsNavLabel')}
                  </span>
                  <BrulionIcon
                    name="chevron-right"
                    size={15}
                    className="mobile-overflow-menu__chevron"
                  />
                </button>

                <button
                  type="button"
                  role="menuitem"
                  className="mobile-overflow-menu__item"
                  onClick={() => {
                    setOverflowOpen(false);
                    void navigate({ destination: 'settings' });
                  }}
                >
                  <BrulionIcon name="settings" size={18} />
                  <span className="mobile-overflow-menu__label">{t('navSettings')}</span>
                  <BrulionIcon
                    name="chevron-right"
                    size={15}
                    className="mobile-overflow-menu__chevron"
                  />
                </button>
              </div>
            </div>
          ) : null}
        </div>
      </header>

      <div className="mobile-pill-wrap">
        <nav className="mobile-pill" aria-label={t('appName')} data-testid="mobile-pill">
          {[
            ...pillItems.map((item) => {
              // One "Agents" tab holds both of its faces: the threads and the projects
              const active =
                activeDestination === item.id ||
                (item.id === 'agents' && activeDestination === 'projects');
              return {
                key: item.id,
                active,
                destination: item.id as DestinationKind | undefined,
                busy: undefined as boolean | undefined,
                testId: undefined as string | undefined,
                label: item.label,
                icon: item.icon,
                dot: Boolean(item.dot),
                onClick: () => void navigate({ destination: item.id }, { recordHistory: false }),
              };
            }),
            ...shownBottomNavItems.map((item) => {
              // An item that opens a view of its extension is current while that view shows.
              const active =
                item.actionKind === 'view' &&
                activeDestination === 'extension' &&
                canonicalExtensionId(activeExtensionId ?? '') ===
                  canonicalExtensionId(item.extension) &&
                (activeExtensionViewId ?? 'main') === (item.target || 'main');
              return {
                key: contributionKey(item),
                active,
                destination: undefined as DestinationKind | undefined,
                busy: contributionBusyKey === contributionKey(item),
                testId: `ext-contrib-bottomNav-${item.id}`,
                label: item.label,
                icon: <ContributionIcon name={item.icon} size={19} />,
                dot: false,
                onClick: () => void runContribution(item),
              };
            }),
          ].map((entry) => (
            <button
              key={entry.key}
              type="button"
              className={`mobile-pill__item ${entry.active ? 'mobile-pill__item--active' : ''}`.trim()}
              data-destination={entry.destination}
              aria-current={entry.active ? 'page' : undefined}
              aria-busy={entry.busy}
              data-testid={entry.testId}
              onClick={entry.onClick}
            >
              <span className="mobile-pill__icon-wrap">
                {entry.icon}
                {entry.dot ? (
                  <span className="shell-rail__dot shell-rail__dot--agent" aria-hidden="true" />
                ) : null}
              </span>
              <span className="mobile-pill__label">{entry.label}</span>
            </button>
          ))}
        </nav>
      </div>

      <Modal
        open={mobileDrawerOpen}
        onClose={() => setMobileDrawerOpen(false)}
        bare
        backdropClassName="mobile-drawer-scrim"
        className="mobile-drawer"
        ariaLabel={t('openMenu')}
        testId="mobile-drawer"
        dialogRef={drawerRef}
        initialFocus="none"
      >
            <div className="mobile-drawer__head">
              <button
                type="button"
                className="mobile-drawer__vault-btn"
                data-testid="mobile-vault-btn"
                aria-label={t('vaultSwitcherOpenAria')}
                onClick={() => {
                  setMobileDrawerOpen(false);
                  setVaultSwitcherOpen(true);
                }}
              >
                <span
                  className="mobile-vault-avatar mobile-vault-avatar--drawer"
                  aria-hidden="true"
                >
                  {vaultInitial}
                </span>
                <span className="mobile-drawer__vault-name">{vaultName}</span>
                <BrulionIcon
                  name="chevrons-up-down"
                  size={15}
                  className="shell-tree__vault-chevron"
                />
              </button>
              <Button
                variant="icon"
                aria-label={t('newPage')}
                onClick={() => {
                  setMobileDrawerOpen(false);
                  void createPage();
                }}
                icon={<BrulionIcon name="square-pen" size={19} />}
              />
            </div>

            <div className="mobile-drawer__scroll">
              {drawerPlaceGroups.map((group, groupIdx) => (
                <div key={group[0]?.id ?? groupIdx} className="mobile-drawer__group">
                  {group.map((place) => {
                    const active = activeDestination === place.id;
                    return (
                      <button
                        key={place.id}
                        type="button"
                        className={`mobile-drawer__place ${active ? 'mobile-drawer__place--active' : ''}`.trim()}
                        data-destination={place.id}
                        onClick={() => void navigate({ destination: place.id })}
                      >
                        <span className="mobile-drawer__place-icon">{place.icon}</span>
                        <span className="mobile-drawer__place-label">{place.label}</span>
                        <span className="mobile-drawer__place-trailing" aria-hidden="true">
                          {place.trailingCount !== undefined ? (
                            <span className="mobile-drawer__place-count voice-meta">
                              {place.trailingCount}
                            </span>
                          ) : null}
                          <BrulionIcon
                            name="chevron-right"
                            size={15}
                            className="mobile-drawer__place-chevron"
                          />
                        </span>
                      </button>
                    );
                  })}
                  {groupIdx === drawerPlaceGroups.length - 1 ? (
                    <button
                      type="button"
                      className={`mobile-drawer__place ${isDocsVault ? 'mobile-drawer__place--active' : ''}`.trim()}
                      data-testid="mobile-drawer-docs-btn"
                      onClick={() => {
                        setMobileDrawerOpen(false);
                        void toggleDocsVault();
                      }}
                    >
                      <span className="mobile-drawer__place-icon">
                        <BrulionIcon name="circle-help" size={20} />
                      </span>
                      <span className="mobile-drawer__place-label">
                        {isDocsVault ? t('docsBannerBackBtn') : t('docsNavLabel')}
                      </span>
                      <span className="mobile-drawer__place-trailing" aria-hidden="true">
                        <BrulionIcon
                          name="chevron-right"
                          size={15}
                          className="mobile-drawer__place-chevron"
                        />
                      </span>
                    </button>
                  ) : null}
                </div>
              ))}

              {pluginDestinations.length > 0 ? (
                <div className="mobile-drawer__group" data-testid="mobile-drawer-plugin-destinations">
                  {pluginDestinations.map((dest) => {
                    const key = `ext:${dest.extension}:${dest.viewId}`;
                    const active =
                      activeDestination === 'extension' &&
                      activeExtensionId === dest.extension &&
                      (activeExtensionViewId ?? 'main') === dest.viewId;
                    const safeIcon: BrulionIconName =
                      dest.icon in BRULION_ICONS ? (dest.icon as BrulionIconName) : 'puzzle';
                    return (
                      <button
                        key={key}
                        type="button"
                        className={`mobile-drawer__place ${active ? 'mobile-drawer__place--active' : ''}`.trim()}
                        data-destination="extension"
                        data-extension-id={dest.extension}
                        onClick={() =>
                          void navigate({
                            destination: 'extension',
                            extensionId: dest.extension,
                            viewId: dest.viewId,
                          })
                        }
                      >
                        <span className="mobile-drawer__place-icon">
                          <BrulionIcon name={safeIcon} size={20} />
                        </span>
                        <span className="mobile-drawer__place-label">{dest.label}</span>
                        <span className="mobile-drawer__place-trailing" aria-hidden="true">
                          <BrulionIcon
                            name="chevron-right"
                            size={15}
                            className="mobile-drawer__place-chevron"
                          />
                        </span>
                      </button>
                    );
                  })}
                </div>
              ) : null}

              <ExtensionSlot
                slot="sidebar"
                // The Gym's "Log workout set" is left out while the drawer shows the Gym itself.
                excludeExtensions={
                  drawerPlaceGroups.some((group) => group.some((place) => place.id === 'gym'))
                    ? ['silownia']
                    : undefined
                }
                onAfterRun={() => setMobileDrawerOpen(false)}
              />

              <div className="mobile-drawer__pages-section">
                <div className="mobile-drawer__pages-head">
                  <button
                    type="button"
                    className="mobile-drawer__pages-toggle"
                    aria-expanded={pagesExpanded}
                    onClick={() => setPagesExpanded((prev) => !prev)}
                  >
                    <span>{t('pages')}</span>
                    <span className="mobile-drawer__pages-count voice-meta">{totalPagesCount}</span>
                    <BrulionIcon
                      name={pagesExpanded ? 'chevron-down' : 'chevron-right'}
                      size={14}
                    />
                  </button>
                  <button
                    type="button"
                    className="mobile-drawer__pages-add"
                    aria-label={t('newPage')}
                    onClick={() => {
                      setMobileDrawerOpen(false);
                      void createPage();
                    }}
                  >
                    <BrulionIcon name="plus" size={17} />
                  </button>
                </div>

                {pagesExpanded && tree ? (
                  <div className="mobile-drawer__tree" data-testid="mobile-drawer-tree">
                    {(() => {
                      const drawerHasJournalPlace = leadingDrawerPlaces.some(
                        (place) => place.id === 'journal',
                      );
                      const renderMobileFolderNode = (node: FolderTreeNode): ReactNode => {
                        if (node.folder.systemKind === 'journals') {
                          if (drawerHasJournalPlace) return null;
                          return (
                            <button
                              key={node.id}
                              type="button"
                              className={`mobile-drawer__tree-row ${activeDestination === 'journal' ? 'mobile-drawer__place--active' : ''}`.trim()}
                              onClick={() => void navigate({ destination: 'journal' })}
                            >
                              <BrulionIcon
                                name="calendar-days"
                                size={18}
                                className="mobile-drawer__journal-icon"
                              />
                              <span className="shell-tree__row-title">{node.leafName}</span>
                            </button>
                          );
                        }

                        const isFolderExpanded = isFolderNodeExpanded(
                          node,
                          expandedFolders,
                          activePageAncestors,
                          MOBILE_EXPANSION_DEFAULTS,
                        );
                        const hasContent = node.children.length > 0 || node.pages.length > 0;

                        return (
                          <div
                            key={node.id}
                            className="mobile-drawer__folder"
                            data-folder-id={node.id}
                            data-depth={node.depth}
                          >
                            <button
                              type="button"
                              className="mobile-drawer__tree-row mobile-drawer__tree-row--folder"
                              aria-expanded={isFolderExpanded}
                              title={node.fullPath}
                              onClick={() => toggleFolder(node.id, isFolderExpanded)}
                              {...treeRowMenu.bind({
                                path: treeFolderPath(node.folder),
                                folder: true,
                                label: node.leafName,
                              })}
                            >
                              <BrulionIcon
                                name={isFolderExpanded ? 'chevron-down' : 'chevron-right'}
                                size={15}
                                className="mobile-drawer__tree-chevron"
                              />
                              <BrulionIcon
                                name={isFolderExpanded ? 'folder-open' : 'folder'}
                                size={16}
                                strokeWidth={1.85}
                                className="mobile-drawer__folder-icon"
                              />
                              <span className="shell-tree__row-title">{node.leafName}</span>
                              <span className="mobile-drawer__folder-count voice-meta">
                                {node.totalPageCount}
                              </span>
                            </button>

                            {isFolderExpanded && hasContent ? (
                              <div
                                className={`mobile-drawer__folder-children ${node.depth >= 2 ? 'mobile-drawer__folder-children--deep' : ''}`.trim()}
                                role="group"
                                aria-label={node.leafName}
                              >
                                {node.children.map((child) => renderMobileFolderNode(child))}
                                {node.pages.map((page) => {
                                  const active =
                                    activeDestination === 'page' && activePageId === page.id;
                                  return (
                                    <button
                                      key={page.id}
                                      type="button"
                                      className={`mobile-drawer__tree-row mobile-drawer__tree-row--page ${active ? 'mobile-drawer__place--active' : ''}`.trim()}
                                      onClick={() => void openPage(page.id)}
                                      {...treeRowMenu.bind({
                                        path: page.id,
                                        folder: false,
                                        label: page.title,
                                      })}
                                    >
                                      {page.encrypted ? (
                                        <BrulionIcon
                                          name="lock"
                                          size={15}
                                          strokeWidth={1.85}
                                          className="mobile-drawer__page-icon mobile-drawer__page-icon--encrypted"
                                          aria-label={t('encTreeEncryptedAria')}
                                        />
                                      ) : (
                                        <BrulionIcon
                                          name="file-text"
                                          size={16}
                                          strokeWidth={1.85}
                                          className="mobile-drawer__page-icon"
                                        />
                                      )}
                                      <span className="shell-tree__row-title">{page.title}</span>
                                    </button>
                                  );
                                })}
                              </div>
                            ) : null}
                          </div>
                        );
                      };

                      return mobileFolderTree.map((node) => renderMobileFolderNode(node));
                    })()}
                  </div>
                ) : null}
              </div>
            </div>

            <div
              className={`mobile-drawer__footer ${hasConflicts ? 'mobile-drawer__footer--has-conflicts' : ''}`.trim()}
            >
              {hasConflicts ? (
                <button
                  type="button"
                  className="mobile-drawer__conflicts-btn"
                  data-testid="mobile-conflicts-btn"
                  aria-label={t('conflictsOpenResolver')}
                  onClick={() => {
                    setMobileDrawerOpen(false);
                    setConflictModalOpen(true);
                  }}
                >
                  <BrulionIcon name="file-diff" size={17} />
                  <span className="mobile-drawer__conflicts-label">
                    {tp('syncConflict', totalConflicts)}
                  </span>
                  <span className="mobile-drawer__conflicts-action">
                    {t('conflictsOpenResolver')}
                  </span>
                  <BrulionIcon name="chevron-right" size={14} />
                </button>
              ) : null}
              <button
                type="button"
                className="mobile-drawer__foot-btn"
                data-testid="mobile-drawer-sync-btn"
                onClick={() => void openSettingsSection('sync')}
              >
                <BrulionIcon name="hard-drive" size={19} />
                <span>{drawerSyncLabel}</span>
              </button>
              <button
                type="button"
                className="mobile-drawer__foot-btn"
                aria-label={dark ? t('themeToggleLight') : t('themeToggleDark')}
                onClick={() => void setAppearance({ dark: !dark })}
              >
                {dark ? (
                  <BrulionIcon name="sun" size={19} />
                ) : (
                  <BrulionIcon name="moon" size={19} />
                )}
                <span>{t('themeShort')}</span>
              </button>
              <button
                type="button"
                className="mobile-drawer__foot-btn"
                data-destination="settings"
                data-testid="mobile-drawer-settings-btn"
                onClick={() => void navigate({ destination: 'settings' })}
              >
                <BrulionIcon name="settings" size={19} />
                <span>{t('navSettings')}</span>
              </button>
            </div>
        <Menu
          open={treeRowMenu.menuState !== null}
          onClose={treeRowMenu.close}
          anchor={
            treeRowMenu.menuState
              ? { x: treeRowMenu.menuState.x, y: treeRowMenu.menuState.y }
              : null
          }
          returnFocusTo={treeRowMenu.menuState?.returnFocusTo ?? null}
          closeOnWindowChange
          aria-label={treeRowMenu.menuState?.payload.label ?? ''}
          entries={
            treeRowMenu.menuState
              ? contributionMenuEntries(folderMenuItems, t('extSlotMenuGroup'), (item) => {
                  const row = treeRowMenu.menuState?.payload;
                  treeRowMenu.close();
                  if (!row) return;
                  setMobileDrawerOpen(false);
                  void runContribution(item, { path: row.path, folder: row.folder });
                })
              : []
          }
          itemTestIdPrefix="mobile-tree-ctx-"
          testId="mobile-tree-context-menu"
        />
      </Modal>

      <Modal
        open={mobileInspectorOpen}
        onClose={() => setMobileInspectorOpen(false)}
        bare
        backdropClassName="mobile-drawer-scrim mobile-drawer-scrim--right"
        className="mobile-inspector-drawer"
        ariaLabel={t('openInspector')}
        testId="mobile-inspector"
        dialogRef={inspectorDrawerRef}
        initialFocus="none"
      >
            <div className="mobile-inspector-drawer__head">
              <span className="mobile-inspector-drawer__title">{t('inspectorTitle')}</span>
              <Button
                variant="icon"
                data-testid="mobile-inspector-close"
                aria-label={t('closeInspector')}
                onClick={() => setMobileInspectorOpen(false)}
                icon={<BrulionIcon name="x" size={18} />}
              />
            </div>
            <div className="mobile-inspector-drawer__body">
              <ViewErrorBoundary scope="inspector" layout="panel" frame="shell-inspector">
                <Inspector />
              </ViewErrorBoundary>
            </div>
      </Modal>
    </>
  );
}
