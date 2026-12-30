import { Database } from 'lucide-react';
import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import {
  BRULION_ICONS,
  BrulionIcon,
  Button,
  isKeyboardFocus,
  TooltipBubble,
  type BrulionIconName,
} from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  getPluginDestinations,
  getVisibleRailGroups,
  isExtensionEnabled,
  type DestinationSpec,
} from '@/shell/destinations';
import { isLocalSyncProvider, useAppStore } from '@/store/appStore';
import { tabletRailLabel } from './railLabel';
import { ExtensionSlot } from './ShellContributionItems';

export interface RailProps {
  tablet?: boolean;
}

const RAIL_FOCUS_TIP_ID = 'shell-rail-focus-tip';

interface RailTipTarget {
  id: string;
  label: string;
  anchor: HTMLElement;
}

/** Whether a focus on a rail item came from the keyboard (not a click on it). */
function isKeyboardRailFocus(target: HTMLElement, pointerDown: boolean): boolean {
  return !pointerDown && isKeyboardFocus(target);
}

function renderDestinationIcon(icon: string, size = 19) {
  if (icon === 'database') {
    return <Database size={size} strokeWidth={1.85} aria-hidden="true" />;
  }
  const safeName: BrulionIconName = icon in BRULION_ICONS ? (icon as BrulionIconName) : 'puzzle';
  return <BrulionIcon name={safeName} size={size} strokeWidth={1.85} />;
}

