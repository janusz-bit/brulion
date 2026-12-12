import { Database } from 'lucide-react';
import { Fragment, useCallback, useEffect, useRef, useState } from 'react';
import { BRULION_ICONS, BrulionIcon, type BrulionIconName } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  getPluginDestinations,
  getVisibleRailGroups,
  isExtensionEnabled,
  type DestinationSpec,
} from '@/shell/destinations';
import { useAppStore } from '@/store/appStore';
import { ExtensionSlot } from './ShellContributionItems';

export interface RailProps {
  tablet?: boolean;
}

function renderDestinationIcon(icon: string, size = 19) {
  if (icon === 'database') {
    return <Database size={size} strokeWidth={1.85} aria-hidden="true" />;
  }
  const safeName: BrulionIconName = icon in BRULION_ICONS ? (icon as BrulionIconName) : 'puzzle';
  return <BrulionIcon name={safeName} size={size} strokeWidth={1.85} />;
}

export function Rail({ tablet = false }: RailProps) {
  const { t } = useI18n();
  const activeDestination = useAppStore((s) => s.activeDestination);
  const activeExtensionId = useAppStore((s) => s.activeExtensionId);
  const activeExtensionViewId = useAppStore((s) => s.activeExtensionViewId);
  const platform = useAppStore((s) => s.platform);
  const vaultName = useAppStore((s) => s.vaultName);
  const dark = useAppStore((s) => s.dark);
  const overdueTasks = useAppStore((s) => s.taskCounts.overdue);
  const flashcardsDueCount = useAppStore((s) => s.flashcardsDueCount);
  const extensions = useAppStore((s) => s.extensions);
  const extensionOverlay = useAppStore((s) => s.extensionOverlay);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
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
  const flashcardsEnabled = isExtensionEnabled(extensions, 'fiszki');

  // Per DESIGN.md & docs/REDESIGN.md: expand on pointer hover ONLY, never on keyboard focus.
  const [hovered, setHovered] = useState(false);
  const [focusedItemId, setFocusedItemId] = useState<string | null>(null);

  const visibleRailGroups = getVisibleRailGroups({ extensions, uiLayout, platform });
  const pluginDestinations = getPluginDestinations({
    overlay: extensionOverlay,
    extensions,
    restrictedMode,
  });

  // Wave 13B: Agents and Code/Projects are one unified AI destination.
  const agentsActive = activeDestination === 'agents' || activeDestination === 'projects';
  // On desktop the outer rail folds away while the unified Agents screen is open, so the user
  // only ever sees one navigation column (the Agents sidebar with its `Agents ▾` switcher).
  const folded = !tablet && agentsActive;
  const effectiveHovered = hovered && railExpands;

  const badgeKindFor = (entry: DestinationSpec): 'danger' | 'agent' | undefined => {
    if (entry.id === 'tasks' && overdueTasks > 0) return 'danger';
    if (entry.id === 'flashcards' && flashcardsEnabled && flashcardsDueCount > 0) return 'danger';
    if (entry.id === 'agents' && (waitingAgents > 0 || runningAgents > 0)) return 'agent';
    return undefined;
  };

  const renderEntry = (entry: DestinationSpec) => {
    const active = entry.id === 'agents' ? agentsActive : activeDestination === entry.id;
    const label = t(entry.labelKey);
    const badgeKind = badgeKindFor(entry);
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
          {renderDestinationIcon(entry.icon, 19)}
          {badgeKind ? (
            <span
              className={`shell-rail__dot shell-rail__dot--${badgeKind}`}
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
          {visibleRailGroups.map((group, idx) => (
            <Fragment key={group[0]?.id ?? idx}>
              {idx > 0 ? <div className="shell-rail__divider" /> : null}
              <div className="shell-rail__group">{group.map(renderEntry)}</div>
            </Fragment>
          ))}
          {pluginDestinations.length > 0 ? (
            <>
              <div className="shell-rail__divider" />
              <div className="shell-rail__group" data-testid="rail-plugin-destinations">
                {pluginDestinations.map((dest) => {
                  const key = `ext:${dest.extension}:${dest.viewId}`;
                  const active =
                    activeDestination === 'extension' &&
                    activeExtensionId === dest.extension &&
                    (activeExtensionViewId ?? 'main') === dest.viewId;
                  const showFocusTip = !tablet && !hovered && focusedItemId === key;
                  return (
                    <button
                      key={key}
                      type="button"
                      className={`shell-rail__item ${active ? 'shell-rail__item--active' : ''}`.trim()}
                      data-destination="extension"
                      data-extension-id={dest.extension}
                      aria-label={dest.label}
                      aria-current={active ? 'page' : undefined}
                      onClick={() =>
                        void navigate({
                          destination: 'extension',
                          extensionId: dest.extension,
                          viewId: dest.viewId,
                        })
                      }
                      onFocus={() => setFocusedItemId(key)}
                      onBlur={() => setFocusedItemId((prev) => (prev === key ? null : prev))}
                    >
                      <span className="shell-rail__icon">
                        {renderDestinationIcon(dest.icon, 19)}
                      </span>
                      <span className="shell-rail__label">{dest.label}</span>
                      {showFocusTip ? (
                        <span className="shell-rail__focus-tip" role="tooltip">
                          {dest.label}
                        </span>
                      ) : null}
                    </button>
                  );
                })}
              </div>
            </>
          ) : null}
          <ExtensionSlot slot="sidebar" collapsed={!effectiveHovered && !tablet} />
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
