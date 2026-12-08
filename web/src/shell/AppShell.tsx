import { Minimize2 } from 'lucide-react';
import { useEffect } from 'react';
import { Button, Spinner, ToastStack } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from '@/views/AgentsView';
import { AllPagesView } from '@/views/AllPagesView';
import { AttachmentsView } from '@/views/AttachmentsView';
import { CalendarView } from '@/views/CalendarView';
import { CanvasView } from '@/views/CanvasView';
import { ExtensionsView } from '@/views/ExtensionsView';
import { FlashcardsView } from '@/views/FlashcardsView';
import { GraphView } from '@/views/GraphView';
import { HabitsView } from '@/views/HabitsView';
import { JournalView } from '@/views/JournalView';
import { PageView } from '@/views/PageView';
import { ProjectsView } from '@/views/ProjectsView';
import { SearchView } from '@/views/SearchView';
import { SettingsView } from '@/views/SettingsView';
import { TagsView } from '@/views/TagsView';
import { TasksView } from '@/views/TasksView';
import { AppLockModal } from './AppLockModal';
import { CommandPalette } from './CommandPalette';
import { ConflictResolverModal } from './ConflictResolverModal';
import { DrawingBoardModal } from './DrawingBoardModal';
import { GlobalReplaceModal } from './GlobalReplaceModal';
import { Inspector } from './Inspector';
import { LockScreenOverlay } from './LockScreenOverlay';
import { MobileChrome } from './MobileChrome';
import { MobileKeyboardBar } from './MobileKeyboardBar';
import { NotificationCenterPopover } from './NotificationCenterPopover';
import { PageTree } from './PageTree';
import { QuickSwitcher } from './QuickSwitcher';
import { Rail } from './Rail';
import { ShortcutsModal } from './ShortcutsModal';
import { StatusBar } from './StatusBar';
import { TabStrip } from './TabStrip';
import { TemplatePickerModal } from './TemplatePickerModal';
import { ThemePagesModal } from './ThemePagesModal';
import { useViewport } from './useViewport';
import { VaultMaintenanceModal } from './VaultMaintenanceModal';
import { VaultSwitcherModal } from './VaultSwitcherModal';