export function Rail({ tablet = false }: RailProps) {
  const { t, tp } = useI18n();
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
  const conflicts = useAppStore((s) => s.conflicts);
  const setConflictModalOpen = useAppStore((s) => s.setConflictModalOpen);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const toggleDocsVault = useAppStore((s) => s.toggleDocsVault);
  const uiLayout = useAppStore((s) => s.uiLayout);
  const sidebarOpen = useAppStore((s) => s.sidebarOpen);
  const toggleSidebar = useAppStore((s) => s.toggleSidebar);
  const railExpands = uiLayout?.railExpands ?? true;
  const flashcardsEnabled = isExtensionEnabled(extensions, 'fiszki');

  // Per DESIGN.md & docs/REDESIGN.md: expand on pointer hover ONLY, never on keyboard focus.
  const [hovered, setHovered] = useState(false);
  const [focusedTip, setFocusedTip] = useState<RailTipTarget | null>(null);
  const [hoverTip, setHoverTip] = useState<RailTipTarget | null>(null);
  const [tipVisible, setTipVisible] = useState(false);
  const railRef = useRef<HTMLElement | null>(null);
  const pointerFocusRef = useRef(false);

  const visibleRailGroups = getVisibleRailGroups({ extensions, uiLayout, platform });
  const hasNativeGymInRail = visibleRailGroups.some((group) =>
    group.some((entry) => entry.id === 'gym'),
  );
  const pluginDestinations = getPluginDestinations({
    overlay: extensionOverlay,
    extensions,
    restrictedMode,
  });

  // Wave 13B: Agents and Code/Projects are one unified AI destination.
  // 2026-12-29 decision (docs/DECISIONS.md): on desktop the left Rail stays permanently visible
  // alongside the Agents sidebar (never folded away).
  const agentsActive = activeDestination === 'agents' || activeDestination === 'projects';
  const effectiveHovered = hovered && railExpands;
  const activeTip = tablet || effectiveHovered ? null : (hoverTip ?? focusedTip);

  // Track global pointer/keyboard modality transitions so clicking anywhere dismisses any
  // floating rail keyboard tooltip and pointer clicks never trigger a focus tooltip.
  useEffect(() => {
    const onPointerDown = () => {
      pointerFocusRef.current = true;
      setFocusedTip(null);
    };
    const onPointerRelease = () => {
      // Clear after synchronous mousedown -> focus dispatch completes.
      window.setTimeout(() => {
        pointerFocusRef.current = false;
      }, 0);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      pointerFocusRef.current = false;
      if (event.key === 'Escape') {
        setFocusedTip(null);
        setHoverTip(null);
      }
    };
    window.addEventListener('pointerdown', onPointerDown, { capture: true, passive: true });
    window.addEventListener('mousedown', onPointerDown, { capture: true, passive: true });
    window.addEventListener('pointerup', onPointerRelease, { capture: true, passive: true });
    window.addEventListener('mouseup', onPointerRelease, { capture: true, passive: true });
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('mousedown', onPointerDown, true);
      window.removeEventListener('pointerup', onPointerRelease, true);
      window.removeEventListener('mouseup', onPointerRelease, true);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, []);

  const handleItemFocus = useCallback((id: string, label: string, anchor: HTMLElement) => {
    if (!isKeyboardRailFocus(anchor, pointerFocusRef.current)) {
      setFocusedTip(null);
      return;
    }
    setFocusedTip({ id, label, anchor });
  }, []);

  const handleItemBlur = useCallback((id: string) => {
    setFocusedTip((prev) => (prev?.id === id ? null : prev));
  }, []);

  const handleItemPointerEnter = useCallback(
    (id: string, label: string, anchor: HTMLElement) => {
      if (tablet || railExpands) return;
      setHoverTip({ id, label, anchor });
    },
    [tablet, railExpands],
  );

  const handleItemPointerLeave = useCallback((id: string) => {
    setHoverTip((prev) => (prev?.id === id ? null : prev));
  }, []);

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

    return (
      <button
        key={entry.id}
        type="button"
        className={`shell-rail__item ${active ? 'shell-rail__item--active' : ''}`.trim()}
        data-destination={entry.id}
        aria-label={label}
        aria-current={active ? 'page' : undefined}
        aria-describedby={activeTip?.id === entry.id ? RAIL_FOCUS_TIP_ID : undefined}
        onClick={() => void navigate({ destination: entry.id })}
        onFocus={(e) => handleItemFocus(entry.id, label, e.currentTarget)}
        onBlur={() => handleItemBlur(entry.id)}
        onPointerEnter={(e) => handleItemPointerEnter(entry.id, label, e.currentTarget)}
        onPointerLeave={() => handleItemPointerLeave(entry.id)}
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
  // The tip is drawn by the shared `TooltipBubble` under the item's icon (DESIGN.md "Layout": the
  // keyboard's focus leaves the rail narrow with the view's name under its icon, not beside it over
  // the page tree). It is hidden while its item is scrolled out of the rail's nav.
  const updateTipPos = useCallback(() => {
    if (!activeTip || !activeTip.anchor.isConnected) {
      setTipVisible(false);
      return;
    }
    const navEl = navRef.current;
    const itemRect = activeTip.anchor.getBoundingClientRect();
    if (navEl && navEl.contains(activeTip.anchor)) {
      const scrollRect = navEl.getBoundingClientRect();
      if (
        scrollRect.height > 0 &&
        itemRect.height > 0 &&
        (itemRect.bottom <= scrollRect.top + 2 || itemRect.top >= scrollRect.bottom - 2)
      ) {
        setTipVisible(false);
        return;
      }
    }
    setTipVisible(true);
  }, [activeTip]);

  useLayoutEffect(() => {
    updateTipPos();
    if (!activeTip) return;
    window.addEventListener('resize', updateTipPos);
    return () => window.removeEventListener('resize', updateTipPos);
  }, [activeTip, updateTipPos]);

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
      className={`shell-rail-slot ${tablet ? 'shell-rail-slot--tablet' : ''}`.trim()}
      data-testid="desktop-rail-slot"
      data-folded="false"
    >
      <nav
        ref={railRef}
        aria-label={t('appName')}
        data-testid="desktop-rail"
        data-expanded={!tablet && effectiveHovered ? 'true' : 'false'}
        className={`shell-rail ${tablet ? 'shell-rail--tablet' : ''} ${!tablet && effectiveHovered ? 'shell-rail--hovered' : ''}`.trim()}
        onPointerDownCapture={() => {
          pointerFocusRef.current = true;
          setFocusedTip(null);
        }}
        onMouseDownCapture={() => {
          pointerFocusRef.current = true;
          setFocusedTip(null);
        }}
        onKeyDownCapture={() => {
          pointerFocusRef.current = false;
        }}
        onPointerEnter={() => {
          if (!tablet && railExpands) setHovered(true);
        }}
        onPointerLeave={() => {
          setHovered(false);
          setHoverTip(null);
        }}
      >
        <button
          type="button"
          className="shell-rail__brand"
          data-testid="rail-vault-btn"
          aria-label={vaultName}
          aria-describedby={activeTip?.id === 'brand' ? RAIL_FOCUS_TIP_ID : undefined}
          title={t('vaultSwitcherOpenAria')}
          onClick={() => setVaultSwitcherOpen(true)}
          onFocus={(e) => handleItemFocus('brand', vaultName, e.currentTarget)}
          onBlur={() => handleItemBlur('brand')}
        >
          <span className="shell-rail__avatar" aria-hidden="true" />
          <span className="shell-rail__label">{vaultName}</span>
        </button>

        {!tablet ? (() => {
          const filesSuppressed = activeDestination === 'settings' || agentsActive;
          const filesOpen = !filesSuppressed && sidebarOpen;
          const filesLabel = t('railFiles');
          const filesTip = `${filesLabel} (Ctrl+B)`;
          return (
            <>
              <Button
                variant="ghost"
                data-testid="rail-files-btn"
                data-active={filesOpen ? 'true' : 'false'}
                className={`shell-rail__item shell-rail__files ${filesOpen ? 'shell-rail__item--active shell-rail__files--active' : ''}`.trim()}
                aria-label={filesLabel}
                aria-pressed={filesOpen}
                aria-describedby={activeTip?.id === 'files' ? RAIL_FOCUS_TIP_ID : undefined}
                disabled={filesSuppressed}
                onClick={toggleSidebar}
                onFocus={(e) => handleItemFocus('files', filesTip, e.currentTarget)}
                onBlur={() => handleItemBlur('files')}
                onPointerEnter={(e) => handleItemPointerEnter('files', filesTip, e.currentTarget)}
                onPointerLeave={() => handleItemPointerLeave('files')}
              >
                <span className="shell-rail__icon">
                  <BrulionIcon name="panel-left" size={19} strokeWidth={1.85} />
                </span>
                <span className="shell-rail__label">{filesLabel}</span>
              </Button>
              <div className="shell-rail__divider" aria-hidden="true" />
            </>
          );
        })() : null}

        <div
          ref={navRef}
          className={`shell-rail__nav ${moreBelow ? 'shell-rail__nav--more-below' : ''}`.trim()}
          data-testid="desktop-rail-nav"
          onScroll={() => {
            measureNav();
            updateTipPos();
          }}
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
                  return (
                    <button
                      key={key}
                      type="button"
                      className={`shell-rail__item ${active ? 'shell-rail__item--active' : ''}`.trim()}
                      data-destination="extension"
                      data-extension-id={dest.extension}
                      aria-label={dest.label}
                      aria-current={active ? 'page' : undefined}
                      aria-describedby={activeTip?.id === key ? RAIL_FOCUS_TIP_ID : undefined}
                      onClick={() =>
                        void navigate({
                          destination: 'extension',
                          extensionId: dest.extension,
                          viewId: dest.viewId,
                        })
                      }
                      onFocus={(e) => handleItemFocus(key, dest.label, e.currentTarget)}
                      onBlur={() => handleItemBlur(key)}
                      onPointerEnter={(e) =>
                        handleItemPointerEnter(key, dest.label, e.currentTarget)
                      }
                      onPointerLeave={() => handleItemPointerLeave(key)}
                    >
                      <span className="shell-rail__icon">
                        {renderDestinationIcon(dest.icon, 19)}
                      </span>
                      <span className="shell-rail__label">{dest.label}</span>
                    </button>
                  );
                })}
              </div>
            </>
          ) : null}
          <ExtensionSlot
            slot="sidebar"
            inRail
            excludeExtensions={hasNativeGymInRail ? ['silownia'] : undefined}
            collapsed={!effectiveHovered && !tablet}
            describedById={RAIL_FOCUS_TIP_ID}
            activeTipId={activeTip?.id ?? null}
            onRailItemFocus={handleItemFocus}
            onRailItemBlur={handleItemBlur}
            onRailItemPointerEnter={handleItemPointerEnter}
            onRailItemPointerLeave={handleItemPointerLeave}
          />
        </div>

        <div className="shell-rail__footer-divider" aria-hidden="true" />
        <div className="shell-rail__group shell-rail__footer">
          {(() => {
            const totalConflicts = Math.max(0, syncStatus.conflictCount, conflicts.length);
            const hasConflicts = totalConflicts > 0;
            const isLocalProvider = isLocalSyncProvider(syncStatus.provider);
            const syncLabel =
              syncStatus.state === 'syncing'
                ? t('syncSyncing')
                : syncStatus.state === 'offline'
                  ? t('syncOffline')
                  : syncStatus.state === 'local' ||
                      (syncStatus.state === 'conflict' && isLocalProvider)
                    ? t('syncLocal')
                    : t('syncSynced');
            const conflictLabel = hasConflicts ? tp('syncConflict', totalConflicts) : '';
            return (
              <div
                className={`shell-rail__sync-cluster ${hasConflicts ? 'shell-rail__sync-cluster--conflict' : ''}`.trim()}
                data-testid="rail-sync-cluster"
              >
                <button
                  type="button"
                  className="shell-rail__item"
                  data-testid="rail-sync-btn"
                  aria-label={t('settingsSyncNow')}
                  aria-describedby={activeTip?.id === 'sync' ? RAIL_FOCUS_TIP_ID : undefined}
                  onClick={() => void triggerSync()}
                  onFocus={(e) => handleItemFocus('sync', syncLabel, e.currentTarget)}
                  onBlur={() => handleItemBlur('sync')}
                  onPointerEnter={(e) => handleItemPointerEnter('sync', syncLabel, e.currentTarget)}
                  onPointerLeave={() => handleItemPointerLeave('sync')}
                >
                  <span className="shell-rail__icon">
                    <BrulionIcon name="refresh-cw" size={18} strokeWidth={1.85} />
                  </span>
                  <span className="shell-rail__label">
                    {tablet ? tabletRailLabel(syncLabel) : syncLabel}
                  </span>
                </button>

                {hasConflicts ? (
                  <button
                    type="button"
                    className="shell-rail__item shell-rail__item--conflict"
                    data-testid="rail-conflicts-btn"
                    aria-label={t('conflictsOpenResolver')}
                    aria-describedby={
                      activeTip?.id === 'sync-conflicts' ? RAIL_FOCUS_TIP_ID : undefined
                    }
                    title={`${t('conflictsOpenResolver')} · ${conflictLabel}`}
                    onClick={() => setConflictModalOpen(true)}
                    onFocus={(e) =>
                      handleItemFocus('sync-conflicts', conflictLabel, e.currentTarget)
                    }
                    onBlur={() => handleItemBlur('sync-conflicts')}
                    onPointerEnter={(e) =>
                      handleItemPointerEnter('sync-conflicts', conflictLabel, e.currentTarget)
                    }
                    onPointerLeave={() => handleItemPointerLeave('sync-conflicts')}
                  >
                    <span className="shell-rail__icon">
                      <BrulionIcon name="file-diff" size={18} strokeWidth={1.85} />
                      <span className="shell-rail__conflict-badge voice-meta" aria-hidden="true">
                        {totalConflicts > 9 ? '9+' : totalConflicts}
                      </span>
                    </span>
                    <span className="shell-rail__label">{conflictLabel}</span>
                  </button>
                ) : null}
              </div>
            );
          })()}

          <button
            type="button"
            className="shell-rail__item"
            aria-label={dark ? t('themeToggleLight') : t('themeToggleDark')}
            aria-describedby={activeTip?.id === 'theme' ? RAIL_FOCUS_TIP_ID : undefined}
            onClick={() => void setAppearance({ dark: !dark })}
            onFocus={(e) => handleItemFocus('theme', t('themeShort'), e.currentTarget)}
            onBlur={() => handleItemBlur('theme')}
            onPointerEnter={(e) => handleItemPointerEnter('theme', t('themeShort'), e.currentTarget)}
            onPointerLeave={() => handleItemPointerLeave('theme')}
          >
            <span className="shell-rail__icon">
              {dark ? (
                <BrulionIcon name="sun" size={18} strokeWidth={1.85} />
              ) : (
                <BrulionIcon name="moon" size={18} strokeWidth={1.85} />
              )}
            </span>
            <span className="shell-rail__label">{t('themeShort')}</span>
          </button>

          <button
            type="button"
            className={`shell-rail__item ${isDocsVault ? 'shell-rail__item--active' : ''}`.trim()}
            data-testid="rail-docs-btn"
            aria-label={t('docsNavLabel')}
            aria-pressed={isDocsVault}
            aria-describedby={activeTip?.id === 'docs' ? RAIL_FOCUS_TIP_ID : undefined}
            title={`${t('docsNavLabel')} (Ctrl+Shift+B)`}
            onClick={() => void toggleDocsVault()}
            onFocus={(e) => handleItemFocus('docs', t('docsNavLabel'), e.currentTarget)}
            onBlur={() => handleItemBlur('docs')}
            onPointerEnter={(e) =>
              handleItemPointerEnter('docs', t('docsNavLabel'), e.currentTarget)
            }
            onPointerLeave={() => handleItemPointerLeave('docs')}
          >
            <span className="shell-rail__icon">
              <BrulionIcon name="circle-help" size={18} strokeWidth={1.85} />
            </span>
            <span className="shell-rail__label">{t('docsNavLabel')}</span>
          </button>

          <button
            type="button"
            className={`shell-rail__item ${activeDestination === 'settings' ? 'shell-rail__item--active' : ''}`.trim()}
            aria-label={t('navSettings')}
            aria-current={activeDestination === 'settings' ? 'page' : undefined}
            aria-describedby={activeTip?.id === 'settings' ? RAIL_FOCUS_TIP_ID : undefined}
            onClick={() => void navigate({ destination: 'settings' })}
            onFocus={(e) => handleItemFocus('settings', t('navSettings'), e.currentTarget)}
            onBlur={() => handleItemBlur('settings')}
            onPointerEnter={(e) =>
              handleItemPointerEnter('settings', t('navSettings'), e.currentTarget)
            }
            onPointerLeave={() => handleItemPointerLeave('settings')}
          >
            <span className="shell-rail__icon">
              <BrulionIcon name="settings" size={18} strokeWidth={1.85} />
            </span>
            <span className="shell-rail__label">{t('navSettings')}</span>
          </button>
        </div>
      </nav>
      {activeTip && tipVisible ? (
        <TooltipBubble
          id={RAIL_FOCUS_TIP_ID}
          label={activeTip.label}
          anchor={activeTip.anchor}
          side="bottom"
        />
      ) : null}
    </div>
  );
}
