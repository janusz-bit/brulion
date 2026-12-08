import { useEffect } from 'react';
import { BrulionIcon, Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { DestinationKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { Inspector } from './Inspector';

export function MobileChrome({ title }: { title: string }) {
  const { t } = useI18n();
  const activeDestination = useAppStore((s) => s.activeDestination);
  const activePageId = useAppStore((s) => s.activePageId);
  const vaultName = useAppStore((s) => s.vaultName);
  const dark = useAppStore((s) => s.dark);
  const tree = useAppStore((s) => s.tree);
  const waitingAgents = useAppStore((s) => s.waitingAgentsCount);
  const flashcardsDueCount = useAppStore((s) => s.flashcardsDueCount);
  const unreadNotifications = useAppStore((s) => s.notificationsUnreadCount);
  const notificationsOpen = useAppStore((s) => s.notificationsOpen);
  const mobileDrawerOpen = useAppStore((s) => s.mobileDrawerOpen);
  const mobileInspectorOpen = useAppStore((s) => s.mobileInspectorOpen);
  const setMobileDrawerOpen = useAppStore((s) => s.setMobileDrawerOpen);
  const setMobileInspectorOpen = useAppStore((s) => s.setMobileInspectorOpen);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const setNotificationsOpen = useAppStore((s) => s.setNotificationsOpen);
  const navigate = useAppStore((s) => s.navigate);
  const openPage = useAppStore((s) => s.openPage);
  const createPage = useAppStore((s) => s.createPage);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const setAppearance = useAppStore((s) => s.setAppearance);

  useEffect(() => {
    if (!mobileDrawerOpen && !mobileInspectorOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      if (mobileInspectorOpen) {
        setMobileInspectorOpen(false);
      } else if (mobileDrawerOpen) {
        setMobileDrawerOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [mobileDrawerOpen, mobileInspectorOpen, setMobileDrawerOpen, setMobileInspectorOpen]);

  // Per docs/REDESIGN.md: default 4-destination floating pill (no "+" capture button).
  const pillItems: Array<{
    id: DestinationKind;
    label: string;
    icon: React.ReactNode;
    dot?: boolean;
  }> = [
    { id: 'journal', label: t('navJournal'), icon: <BrulionIcon name="book-open" size={19} /> },
    { id: 'tasks', label: t('navTasks'), icon: <BrulionIcon name="list-todo" size={19} /> },
    { id: 'search', label: t('navSearch'), icon: <BrulionIcon name="search" size={19} /> },
    {
      id: 'agents',
      label: t('navAgents'),
      icon: <BrulionIcon name="sparkles" size={19} />,
      dot: waitingAgents > 0,
    },
  ];

  // Places not held by the pill — shown in the single-column Left Drawer.
  const drawerPlaces: Array<{
    id: DestinationKind;
    label: string;
    icon: React.ReactNode;
    trailingCount?: number;
  }> = [
    { id: 'calendar', label: t('navCalendar'), icon: <BrulionIcon name="calendar" size={20} /> },
    { id: 'habits', label: t('navHabits'), icon: <BrulionIcon name="flame" size={20} /> },
    {
      id: 'flashcards',
      label: t('navFlashcards'),
      icon: <BrulionIcon name="layers" size={20} />,
      trailingCount: flashcardsDueCount > 0 ? flashcardsDueCount : undefined,
    },
    { id: 'canvas', label: t('navCanvas'), icon: <BrulionIcon name="layout-grid" size={20} /> },
    { id: 'allPages', label: t('navAllPages'), icon: <BrulionIcon name="files" size={20} /> },
    { id: 'tags', label: t('navTags'), icon: <BrulionIcon name="hash" size={20} /> },
    { id: 'graph', label: t('navGraph'), icon: <BrulionIcon name="network" size={20} /> },
    { id: 'attachments', label: t('navAttachments'), icon: <BrulionIcon name="paperclip" size={20} /> },
    { id: 'extensions', label: t('navExtensions'), icon: <BrulionIcon name="puzzle" size={20} /> },
  ];

  return (
    <>
      <header className="mobile-appbar" data-testid="mobile-appbar">
        <Button
          variant="icon"
          aria-label={t('openMenu')}
          onClick={() => setMobileDrawerOpen(true)}
          icon={<BrulionIcon name="menu" size={20} />}
        />
        <div className="mobile-appbar__title">{title}</div>
        <div className="mobile-appbar__actions">
          <button
            type="button"
            className="b-btn b-btn--icon mobile-appbar__notif-btn"
            data-testid="mobile-notifications-btn"
            aria-label={t('notificationsOpenAria')}
            aria-expanded={notificationsOpen}
            onClick={() => setNotificationsOpen(!notificationsOpen)}
          >
            <BrulionIcon name="bell" size={19} />
            {unreadNotifications > 0 ? (
              <span
                className="mobile-appbar__notif-badge voice-meta"
                data-testid="mobile-notifications-badge"
              >
                {unreadNotifications}
              </span>
            ) : null}
          </button>
          <Button
            variant="icon"
            aria-label={t('openInspector')}
            onClick={() => setMobileInspectorOpen(true)}
            icon={<BrulionIcon name="panel-right" size={20} />}
          />
        </div>
      </header>

      <button
        type="button"
        className="mobile-inspector-handle"
        aria-label={t('openInspector')}
        onClick={() => setMobileInspectorOpen(true)}
      />

      <div className="mobile-pill-wrap">
        <nav className="mobile-pill" aria-label={t('appName')} data-testid="mobile-pill">
          {pillItems.map((item) => {
            // Wave 13B: Agents and Code/Projects share one unified AI destination.
            const active =
              item.id === 'agents'
                ? activeDestination === 'agents' || activeDestination === 'projects'
                : activeDestination === item.id;
            return (
              <button
                key={item.id}
                type="button"
                className={`mobile-pill__item ${active ? 'mobile-pill__item--active' : ''}`.trim()}
                aria-current={active ? 'page' : undefined}
                onClick={() => void navigate({ destination: item.id })}
              >
                <span style={{ position: 'relative', display: 'inline-flex' }}>
                  {item.icon}
                  {item.dot ? (
                    <span className="shell-rail__dot shell-rail__dot--agent" aria-hidden="true" />
                  ) : null}
                </span>
                <span>{item.label}</span>
              </button>
            );
          })}
        </nav>
      </div>

      {mobileDrawerOpen ? (
        <div
          className="mobile-drawer-scrim"
          role="presentation"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setMobileDrawerOpen(false);
          }}
        >
          <aside className="mobile-drawer" aria-label={t('openMenu')} data-testid="mobile-drawer">
            <div className="mobile-drawer__head">
              <button
                type="button"
                className="mobile-drawer__vault-btn"
                data-testid="mobile-vault-btn"
                aria-label={t('vaultSwitcherOpenAria')}
                onClick={() => setVaultSwitcherOpen(true)}
              >
                <span className="shell-rail__avatar" aria-hidden="true" />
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
                onClick={() => void createPage()}
                icon={<BrulionIcon name="plus" size={20} />}
              />
            </div>

            <div className="mobile-drawer__scroll">
              {drawerPlaces.map((place) => {
                const active = activeDestination === place.id;
                return (
                  <button
                    key={place.id}
                    type="button"
                    className={`mobile-drawer__place ${active ? 'mobile-drawer__place--active' : ''}`.trim()}
                    onClick={() => void navigate({ destination: place.id })}
                  >
                    <span style={{ color: 'var(--brulion-fg-muted)', display: 'inline-flex' }}>
                      {place.icon}
                    </span>
                    <span>{place.label}</span>
                    {place.trailingCount !== undefined ? (
                      <span className="mobile-drawer__place-count voice-meta">
                        {place.trailingCount}
                      </span>
                    ) : null}
                  </button>
                );
              })}

              <div className="mobile-drawer__divider" />
              <div className="shell-tree__section-title">{t('pages')}</div>
              {tree?.folders.flatMap((folder) =>
                folder.pages.map((page) => {
                  const active = activeDestination === 'page' && activePageId === page.id;
                  return (
                    <button
                      key={page.id}
                      type="button"
                      className={`mobile-drawer__place ${active ? 'mobile-drawer__place--active' : ''}`.trim()}
                      style={{ minHeight: 44 }}
                      onClick={() => void openPage(page.id)}
                    >
                      <BrulionIcon name="file-text" size={18} style={{ color: 'var(--brulion-fg-muted)' }} />
                      <span className="shell-tree__row-title">{page.title}</span>
                    </button>
                  );
                }),
              )}
            </div>

            <div className="mobile-drawer__footer">
              <button
                type="button"
                className="mobile-drawer__foot-btn"
                onClick={() => void triggerSync()}
              >
                <BrulionIcon name="refresh-cw" size={19} />
                <span>{t('syncSynced')}</span>
              </button>
              <button
                type="button"
                className="mobile-drawer__foot-btn"
                aria-label={dark ? t('themeToggleLight') : t('themeToggleDark')}
                onClick={() => void setAppearance({ dark: !dark })}
              >
                {dark ? <BrulionIcon name="sun" size={19} /> : <BrulionIcon name="moon" size={19} />}
                <span>{t('themeShort')}</span>
              </button>
              <button
                type="button"
                className="mobile-drawer__foot-btn"
                onClick={() => void navigate({ destination: 'settings' })}
              >
                <BrulionIcon name="settings" size={19} />
                <span>{t('navSettings')}</span>
              </button>
            </div>
          </aside>
        </div>
      ) : null}

      {mobileInspectorOpen ? (
        <div
          className="mobile-drawer-scrim mobile-drawer-scrim--right"
          role="presentation"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setMobileInspectorOpen(false);
          }}
        >
          <div className="mobile-inspector-drawer" data-testid="mobile-inspector">
            <Inspector />
          </div>
        </div>
      ) : null}
    </>
  );
}