export function AppShell() {
  const { t } = useI18n();
  const viewport = useViewport();

  const ready = useAppStore((s) => s.ready);
  const error = useAppStore((s) => s.error);
  const bootstrap = useAppStore((s) => s.bootstrap);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const activePage = useAppStore((s) => s.activePage);
  const splitPage = useAppStore((s) => s.splitPage);
  const sidebarOpen = useAppStore((s) => s.sidebarOpen);
  const inspectorOpen = useAppStore((s) => s.inspectorOpen);
  const focusMode = useAppStore((s) => s.focusMode);
  const paletteOpen = useAppStore((s) => s.paletteOpen);
  const switcherOpen = useAppStore((s) => s.switcherOpen);
  const shortcutsOpen = useAppStore((s) => s.shortcutsOpen);
  const conflictModalOpen = useAppStore((s) => s.conflictModalOpen);
  const vaultSwitcherOpen = useAppStore((s) => s.vaultSwitcherOpen);
  const globalReplaceOpen = useAppStore((s) => s.globalReplaceOpen);
  const notificationsOpen = useAppStore((s) => s.notificationsOpen);
  const maintenanceModalOpen = useAppStore((s) => s.maintenanceModalOpen);
  const templatePickerOpen = useAppStore((s) => s.templatePickerOpen);
  const appLockModalOpen = useAppStore((s) => s.appLockModalOpen);
  const themePagesModalOpen = useAppStore((s) => s.themePagesModalOpen);
  const drawingBoardOpen = useAppStore((s) => s.drawingBoardOpen);
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  const pinConfigured = useAppStore((s) => s.lockStatus.pinConfigured);
  const idleTimeoutMinutes = useAppStore((s) => s.lockStatus.idleTimeoutMinutes);
  const lockOnBackground = useAppStore((s) => s.lockStatus.lockOnBackground);
  const toasts = useAppStore((s) => s.toasts);
  const reportLockActivity = useAppStore((s) => s.reportLockActivity);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const setSwitcherOpen = useAppStore((s) => s.setSwitcherOpen);
  const setShortcutsOpen = useAppStore((s) => s.setShortcutsOpen);
  const setGlobalReplaceOpen = useAppStore((s) => s.setGlobalReplaceOpen);
  const toggleInspector = useAppStore((s) => s.toggleInspector);
  const toggleFocusMode = useAppStore((s) => s.toggleFocusMode);
  const setFocusMode = useAppStore((s) => s.setFocusMode);
  const createPage = useAppStore((s) => s.createPage);
  const navigate = useAppStore((s) => s.navigate);
  const openPage = useAppStore((s) => s.openPage);
  const closeSplitPane = useAppStore((s) => s.closeSplitPane);
  const dismissToast = useAppStore((s) => s.dismissToast);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isLocked) return;

      const mod = event.ctrlKey || event.metaKey;
      const lower = event.key.toLowerCase();

      if (mod && event.shiftKey && lower === 'h') {
        event.preventDefault();
        setGlobalReplaceOpen(!globalReplaceOpen);
        return;
      }
      if (mod && lower === 'k') {
        event.preventDefault();
        setPaletteOpen(!paletteOpen);
        return;
      }
      if (mod && lower === 'o') {
        event.preventDefault();
        setSwitcherOpen(!switcherOpen);
        return;
      }
      if (mod && event.key === '\\') {
        event.preventDefault();
        toggleInspector();
        return;
      }
      if (event.key === 'F8') {
        event.preventDefault();
        toggleFocusMode();
        return;
      }
      if (mod && lower === 'n') {
        event.preventDefault();
        void createPage();
        return;
      }
      if (mod && lower === 'j') {
        event.preventDefault();
        void navigate({ destination: 'journal' });
        return;
      }
      if (mod && event.key === '/') {
        event.preventDefault();
        setShortcutsOpen(!shortcutsOpen);
        return;
      }
      const target = event.target instanceof HTMLElement ? event.target : null;
      const isEditable = Boolean(
        target &&
          (target.tagName === 'INPUT' ||
            target.tagName === 'TEXTAREA' ||
            target.tagName === 'SELECT' ||
            target.isContentEditable),
      );
      if (
        !isEditable &&
        !event.ctrlKey &&
        !event.metaKey &&
        !event.altKey &&
        event.key === '?'
      ) {
        event.preventDefault();
        setShortcutsOpen(!shortcutsOpen);
        return;
      }
      if (
        event.key === 'Escape' &&
        focusMode &&
        !paletteOpen &&
        !switcherOpen &&
        !shortcutsOpen &&
        !conflictModalOpen &&
        !vaultSwitcherOpen &&
        !globalReplaceOpen &&
        !notificationsOpen &&
        !maintenanceModalOpen &&
        !templatePickerOpen &&
        !appLockModalOpen &&
        !themePagesModalOpen &&
        !drawingBoardOpen
      ) {
        event.preventDefault();
        setFocusMode(false);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    isLocked,
    paletteOpen,
    switcherOpen,
    shortcutsOpen,
    conflictModalOpen,
    vaultSwitcherOpen,
    globalReplaceOpen,
    notificationsOpen,
    maintenanceModalOpen,
    templatePickerOpen,
    appLockModalOpen,
    themePagesModalOpen,
    drawingBoardOpen,
    focusMode,
    setPaletteOpen,
    setSwitcherOpen,
    setShortcutsOpen,
    setGlobalReplaceOpen,
    toggleInspector,
    toggleFocusMode,
    setFocusMode,
    createPage,
    navigate,
  ]);

  useEffect(() => {
    if (!ready || !pinConfigured || isLocked) return;
    if (idleTimeoutMinutes <= 0 && !lockOnBackground) return;

    let lastPing = 0;
    const onUserActivity = () => {
      const now = Date.now();
      if (now - lastPing < 30_000) return;
      lastPing = now;
      void reportLockActivity('activity');
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') {
        void reportLockActivity('background');
      } else if (document.visibilityState === 'visible') {
        void reportLockActivity('foreground');
      }
    };

    window.addEventListener('pointerdown', onUserActivity, { passive: true });
    window.addEventListener('keydown', onUserActivity, { passive: true });
    document.addEventListener('visibilitychange', onVisibilityChange);
    const tickTimer =
      idleTimeoutMinutes > 0
        ? window.setInterval(() => {
            void reportLockActivity('tick');
          }, 30_000)
        : null;

    return () => {
      window.removeEventListener('pointerdown', onUserActivity);
      window.removeEventListener('keydown', onUserActivity);
      document.removeEventListener('visibilitychange', onVisibilityChange);
      if (tickTimer !== null) {
        window.clearInterval(tickTimer);
      }
    };
  }, [ready, pinConfigured, isLocked, idleTimeoutMinutes, lockOnBackground, reportLockActivity]);

  if (error) {
    return (
      <div className="app-shell app-shell--error" data-testid="app-shell-error" role="alert">
        <p className="app-shell__error-message">{error}</p>
        <Button
          variant="primary"
          data-testid="app-shell-retry-btn"
          onClick={() => void bootstrap()}
        >
          {t('retry')}
        </Button>
      </div>
    );
  }

  if (!ready) {
    return (
      <div className="app-shell" style={{ alignItems: 'center', justifyContent: 'center' }}>
        <Spinner size={22} label={t('appName')} />
      </div>
    );
  }

  const isMobileChrome = viewport.usesPill;
  const isDesktop = viewport.mode === 'desktop';
  const showDesktopTree =
    isDesktop &&
    !focusMode &&
    sidebarOpen &&
    activeDestination !== 'settings' &&
    activeDestination !== 'agents';
  const showDesktopInspector =
    isDesktop &&
    !focusMode &&
    inspectorOpen &&
    activeDestination !== 'settings' &&
    activeDestination !== 'agents';

  const currentViewTitle = (() => {
    switch (activeDestination) {
      case 'journal':
        return t('navJournal');
      case 'calendar':
        return t('navCalendar');
      case 'tasks':
        return t('navTasks');
      case 'flashcards':
        return t('navFlashcards');
      case 'habits':
        return t('navHabits');
      case 'canvas':
        return t('navCanvas');
      case 'allPages':
        return t('navAllPages');
      case 'tags':
        return t('navTags');
      case 'graph':
        return t('navGraph');
      case 'search':
        return t('navSearch');
      case 'attachments':
        return t('navAttachments');
      case 'agents':
        return t('navAgents');
      case 'projects':
        return t('navProjects');
      case 'extensions':
        return t('navExtensions');
      case 'settings':
        return t('navSettings');
      case 'page':
        return activePage?.title ?? t('untitledPage');
    }
  })();

  const renderActiveView = () => {
    switch (activeDestination) {
      case 'journal':
        return <JournalView compact={isMobileChrome} focusMode={focusMode} />;
      case 'page':
        return <PageView compact={isMobileChrome} focusMode={focusMode} />;
      case 'tasks':
        return <TasksView />;
      case 'calendar':
        return <CalendarView />;
      case 'flashcards':
        return <FlashcardsView />;
      case 'habits':
        return <HabitsView />;
      case 'canvas':
        return <CanvasView />;
      case 'search':
        return <SearchView />;
      case 'attachments':
        return <AttachmentsView />;
      case 'allPages':
        return <AllPagesView />;
      case 'tags':
        return <TagsView />;
      case 'graph':
        return <GraphView />;
      case 'agents':
        return <AgentsView compact={isMobileChrome} />;
      case 'projects':
        return <ProjectsView />;
      case 'extensions':
        return <ExtensionsView />;
      case 'settings':
        return <SettingsView compact={isMobileChrome} />;
    }
  };

  return (
    <div
      className="app-shell"
      data-testid="app-shell"
      data-viewport={viewport.mode}
      data-focus-mode={focusMode ? 'true' : 'false'}
    >
      {isMobileChrome && !focusMode ? <MobileChrome title={currentViewTitle} /> : null}
      <MobileKeyboardBar />

      <div className="app-shell__body">
        {!isMobileChrome && !focusMode ? <Rail tablet={!isDesktop} /> : null}

        {showDesktopTree ? <PageTree /> : null}

        <div className="shell-workspace">
          {isDesktop && !focusMode ? <TabStrip /> : null}

          <div
            className={`shell-sheet-wrap ${focusMode ? 'shell-sheet-wrap--focus' : ''} ${isMobileChrome ? 'shell-sheet-wrap--mobile' : ''} ${isDesktop && !focusMode && splitPage ? 'shell-sheet-wrap--split' : ''}`.trim()}
          >
            <main className="shell-sheet" aria-label={currentViewTitle}>
              {focusMode ? (
                <Button
                  variant="secondary"
                  size="sm"
                  className="focus-exit-btn"
                  icon={<Minimize2 size={14} />}
                  onClick={() => setFocusMode(false)}
                >
                  {t('exitFocusMode')}
                </Button>
              ) : null}
              {renderActiveView()}
            </main>
            {isDesktop && !focusMode && splitPage ? (
              <section
                className="shell-sheet shell-sheet--split"
                aria-label={splitPage.title || t('untitledPage')}
              >
                <PageView
                  pageOverride={splitPage}
                  isSplitPane
                  onCloseSplitPane={closeSplitPane}
                  onPromoteSplitPane={() => {
                    const targetId = splitPage.id;
                    closeSplitPane();
                    void openPage(targetId);
                  }}
                />
              </section>
            ) : null}
          </div>
        </div>

        {showDesktopInspector ? <Inspector /> : null}
      </div>

      {isDesktop && !focusMode ? <StatusBar /> : null}

      <CommandPalette />
      <QuickSwitcher />
      <VaultSwitcherModal />
      <GlobalReplaceModal />
      <ConflictResolverModal />
      <ShortcutsModal />
      <VaultMaintenanceModal />
      <TemplatePickerModal />
      <AppLockModal />
      <ThemePagesModal />
      <DrawingBoardModal />
      <NotificationCenterPopover mobile={isMobileChrome} />
      <LockScreenOverlay />
      <ToastStack toasts={toasts} onDismiss={dismissToast} closeLabel={t('close')} />
    </div>
  );
}
