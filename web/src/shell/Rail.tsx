import { Database } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { BrulionIcon } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { DestinationKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ShellContributionItems } from './ShellContributionItems';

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
    | 'navGym'
    | 'navCanvas'
    | 'navBases'
    | 'navAllPages'
    | 'navTags'
    | 'navGraph'
    | 'navSearch'
    | 'navAttachments'
    | 'navAgents'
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
  const extensions = useAppStore((s) => s.extensions);
  const waitingAgents = useAppStore((s) => s.waitingAgentsCount);
  const runningAgents = useAppStore((s) => s.runningAgentsCount);
  const navigate = useAppStore((s) => s.navigate);
  const setAppearance = useAppStore((s) => s.setAppearance);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const syncStatus = useAppStore((s) => s.syncStatus);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const toggleDocsVault = useAppStore((s) => s.toggleDocsVault);
  const uiLayout = useAppStore((s) => s.uiLayout);
  const railExpands = uiLayout?.railExpands ?? true;
  const flashcardsExt = extensions.find(
    (ext) => ext.id === 'fiszki' || ext.id === 'ext-flashcards' || ext.id === 'flashcards',
  );
  const flashcardsEnabled = flashcardsExt ? flashcardsExt.enabled : true;

  // Per DESIGN.md & docs/REDESIGN.md: expand on pointer hover ONLY, never on keyboard focus.
  const [hovered, setHovered] = useState(false);
  const [focusedItemId, setFocusedItemId] = useState<string | null>(null);

  const primaryGroup: RailEntry[] = [
    { id: 'journal', labelKey: 'navJournal', icon: <BrulionIcon name="book-open" size={19} strokeWidth={1.85} /> },
    { id: 'calendar', labelKey: 'navCalendar', icon: <BrulionIcon name="calendar" size={19} strokeWidth={1.85} /> },
    {
      id: 'tasks',
      labelKey: 'navTasks',
      icon: <BrulionIcon name="list-todo" size={19} strokeWidth={1.85} />,
      badgeKind: overdueTasks > 0 ? 'danger' : undefined,
      badgeCount: overdueTasks,
    },
  ];

  const productivityGroup: RailEntry[] = [
    { id: 'habits', labelKey: 'navHabits', icon: <BrulionIcon name="flame" size={19} strokeWidth={1.85} /> },
    {
      id: 'flashcards',
      labelKey: 'navFlashcards',
      icon: <BrulionIcon name="layers" size={19} strokeWidth={1.85} />,
      badgeKind: flashcardsEnabled && flashcardsDueCount > 0 ? 'danger' : undefined,
      badgeCount: flashcardsEnabled ? flashcardsDueCount : 0,
    },
    { id: 'gym', labelKey: 'navGym', icon: <BrulionIcon name="dumbbell" size={19} strokeWidth={1.85} /> },
    { id: 'canvas', labelKey: 'navCanvas', icon: <BrulionIcon name="layout-grid" size={19} strokeWidth={1.85} /> },
    { id: 'bases', labelKey: 'navBases', icon: <Database size={19} strokeWidth={1.85} aria-hidden="true" /> },
  ];

  const libraryGroup: RailEntry[] = [
    { id: 'allPages', labelKey: 'navAllPages', icon: <BrulionIcon name="files" size={19} strokeWidth={1.85} /> },
    { id: 'tags', labelKey: 'navTags', icon: <BrulionIcon name="hash" size={19} strokeWidth={1.85} /> },
    { id: 'graph', labelKey: 'navGraph', icon: <BrulionIcon name="network" size={19} strokeWidth={1.85} /> },
    { id: 'attachments', labelKey: 'navAttachments', icon: <BrulionIcon name="paperclip" size={19} strokeWidth={1.85} /> },
    { id: 'search', labelKey: 'navSearch', icon: <BrulionIcon name="search" size={19} strokeWidth={1.85} /> },
  ];

  const workspaceGroup: RailEntry[] = [
    {
      id: 'agents',
      labelKey: 'navAgents',
      icon: <BrulionIcon name="sparkles" size={19} strokeWidth={1.85} />,
      badgeKind: waitingAgents > 0 || runningAgents > 0 ? 'agent' : undefined,
      badgeCount: waitingAgents,
    },
    { id: 'extensions', labelKey: 'navExtensions', icon: <BrulionIcon name="puzzle" size={19} strokeWidth={1.85} /> },
  ];

  const hiddenRailDestinations = new Set<string>();
  if (uiLayout?.railItems) {
    for (const item of uiLayout.railItems) {
      if (!item.visible) {
        const destId = item.id === 'journals' ? 'journal' : item.id;
        hiddenRailDestinations.add(destId);
      }
    }
  }
  const filterRailGroup = (group: RailEntry[]) =>
    hiddenRailDestinations.size === 0
      ? group
      : group.filter((entry) => !hiddenRailDestinations.has(entry.id));

  // Wave 13B: Agents and Code/Projects are one unified AI destination.
  const agentsActive = activeDestination === 'agents' || activeDestination === 'projects';
  // On desktop the outer rail folds away while the unified Agents screen is open, so the user
  // only ever sees one navigation column (the Agents sidebar with its `Agents ▾` switcher).
  const folded = !tablet && agentsActive;
  const effectiveHovered = hovered && railExpands;

  const renderEntry = (entry: RailEntry) => {
    const active = entry.id === 'agents' ? agentsActive : activeDestination === entry.id;
    const label = t(entry.labelKey);
    const showFocusTip = !tablet && !hovered && focusedItemId === entry.id;

    return (
      <button
        key={entry.id}
        type="button"
        className={`shell-rail__item ${active ? 'shell-rail__item--active' : ''}`.trim()}
        data-destination={entry.id}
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

  // The nav scrolls (its scrollbar is hidden) when the window is too short for every entry: fade
  // its edge so the cut-off entry reads as "more below" instead of a broken icon.
  const navRef = useRef<HTMLDivElement | null>(null);
  const [moreBelow, setMoreBelow] = useState(false);
  const measureNav = useCallback(() => {
    const el = navRef.current;
    if (!el) return;
    setMoreBelow(el.scrollTop + el.clientHeight < el.scrollHeight - 2);
  }, []);
  useEffect(() => {
    measureNav();
    const el = navRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => measureNav());
    observer.observe(el);
    for (const child of Array.from(el.children)) observer.observe(child);
    return () => observer.disconnect();
  }, [measureNav]);

  return (
    <div
      className={`shell-rail-slot ${tablet ? 'shell-rail-slot--tablet' : ''} ${folded ? 'shell-rail-slot--agents-folded' : ''}`.trim()}
      data-testid="desktop-rail-slot"
      data-folded={folded ? 'true' : 'false'}
    >
      <nav
        aria-label={t('appName')}
        data-testid="desktop-rail"
        data-expanded={!tablet && !folded && effectiveHovered ? 'true' : 'false'}
        className={`shell-rail ${tablet ? 'shell-rail--tablet' : ''} ${!tablet && !folded && effectiveHovered ? 'shell-rail--hovered' : ''}`.trim()}
        onPointerEnter={() => {
          if (!tablet && !folded && railExpands) setHovered(true);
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

        <div
          ref={navRef}
          className={`shell-rail__nav ${moreBelow ? 'shell-rail__nav--more-below' : ''}`.trim()}
          data-testid="desktop-rail-nav"
          onScroll={measureNav}
        >
          <div className="shell-rail__group">{filterRailGroup(primaryGroup).map(renderEntry)}</div>
          <div className="shell-rail__divider" />
          <div className="shell-rail__group">{filterRailGroup(productivityGroup).map(renderEntry)}</div>
          <div className="shell-rail__divider" />
          <div className="shell-rail__group">{filterRailGroup(libraryGroup).map(renderEntry)}</div>
          <div className="shell-rail__divider" />
          <div className="shell-rail__group">{filterRailGroup(workspaceGroup).map(renderEntry)}</div>
          <ShellContributionItems slot="sidebar" collapsed={!effectiveHovered && !tablet} />
        </div>

        <div className="shell-rail__group shell-rail__footer">
          {(() => {
            const syncLabel =
              syncStatus.state === 'syncing'
                ? t('syncSyncing')
                : syncStatus.state === 'conflict'
                  ? t('syncConflict', { count: syncStatus.conflictCount })
                  : syncStatus.state === 'offline'
                    ? t('syncOffline')
                    : syncStatus.state === 'local'
                      ? t('syncLocal')
                      : t('syncSynced');
            return (
              <button
                type="button"
                className="shell-rail__item"
                aria-label={t('settingsSyncNow')}
                onClick={() => void triggerSync()}
                onFocus={() => setFocusedItemId('sync')}
                onBlur={() => setFocusedItemId((prev) => (prev === 'sync' ? null : prev))}
              >
                <span className="shell-rail__icon">
                  <BrulionIcon name="refresh-cw" size={18} strokeWidth={1.85} />
                </span>
                <span className="shell-rail__label">{syncLabel}</span>
                {!tablet && !hovered && focusedItemId === 'sync' ? (
                  <span className="shell-rail__focus-tip" role="tooltip">
                    {syncLabel}
                  </span>
                ) : null}
              </button>
            );
          })()}

          <button
            type="button"
            className="shell-rail__item"
            aria-label={dark ? t('themeToggleLight') : t('themeToggleDark')}
            onClick={() => void setAppearance({ dark: !dark })}
            onFocus={() => setFocusedItemId('theme')}
            onBlur={() => setFocusedItemId((prev) => (prev === 'theme' ? null : prev))}
          >
            <span className="shell-rail__icon">
              {dark ? (
                <BrulionIcon name="sun" size={18} strokeWidth={1.85} />
              ) : (
                <BrulionIcon name="moon" size={18} strokeWidth={1.85} />
              )}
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
            className={`shell-rail__item ${isDocsVault ? 'shell-rail__item--active' : ''}`.trim()}
            data-testid="rail-docs-btn"
            aria-label={t('docsNavLabel')}
            aria-pressed={isDocsVault}
            title={`${t('docsNavLabel')} (Ctrl+Shift+B)`}
            onClick={() => void toggleDocsVault()}
            onFocus={() => setFocusedItemId('docs')}
            onBlur={() => setFocusedItemId((prev) => (prev === 'docs' ? null : prev))}
          >
            <span className="shell-rail__icon">
              <BrulionIcon name="circle-help" size={18} strokeWidth={1.85} />
            </span>
            <span className="shell-rail__label">{t('docsNavLabel')}</span>
            {!tablet && !hovered && focusedItemId === 'docs' ? (
              <span className="shell-rail__focus-tip" role="tooltip">
                {t('docsNavLabel')}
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
              <BrulionIcon name="settings" size={18} strokeWidth={1.85} />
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
