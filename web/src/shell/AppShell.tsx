import { ArrowLeft, BookOpen, Minimize2, PanelRight } from 'lucide-react';
import { Suspense, useEffect, useState, type ReactNode } from 'react';
import { Button, Modal, Spinner, ToastStack } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  ipcReportUiState,
  isDesktopTauri,
  isTauriRuntime,
  registerActiveBrowserClient,
  startWebReminderWatcher,
  subscribeAutomationRuleFired,
  subscribePwaInstalled,
  subscribeScheduleRan,
  subscribeSyncProgress,
  type HotkeyBindingDto,
} from '@/rpc';
import {
  subscribeEphemeralPluginApproval,
  subscribeExtensionNotify,
  subscribeExtensionTimers,
} from '@/rpc/nativeBridge';
import {
  findViewReplacement,
  isDestinationEnabled,
  luauExtensionsKey,
} from '@/shell/destinations';
import { hasBlockingOverlay } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { applyStoredTypographyPreferences } from './ObsidianSettingsPanels';
import { BasesView } from '@/views/BasesView';
import { JournalView, requestJournalTodayFocus } from '@/views/JournalView';
import { PageView, requestPageTitleFocus } from '@/views/PageView';
import { ViewErrorBoundary } from './ErrorBoundary';
import { Inspector } from './Inspector';
import { useAndroidBackSync } from './androidBack';
import { lazyWithPreload, scheduleIdlePreload } from './lazyShell';
import { AndroidPlatformBridge } from './AndroidPlatformBridge';
import { CommandPalette } from './CommandPalette';
import { LazyModalFallback } from './LazyModalFallback';
import { LockScreenOverlay } from './LockScreenOverlay';
import { MobileChrome } from './MobileChrome';
import { MobileKeyboardBar } from './MobileKeyboardBar';
import { NotificationCenterPopover } from './NotificationCenterPopover';
import { OverlayErrorBoundary } from './OverlayErrorBoundary';
import { PageTree } from './PageTree';
import { ExtensionWrapSlot } from './ExtensionSlotHost';
import { isProtectedSlot } from './slotResolver';
import { QuickSwitcher } from './QuickSwitcher';
import { Rail } from './Rail';
import { StatusBar } from './StatusBar';
import { TabStrip } from './TabStrip';
import { FolderActionModal } from './FolderActionModal';
import { TemplatePickerModal } from './TemplatePickerModal';
import { QuickCaptureModal } from './QuickCaptureWindow';
import { LiveDictationBar } from './LiveDictationBar';
import { MediaFullscreen } from './MediaFullscreen';
import { MediaNowPlaying } from './MediaNowPlaying';
import { ShellAiReportDialog } from './ShellAiReportDialog';
import { ShellExtensionApproval } from './ShellExtensionApproval';
import { ShellExtensionQuestion } from './ShellExtensionQuestion';
import { UnsavedSourceQuestion } from './UnsavedSourceQuestion';
import { useUnsavedSources } from './sourceSaves';
import { ShellExtensionSettings } from './ShellExtensionSettings';
import { ShellMacroDialog } from './ShellMacroDialog';
import { ShellPwaBanner } from './ShellPwaBanner';
import { ShellTimerBanner } from './ShellTimerBanner';
import { ShellUpdateBanner } from './ShellUpdateBanner';
import { TrayCalendarPreviewModal } from './TrayCalendarPopup';
import { WritingDialog } from './WritingDialog';
import { useToastSlot } from './toastSlot';
import { useAppLockActivity } from './useAppLockActivity';
import { useEncryptedNotesLock } from './useEncryptedNotesLock';
import { useExtensionReactions } from './useExtensionReactions';
import { useExtensionShortcuts } from './useExtensionShortcuts';
import { useNativeAppEvents } from './useNativeAppEvents';
import { useViewport } from './useViewport';
import { useWebviewRecoveryNotice } from './useWebviewRecoveryNotice';
import { recordQaAppearance, recordQaDestination, recordQaSurface } from './qaCoverage';

// Every view but the first one (Journal, and Page — which the page window and the page tree
// also import) is split into its own chunk so the entry bundle the WebView parses before the
// first paint stays lean. The chunks of the phone's bottom-bar views are warmed at idle even
// there (`warm`); the others are warmed one at a time on bigger screens (`scheduleIdlePreload`).
const TasksView = lazyWithPreload(
  () => import('@/views/TasksView').then((m) => ({ default: m.TasksView })),
  { warm: true },
);
const SearchView = lazyWithPreload(
  () => import('@/views/SearchView').then((m) => ({ default: m.SearchView })),
  { warm: true },
);
const AllPagesView = lazyWithPreload(() =>
  import('@/views/AllPagesView').then((m) => ({ default: m.AllPagesView })),
);
const TagsView = lazyWithPreload(() =>
  import('@/views/TagsView').then((m) => ({ default: m.TagsView })),
);
const ChatSidePane = lazyWithPreload(() =>
  import('./ChatSidePane').then((m) => ({ default: m.ChatSidePane })),
);
const SettingsView = lazyWithPreload(() =>
  import('@/views/SettingsView').then((m) => ({ default: m.SettingsView })),
);
const AgentsView = lazyWithPreload(() =>
  import('@/views/AgentsView').then((m) => ({ default: m.AgentsView })),
);
const ProjectsView = lazyWithPreload(() =>
  import('@/views/ProjectsView').then((m) => ({ default: m.ProjectsView })),
);
const AttachmentsView = lazyWithPreload(() =>
  import('@/views/AttachmentsView').then((m) => ({ default: m.AttachmentsView })),
);
const ExtensionsView = lazyWithPreload(() =>
  import('@/views/ExtensionsView').then((m) => ({ default: m.ExtensionsView })),
);
const ExtensionHostView = lazyWithPreload(() =>
  import('@/views/ExtensionHostView').then((m) => ({ default: m.ExtensionHostView })),
);
const CanvasView = lazyWithPreload(() =>
  import('@/views/CanvasView').then((m) => ({ default: m.CanvasView })),
);
const PdfTabView = lazyWithPreload(() =>
  import('@/views/PdfTabView').then((m) => ({ default: m.PdfTabView })),
);
const WebViewerView = lazyWithPreload(() =>
  import('@/views/WebViewerView').then((m) => ({ default: m.WebViewerView })),
);
const GraphView = lazyWithPreload(() =>
  import('@/views/GraphView').then((m) => ({ default: m.GraphView })),
);
const CalendarView = lazyWithPreload(
  () => import('@/views/CalendarView').then((m) => ({ default: m.CalendarView })),
  { warm: true },
);
const FlashcardsView = lazyWithPreload(() =>
  import('@/views/FlashcardsView').then((m) => ({ default: m.FlashcardsView })),
);
const HabitsView = lazyWithPreload(() =>
  import('@/views/HabitsView').then((m) => ({ default: m.HabitsView })),
);
const GymView = lazyWithPreload(() =>
  import('@/views/GymView').then((m) => ({ default: m.GymView })),
);

