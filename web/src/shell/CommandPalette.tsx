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
  FilePlus2,
  FileText,
  Flame,
  FolderOpen,
  GitCompare,
  Keyboard,
  Layers,
  LayoutDashboard,
  Lock,
  Palette,
  Paperclip,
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
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { BrulionIcon, Kbd, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { desktopOpenPageWindow, isDesktopTauri, type CommandEntry } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { foldText, fuzzyScore } from './fuzzy';

interface PaletteOption {
  id: string;
  title: string;
  description?: string;
  shortcut?: string;
  group: string;
  kind: 'command' | 'page' | 'create-named' | 'extension-cmd' | 'lifecycle-action';
  commandId?: string;
  argument?: string;
  pageId?: string;
  extensionId?: string;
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
    | 'system-check-updates'
    | 'manage-macros'
    | 'scan-open';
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
  const runCommand = useAppStore((s) => s.runCommand);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const openPage = useAppStore((s) => s.openPage);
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
  const checkForUpdates = useAppStore((s) => s.checkForUpdates);
  const openMacroManager = useAppStore((s) => s.openMacroManager);
  const openScanView = useAppStore((s) => s.openScanView);

  const [query, setQuery] = useState('');
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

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
        lifecycleAction: 'open-gym',
      },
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

    return out;
  }, [
    commands,
    recentCommandIds,
    tree,
    extensions,
    query,
    splitPageId,
    platform,
    activePageId,
    activePage?.title,
    desktopSettings?.shortcutRegistered,
    desktopSettings?.globalCaptureShortcut,
    t,
  ]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  const executeOption = (option: PaletteOption | undefined) => {
    if (!option) return;
    if (option.kind === 'lifecycle-action' && option.lifecycleAction) {
      setOpen(false);
      switch (option.lifecycleAction) {
        case 'new-from-template':
          setTemplatePickerOpen(true);
          break;
        case 'open-weekly':
          void openPeriodicNote('weekly');
          break;
        case 'open-monthly':
          void openPeriodicNote('monthly');
          break;
        case 'open-backups':
          void openMaintenanceTab('backups');
          break;
        case 'open-trash':
          void openMaintenanceTab('trash');
          break;
        case 'open-cleanup':
          void openMaintenanceTab('cleanup');
          break;
        case 'open-stats':
          void openMaintenanceTab('stats');
          break;
        case 'open-applock':
          setAppLockModalOpen(true);
          break;
        case 'lock-all-notes':
          void lockEncryptedNote();
          break;
        case 'toggle-vim':
          void toggleVimMode();
          break;
        case 'open-themes':
          setThemePagesModalOpen(true);
          break;
        case 'open-drawing':
          openDrawingBoard(activePageId ? { insertIntoPageId: activePageId } : undefined);
          break;
        case 'open-gym':
          void openGymShortcut();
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
            void desktopOpenPageWindow(activePageId, activePage?.title);
          }
          break;
        case 'intro-open':
          setIntroOpen(true, true);
          break;
        case 'system-check-updates':
          void checkForUpdates();
          break;
        case 'manage-macros':
          openMacroManager();
          break;
        case 'scan-open':
          openScanView(activePageId ? { insertIntoPageId: activePageId } : undefined);
          break;
        case 'toggle-split': {
          if (splitPageId) {
            closeSplitPane();
          } else {
            const pages = tree?.folders.flatMap((f) => f.pages) ?? [];
            const candidate = pages.find((p) => p.id !== activePageId) ?? pages[0];
            if (candidate) {
              void openInSplitPane(candidate.id);
            }
          }
          break;
        }
      }
      return;
    }
    if (option.kind === 'page' && option.pageId) {
      void openPage(option.pageId);
    } else if (
      option.kind === 'extension-cmd' &&
      option.extensionId &&
      option.extensionCommandId
    ) {
      setOpen(false);
      void runExtensionCommand(option.extensionId, option.extensionCommandId);
    } else if (option.commandId) {
      void runCommand(option.commandId, option.argument);
    }
  };

  const renderedGroups: Array<{ label: string; entries: Array<{ option: PaletteOption; index: number }> }> = [];
  items.forEach((option, index) => {
    const last = renderedGroups[renderedGroups.length - 1];
    if (last && last.label === option.group) {
      last.entries.push({ option, index });
    } else {
      renderedGroups.push({ label: option.group, entries: [{ option, index }] });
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
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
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

      <div className="palette-list" role="listbox" aria-label="Command results">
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
                      type="button"
                      role="option"
                      aria-selected={active}
                      className={`palette-row ${active ? 'palette-row--active' : ''}`.trim()}
                      data-testid={option.lifecycleAction === 'open-gym' ? 'cmd-open-gym' : undefined}
                      onMouseEnter={() => setSelectedIndex(index)}
                      onClick={() => executeOption(option)}
                    >
                      <span className="palette-row__main">
                        {option.kind === 'lifecycle-action' ? (
                          option.lifecycleAction === 'open-gym' ? (
                            <BrulionIcon
                              name="dumbbell"
                              size={16}
                              style={{ color: 'var(--brulion-accent)', flexShrink: 0 }}
                            />
                          ) : option.lifecycleAction === 'new-from-template' ? (
                            <FilePlus2 size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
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
                            <Shield size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'lock-all-notes' ? (
                            <Lock size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'toggle-vim' ? (
                            <Terminal size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-themes' ? (
                            <Palette size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'open-drawing' ? (
                            <PenTool size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'toggle-split' ? (
                            <Columns2 size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'logs-open' ? (
                            <ScrollText size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'capture-open' ? (
                            <Plus size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'tray-calendar-preview' ? (
                            <CalendarDays size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'page-open-window' ? (
                            <AppWindow size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'intro-open' ? (
                            <Sparkles size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'system-check-updates' ? (
                            <RefreshCw size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'manage-macros' ? (
                            <Braces size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                          ) : option.lifecycleAction === 'scan-open' ? (
                            <ScanLine size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                          ) : (
                            <Archive size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                          )
                        ) : option.kind === 'page' ? (
                          <FileText size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.kind === 'create-named' ? (
                          <Plus size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                        ) : option.kind === 'extension-cmd' ? (
                          <Puzzle size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'go-flashcards' ? (
                          <Layers size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'go-habits' ? (
                          <Flame size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'go-canvas' ? (
                          <LayoutDashboard size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'resolve-conflicts' ? (
                          <GitCompare size={16} style={{ color: 'var(--brulion-danger-text)', flexShrink: 0 }} />
                        ) : option.commandId === 'show-shortcuts' ? (
                          <Keyboard size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        ) : option.commandId === 'go-attachments' ? (
                          <Paperclip size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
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
