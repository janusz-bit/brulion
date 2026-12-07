import {
  BookOpen,
  Bot,
  Calendar,
  CheckSquare,
  FileText,
  Flame,
  FolderGit2,
  Hash,
  Layers,
  LayoutDashboard,
  Moon,
  Network,
  Paperclip,
  Puzzle,
  RefreshCw,
  Search,
  Settings,
  Sun,
} from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { useI18n } from '@/i18n/useI18n';
import type { DestinationKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export interface RailProps {
  tablet?: boolean;
}

interface RailEntry {
  id: DestinationKind;
  labelKey:
    | 'navJournal'
    | 'navCalendar'
    | 'navTasks'
    | 'navFlashcards'
    | 'navHabits'
    | 'navCanvas'
    | 'navAllPages'
    | 'navTags'
    | 'navGraph'
    | 'navSearch'
    | 'navAttachments'
    | 'navAgents'
    | 'navProjects'
    | 'navExtensions';
  icon: ReactNode;
  badgeKind?: 'danger' | 'agent';
  badgeCount?: number;
}

export function Rail({ tablet = false }: RailProps) {
  const { t } = useI18n();
  const activeDestination = useAppStore((s) => s.activeDestination);
  const vaultName = useAppStore((s) => s.vaultName);
  const dark = useAppStore((s) => s.dark);
  const overdueTasks = useAppStore((s) => s.taskCounts.overdue);
  const flashcardsDueCount = useAppStore((s) => s.flashcardsDueCount);
  const waitingAgents = useAppStore((s) => s.waitingAgentsCount);
  const runningAgents = useAppStore((s) => s.runningAgentsCount);
  const navigate = useAppStore((s) => s.navigate);
  const setAppearance = useAppStore((s) => s.setAppearance);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);

  // Per DESIGN.md & docs/REDESIGN.md: expand on pointer hover ONLY, never on keyboard focus.
  const [hovered, setHovered] = useState(false);
  const [focusedItemId, setFocusedItemId] = useState<string | null>(null);

  const primaryGroup: RailEntry[] = [
    { id: 'journal', labelKey: 'navJournal', icon: <BookOpen size={19} strokeWidth={1.75} /> },
    { id: 'calendar', labelKey: 'navCalendar', icon: <Calendar size={19} strokeWidth={1.75} /> },
    {
      id: 'tasks',
      labelKey: 'navTasks',
      icon: <CheckSquare size={19} strokeWidth={1.75} />,
      badgeKind: overdueTasks > 0 ? 'danger' : undefined,
      badgeCount: overdueTasks,
    },
  ];

  const productivityGroup: RailEntry[] = [
    { id: 'habits', labelKey: 'navHabits', icon: <Flame size={19} strokeWidth={1.75} /> },
    {
      id: 'flashcards',
      labelKey: 'navFlashcards',
      icon: <Layers size={19} strokeWidth={1.75} />,
      badgeKind: flashcardsDueCount > 0 ? 'danger' : undefined,
      badgeCount: flashcardsDueCount,
    },
    { id: 'canvas', labelKey: 'navCanvas', icon: <LayoutDashboard size={19} strokeWidth={1.75} /> },
  ];

  const libraryGroup: RailEntry[] = [
    { id: 'allPages', labelKey: 'navAllPages', icon: <FileText size={19} strokeWidth={1.75} /> },
    { id: 'tags', labelKey: 'navTags', icon: <Hash size={19} strokeWidth={1.75} /> },
    { id: 'graph', labelKey: 'navGraph', icon: <Network size={19} strokeWidth={1.75} /> },
    { id: 'attachments', labelKey: 'navAttachments', icon: <Paperclip size={19} strokeWidth={1.75} /> },
    { id: 'search', labelKey: 'navSearch', icon: <Search size={19} strokeWidth={1.75} /> },
  ];

  const workspaceGroup: RailEntry[] = [
    {
      id: 'agents',
      labelKey: 'navAgents',
      icon: <Bot size={19} strokeWidth={1.75} />,
      badgeKind: waitingAgents > 0 || runningAgents > 0 ? 'agent' : undefined,
      badgeCount: waitingAgents,
    },
    { id: 'projects', labelKey: 'navProjects', icon: <FolderGit2 size={19} strokeWidth={1.75} /> },
    { id: 'extensions', labelKey: 'navExtensions', icon: <Puzzle size={19} strokeWidth={1.75} /> },
  ];

  const renderEntry = (entry: RailEntry) => {
    const active = activeDestination === entry.id;
    const label = t(entry.labelKey);
    const showFocusTip = !tablet && !hovered && focusedItemId === entry.id;

    return (
      <button
        key={entry.id}
        type="button"
        className={`shell-rail__item ${active ? 'shell-rail__item--active' : ''}`.trim()}
        aria-label={label}
        aria-current={active ? 'page' : undefined}
        onClick={() => void navigate({ destination: entry.id })}
        onFocus={() => setFocusedItemId(entry.id)}
        onBlur={() => setFocusedItemId((prev) => (prev === entry.id ? null : prev))}
      >
        <span className="shell-rail__icon">
          {entry.icon}
          {entry.badgeKind ? (
            <span
              className={`shell-rail__dot shell-rail__dot--${entry.badgeKind}`}
              aria-hidden="true"
            />
          ) : null}
        </span>
        <span className="shell-rail__label">{label}</span>
        {showFocusTip ? (
          <span className="shell-rail__focus-tip" role="tooltip">
            {label}
          </span>
        ) : null}
      </button>
    );
  };

  return (
    <div className={`shell-rail-slot ${tablet ? 'shell-rail-slot--tablet' : ''}`.trim()}>
      <nav
        aria-label={t('appName')}
        data-testid="desktop-rail"
        data-expanded={!tablet && hovered ? 'true' : 'false'}
        className={`shell-rail ${tablet ? 'shell-rail--tablet' : ''} ${!tablet && hovered ? 'shell-rail--hovered' : ''}`.trim()}
        onPointerEnter={() => {
          if (!tablet) setHovered(true);
        }}
        onPointerLeave={() => setHovered(false)}
      >
        <button
          type="button"
          className="shell-rail__brand"
          data-testid="rail-vault-btn"
          aria-label={vaultName}
          title={t('vaultSwitcherOpenAria')}
          onClick={() => setVaultSwitcherOpen(true)}
        >
          <span className="shell-rail__avatar" aria-hidden="true" />
          <span className="shell-rail__label">{vaultName}</span>
        </button>

        <div className="shell-rail__group">{primaryGroup.map(renderEntry)}</div>
        <div className="shell-rail__divider" />
        <div className="shell-rail__group">{productivityGroup.map(renderEntry)}</div>
        <div className="shell-rail__divider" />
        <div className="shell-rail__group">{libraryGroup.map(renderEntry)}</div>
        <div className="shell-rail__divider" />
        <div className="shell-rail__group">{workspaceGroup.map(renderEntry)}</div>

        <div className="shell-rail__spacer" />

        <div className="shell-rail__group">
          <button
            type="button"
            className="shell-rail__item"
            aria-label={t('settingsSyncNow')}
            onClick={() => void triggerSync()}
            onFocus={() => setFocusedItemId('sync')}
            onBlur={() => setFocusedItemId((prev) => (prev === 'sync' ? null : prev))}
          >
            <span className="shell-rail__icon">
              <RefreshCw size={18} strokeWidth={1.75} />
            </span>
            <span className="shell-rail__label">{t('syncSynced')}</span>
            {!tablet && !hovered && focusedItemId === 'sync' ? (
              <span className="shell-rail__focus-tip" role="tooltip">
                {t('syncSynced')}
              </span>
            ) : null}
          </button>

          <button
            type="button"
            className="shell-rail__item"
            aria-label={dark ? t('themeToggleLight') : t('themeToggleDark')}
            onClick={() => void setAppearance({ dark: !dark })}
            onFocus={() => setFocusedItemId('theme')}
            onBlur={() => setFocusedItemId((prev) => (prev === 'theme' ? null : prev))}
          >
            <span className="shell-rail__icon">
              {dark ? <Sun size={18} strokeWidth={1.75} /> : <Moon size={18} strokeWidth={1.75} />}
            </span>
            <span className="shell-rail__label">{t('themeShort')}</span>
            {!tablet && !hovered && focusedItemId === 'theme' ? (
              <span className="shell-rail__focus-tip" role="tooltip">
                {t('themeShort')}
              </span>
            ) : null}
          </button>

          <button
            type="button"
            className={`shell-rail__item ${activeDestination === 'settings' ? 'shell-rail__item--active' : ''}`.trim()}
            aria-label={t('navSettings')}
            aria-current={activeDestination === 'settings' ? 'page' : undefined}
            onClick={() => void navigate({ destination: 'settings' })}
            onFocus={() => setFocusedItemId('settings')}
            onBlur={() => setFocusedItemId((prev) => (prev === 'settings' ? null : prev))}
          >
            <span className="shell-rail__icon">
              <Settings size={18} strokeWidth={1.75} />
            </span>
            <span className="shell-rail__label">{t('navSettings')}</span>
            {!tablet && !hovered && focusedItemId === 'settings' ? (
              <span className="shell-rail__focus-tip" role="tooltip">
                {t('navSettings')}
              </span>
            ) : null}
          </button>
        </div>
      </nav>
    </div>
  );
}
