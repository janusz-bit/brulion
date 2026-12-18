import {
  AppWindow,
  Archive,
  BarChart3,
  Bell,
  BookOpen,
  Braces,
  CalendarDays,
  CalendarRange,
  Columns2,
  Command,
  Database,
  Dices,
  FilePlus2,
  FileText,
  Fingerprint,
  Focus,
  FolderInput,
  FolderOpen,
  FolderPlus,
  GitCompare,
  Globe,
  Keyboard,
  ListTree,
  Lock,
  Palette,
  PenTool,
  Plus,
  Puzzle,
  RefreshCw,
  Replace,
  ScanLine,
  ScrollText,
  Search,
  Shield,
  Sparkles,
  SunMoon,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { BrulionIcon, Kbd, Modal, type BrulionIconName } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { desktopOpenPageWindow, isDesktopTauri, type CommandEntry } from '@/rpc';
import { getPluginDestinations, isExtensionEnabled } from '@/shell/destinations';
import { useAppStore } from '@/store/appStore';
import { requestPageTitleFocus } from '@/views/PageView';
import { foldText, fuzzyScore } from './fuzzy';

/**
 * A command that goes to a place of the rail carries that place's icon (`shell/destinations.ts`),
 * so the palette's "Go to" list reads as the rail does — not a column of the generic ⌘ mark.
 */
const COMMAND_RAIL_ICONS: Record<string, BrulionIconName> = {
  'go-journal': 'book-open',
  'go-calendar': 'calendar',
  'go-tasks': 'list-todo',
  'go-habits': 'flame',
  'go-flashcards': 'layers',
  'go-gym': 'dumbbell',
  'go-canvas': 'layout-grid',
  'go-all-pages': 'files',
  'go-tags': 'hash',
  'go-graph': 'network',
  'go-attachments': 'paperclip',
  'go-search': 'search',
  'go-agents': 'sparkles',
  'go-settings': 'settings',
  'sync-now': 'refresh-cw',
};

interface PaletteOption {
  id: string;
  title: string;
  description?: string;
  shortcut?: string;
  group: string;
  kind: 'command' | 'page' | 'create-named' | 'extension-cmd' | 'extension-view' | 'lifecycle-action';
  commandId?: string;
  argument?: string;
  pageId?: string;
  extensionId?: string;
  extensionViewId?: string;
  extensionCommandId?: string;
  lifecycleAction?:
    | 'new-from-template'
    | 'open-weekly'
    | 'open-monthly'
    | 'open-backups'
    | 'open-trash'
    | 'open-cleanup'
    | 'open-stats'
    | 'open-applock'
    | 'lock-all-notes'
    | 'toggle-vim'
    | 'open-themes'
    | 'open-drawing'
    | 'toggle-split'
    | 'open-gym'
    | 'logs-open'
    | 'capture-open'
    | 'tray-calendar-preview'
    | 'page-open-window'
    | 'intro-open'
    | 'start-screen-open'
    | 'system-check-updates'
    | 'manage-macros'
    | 'scan-open'
    | 'journal-yesterday'
    | 'journal-tomorrow'
    | 'nav-back'
    | 'nav-forward'
    | 'tab-close'
    | 'tab-next'
    | 'tab-prev'
    | 'page-rename'
    | 'page-trash'
    | 'page-copy-link'
    | 'page-history'
    | 'page-export'
    | 'page-qr'
    | 'page-add-property'
    | 'page-find'
    | 'page-favorite'
    | 'page-source'
    | 'page-reading'
    | 'page-toggle-mode'
    | 'toggle-inspector'
    | 'toggle-chat-pane'
    | 'shortcuts-sheet'
    | 'theme-system'
    | 'language-settings'
    | 'sync-settings'
    | 'ai-settings'
    | 'about';
}

/** A day `offset` days from today as YYYY-MM-DD (local wall-clock date). */
function isoDayFromToday(offset: number): string {
  const d = new Date();
  d.setDate(d.getDate() + offset);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function pageAction(action: string): void {
  window.dispatchEvent(new CustomEvent('brulion:page-action', { detail: { action } }));
}

const CREATE_PREFIXES = ['nowa strona ', 'new page ', 'neue seite '];

export function CommandPalette() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.paletteOpen);
  const setOpen = useAppStore((s) => s.setPaletteOpen);
  const commands = useAppStore((s) => s.commands);
  const recentCommandIds = useAppStore((s) => s.recentCommandIds);
  const tree = useAppStore((s) => s.tree);
  const extensions = useAppStore((s) => s.extensions);
  const extensionOverlay = useAppStore((s) => s.extensionOverlay);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const runCommand = useAppStore((s) => s.runCommand);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const openJournalDay = useAppStore((s) => s.openJournalDay);
  const setTemplatePickerOpen = useAppStore((s) => s.setTemplatePickerOpen);
  const openMaintenanceTab = useAppStore((s) => s.openMaintenanceTab);
  const openPeriodicNote = useAppStore((s) => s.openPeriodicNote);
  const setAppLockModalOpen = useAppStore((s) => s.setAppLockModalOpen);
  const lockEncryptedNote = useAppStore((s) => s.lockEncryptedNote);
  const toggleVimMode = useAppStore((s) => s.toggleVimMode);
  const setThemePagesModalOpen = useAppStore((s) => s.setThemePagesModalOpen);
  const openDrawingBoard = useAppStore((s) => s.openDrawingBoard);
  const activePageId = useAppStore((s) => s.activePageId);
  const splitPageId = useAppStore((s) => s.splitPageId);
  const openInSplitPane = useAppStore((s) => s.openInSplitPane);
  const closeSplitPane = useAppStore((s) => s.closeSplitPane);
  const openGymShortcut = useAppStore((s) => s.openGymShortcut);
  const platform = useAppStore((s) => s.platform);
  const activePage = useAppStore((s) => s.activePage);
  const desktopSettings = useAppStore((s) => s.desktopSettings);
  const setLogsOpen = useAppStore((s) => s.setLogsOpen);
  const openQuickCapture = useAppStore((s) => s.openQuickCapture);
  const setTrayPreviewOpen = useAppStore((s) => s.setTrayPreviewOpen);
  const setIntroOpen = useAppStore((s) => s.setIntroOpen);
  const setStartScreenOpen = useAppStore((s) => s.setStartScreenOpen);
  const checkForUpdates = useAppStore((s) => s.checkForUpdates);
  const openMacroManager = useAppStore((s) => s.openMacroManager);
  const openScanView = useAppStore((s) => s.openScanView);
  const goBack = useAppStore((s) => s.goBack);
  const goForward = useAppStore((s) => s.goForward);
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);
  const closeTab = useAppStore((s) => s.closeTab);
  const selectTab = useAppStore((s) => s.selectTab);
  const deletePage = useAppStore((s) => s.deletePage);
  const togglePageFavorite = useAppStore((s) => s.togglePageFavorite);
  const runEditorCommand = useAppStore((s) => s.runEditorCommand);
  const toggleInspector = useAppStore((s) => s.toggleInspector);
  const toggleChatSidePane = useAppStore((s) => s.toggleChatSidePane);
  const setShortcutsOpen = useAppStore((s) => s.setShortcutsOpen);
  const setAppearance = useAppStore((s) => s.setAppearance);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const pushToast = useAppStore((s) => s.pushToast);
  const activeDestination = useAppStore((s) => s.activeDestination);

  const [query, setQuery] = useState('');
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setSelectedIndex(0);
    const rafId = requestAnimationFrame(() => inputRef.current?.focus());
    return () => cancelAnimationFrame(rafId);
  }, [open]);

  const groupLabel = (group: CommandEntry['group']) => {
    switch (group) {
      case 'recent':
        return t('paletteGroupRecent');
      case 'goTo':
        return t('paletteGroupGoTo');
      case 'create':
        return t('paletteGroupCreate');
      case 'appearance':
        return t('paletteGroupAppearance');
      case 'actions':
        return t('paletteGroupActions');
    }
  };

  const items = useMemo<PaletteOption[]>(() => {
    const trimmed = query.trim();
    const folded = foldText(trimmed);

    // Support typed command with argument: "nowa strona Ideas" / "new page Ideas"
    for (const prefix of CREATE_PREFIXES) {
      if (folded.startsWith(prefix) && trimmed.length > prefix.length) {
        const arg = trimmed.slice(prefix.length).trim();
        if (arg) {
          return [
            {
              id: `create-${arg}`,
              title: t('paletteCreateNamed', { title: arg }),
              group: t('paletteGroupCreate'),
              kind: 'create-named',
              commandId: 'new-page',
              argument: arg,
            },
          ];
        }
      }
    }

    const onPage = activeDestination === 'page' && Boolean(activePage);
    const lifecycleActions: Array<{
      id: string;
      title: string;
      description: string;
      shortcut?: string;
      group: string;
      keywords: string[];
      lifecycleAction: NonNullable<PaletteOption['lifecycleAction']>;
    }> = [
      {
        id: 'lifecycle-new-template',
        title: t('lifecycleTemplatesNewFromButton'),
        description: t('lifecycleTemplatesPickerTitle'),
        group: t('paletteGroupCreate'),
        keywords: ['template', 'szablon', 'vorlage', 'nowa z szablonu', 'new from template'],
        lifecycleAction: 'new-from-template',
      },
      {
        id: 'lifecycle-weekly',
        title: t('lifecyclePeriodicThisWeek'),
        description: t('lifecyclePeriodicTitle'),
        group: t('paletteGroupGoTo'),
        keywords: ['week', 'weekly', 'tydzien', 'tygodniowa', 'woche', 'periodic'],
        lifecycleAction: 'open-weekly',
      },
      {
        id: 'lifecycle-monthly',
        title: t('lifecyclePeriodicThisMonth'),
        description: t('lifecyclePeriodicTitle'),
        group: t('paletteGroupGoTo'),
        keywords: ['month', 'monthly', 'miesiac', 'miesieczna', 'monat', 'periodic'],
        lifecycleAction: 'open-monthly',
      },
      {
        id: 'lifecycle-trash',
        title: t('lifecycleMaintenanceTabTrash'),
        description: t('lifecycleMaintenanceTitle'),
        group: t('paletteGroupActions'),
        keywords: ['trash', 'kosz', 'papierkorb', 'restore', 'przywroc'],
        lifecycleAction: 'open-trash',
      },
      {
        id: 'lifecycle-cleanup',
        title: t('lifecycleMaintenanceTabCleanup'),
        description: t('lifecycleMaintenanceTitle'),
        group: t('paletteGroupActions'),
        keywords: ['cleanup', 'porzadki', 'orphan', 'aufraumen', 'unreferenced'],
        lifecycleAction: 'open-cleanup',
      },
      {
        id: 'lifecycle-stats',
        title: t('lifecycleMaintenanceTabStats'),
        description: t('lifecycleStatsVaultTitle'),
        group: t('paletteGroupActions'),
        keywords: ['stats', 'statistics', 'statystyki', 'statistiken', 'words', 'streak'],
        lifecycleAction: 'open-stats',
      },
      {
        id: 'lifecycle-backups',
        title: t('lifecycleMaintenanceTabBackups'),
        description: t('lifecycleMaintenanceTitle'),
        group: t('paletteGroupActions'),
        keywords: ['backups', 'kopie', 'sicherungen', 'maintenance'],
        lifecycleAction: 'open-backups',
      },
      {
        id: 'security-applock-settings',
        title: t('appLockTitle'),
        description: t('appLockOpenAria'),
        group: t('paletteGroupActions'),
        keywords: ['applock', 'pin', 'blokada', 'sperre', 'security', 'szyfrowanie', 'encryption'],
        lifecycleAction: 'open-applock',
      },
      {
        id: 'security-lock-all-notes',
        title: t('appLockClearKeyringButton'),
        description: t('appLockKeyringSection'),
        group: t('paletteGroupActions'),
        keywords: ['keyring', 'mdenc', 'encrypt', 'klucze', 'notatki', 'lock notes'],
        lifecycleAction: 'lock-all-notes',
      },
      {
        id: 'wave9-toggle-vim',
        title: t('vimPaletteTitle'),
        description: t('vimToggleAria'),
        group: t('paletteGroupActions'),
        keywords: ['vim', 'modal', 'normal', 'insert', 'editor', 'edytor'],
        lifecycleAction: 'toggle-vim',
      },
      {
        id: 'wave9-open-themes',
        title: t('themePagesTitle'),
        description: t('themePagesSubtitle'),
        group: t('paletteGroupAppearance'),
        keywords: ['theme', 'motyw', 'css', 'palette', 'wyglad', 'custom theme'],
        lifecycleAction: 'open-themes',
      },
      {
        id: 'wave9-open-drawing',
        title: t('drawingBoardTitle'),
        description: t('slashDrawingDesc'),
        group: t('paletteGroupCreate'),
        keywords: ['draw', 'drawing', 'svg', 'sketch', 'rysunek', 'szkic', 'excalidraw'],
        lifecycleAction: 'open-drawing',
      },
      {
        id: 'wave9-toggle-split',
        title: splitPageId ? t('splitPaneClose') : t('splitViewButton'),
        description: t('splitViewPickerTitle'),
        group: t('paletteGroupActions'),
        keywords: ['split', 'dual', 'pane', 'podziel', 'obok', 'side by side'],
        lifecycleAction: 'toggle-split',
      },
      ...(isExtensionEnabled(extensions, 'silownia')
        ? [
            {
              id: 'gym-open',
              title: t('gymQuickPaletteTitle'),
              description: t('gymQuickPaletteDesc'),
              group: t('paletteGroupGoTo'),
              keywords: [
                'gym',
                'silownia',
                'siłownia',
                'workout',
                'trening',
                'training',
                'fitness',
                'exercise',
                'cwiczenia',
                'dumbbell',
              ],
              lifecycleAction: 'open-gym' as const,
            },
          ]
        : []),
      {
        id: 'logs-open',
        title: t('paletteLogsOpen'),
        description: t('settingsSystemLogsTitle'),
        group: t('paletteGroupActions'),
        keywords: ['logs', 'diagnostics', 'events', 'dziennik', 'zdarzenia', 'protokoll', 'debug'],
        lifecycleAction: 'logs-open',
      },
      {
        id: 'capture-open',
        title: t('paletteCaptureOpen'),
        description: t('settingsSystemShortcutDesc'),
        shortcut: desktopSettings?.shortcutRegistered
          ? desktopSettings.globalCaptureShortcut
          : undefined,
        group: t('paletteGroupCreate'),
        keywords: ['quick', 'capture', 'szybka', 'notatka', 'schnellnotiz', 'voice', 'inbox'],
        lifecycleAction: 'capture-open',
      },
      ...(platform !== 'android' && platform !== 'ios'
        ? [
            {
              id: 'tray-calendar-preview',
              title: t('paletteTrayPreview'),
              description: t('trayTitle'),
              group: t('paletteGroupGoTo'),
              keywords: ['tray', 'calendar', 'popup', 'zasobnik', 'kalendarz', 'kalender'],
              lifecycleAction: 'tray-calendar-preview' as const,
            },
          ]
        : []),
      ...(isDesktopTauri(platform) && activePageId
        ? [
            {
              id: 'page-open-window',
              title: t('pageOpenInWindow'),
              description: activePage?.title ?? '',
              group: t('paletteGroupActions'),
              keywords: ['window', 'okno', 'fenster', 'detach', 'popout', 'new window'],
              lifecycleAction: 'page-open-window' as const,
            },
          ]
        : []),
      {
        id: 'intro-open',
        title: t('paletteIntroOpen'),
        description: t('settingsSystemIntroDesc'),
        group: t('paletteGroupActions'),
        keywords: ['welcome', 'onboarding', 'intro', 'wizard', 'kreator', 'powitalny', 'assistent'],
        lifecycleAction: 'intro-open',
      },
      {
        id: 'start-screen-open',
        title: t('paletteStartScreenOpen'),
        description: t('startTitleReturning'),
        group: t('paletteGroupActions'),
        keywords: [
          'start',
          'welcome',
          'notebooks',
          'vaults',
          'onboarding',
          'ekran startowy',
          'notatniki',
          'startbildschirm',
        ],
        lifecycleAction: 'start-screen-open',
      },
      {
        id: 'system-check-updates',
        title: t('settingsSystemCheckNow'),
        description: t('settingsSystemUpdatesGroup'),
        group: t('paletteGroupActions'),
        keywords: ['update', 'updates', 'release', 'aktualizacja', 'aktualizacje', 'version'],
        lifecycleAction: 'system-check-updates',
      },
      {
        id: 'm9b-manage-macros',
        title: t('userMacroDialogTitle'),
        description: t('userMacroAcManage'),
        group: t('paletteGroupActions'),
        keywords: ['macro', 'macros', 'makro', 'makra', 'template', 'snippet', '{{'],
        lifecycleAction: 'manage-macros',
      },
      {
        id: 'm10a-scan-open',
        title: t('scanPaletteCommand'),
        description: t('scanTitle'),
        group: t('paletteGroupCreate'),
        keywords: ['scan', 'scanner', 'skan', 'skaner', 'camera', 'aparat', 'document', 'pdf'],
        lifecycleAction: 'scan-open',
      },
      // Commands of the pre-Rust app's palette (v0.38), restored.
      {
        id: 'restored-journal-yesterday',
        title: t('palCmdJournalYesterday'),
        description: isoDayFromToday(-1),
        group: t('paletteGroupGoTo'),
        keywords: ['yesterday', 'wczoraj', 'gestern', 'journal', 'dziennik'],
        lifecycleAction: 'journal-yesterday',
      },
      {
        id: 'restored-journal-tomorrow',
        title: t('palCmdJournalTomorrow'),
        description: isoDayFromToday(1),
        group: t('paletteGroupGoTo'),
        keywords: ['tomorrow', 'jutro', 'morgen', 'journal', 'dziennik'],
        lifecycleAction: 'journal-tomorrow',
      },
      {
        id: 'restored-nav-back',
        title: t('palCmdBack'),
        description: '',
        shortcut: 'Alt+←',
        group: t('paletteGroupGoTo'),
        keywords: ['back', 'wstecz', 'zurück', 'history', 'historia'],
        lifecycleAction: 'nav-back',
      },
      {
        id: 'restored-nav-forward',
        title: t('palCmdForward'),
        description: '',
        shortcut: 'Alt+→',
        group: t('paletteGroupGoTo'),
        keywords: ['forward', 'dalej', 'naprzód', 'vorwärts'],
        lifecycleAction: 'nav-forward',
      },
      ...(tabs.length > 1
        ? [
            {
              id: 'restored-tab-next',
              title: t('palCmdNextTab'),
              description: '',
              shortcut: 'Ctrl+Tab',
              group: t('paletteGroupActions'),
              keywords: ['tab', 'karta', 'next', 'następna'],
              lifecycleAction: 'tab-next' as const,
            },
            {
              id: 'restored-tab-prev',
              title: t('palCmdPrevTab'),
              description: '',
              shortcut: 'Ctrl+Shift+Tab',
              group: t('paletteGroupActions'),
              keywords: ['tab', 'karta', 'previous', 'poprzednia'],
              lifecycleAction: 'tab-prev' as const,
            },
          ]
        : []),
      ...(tabs.length > 0
        ? [
            {
              id: 'restored-tab-close',
              title: t('palCmdCloseTab'),
              description: '',
              shortcut: 'Ctrl+W',
              group: t('paletteGroupActions'),
              keywords: ['tab', 'karta', 'close', 'zamknij', 'schließen'],
              lifecycleAction: 'tab-close' as const,
            },
          ]
        : []),
      ...(onPage
        ? [
            {
              id: 'restored-page-rename',
              title: t('palCmdRenamePage'),
              description: activePage?.title ?? '',
              shortcut: 'F2',
              group: t('paletteGroupActions'),
              keywords: ['rename', 'zmień nazwę', 'nazwa', 'title', 'tytuł', 'umbenennen'],
              lifecycleAction: 'page-rename' as const,
            },
            {
              id: 'restored-page-toggle-mode',
              title: t('palCmdToggleNoteMode'),
              description: activePage?.title ?? '',
              group: t('paletteGroupActions'),
              keywords: ['mode', 'tryb', 'document', 'dokument', 'outline', 'konspekt', 'modus'],
              lifecycleAction: 'page-toggle-mode' as const,
            },
            {
              id: 'restored-page-source',
              title: t('palCmdSourceMode'),
              description: '',
              shortcut: 'Ctrl+E',
              group: t('paletteGroupActions'),
              keywords: ['source', 'źródło', 'markdown', 'quelltext', 'raw'],
              lifecycleAction: 'page-source' as const,
            },
            {
              id: 'restored-page-reading',
              title: t('palCmdReadingMode'),
              description: '',
              shortcut: 'Ctrl+Shift+E',
              group: t('paletteGroupActions'),
              keywords: ['reading', 'czytanie', 'preview', 'podgląd', 'lesen'],
              lifecycleAction: 'page-reading' as const,
            },
            {
              id: 'restored-page-find',
              title: t('palCmdFindInPage'),
              description: '',
              shortcut: 'Ctrl+F',
              group: t('paletteGroupActions'),
              keywords: ['find', 'znajdź', 'szukaj', 'suchen', 'search'],
              lifecycleAction: 'page-find' as const,
            },
            {
              id: 'restored-page-add-property',
              title: t('palCmdAddProperty'),
              description: '',
              group: t('paletteGroupActions'),
              keywords: ['property', 'właściwość', 'frontmatter', 'eigenschaft'],
              lifecycleAction: 'page-add-property' as const,
            },
            {
              id: 'restored-page-favorite',
              title: t('palCmdFavoritePage'),
              description: activePage?.title ?? '',
              group: t('paletteGroupActions'),
              keywords: ['favorite', 'ulubione', 'star', 'gwiazdka', 'favorit'],
              lifecycleAction: 'page-favorite' as const,
            },
            {
              id: 'restored-page-copy-link',
              title: t('palCmdCopyPageLink'),
              description: activePage ? `[[${activePage.title}]]` : '',
              group: t('paletteGroupActions'),
              keywords: ['link', 'copy', 'kopiuj', 'wikilink', 'kopieren'],
              lifecycleAction: 'page-copy-link' as const,
            },
            {
              id: 'restored-page-history',
              title: t('palCmdPageHistory'),
              description: '',
              group: t('paletteGroupActions'),
              keywords: ['history', 'historia', 'versions', 'wersje', 'verlauf'],
              lifecycleAction: 'page-history' as const,
            },
            {
              id: 'restored-page-export',
              title: t('palCmdExportPage'),
              description: '',
              group: t('paletteGroupActions'),
              keywords: ['export', 'eksport', 'pdf', 'docx', 'html'],
              lifecycleAction: 'page-export' as const,
            },
            {
              id: 'restored-page-qr',
              title: t('palCmdPageQr'),
              description: '',
              group: t('paletteGroupActions'),
              keywords: ['qr', 'kod', 'share', 'udostępnij', 'teilen'],
              lifecycleAction: 'page-qr' as const,
            },
            {
              id: 'restored-page-trash',
              title: t('palCmdTrashPage'),
              description: activePage?.title ?? '',
              group: t('paletteGroupActions'),
              keywords: ['delete', 'usuń', 'trash', 'kosz', 'löschen', 'papierkorb'],
              lifecycleAction: 'page-trash' as const,
            },
          ]
        : []),
      {
        id: 'restored-toggle-inspector',
        title: t('palCmdToggleInspector'),
        description: '',
        shortcut: 'Ctrl+\\',
        group: t('paletteGroupAppearance'),
        keywords: ['panel', 'inspector', 'sidebar', 'boczny', 'seitenleiste'],
        lifecycleAction: 'toggle-inspector',
      },
      {
        id: 'restored-toggle-chat-pane',
        title: t('aiChatPaneTitle'),
        description: t('aiChatPaneEmpty'),
        shortcut: 'Ctrl+Alt+C',
        group: t('paletteGroupActions'),
        keywords: [
          'chat',
          'czat',
          'side chat',
          'czat boczny',
          'chat-pane',
          'ai',
          'asystent',
          'assistant',
          'panel',
          'boczny',
          'seitenchat',
        ],
        lifecycleAction: 'toggle-chat-pane',
      },
      {
        id: 'restored-shortcuts',
        title: t('palCmdShortcuts'),
        description: '',
        shortcut: 'Ctrl+/',
        group: t('paletteGroupActions'),
        keywords: ['shortcuts', 'skróty', 'keyboard', 'klawiszowe', 'tastenkürzel', 'hotkeys'],
        lifecycleAction: 'shortcuts-sheet',
      },
      {
        id: 'restored-theme-system',
        title: t('palCmdThemeSystem'),
        description: '',
        group: t('paletteGroupAppearance'),
        keywords: ['theme', 'motyw', 'system', 'systemowy', 'design', 'auto'],
        lifecycleAction: 'theme-system',
      },
      {
        id: 'restored-language',
        title: t('palCmdLanguage'),
        description: '',
        group: t('paletteGroupAppearance'),
        keywords: ['language', 'język', 'sprache', 'polski', 'english', 'deutsch'],
        lifecycleAction: 'language-settings',
      },
      {
        id: 'restored-sync-settings',
        title: t('palCmdSyncCenter'),
        description: '',
        group: t('paletteGroupActions'),
        keywords: ['sync', 'synchronizacja', 'syncthing', 'nextcloud', 'webdav'],
        lifecycleAction: 'sync-settings',
      },
      {
        id: 'restored-ai-settings',
        title: t('palCmdAiSettings'),
        description: '',
        group: t('paletteGroupActions'),
        keywords: [
          'ai',
          'assistant',
          'asystent',
          'ki',
          'claude',
          'anthropic',
          'openai',
          'ollama',
          'llm',
          'local',
          'gguf',
          'mcp',
          'acp',
          'model',
          'ustawienia ai',
          'einstellungen',
        ],
        lifecycleAction: 'ai-settings',
      },
      {
        id: 'restored-about',
        title: t('palCmdAbout'),
        description: '',
        group: t('paletteGroupActions'),
        keywords: ['about', 'o programie', 'version', 'wersja', 'über'],
        lifecycleAction: 'about',
      },
    ];

    const out: PaletteOption[] = [];

    if (!trimmed) {
      for (const recentId of recentCommandIds) {
        const cmd = commands.find((c) => c.id === recentId);
        if (cmd) {
          out.push({
            id: `recent-${cmd.id}`,
            title: cmd.title,
            description: cmd.description,
            shortcut: cmd.shortcut,
            group: t('paletteGroupRecent'),
            kind: 'command',
            commandId: cmd.id,
          });
        }
      }
      for (const cmd of commands) {
        out.push({
          id: cmd.id,
          title: cmd.title,
          description: cmd.description,
          shortcut: cmd.shortcut,
          group: groupLabel(cmd.group),
          kind: 'command',
          commandId: cmd.id,
        });
      }
      for (const act of lifecycleActions) {
        out.push({
          id: act.id,
          title: act.title,
          description: act.description,
          shortcut: act.shortcut,
          group: act.group,
          kind: 'lifecycle-action',
          lifecycleAction: act.lifecycleAction,
        });
      }
      for (const dest of getPluginDestinations({
        overlay: extensionOverlay,
        extensions,
        restrictedMode,
      })) {
        out.push({
          id: `ext-view-${dest.extension}-${dest.viewId}`,
          title: dest.label,
          description: dest.extensionTitle,
          group: t('paletteGroupGoTo'),
          kind: 'extension-view',
          extensionId: dest.extension,
          extensionViewId: dest.viewId,
        });
      }
      return out;
    }

    const scoredCommands = commands
      .map((cmd) => ({
        cmd,
        score: Math.max(
          fuzzyScore(trimmed, cmd.title),
          fuzzyScore(trimmed, cmd.description ?? ''),
          ...(cmd.keywords ?? []).map((kw) => fuzzyScore(trimmed, kw)),
        ),
      }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score);

    for (const { cmd } of scoredCommands) {
      out.push({
        id: cmd.id,
        title: cmd.title,
        description: cmd.description,
        shortcut: cmd.shortcut,
        group: groupLabel(cmd.group),
        kind: 'command',
        commandId: cmd.id,
      });
    }

    const scoredLifecycle = lifecycleActions
      .map((act) => ({
        act,
        score: Math.max(
          fuzzyScore(trimmed, act.title),
          fuzzyScore(trimmed, act.description),
          ...act.keywords.map((kw) => fuzzyScore(trimmed, kw)),
        ),
      }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score);

    for (const { act } of scoredLifecycle) {
      out.push({
        id: act.id,
        title: act.title,
        description: act.description,
        shortcut: act.shortcut,
        group: act.group,
        kind: 'lifecycle-action',
        lifecycleAction: act.lifecycleAction,
      });
    }

    const allPages = tree?.folders.flatMap((f) => f.pages) ?? [];
    const scoredPages = allPages
      .map((page) => ({
        page,
        score: Math.max(fuzzyScore(trimmed, page.title), fuzzyScore(trimmed, page.folderName)),
      }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, 6);

    for (const { page } of scoredPages) {
      out.push({
        id: `page-${page.id}`,
        title: page.title,
        description: page.folderName,
        group: t('paletteGroupPages'),
        kind: 'page',
        pageId: page.id,
      });
    }

    const scoredExtCmds = extensions
      .filter((ext) => ext.enabled)
      .flatMap((ext) =>
        ext.commands.map((cmd) => ({
          ext,
          cmd,
          score: Math.max(fuzzyScore(trimmed, cmd.title), fuzzyScore(trimmed, ext.name)),
        })),
      )
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, 4);

    for (const { ext, cmd } of scoredExtCmds) {
      out.push({
        id: `ext-${ext.id}-${cmd.id}`,
        title: `${ext.name}: ${cmd.title}`,
        description: t('navExtensions'),
        group: t('paletteGroupActions'),
        kind: 'extension-cmd',
        extensionId: ext.id,
        extensionCommandId: cmd.id,
      });
    }

    for (const dest of getPluginDestinations({
      overlay: extensionOverlay,
      extensions,
      restrictedMode,
    })) {
      const score = Math.max(
        fuzzyScore(trimmed, dest.label),
        fuzzyScore(trimmed, dest.extensionTitle),
      );
      if (score > 0) {
        out.push({
          id: `ext-view-${dest.extension}-${dest.viewId}`,
          title: dest.label,
          description: dest.extensionTitle,
          group: t('paletteGroupGoTo'),
          kind: 'extension-view',
          extensionId: dest.extension,
          extensionViewId: dest.viewId,
        });
      }
    }

    return out;
  }, [
    commands,
    recentCommandIds,
    tree,
    extensions,
    extensionOverlay,
    restrictedMode,
    query,
    splitPageId,
    platform,
    activePageId,
    activePage,
    activeDestination,
    tabs.length,
    desktopSettings?.shortcutRegistered,
    desktopSettings?.globalCaptureShortcut,
    t,
  ]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  useEffect(() => {
    if (!open) return;
    const activeEl = listRef.current?.querySelector<HTMLElement>(
      `[data-palette-index="${selectedIndex}"]`,
    );
    activeEl?.scrollIntoView?.({ block: 'nearest' });
  }, [open, selectedIndex, items.length]);

  const safeRun = (work: Promise<unknown> | void) => {
    if (!work || typeof (work as Promise<unknown>).catch !== 'function') return;
    void (work as Promise<unknown>).catch((err) => {
      pushToast({
        id: `palette-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    });
  };

  const executeOption = (option: PaletteOption | undefined) => {
    if (!option) return;
    if (option.kind === 'lifecycle-action' && option.lifecycleAction) {
      setOpen(false);
      switch (option.lifecycleAction) {
        case 'new-from-template':
          setTemplatePickerOpen(true);
          break;
        case 'open-weekly':
          safeRun(openPeriodicNote('weekly'));
          break;
        case 'open-monthly':
          safeRun(openPeriodicNote('monthly'));
          break;
        case 'open-backups':
          safeRun(openMaintenanceTab('backups'));
          break;
        case 'open-trash':
          safeRun(openMaintenanceTab('trash'));
          break;
        case 'open-cleanup':
          safeRun(openMaintenanceTab('cleanup'));
          break;
        case 'open-stats':
          safeRun(openMaintenanceTab('stats'));
          break;
        case 'open-applock':
          setAppLockModalOpen(true);
          break;
        case 'lock-all-notes':
          safeRun(lockEncryptedNote());
          break;
        case 'toggle-vim':
          safeRun(toggleVimMode());
          break;
        case 'open-themes':
          setThemePagesModalOpen(true);
          break;
        case 'open-drawing':
          openDrawingBoard(activePageId ? { insertIntoPageId: activePageId } : undefined);
          break;
        case 'open-gym':
          safeRun(openGymShortcut());
          break;
        case 'logs-open':
          setLogsOpen(true);
          break;
        case 'capture-open':
          openQuickCapture();
          break;
        case 'tray-calendar-preview':
          setTrayPreviewOpen(true);
          break;
        case 'page-open-window':
          if (activePageId) {
            safeRun(desktopOpenPageWindow(activePageId, activePage?.title));
          }
          break;
        case 'intro-open':
          setIntroOpen(true, true);
          break;
        case 'start-screen-open':
          setStartScreenOpen(true, 'switch');
          break;
        case 'system-check-updates':
          safeRun(checkForUpdates());
          break;
        case 'manage-macros':
          openMacroManager();
          break;
        case 'scan-open':
          openScanView(activePageId ? { insertIntoPageId: activePageId } : undefined);
          break;
        // The day as its page, also when it has no note yet (nothing is made by going there).
        case 'journal-yesterday':
          safeRun(openJournalDay(isoDayFromToday(-1)));
          break;
        case 'journal-tomorrow':
          safeRun(openJournalDay(isoDayFromToday(1)));
          break;
        case 'nav-back':
          safeRun(goBack());
          break;
        case 'nav-forward':
          safeRun(goForward());
          break;
        case 'tab-close':
          if (activeTabId) safeRun(closeTab(activeTabId));
          break;
        case 'tab-next':
        case 'tab-prev': {
          const idx = tabs.findIndex((tab) => tab.id === activeTabId);
          if (tabs.length > 1 && idx >= 0) {
            const step = option.lifecycleAction === 'tab-next' ? 1 : -1;
            const next = tabs[(idx + step + tabs.length) % tabs.length];
            if (next) safeRun(selectTab(next.id));
          }
          break;
        }
        case 'page-rename': {
          const pageId = activePageId ?? activePage?.id;
          if (pageId) {
            requestPageTitleFocus(pageId);
          } else {
            window.dispatchEvent(new CustomEvent('brulion:focus-page-title'));
          }
          break;
        }
        case 'page-toggle-mode':
          if (activePage) {
            safeRun(
              runEditorCommand(activePage.id, {
                type: 'setMode',
                mode: activePage.mode === 'document' ? 'outline' : 'document',
              }),
            );
          }
          break;
        case 'page-source':
          window.dispatchEvent(new CustomEvent('brulion:toggle-source-mode'));
          break;
        case 'page-reading':
          window.dispatchEvent(new CustomEvent('brulion:toggle-reading-mode'));
          break;
        case 'page-find':
          pageAction('find');
          break;
        case 'page-add-property':
          pageAction('add-property');
          break;
        case 'page-history':
          pageAction('history');
          break;
        case 'page-export':
          pageAction('export');
          break;
        case 'page-qr':
          pageAction('qr');
          break;
        case 'page-favorite':
          if (activePage) safeRun(togglePageFavorite(activePage.id));
          break;
        case 'page-copy-link':
          if (activePage) {
            const link = `[[${activePage.title}]]`;
            void navigator.clipboard
              ?.writeText(link)
              .then(() =>
                pushToast({
                  id: `copied-link-${Date.now()}`,
                  message: t('palCmdCopiedPageLink', { link }),
                  tone: 'neutral',
                }),
              )
              .catch(() => undefined);
          }
          break;
        case 'page-trash':
          if (activePage) safeRun(deletePage(activePage.id));
          break;
        case 'toggle-inspector':
          toggleInspector();
          break;
        case 'toggle-chat-pane':
          toggleChatSidePane();
          break;
        case 'shortcuts-sheet':
          setShortcutsOpen(true);
          break;
        case 'theme-system':
          safeRun(setAppearance({ themeMode: 'system' }));
          break;
        case 'language-settings':
          safeRun(openSettingsSection('language'));
          break;
        case 'sync-settings':
          safeRun(openSettingsSection('sync'));
          break;
        case 'ai-settings':
          safeRun(openSettingsSection('ai'));
          break;
        case 'about':
          safeRun(openSettingsSection('about'));
          break;
        case 'toggle-split': {
          if (splitPageId) {
            closeSplitPane();
          } else {
            const pages = tree?.folders.flatMap((f) => f.pages) ?? [];
            const candidate = pages.find((p) => p.id !== activePageId) ?? pages[0];
            if (candidate) {
              safeRun(openInSplitPane(candidate.id));
            }
          }
          break;
        }
      }
      return;
    }
    if (option.kind === 'page' && option.pageId) {
      safeRun(openPage(option.pageId));
    } else if (option.kind === 'extension-view' && option.extensionId) {
      setOpen(false);
      safeRun(
        navigate({
          destination: 'extension',
          extensionId: option.extensionId,
          viewId: option.extensionViewId ?? 'main',
        }),
      );
    } else if (
      option.kind === 'extension-cmd' &&
      option.extensionId &&
      option.extensionCommandId
    ) {
      setOpen(false);
      safeRun(runExtensionCommand(option.extensionId, option.extensionCommandId));
    } else if (option.commandId) {
      safeRun(runCommand(option.commandId, option.argument));
    }
  };

  const renderedGroups: Array<{ label: string; entries: Array<{ option: PaletteOption; index: number }> }> = [];
  const groupsByLabel = new Map<
    string,
    { label: string; entries: Array<{ option: PaletteOption; index: number }> }
  >();
  items.forEach((option, index) => {
    const existing = groupsByLabel.get(option.group);
    if (existing) {
      existing.entries.push({ option, index });
    } else {
      const group = { label: option.group, entries: [{ option, index }] };
      groupsByLabel.set(option.group, group);
      renderedGroups.push(group);
    }
  });

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('shortcutPalette')}
      className="b-modal--palette"
    >
      <div className="palette-input-row">
        <Search size={17} style={{ color: 'var(--brulion-fg-muted)', flexShrink: 0 }} />
        <input
          ref={inputRef}
          type="text"
          className="palette-input"
          placeholder={t('palettePlaceholder')}
          aria-label={t('palettePlaceholder')}
          aria-activedescendant={
            items[selectedIndex] ? `palette-opt-${selectedIndex}` : undefined
          }
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            // An IME composition owns its keys: Enter confirms the composed text (Chromium: `isComposing`;
            // WebKit fires the confirming Enter with `keyCode` 229 after `compositionend`).
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setSelectedIndex((prev) => (items.length === 0 ? 0 : (prev + 1) % items.length));
            } else if (e.key === 'ArrowUp') {
              e.preventDefault();
              setSelectedIndex((prev) =>
                items.length === 0 ? 0 : (prev - 1 + items.length) % items.length,
              );
            } else if (e.key === 'Enter') {
              e.preventDefault();
              executeOption(items[selectedIndex]);
            }
          }}
        />
        <Kbd className="palette-esc-kbd">Esc</Kbd>
        <button
          type="button"
          className="palette-close-btn"
          data-testid="palette-close-btn"
          aria-label={t('close')}
          onClick={() => setOpen(false)}
        >
          <X size={18} />
        </button>
      </div>

      <div
        ref={listRef}
        className="palette-list"
        role="listbox"
        aria-label={t('shortcutPalette')}
      >
        {items.length === 0 ? (
          <div style={{ padding: '16px 12px', color: 'var(--brulion-fg-muted)' }}>
            {t('paletteEmpty')}
          </div>
        ) : (
          renderedGroups.map((group, groupIdx) => (
            <div key={`${group.label}-${groupIdx}`} className="palette-group">
              <div className="palette-group-label">{group.label}</div>
              <div className="palette-group-card">
                {group.entries.map(({ option, index }) => {
                  const active = index === selectedIndex;
                  return (
                    <button
                      key={option.id}
                      id={`palette-opt-${index}`}
                      data-palette-index={index}
                      type="button"
                      role="option"
                      aria-selected={active}
                      className={`palette-row ${active ? 'palette-row--active' : ''}`.trim()}
                      data-testid={
                        option.lifecycleAction === 'open-gym'
                          ? 'cmd-open-gym'
                          : option.lifecycleAction === 'toggle-chat-pane'
                            ? 'cmd-toggle-chat-pane'
                            : undefined
                      }
                      onMouseEnter={() => setSelectedIndex(index)}
                      onClick={() => executeOption(option)}
                    >
                      <span className="palette-row__main">
                        {option.kind === 'lifecycle-action' ? (
                          option.lifecycleAction === 'open-gym' ? (
                            <BrulionIcon
                              name="dumbbell"
                              size={16}
                              style={{ color: 'var(--brulion-fg)', flexShrink: 0 }}
                            />
                          ) : option.lifecycleAction === 'toggle-chat-pane' ? (
                            <Sparkles size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'new-from-template' ? (
                            <FilePlus2 size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-weekly' ? (
                            <CalendarRange size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-monthly' ? (
                            <CalendarDays size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-trash' ? (
                            <Trash2 size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-cleanup' ? (
                            <Sparkles size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-stats' ? (
                            <BarChart3 size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-applock' ? (
                            <Shield size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'lock-all-notes' ? (
                            <Lock size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'toggle-vim' ? (
                            <Terminal size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-themes' ? (
                            <Palette size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-drawing' ? (
                            <PenTool size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'toggle-split' ? (
                            <Columns2 size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'logs-open' ? (
                            <ScrollText size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'capture-open' ? (
                            <Plus size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'tray-calendar-preview' ? (
                            <CalendarDays size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'page-open-window' ? (
                            <AppWindow size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'intro-open' ? (
                            <Sparkles size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'start-screen-open' ? (
                            <FolderOpen size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'system-check-updates' ? (
                            <RefreshCw size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'manage-macros' ? (
                            <Braces size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'scan-open' ? (
                            <ScanLine size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : (
                            <Archive size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          )
                        ) : option.kind === 'page' ? (
                          <FileText size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.kind === 'create-named' ? (
                          <Plus size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.kind === 'extension-cmd' || option.kind === 'extension-view' ? (
                          <Puzzle size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId && COMMAND_RAIL_ICONS[option.commandId] ? (
                          <BrulionIcon
                            name={COMMAND_RAIL_ICONS[option.commandId]!}
                            size={16}
                            style={{ color: 'var(--brulion-fg)', flexShrink: 0 }}
                          />
                        ) : option.commandId === 'go-bases' ? (
                          <Database size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'go-web-viewer' ? (
                          <Globe size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'new-page' ? (
                          <FilePlus2 size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'new-folder' ? (
                          <FolderPlus size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'new-tab' ? (
                          <Plus size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'move-page' ? (
                          <FolderInput size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'unique-note' ? (
                          <Fingerprint size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'random-note' ? (
                          <Dices size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'toggle-theme' ? (
                          <SunMoon size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'toggle-outline-style' ? (
                          <ListTree size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'toggle-focus' ? (
                          <Focus size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'backup-now' ? (
                          <Archive size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'resolve-conflicts' ? (
                          <GitCompare size={16} style={{ color: 'var(--brulion-danger-text)', flexShrink: 0 }} />
                        ) : option.commandId === 'show-shortcuts' ? (
                          <Keyboard size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'switch-vault' ? (
                          <FolderOpen size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'open-docs' ? (
                          <BookOpen size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                        ) : option.commandId === 'global-replace' ? (
                          <Replace size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'lock-vault' ? (
                          <Lock size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'open-notifications' ? (
                          <Bell size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : (
                          <Command size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        )}
                        <span className="palette-row__text">
                          <span className="palette-row__title">{option.title}</span>
                          {option.description ? (
                            <span className="palette-row__desc">{option.description}</span>
                          ) : null}
                        </span>
                      </span>
                      {option.shortcut ? (
                        <Kbd className="palette-row__shortcut">{option.shortcut}</Kbd>
                      ) : null}
                    </button>
                  );
                })}
              </div>
            </div>
          ))
        )}
      </div>

      <div className="palette-footer">
        <span>{t('paletteFooterHint')}</span>
        <span className="palette-footer__keys">
          <span>
            <Kbd>↑↓</Kbd> {t('paletteFooterNavigate')}
          </span>
          <span>
            <Kbd>↵</Kbd> {t('paletteFooterOpen')}
          </span>
        </span>
      </div>
    </Modal>
  );
}