// Heavy modals only mount (and fetch their chunk) when their open flag is set.
const DrawingBoardModal = lazyWithPreload(() =>
  import('./DrawingBoardModal').then((m) => ({ default: m.DrawingBoardModal })),
);
const ScanView = lazyWithPreload(() =>
  import('@/views/m10a/scan/ScanView').then((m) => ({ default: m.ScanView })),
);
const VaultMaintenanceModal = lazyWithPreload(() =>
  import('./VaultMaintenanceModal').then((m) => ({ default: m.VaultMaintenanceModal })),
);
const ThemePagesModal = lazyWithPreload(() =>
  import('./ThemePagesModal').then((m) => ({ default: m.ThemePagesModal })),
);
const ConflictResolverModal = lazyWithPreload(() =>
  import('./ConflictResolverModal').then((m) => ({ default: m.ConflictResolverModal })),
);
const SyncDeletionGuardModal = lazyWithPreload(() =>
  import('./SyncDeletionGuardModal').then((m) => ({ default: m.SyncDeletionGuardModal })),
);
const GlobalReplaceModal = lazyWithPreload(() =>
  import('./GlobalReplaceModal').then((m) => ({ default: m.GlobalReplaceModal })),
);
const VaultSwitcherModal = lazyWithPreload(() =>
  import('./VaultSwitcherModal').then((m) => ({ default: m.VaultSwitcherModal })),
);
const AppLockModal = lazyWithPreload(() =>
  import('./AppLockModal').then((m) => ({ default: m.AppLockModal })),
);
const ShortcutsModal = lazyWithPreload(() =>
  import('./ShortcutsModal').then((m) => ({ default: m.ShortcutsModal })),
);
const ComponentGallery = lazyWithPreload(() =>
  import('@/components/gallery/ComponentGallery').then((m) => ({ default: m.ComponentGallery })),
);
const IntroView = lazyWithPreload(() =>
  import('@/views/IntroView').then((m) => ({ default: m.IntroView })),
);
const StartView = lazyWithPreload(() =>
  import('@/views/StartView').then((m) => ({ default: m.StartView })),
);
const LogsView = lazyWithPreload(() =>
  import('@/views/LogsView').then((m) => ({ default: m.LogsView })),
);

export function AppShell() {
  const { t } = useI18n();
  const viewport = useViewport();
  useAndroidBackSync();

  const ready = useAppStore((s) => s.ready);
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const error = useAppStore((s) => s.error);
  const bootstrap = useAppStore((s) => s.bootstrap);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const goBack = useAppStore((s) => s.goBack);
  const goForward = useAppStore((s) => s.goForward);
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);
  const closeTab = useAppStore((s) => s.closeTab);
  const selectTab = useAppStore((s) => s.selectTab);
  const activePage = useAppStore((s) => s.activePage);
  const splitPage = useAppStore((s) => s.splitPage);
  const splitDirection = useAppStore((s) => s.splitDirection);
  const sidebarOpen = useAppStore((s) => s.sidebarOpen);
  const inspectorOpen = useAppStore((s) => s.inspectorOpen);
  const focusMode = useAppStore((s) => s.focusMode);
  const runCommand = useAppStore((s) => s.runCommand);
  const [customHotkeys, setCustomHotkeys] = useState<HotkeyBindingDto[]>([]);
  const [tabletInspectorOpen, setTabletInspectorOpen] = useState(false);
  const paletteOpen = useAppStore((s) => s.paletteOpen);
  const switcherOpen = useAppStore((s) => s.switcherOpen);
  const shortcutsOpen = useAppStore((s) => s.shortcutsOpen);
  const conflictModalOpen = useAppStore((s) => s.conflictModalOpen);
  const syncDeletionGuardOpen = useAppStore((s) => s.syncDeletionGuardOpen);
  const setSyncProgress = useAppStore((s) => s.setSyncProgress);
  const loadSyncPendingDeletions = useAppStore((s) => s.loadSyncPendingDeletions);
  const vaultSwitcherOpen = useAppStore((s) => s.vaultSwitcherOpen);
  const globalReplaceOpen = useAppStore((s) => s.globalReplaceOpen);
  const notificationsOpen = useAppStore((s) => s.notificationsOpen);
  const maintenanceModalOpen = useAppStore((s) => s.maintenanceModalOpen);
  const templatePickerOpen = useAppStore((s) => s.templatePickerOpen);
  const appLockModalOpen = useAppStore((s) => s.appLockModalOpen);
  const themePagesModalOpen = useAppStore((s) => s.themePagesModalOpen);
  const drawingBoardOpen = useAppStore((s) => s.drawingBoardOpen);
  const scanViewOpen = useAppStore((s) => s.scanViewOpen);
  const folderModal = useAppStore((s) => s.folderModal);
  const aiReportTarget = useAppStore((s) => s.aiReportTarget);
  const writingDialog = useAppStore((s) => s.writingDialog);
  const macroDialog = useAppStore((s) => s.macroDialog);
  const extensionApprovalTarget = useAppStore((s) => s.extensionApprovalTarget);
  const extensionQuestion = useAppStore((s) => s.extensionQuestion);
  const extensionSettingsTarget = useAppStore((s) => s.extensionSettingsTarget);
  const mediaFullscreen = useAppStore((s) => Boolean(s.mediaPlayer?.fullscreenOpen));
  const introOpen = useAppStore((s) => s.introOpen);
  const componentGalleryOpen = useAppStore((s) => s.componentGalleryOpen);
  const startScreenOpen = useAppStore((s) => s.startScreenOpen);
  const logsOpen = useAppStore((s) => s.logsOpen);
  const quickCaptureOpen = useAppStore((s) => s.quickCaptureOpen);
  const trayPreviewOpen = useAppStore((s) => s.trayPreviewOpen);
  const platform = useAppStore((s) => s.platform);
  const loadUserMacros = useAppStore((s) => s.loadUserMacros);
  const loadExtensionContributions = useAppStore((s) => s.loadExtensionContributions);
  const followLuauExtensions = useAppStore((s) => s.followLuauExtensions);
  const hydrateExtensionTimers = useAppStore((s) => s.hydrateExtensionTimers);
  const applyExtensionTimersEvent = useAppStore((s) => s.applyExtensionTimersEvent);
  const handleExtensionNotifyEvent = useAppStore((s) => s.handleExtensionNotifyEvent);
  const openEphemeralPluginApproval = useAppStore((s) => s.openEphemeralPluginApproval);
  const notebookLuau = useAppStore((s) => luauExtensionsKey(s.extensions));
  const pushToast = useAppStore((s) => s.pushToast);
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  const openedBehindLock = useAppStore((s) => s.openedBehindLock);
  const unsavedSources = useUnsavedSources((s) => s.asked);
  const pinConfigured = useAppStore((s) => s.lockStatus.pinConfigured);
  const idleTimeoutMinutes = useAppStore((s) => s.lockStatus.idleTimeoutMinutes);
  const lockOnBackground = useAppStore((s) => s.lockStatus.lockOnBackground);
  const toasts = useAppStore((s) => s.toasts);
  const toastSlot = useToastSlot();
  const reportLockActivity = useAppStore((s) => s.reportLockActivity);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const setSwitcherOpen = useAppStore((s) => s.setSwitcherOpen);
  const setShortcutsOpen = useAppStore((s) => s.setShortcutsOpen);
  const setGlobalReplaceOpen = useAppStore((s) => s.setGlobalReplaceOpen);
  const toggleSidebar = useAppStore((s) => s.toggleSidebar);
  const toggleInspector = useAppStore((s) => s.toggleInspector);
  const toggleChatSidePane = useAppStore((s) => s.toggleChatSidePane);
  const chatSidePaneOpen = useAppStore((s) => s.chatSidePaneOpen);
  const dictationOpen = useAppStore((s) => s.dictationOpen);
  const startDictation = useAppStore((s) => s.startDictation);
  const stopDictation = useAppStore((s) => s.stopDictation);
  const toggleFocusMode = useAppStore((s) => s.toggleFocusMode);
  const setFocusMode = useAppStore((s) => s.setFocusMode);
  const createPage = useAppStore((s) => s.createPage);
  const navigate = useAppStore((s) => s.navigate);
  const openPage = useAppStore((s) => s.openPage);
  const closeSplitPane = useAppStore((s) => s.closeSplitPane);
  const dismissToast = useAppStore((s) => s.dismissToast);
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const toggleDocsVault = useAppStore((s) => s.toggleDocsVault);
  const uiLayout = useAppStore((s) => s.uiLayout);
  const extensions = useAppStore((s) => s.extensions);
  const extensionOverlay = useAppStore((s) => s.extensionOverlay);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const activeExtensionId = useAppStore((s) => s.activeExtensionId);
  const activeExtensionViewId = useAppStore((s) => s.activeExtensionViewId);
  const bypassedViewReplacements = useAppStore((s) => s.bypassedViewReplacements);
  const bypassViewReplacement = useAppStore((s) => s.bypassViewReplacement);
  const dark = useAppStore((s) => s.dark);
  const language = useAppStore((s) => s.language);
  const density = useAppStore((s) => s.density);
  const borderlessSheet = useAppStore((s) => s.borderlessSheet);
  const editorSourceMode = useAppStore((s) => Boolean(s.settings?.editorSourceMode));
  const vimMode = useAppStore((s) => s.vimModeEnabled || Boolean(s.settings?.vimMode));
  const showTabBar = uiLayout?.tabBar ?? true;

  // Record rendered destination & appearance profile for automated QA coverage checks.
  useEffect(() => {
    if (!ready || introOpen || startScreenOpen) return;
    recordQaDestination(activeDestination);
  }, [ready, introOpen, startScreenOpen, activeDestination]);

  useEffect(() => {
    if (!ready || introOpen || startScreenOpen) return;
    const qaViewport = viewport.isLandscapePhone
      ? 'landscape'
      : viewport.mode === 'phone'
        ? viewport.width <= 375
          ? 'narrow'
          : 'portrait'
        : viewport.mode;
    recordQaAppearance({
      theme: dark ? 'dark' : 'light',
      language,
      density,
      borderlessSheet,
      viewport: qaViewport,
      editorMode: editorSourceMode ? 'source' : 'outliner',
      vimMode,
    });
  }, [
    ready,
    introOpen,
    startScreenOpen,
    dark,
    language,
    density,
    borderlessSheet,
    viewport.isLandscapePhone,
    viewport.mode,
    viewport.width,
    editorSourceMode,
    vimMode,
  ]);

  // Restore persisted typography preferences (readable line length, strict breaks, zoom, custom fonts)
  useEffect(() => {
    applyStoredTypographyPreferences();
  }, []);

  useWebviewRecoveryNotice(ready);

  // Wire browser/WASM parity client, reminder notification watcher, and PWA install toast
  useEffect(() => {
    if (isTauriRuntime()) return;
    registerActiveBrowserClient(client ?? null);
    const stopWatcher = client ? startWebReminderWatcher(client) : () => {};
    const unsubInstalled = subscribePwaInstalled(() => {
      pushToast({
        id: 'pwa-installed',
        message: t('pwaBannerInstalledToast'),
        tone: 'success',
      });
    });
    return () => {
      stopWatcher();
      unsubInstalled();
      registerActiveBrowserClient(null);
    };
  }, [client, pushToast, t]);

  // Subscribe to native live sync progress & check any paused deletion-guard state
  useEffect(() => {
    if (!ready) return;
    void loadSyncPendingDeletions();
    return subscribeSyncProgress((progress) => {
      setSyncProgress(progress.running ? progress : null);
    });
  }, [ready, setSyncProgress, loadSyncPendingDeletions]);

  // Load extension UI slot contributions whenever the active vault changes
  useEffect(() => {
    if (!ready) return;
    void loadExtensionContributions();
  }, [ready, vaultPath, loadExtensionContributions]);

  // The app's VM follows the notebook's Luau that is on and approved: what it registers (the
  // palette's commands and views, items, a theme) is known only once the VM has run it.
  useEffect(() => {
    if (!ready || isLocked) return;
    followLuauExtensions();
  }, [ready, isLocked, vaultPath, language, notebookLuau, followLuauExtensions]);

  // Load user macros when the active vault changes and when the interface language does: the
  // engine names the built-in macros in the language it has.
  useEffect(() => {
    if (!ready) return;
    void loadUserMacros();
  }, [ready, vaultPath, language, loadUserMacros]);

  // Subscribe to native reactive vault automation rule & background schedule events
  useEffect(() => {
    if (!ready || !isTauriRuntime()) return;
    const unsubRule = subscribeAutomationRuleFired((evt) => {
      if (evt.ok) {
        pushToast({
          id: `vault-rule-${evt.ruleId}-${evt.timestampMs}`,
          message: evt.summary ? `${evt.ruleName}: ${evt.summary}` : evt.ruleName,
          tone: 'success',
        });
      } else if (evt.summary) {
        pushToast({
          id: `vault-rule-err-${evt.ruleId}-${evt.timestampMs}`,
          message: `${evt.ruleName}: ${evt.summary}`,
          tone: 'danger',
        });
      }
    });
    const unsubSched = subscribeScheduleRan((evt) => {
      if (!evt.ok && evt.message) {
        pushToast({
          id: `sched-err-${evt.ruleId}-${Date.now()}`,
          message: evt.message,
          tone: 'danger',
        });
      }
    });
    return () => {
      unsubRule();
      unsubSched();
    };
  }, [ready, pushToast]);

  useExtensionReactions(ready);

  // Hydrate persistent extension timers and subscribe to live timer/notify/ephemeral-approval events while unlocked.
  useEffect(() => {
    if (!ready || !isTauriRuntime() || isLocked) return;
    void hydrateExtensionTimers();
    const unsubTimers = subscribeExtensionTimers((evt) => {
      applyExtensionTimersEvent(evt);
    });
    const unsubNotify = subscribeExtensionNotify((evt) => {
      handleExtensionNotifyEvent(evt);
    });
    const unsubEphemeralApproval = subscribeEphemeralPluginApproval((pending) => {
      if (!useAppStore.getState().lockStatus.locked) {
        openEphemeralPluginApproval(pending);
      }
    });
    return () => {
      unsubTimers();
      unsubNotify();
      unsubEphemeralApproval();
    };
  }, [
    ready,
    vaultPath,
    isLocked,
    hydrateExtensionTimers,
    applyExtensionTimersEvent,
    handleExtensionNotifyEvent,
    openEphemeralPluginApproval,
  ]);

  // The desktop app's events: control requests, navigation, `brulion://` links, tray actions.
  useNativeAppEvents(ready, platform);
  // The keys the extensions' commands suggest, where nothing else has them (docs/EXTENSIONS.md).
  useExtensionShortcuts();

  // Keep native IPC server informed of the active destination & page
  useEffect(() => {
    if (!ready || !isDesktopTauri(platform)) return;
    void ipcReportUiState({
      destination: activeDestination,
      pageId: activePage?.id ?? '',
      pageTitle: activePage?.title ?? '',
      focused: typeof document !== 'undefined' ? document.hasFocus() : true,
    });
  }, [ready, platform, activeDestination, activePage?.id, activePage?.title]);

  // Load and inject enabled CSS snippets into a managed <style> tag
  // (A locked shell refuses to list them: those of a notebook with a PIN come after the unlock.)
  useEffect(() => {
    if (!ready || !client || isLocked) return;
    let cancelled = false;
    const loadSnippets = () => {
      void client
        .call('snippets.list', {})
        .then((res) => {
          if (cancelled) return;
          const combined = res.snippets
            .filter((sn) => sn.enabled && sn.css.trim().length > 0)
            .map((sn) => sn.css.replace(/<\/style/gi, '/* blocked */'))
            .join('\n\n');
          let styleEl = document.getElementById('brulion-user-snippets') as HTMLStyleElement | null;
          if (!combined) {
            if (styleEl) styleEl.textContent = '';
            return;
          }
          if (!styleEl) {
            styleEl = document.createElement('style');
            styleEl.id = 'brulion-user-snippets';
            document.head.appendChild(styleEl);
          }
          styleEl.textContent = combined;
        })
        .catch(() => {
          // Ignore transports without snippets support
        });
    };
    loadSnippets();
    window.addEventListener('brulion-snippets-changed', loadSnippets);
    return () => {
      cancelled = true;
      window.removeEventListener('brulion-snippets-changed', loadSnippets);
    };
  }, [ready, client, isLocked, vaultPath]);

  // Load custom hotkeys overrides from .brulion/hotkeys.json (after the unlock, as the snippets)
  useEffect(() => {
    if (!ready || !client || isLocked) return;
    let cancelled = false;
    const loadHotkeys = () => {
      void client
        .call('hotkeys.list', {})
        .then((res) => {
          if (!cancelled) setCustomHotkeys(res.bindings);
        })
        .catch(() => {
          if (!cancelled) setCustomHotkeys([]);
        });
    };
    loadHotkeys();
    window.addEventListener('brulion-hotkeys-changed', loadHotkeys);
    return () => {
      cancelled = true;
      window.removeEventListener('brulion-hotkeys-changed', loadHotkeys);
    };
  }, [ready, client, isLocked, vaultPath]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const liveState = useAppStore.getState();
      if (liveState.lockStatus.locked) return;

      const mod = event.ctrlKey || event.metaKey;
      if (event.defaultPrevented) return;
      if (liveState.introOpen || liveState.startScreenOpen) return;

      const lower = event.key.toLowerCase();
      const target =
        event.target instanceof HTMLElement
          ? event.target
          : event.target instanceof Node
            ? event.target.parentElement
            : null;
      const isTerminalHost = (node: HTMLElement | null) =>
        Boolean(node && node.closest('.cide-term__screen, [data-keys-owner="terminal"]'));
      const isNodeEditable = (node: HTMLElement | null) =>
        Boolean(
          node &&
            (node.tagName === 'INPUT' ||
              node.tagName === 'TEXTAREA' ||
              node.tagName === 'SELECT' ||
              node.isContentEditable ||
              node.getAttribute('role') === 'textbox' ||
              isTerminalHost(node)),
        );
      if (isTerminalHost(target)) {
        // Terminal owns every key chord (Ctrl+W, Ctrl+N, Ctrl+J, Ctrl+K, ?, Alt+arrows…).
        return;
      }
      const isEditable = isNodeEditable(target);

      const normalizeChord = (raw: string): string =>
        raw
          .trim()
          .replace(/\bMeta\b/gi, 'Ctrl')
          .replace(/\bCmd\b/gi, 'Ctrl')
          .replace(/\bMod\b/gi, 'Ctrl')
          .toLowerCase();
      const keyToken =
        event.key === ' '
          ? 'Space'
          : event.key.length === 1
            ? event.key.toUpperCase()
            : event.key;
      const isDefaultOverridden = (...commandIds: string[]): boolean =>
        customHotkeys.some((b) => commandIds.includes(b.commandId));

      // Honor user custom hotkeys first (never hijack single-key typing in inputs unless Ctrl/Meta/Alt held)
      if (
        customHotkeys.length > 0 &&
        !['Control', 'Shift', 'Alt', 'Meta'].includes(event.key) &&
        (!isEditable || mod || event.altKey)
      ) {
        const parts: string[] = [];
        if (mod) parts.push('Ctrl');
        if (event.altKey) parts.push('Alt');
        if (event.shiftKey) parts.push('Shift');
        parts.push(keyToken);
        const pressed = parts.join('+').toLowerCase();
        const match = customHotkeys.find(
          (b) => b.keys !== '__unset__' && normalizeChord(b.keys) === pressed,
        );
        if (match) {
          event.preventDefault();
          if (match.commandId === 'go-journal' || match.commandId === 'nav.journal') {
            requestJournalTodayFocus({ editable: true });
          }
          void runCommand(match.commandId);
          return;
        }
      }

      if (mod && event.shiftKey && lower === 'f' && !isDefaultOverridden('go-search')) {
        event.preventDefault();
        void navigate({ destination: 'search' });
        return;
      }
      if (
        mod &&
        event.shiftKey &&
        lower === 'l' &&
        !isDefaultOverridden('go-agents') &&
        isDestinationEnabled('agents', liveState.extensions, liveState.platform)
      ) {
        event.preventDefault();
        void navigate({ destination: 'agents' });
        return;
      }
      if (
        mod &&
        event.shiftKey &&
        lower === 'h' &&
        !isDefaultOverridden('global-replace', 'search.globalReplace')
      ) {
        event.preventDefault();
        setGlobalReplaceOpen(!globalReplaceOpen);
        return;
      }
      if (
        mod &&
        event.shiftKey &&
        lower === 'b' &&
        !isDefaultOverridden('open-docs', 'toggle-docs', 'vault.toggleDocs')
      ) {
        event.preventDefault();
        void toggleDocsVault();
        return;
      }
      if (
        mod &&
        !event.shiftKey &&
        !event.altKey &&
        lower === 'k' &&
        !isDefaultOverridden('open-palette', 'shell.palette')
      ) {
        event.preventDefault();
        setPaletteOpen(!paletteOpen);
        return;
      }
      if (
        mod &&
        !event.shiftKey &&
        !event.altKey &&
        lower === 'o' &&
        !isDefaultOverridden('open-switcher', 'shell.switcher')
      ) {
        event.preventDefault();
        setSwitcherOpen(!switcherOpen);
        return;
      }
      if (
        mod &&
        !event.shiftKey &&
        !event.altKey &&
        lower === 'b' &&
        activeDestination !== 'settings' &&
        (!isEditable || activeDestination === 'agents' || activeDestination === 'projects') &&
        !isDefaultOverridden('toggle-sidebar', 'shell.toggleSidebar')
      ) {
        event.preventDefault();
        toggleSidebar();
        return;
      }
      if (
        mod &&
        event.key === '\\' &&
        !isDefaultOverridden('toggle-inspector', 'shell.toggleInspector')
      ) {
        event.preventDefault();
        if (viewport.mode === 'tablet' && !viewport.usesPill) {
          setTabletInspectorOpen((open) => !open);
        } else {
          toggleInspector();
        }
        return;
      }
      if (mod && event.altKey && !event.shiftKey && lower === 'w' && !isDefaultOverridden('open-weekly')) {
        event.preventDefault();
        void liveState.openPeriodicNote('weekly');
        return;
      }
      if (mod && event.altKey && !event.shiftKey && lower === 'm' && !isDefaultOverridden('open-monthly')) {
        event.preventDefault();
        void liveState.openPeriodicNote('monthly');
        return;
      }
      if (mod && event.altKey && lower === 'c') {
        event.preventDefault();
        toggleChatSidePane();
        return;
      }
      if (mod && event.shiftKey && lower === 'd') {
        event.preventDefault();
        if (dictationOpen) stopDictation();
        else if (platform !== 'android') startDictation(activeDestination === 'agents' ? 'chat' : 'editor');
        return;
      }
      if (event.key === 'F8' && !isDefaultOverridden('toggle-focus', 'shell.focusMode')) {
        event.preventDefault();
        toggleFocusMode();
        return;
      }
      if (
        mod &&
        !event.shiftKey &&
        !event.altKey &&
        lower === 'n' &&
        !isDefaultOverridden('new-page', 'page.new')
      ) {
        event.preventDefault();
        // The new page's title takes the focus, selected, so typing names the page right away.
        void createPage().then((created) => {
          if (created) requestPageTitleFocus(created.id);
        });
        return;
      }
      if (mod && !event.altKey && !event.shiftKey && event.key === ',' && !isDefaultOverridden('go-settings')) {
        event.preventDefault();
        void navigate({ destination: 'settings' });
        return;
      }
      if (mod && !event.altKey && lower === 'e') {
        event.preventDefault();
        // Ctrl+E: Markdown source ↔ outline; Ctrl+Shift+E: Reading ↔ outline (PageView listens).
        window.dispatchEvent(
          new CustomEvent(
            event.shiftKey ? 'brulion:toggle-reading-mode' : 'brulion:toggle-source-mode',
          ),
        );
        return;
      }
      if (mod && !event.altKey && !event.shiftKey && lower === 't' && !isDefaultOverridden('new-tab')) {
        event.preventDefault();
        // New tab: the catalog's `new-tab` command (the list of all pages in a fresh tab).
        void runCommand('new-tab');
        return;
      }
      if (
        mod &&
        !event.shiftKey &&
        !event.altKey &&
        lower === 'j' &&
        !isDefaultOverridden('go-journal', 'nav.journal')
      ) {
        event.preventDefault();
        requestJournalTodayFocus({ editable: true });
        void navigate({ destination: 'journal' });
        return;
      }
      // The pre-Rust app's navigation keys: Alt+←/→ back and forward (outside text fields, where
      // Alt+arrows belong to the editor), Ctrl+W closes the tab, Ctrl+(Shift+)Tab cycles tabs,
      // F2 renames the open page.
      {
        const inText = isNodeEditable(target);
        if (event.altKey && !mod && !event.shiftKey && !inText) {
          if (event.key === 'ArrowLeft') {
            event.preventDefault();
            void goBack();
            return;
          }
          if (event.key === 'ArrowRight') {
            event.preventDefault();
            void goForward();
            return;
          }
        }
        if (mod && !event.altKey && !event.shiftKey && lower === 'w' && activeTabId) {
          const activeTab = tabs.find((tab) => tab.id === activeTabId);
          event.preventDefault();
          if (!activeTab?.pinned) {
            void closeTab(activeTabId);
          }
          return;
        }
        if (mod && !event.altKey && event.key === 'Tab' && tabs.length > 1) {
          event.preventDefault();
          const idx = tabs.findIndex((tab) => tab.id === activeTabId);
          const next = tabs[(Math.max(0, idx) + (event.shiftKey ? -1 : 1) + tabs.length) % tabs.length];
          if (next) void selectTab(next.id);
          return;
        }
        if (event.key === 'F2' && !mod && !event.altKey && !inText && activeDestination === 'page') {
          const pageId =
            useAppStore.getState().activePageId ?? useAppStore.getState().activePage?.id;
          event.preventDefault();
          if (pageId) {
            requestPageTitleFocus(pageId);
          } else {
            window.dispatchEvent(new CustomEvent('brulion:focus-page-title'));
          }
          return;
        }
      }
      if (
        mod &&
        !event.altKey &&
        (event.key === '/' || event.code === 'Slash') &&
        !isDefaultOverridden('show-shortcuts', 'shell.shortcuts')
      ) {
        event.preventDefault();
        setShortcutsOpen(!shortcutsOpen);
        return;
      }
      if (
        !isEditable &&
        !event.ctrlKey &&
        !event.metaKey &&
        !event.altKey &&
        event.key === '?' &&
        !isDefaultOverridden('show-shortcuts', 'shell.shortcuts')
      ) {
        event.preventDefault();
        setShortcutsOpen(!shortcutsOpen);
        return;
      }
      if (event.key === 'Escape' && focusMode) {
        if (event.defaultPrevented || isEditable) return;
        const hasOverlayOpen =
          hasBlockingOverlay() ||
          paletteOpen ||
          switcherOpen ||
          shortcutsOpen ||
          conflictModalOpen ||
          syncDeletionGuardOpen ||
          vaultSwitcherOpen ||
          globalReplaceOpen ||
          notificationsOpen ||
          maintenanceModalOpen ||
          templatePickerOpen ||
          appLockModalOpen ||
          themePagesModalOpen ||
          drawingBoardOpen ||
          scanViewOpen ||
          Boolean(folderModal) ||
          Boolean(aiReportTarget) ||
          Boolean(writingDialog?.open) ||
          Boolean(macroDialog) ||
          Boolean(extensionApprovalTarget) ||
          Boolean(extensionQuestion) ||
          Boolean(extensionSettingsTarget) ||
          mediaFullscreen ||
          dictationOpen ||
          introOpen ||
          startScreenOpen ||
          logsOpen ||
          quickCaptureOpen ||
          trayPreviewOpen ||
          Boolean(document.querySelector('[role="dialog"], [role="alertdialog"]'));
        if (!hasOverlayOpen) {
          event.preventDefault();
          setFocusMode(false);
        }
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
    syncDeletionGuardOpen,
    vaultSwitcherOpen,
    globalReplaceOpen,
    notificationsOpen,
    maintenanceModalOpen,
    templatePickerOpen,
    appLockModalOpen,
    themePagesModalOpen,
    drawingBoardOpen,
    scanViewOpen,
    folderModal,
    aiReportTarget,
    writingDialog,
    macroDialog,
    extensionApprovalTarget,
    extensionQuestion,
    extensionSettingsTarget,
    mediaFullscreen,
    introOpen,
    startScreenOpen,
    logsOpen,
    quickCaptureOpen,
    trayPreviewOpen,
    focusMode,
    setPaletteOpen,
    setSwitcherOpen,
    setShortcutsOpen,
    setGlobalReplaceOpen,
    toggleSidebar,
    toggleInspector,
    toggleChatSidePane,
    dictationOpen,
    startDictation,
    stopDictation,
    platform,
    activeDestination,
    toggleFocusMode,
    setFocusMode,
    createPage,
    navigate,
    toggleDocsVault,
    customHotkeys,
    runCommand,
    goBack,
    goForward,
    tabs,
    activeTabId,
    closeTab,
    selectTab,
    viewport.mode,
    viewport.usesPill,
  ]);

  useEncryptedNotesLock();

  const locksByItself = pinConfigured && (idleTimeoutMinutes > 0 || lockOnBackground);
  useAppLockActivity(locksByItself);

  useEffect(() => {
    if (!ready || !locksByItself || isLocked) return;
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') {
        void reportLockActivity('background');
      } else if (document.visibilityState === 'visible') {
        void reportLockActivity('foreground');
      }
    };

    document.addEventListener('visibilitychange', onVisibilityChange);
    const tickTimer =
      idleTimeoutMinutes > 0
        ? window.setInterval(() => {
            void reportLockActivity('tick');
          }, 30_000)
        : null;

    return () => {
      document.removeEventListener('visibilitychange', onVisibilityChange);
      if (tickTimer !== null) {
        window.clearInterval(tickTimer);
      }
    };
  }, [ready, locksByItself, isLocked, idleTimeoutMinutes, reportLockActivity]);

  // Warm deferred view/modal chunks once the shell is interactive so later
  // navigation feels instant without inflating the startup bundle: one chunk per idle
  // slice, and on a phone only the bottom bar's views (parsing competes with scrolling there).
  const gentlePreload = viewport.usesPill || platform === 'android';
  useEffect(() => {
    if (!ready) return;
    return scheduleIdlePreload(1200, { gentle: gentlePreload });
  }, [ready, gentlePreload]);

  const isMobileChrome = viewport.usesPill;
  const isDesktop = viewport.mode === 'desktop';
  const isTablet = viewport.mode === 'tablet' && !isMobileChrome;
  const isAgentsDestination =
    activeDestination === 'agents' || activeDestination === 'projects';
  const hideTabletRail =
    isTablet && (activeDestination === 'settings' || isAgentsDestination);
  const showDesktopTree =
    isDesktop &&
    !focusMode &&
    sidebarOpen &&
    activeDestination !== 'settings' &&
    !isAgentsDestination;
  const showDesktopInspector =
    isDesktop &&
    !focusMode &&
    inspectorOpen &&
    activeDestination !== 'settings' &&
    !isAgentsDestination;
  const showTabletInspectorToggle =
    ready &&
    !error &&
    isTablet &&
    !focusMode &&
    activeDestination !== 'settings' &&
    !isAgentsDestination;
  const showTabletInspectorSheet = showTabletInspectorToggle && tabletInspectorOpen;

  useEffect(() => {
    if (!ready || error || introOpen || startScreenOpen) return;
    if (!isMobileChrome && !focusMode && !hideTabletRail) recordQaSurface('desktop-rail');
    if (showDesktopTree) recordQaSurface('page-tree');
    if (isDesktop && !focusMode && showTabBar) recordQaSurface('tab-strip');
    if (isDesktop && !focusMode) recordQaSurface('status-bar');
    if (showDesktopInspector || showTabletInspectorSheet) recordQaSurface('desktop-inspector');
  }, [
    ready,
    error,
    introOpen,
    startScreenOpen,
    isMobileChrome,
    isDesktop,
    focusMode,
    hideTabletRail,
    showDesktopTree,
    showTabBar,
    showDesktopInspector,
    showTabletInspectorSheet,
  ]);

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

  if (!ready && isLocked) {
    // The app started locked: the shell gives nothing of the notebook before the unlock.
    return (
      <div className="app-shell">
        <AndroidPlatformBridge />
        <LockScreenOverlay />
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
      case 'gym':
        return t('navGym');
      case 'canvas':
        return t('navCanvas');
      case 'bases':
        return t('navBases');
      case 'pdf':
        return t('pdfViewerTitle');
      case 'webViewer':
        return t('navWebViewer');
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
      case 'extension': {
        const dest = extensionOverlay?.destinations.find(
          (d) =>
            d.extension === activeExtensionId &&
            d.viewId === (activeExtensionViewId ?? 'main'),
        );
        return dest?.label ?? activeExtensionId ?? t('navExtensions');
      }
      case 'settings':
        return t('navSettings');
      case 'page':
        return activePage?.title ?? t('untitledPage');
    }
  })();

  const lazyFallback = (
    <div className="shell-lazy-fallback" data-testid="shell-lazy-fallback">
      <Spinner size={20} label={t('loading')} />
    </div>
  );

  // Every dialog, sheet and popover the shell mounts has a boundary of its own: one that fails
  // to render says so in a small dialog ("Try again", "Close") and the window goes on
  // (docs/TAURI.md "When a view fails to render"). `close` clears its open flag in the store.
  const overlay = (name: string, open: boolean, close: (() => void) | undefined, node: ReactNode) => (
    <OverlayErrorBoundary name={name} open={open} onClose={close}>
      {node}
    </OverlayErrorBoundary>
  );

  const renderLazyModal = (
    name: string,
    open: boolean,
    close: (() => void) | undefined,
    node: ReactNode,
  ) =>
    open
      ? overlay(
          name,
          open,
          close,
          <Suspense
            fallback={
              // The assistant's pane is a dialog on a phone only; the lock screen, drawn over the
              // dialog, needs the keys for its passphrase.
              <LazyModalFallback
                holdKeys={!isLocked && (name !== 'chat-pane' || isMobileChrome)}
                onClose={close}
              />
            }
          >
            {node}
          </Suspense>,
        )
      : null;

  const store = useAppStore.getState;

  const viewReplacement = !bypassedViewReplacements[activeDestination]
    ? findViewReplacement({
        destination: activeDestination,
        overlay: extensionOverlay,
        extensions,
        restrictedMode,
      })
    : null;

  // The side panel follows the page: another page is another try.
  const inspectorResetKey = `${activeDestination}|${activePage?.id ?? ''}`;

  // What the view's boundary retries on: going anywhere else renders the view anew.
  const viewResetKey = [
    activeDestination,
    activeTabId ?? '',
    activeDestination === 'page' ? (activePage?.id ?? '') : '',
    activeDestination === 'extension' ? `${activeExtensionId ?? ''}/${activeExtensionViewId ?? ''}` : '',
    viewReplacement ? `${viewReplacement.extension}/${viewReplacement.view}` : '',
  ].join('|');

  const renderActiveView = () => {
    if (viewReplacement) {
      return (
        <ExtensionHostView
          extensionId={viewReplacement.extension}
          viewId={viewReplacement.view}
          title={currentViewTitle}
          replacedBuiltin={activeDestination}
          onUseBuiltin={() => bypassViewReplacement(activeDestination)}
        />
      );
    }

    const wrapIfAllowed = (node: ReactNode) =>
      isProtectedSlot(activeDestination) || activeDestination === 'extension' ? (
        node
      ) : (
        <ExtensionWrapSlot
          slot={activeDestination}
          params={{ destination: activeDestination, compact: isMobileChrome }}
        >
          {node}
        </ExtensionWrapSlot>
      );

    switch (activeDestination) {
      case 'journal':
        return wrapIfAllowed(<JournalView compact={isMobileChrome} focusMode={focusMode} />);
      case 'page':
        return wrapIfAllowed(<PageView compact={isMobileChrome} focusMode={focusMode} />);
      case 'tasks':
        return wrapIfAllowed(<TasksView />);
      case 'calendar':
        return wrapIfAllowed(<CalendarView />);
      case 'flashcards':
        return wrapIfAllowed(<FlashcardsView />);
      case 'habits':
        return wrapIfAllowed(<HabitsView />);
      case 'gym':
        return wrapIfAllowed(<GymView />);
      case 'canvas':
        return wrapIfAllowed(<CanvasView />);
      case 'bases':
        return wrapIfAllowed(<BasesView />);
      case 'pdf':
        return wrapIfAllowed(<PdfTabView />);
      case 'webViewer':
        return wrapIfAllowed(<WebViewerView />);
      case 'search':
        return wrapIfAllowed(<SearchView />);
      case 'attachments':
        return wrapIfAllowed(<AttachmentsView />);
      case 'allPages':
        return wrapIfAllowed(<AllPagesView />);
      case 'tags':
        return wrapIfAllowed(<TagsView />);
      case 'graph':
        return wrapIfAllowed(<GraphView />);
      case 'agents':
        return wrapIfAllowed(<AgentsView compact={isMobileChrome} />);
      case 'projects':
        return wrapIfAllowed(<ProjectsView />);
      case 'extensions':
        return <ExtensionsView />;
      case 'extension':
        return (
          <ExtensionHostView
            extensionId={activeExtensionId ?? ''}
            viewId={activeExtensionViewId ?? 'main'}
            title={currentViewTitle}
          />
        );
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
      data-dictating={dictationOpen ? 'true' : 'false'}
      data-agents-unified={isAgentsDestination && !viewReplacement ? 'true' : undefined}
    >
      <div
        className="app-shell__stage"
        style={{
          display: 'flex',
          flexDirection: 'column',
          flex: 1,
          minHeight: 0,
          width: '100%',
        }}
        inert={introOpen || startScreenOpen || undefined}
        aria-hidden={introOpen || startScreenOpen || undefined}
      >
        {isMobileChrome && !focusMode ? <MobileChrome title={currentViewTitle} /> : null}
        <MobileKeyboardBar />

        <div className="app-shell__body">
        {!isMobileChrome && !focusMode && !hideTabletRail ? <Rail tablet={!isDesktop} /> : null}

        {showDesktopTree ? (
          <ViewErrorBoundary
            key={openedBehindLock}
            scope="page-tree"
            layout="panel"
            frame="shell-tree"
          >
            <PageTree />
          </ViewErrorBoundary>
        ) : null}

        <div className="shell-workspace">
          <div className="shell-banners" data-testid="shell-banners">
            <ShellTimerBanner compact={isMobileChrome} />
            {isDocsVault && !focusMode ? (
              <div
                className="docs-vault-banner"
                data-testid="docs-vault-banner"
                role="region"
                aria-label={t('docsBannerTitle')}
              >
                <div className="docs-vault-banner__info">
                  <BookOpen size={15} className="docs-vault-banner__icon" aria-hidden="true" />
                  <span className="docs-vault-banner__title">{t('docsBannerTitle')}</span>
                  {!isMobileChrome ? (
                    <span className="docs-vault-banner__hint">{t('docsBannerHint')}</span>
                  ) : null}
                </div>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-testid="docs-back-to-vault-btn"
                  icon={<ArrowLeft size={14} />}
                  onClick={() => void toggleDocsVault()}
                >
                  {t('docsBannerBackBtn')}
                </Button>
              </div>
            ) : null}
            <ShellUpdateBanner compact={isMobileChrome} />
            <ShellPwaBanner compact={isMobileChrome} />
          </div>
          {isDesktop && !focusMode && showTabBar ? <TabStrip /> : null}
          {isTablet && !focusMode && activeDestination === 'settings' ? (
            <div
              className="tablet-settings-bar"
              data-testid="tablet-settings-back-bar"
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 'var(--brulion-space-2)',
                padding: 'var(--brulion-space-2) var(--brulion-space-3)',
                background: 'var(--brulion-bg-pane)',
                borderBottom: '1px solid var(--brulion-border-subtle)',
                flexShrink: 0,
              }}
            >
              <Button
                type="button"
                variant="ghost"
                size="sm"
                icon={<ArrowLeft size={15} />}
                data-testid="tablet-settings-back-btn"
                onClick={() => {
                  if (store().historyBack.length > 0) {
                    void goBack();
                  } else {
                    void navigate({ destination: 'journal' });
                  }
                }}
              >
                {t('back')}
              </Button>
              <span style={{ fontWeight: 600, fontSize: 'var(--brulion-text-body)' }}>
                {t('navSettings')}
              </span>
            </div>
          ) : null}

          <div
            className={`shell-sheet-wrap ${focusMode ? 'shell-sheet-wrap--focus' : ''} ${isMobileChrome ? 'shell-sheet-wrap--mobile' : ''} ${activeDestination === 'settings' ? 'shell-sheet-wrap--settings' : ''} ${isDesktop && !focusMode && splitPage ? 'shell-sheet-wrap--split' : ''} ${isDesktop && !focusMode && splitPage && splitDirection === 'horizontal' ? 'shell-sheet-wrap--split-horizontal' : ''}`.trim()}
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
              <ViewErrorBoundary
                // (`CanvasView` follows the lock by itself, and its sketch is nowhere else.)
                key={activeDestination === 'canvas' ? 'canvas' : openedBehindLock}
                scope="view"
                name={activeDestination}
                resetKey={viewResetKey}
                action={
                  viewReplacement
                    ? {
                        label: t('extUseBuiltinView'),
                        onClick: () => bypassViewReplacement(activeDestination),
                        testId: 'render-error-use-builtin',
                      }
                    : undefined
                }
              >
                <Suspense fallback={lazyFallback}>{renderActiveView()}</Suspense>
              </ViewErrorBoundary>
            </main>
            {isDesktop && !focusMode && splitPage ? (
              <section
                className="shell-sheet shell-sheet--split"
                aria-label={splitPage.title || t('untitledPage')}
              >
                <ViewErrorBoundary
                  scope="split"
                  resetKey={splitPage.id}
                  onClose={closeSplitPane}
                >
                  <PageView
                    pageOverride={splitPage}
                    isSplitPane
                    onCloseSplitPane={closeSplitPane}
                    onPromoteSplitPane={() => {
                      const targetId = splitPage.id;
                      void closeSplitPane().then((closed) => {
                        if (closed) void openPage(targetId);
                      });
                    }}
                  />
                </ViewErrorBoundary>
              </section>
            ) : null}
          </div>
        </div>

        {showDesktopInspector ? (
          <ViewErrorBoundary
            scope="inspector"
            layout="panel"
            frame="shell-inspector"
            resetKey={inspectorResetKey}
          >
            <Inspector />
          </ViewErrorBoundary>
        ) : null}
        {showTabletInspectorToggle && !showTabletInspectorSheet ? (
          <button
            type="button"
            className="tablet-inspector-fab"
            data-testid="tablet-inspector-toggle"
            aria-label={t('openInspector')}
            title={`${t('openInspector')} (Ctrl+\\)`}
            onClick={() => setTabletInspectorOpen(true)}
          >
            <PanelRight size={17} aria-hidden="true" />
          </button>
        ) : null}
        <Modal
          open={showTabletInspectorSheet}
          onClose={() => setTabletInspectorOpen(false)}
          bare
          backdropClassName="mobile-drawer-scrim mobile-drawer-scrim--right"
          className="mobile-inspector-drawer"
          ariaLabel={t('inspectorTitle')}
          testId="tablet-inspector-sheet"
        >
              <div className="mobile-inspector-drawer__head">
                <span className="mobile-inspector-drawer__title">{t('inspectorTitle')}</span>
                <Button
                  variant="icon"
                  data-testid="tablet-inspector-close"
                  aria-label={t('closeInspector')}
                  onClick={() => setTabletInspectorOpen(false)}
                  icon={<Minimize2 size={16} />}
                />
              </div>
              <div className="mobile-inspector-drawer__body">
                <ViewErrorBoundary
            scope="inspector"
            layout="panel"
            frame="shell-inspector"
            resetKey={inspectorResetKey}
          >
                  <Inspector />
                </ViewErrorBoundary>
              </div>
        </Modal>
        {renderLazyModal(
          'chat-pane',
          chatSidePaneOpen,
          () => store().setChatSidePaneOpen(false),
          <ChatSidePane compact={isMobileChrome} />,
        )}
      </div>

        <LiveDictationBar />
        <MediaNowPlaying />
        {isDesktop && !focusMode ? <StatusBar /> : null}
      </div>
      {overlay(
        'media-fullscreen',
        mediaFullscreen,
        () => store().setMediaFullscreenOpen(false),
        <MediaFullscreen />,
      )}
      {overlay(
        'ai-report',
        Boolean(aiReportTarget),
        () => store().closeAiReportDialog(),
        <ShellAiReportDialog />,
      )}
      {overlay(
        'writing-dialog',
        Boolean(writingDialog?.open),
        () => store().closeWritingDialog(),
        <WritingDialog />,
      )}
      {overlay('macro', Boolean(macroDialog), () => store().closeMacroDialog(), <ShellMacroDialog />)}
      {overlay(
        'extension-approval',
        Boolean(extensionApprovalTarget),
        () => store().closeExtensionApproval(),
        <ShellExtensionApproval />,
      )}
      {overlay(
        'extension-question',
        Boolean(extensionQuestion),
        () => store().closeExtensionQuestion(),
        <ShellExtensionQuestion />,
      )}
      {overlay(
        'extension-settings',
        Boolean(extensionSettingsTarget),
        () => store().closeExtensionSettings(),
        <ShellExtensionSettings />,
      )}

      {/* In the entry chunk: what is typed right after its shortcut has a field to go to. */}
      {paletteOpen
        ? overlay('palette', paletteOpen, () => setPaletteOpen(false), <CommandPalette />)
        : null}
      {overlay('switcher', switcherOpen, () => setSwitcherOpen(false), <QuickSwitcher />)}
      {renderLazyModal(
        'vault-switcher',
        vaultSwitcherOpen,
        () => store().setVaultSwitcherOpen(false),
        <VaultSwitcherModal />,
      )}
      {renderLazyModal(
        'global-replace',
        globalReplaceOpen,
        () => setGlobalReplaceOpen(false),
        <GlobalReplaceModal />,
      )}
      {renderLazyModal(
        'conflicts',
        conflictModalOpen,
        () => store().setConflictModalOpen(false),
        <ConflictResolverModal />,
      )}
      {renderLazyModal(
        'sync-deletion-guard',
        syncDeletionGuardOpen,
        () => store().setSyncDeletionGuardOpen(false),
        <SyncDeletionGuardModal />,
      )}
      {renderLazyModal('shortcuts', shortcutsOpen, () => setShortcutsOpen(false), <ShortcutsModal />)}
      {renderLazyModal(
        'component-gallery',
        componentGalleryOpen,
        () => store().setComponentGalleryOpen(false),
        <ComponentGallery />,
      )}
      {renderLazyModal(
        'maintenance',
        maintenanceModalOpen,
        () => store().setMaintenanceModalOpen(false),
        <VaultMaintenanceModal />,
      )}
      {overlay(
        'template-picker',
        templatePickerOpen,
        () => store().setTemplatePickerOpen(false),
        <TemplatePickerModal />,
      )}
      {overlay(
        'folder-action',
        Boolean(folderModal),
        () => store().setFolderModal(null),
        <FolderActionModal />,
      )}
      {renderLazyModal(
        'app-lock',
        appLockModalOpen,
        () => store().setAppLockModalOpen(false),
        <AppLockModal />,
      )}
      {renderLazyModal(
        'theme-pages',
        themePagesModalOpen,
        () => store().setThemePagesModalOpen(false),
        <ThemePagesModal />,
      )}
      {renderLazyModal(
        'drawing-board',
        drawingBoardOpen,
        () => store().closeDrawingBoard(),
        <DrawingBoardModal />,
      )}
      {renderLazyModal('scan', scanViewOpen, () => store().closeScanView(), <ScanView />)}
      {renderLazyModal(
        'logs',
        logsOpen,
        () => store().setLogsOpen(false),
        <LogsView compact={isMobileChrome} />,
      )}
      {/* The start screen and the first-run setup have nothing behind them to close to. */}
      {renderLazyModal('start', startScreenOpen, undefined, <StartView />)}
      {renderLazyModal('intro', introOpen, undefined, <IntroView />)}
      {overlay(
        'unsaved-source',
        Boolean(unsavedSources),
        () => useUnsavedSources.getState().answer(false),
        <UnsavedSourceQuestion />,
      )}
      {overlay(
        'quick-capture',
        quickCaptureOpen,
        () => store().closeQuickCapture(),
        <QuickCaptureModal compact={isMobileChrome} />,
      )}
      {overlay(
        'tray-preview',
        trayPreviewOpen,
        () => store().setTrayPreviewOpen(false),
        <TrayCalendarPreviewModal />,
      )}
      {overlay(
        'notifications',
        notificationsOpen,
        () => store().setNotificationsOpen(false),
        <NotificationCenterPopover mobile={isMobileChrome} />,
      )}
      <AndroidPlatformBridge />
      <LockScreenOverlay />
      <ToastStack
        toasts={toasts}
        onDismiss={dismissToast}
        closeLabel={t('close')}
        slot={toastSlot}
      />
    </div>
  );
}
