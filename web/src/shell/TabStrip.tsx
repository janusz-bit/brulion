import { ChevronLeft, ChevronRight, Columns2, Layers, Pin, PinOff, Rows2 } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { BrulionIcon, Button, Menu, type MenuEntry } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { DestinationKind, TabItem } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useItemContextMenu } from './itemContextMenu';
import {
  contributionMenuEntries,
  ExtensionSlot,
  useContributionRunner,
  useSlotItems,
} from './ShellContributionItems';

/** Room kept beside the active tab for the ‹ › buttons that lie over the list's ends. */
const SCROLL_BUTTON_CLEARANCE = 28;

/** The tab's pin button and the tab menu's Pin/Unpin both end here. */
function toggleTabPin(
  client: ReturnType<typeof useAppStore.getState>['client'],
  tab: TabItem,
): void {
  if (!client) return;
  void client
    .call('tabs.pin', { tabId: tab.id, pinned: !tab.pinned })
    .then((next) => useAppStore.setState({ tabs: next.tabs, activeTabId: next.activeTabId }))
    .catch((err) => {
      useAppStore.getState().pushToast({
        id: `tab-pin-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    });
}

export function TabStrip() {
  const { t } = useI18n();
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const historyBack = useAppStore((s) => s.historyBack);
  const historyForward = useAppStore((s) => s.historyForward);
  const sidebarOpen = useAppStore((s) => s.sidebarOpen);
  const inspectorOpen = useAppStore((s) => s.inspectorOpen);
  const stackedTabs = useAppStore((s) => s.stackedTabs);
  const splitPage = useAppStore((s) => s.splitPage);
  const splitDirection = useAppStore((s) => s.splitDirection);
  const goBack = useAppStore((s) => s.goBack);
  const goForward = useAppStore((s) => s.goForward);
  const selectTab = useAppStore((s) => s.selectTab);
  const closeTab = useAppStore((s) => s.closeTab);
  const client = useAppStore((s) => s.client);
  const toggleSidebar = useAppStore((s) => s.toggleSidebar);
  const toggleInspector = useAppStore((s) => s.toggleInspector);
  const toggleFocusMode = useAppStore((s) => s.toggleFocusMode);
  const toggleStackedTabs = useAppStore((s) => s.toggleStackedTabs);
  const toggleSplitDirection = useAppStore((s) => s.toggleSplitDirection);

  const tabMenu = useItemContextMenu<string>();
  const tabMenuItems = useSlotItems('tabMenu');
  const { run: runContribution } = useContributionRunner();
  const listRef = useRef<HTMLDivElement | null>(null);
  const [overflow, setOverflow] = useState({ left: false, right: false });

  // Which ends of the tab list hide tabs: drives the ‹ › buttons.
  const updateOverflow = useCallback(() => {
    const list = listRef.current;
    if (!list) return;
    const max = list.scrollWidth - list.clientWidth;
    const left = list.scrollLeft > 1;
    const right = max - list.scrollLeft > 1;
    setOverflow((prev) => (prev.left === left && prev.right === right ? prev : { left, right }));
  }, []);

  useEffect(() => {
    const list = listRef.current;
    if (!list) return undefined;
    updateOverflow();
    list.addEventListener('scroll', updateOverflow, { passive: true });
    window.addEventListener('resize', updateOverflow);
    const observer =
      typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(updateOverflow);
    observer?.observe(list);
    return () => {
      list.removeEventListener('scroll', updateOverflow);
      window.removeEventListener('resize', updateOverflow);
      observer?.disconnect();
    };
  }, [updateOverflow]);

  // A new tab or a chosen one scrolls into view, clear of the ‹ › buttons.
  const tabCount = tabs.length;
  useEffect(() => {
    const list = listRef.current;
    if (!list || !activeTabId) return;
    const tab = Array.from(list.children).find(
      (el) => (el as HTMLElement).dataset.tabId === activeTabId,
    ) as HTMLElement | undefined;
    if (tab) {
      const start = tab.offsetLeft - SCROLL_BUTTON_CLEARANCE;
      const end = tab.offsetLeft + tab.offsetWidth + SCROLL_BUTTON_CLEARANCE;
      if (start < list.scrollLeft) {
        list.scrollLeft = Math.max(0, start);
      } else if (end > list.scrollLeft + list.clientWidth) {
        list.scrollLeft = end - list.clientWidth;
      }
    }
    updateOverflow();
  }, [activeTabId, tabCount, stackedTabs, updateOverflow]);

  // Titles and pins change the tabs' widths without changing their number.
  useEffect(() => {
    updateOverflow();
  }, [tabs, updateOverflow]);

  const scrollTabs = (direction: -1 | 1) => {
    const list = listRef.current;
    if (!list) return;
    const max = Math.max(0, list.scrollWidth - list.clientWidth);
    const step = Math.max(120, Math.round(list.clientWidth * 0.6));
    list.scrollLeft = Math.min(max, Math.max(0, list.scrollLeft + direction * step));
    updateOverflow();
  };

  const labelForTab = (tab: TabItem): string => {
    const map: Partial<Record<DestinationKind, string>> = {
      journal: t('navJournal'),
      calendar: t('navCalendar'),
      tasks: t('navTasks'),
      flashcards: t('navFlashcards'),
      habits: t('navHabits'),
      gym: t('navGym'),
      canvas: t('navCanvas'),
      bases: t('navBases'),
      pdf: t('pdfViewerTitle'),
      webViewer: t('navWebViewer'),
      allPages: t('navAllPages'),
      tags: t('navTags'),
      graph: t('navGraph'),
      search: t('navSearch'),
      attachments: t('navAttachments'),
      agents: t('navAgents'),
      projects: t('navProjects'),
      extensions: t('navExtensions'),
      settings: t('navSettings'),
    };
    if (tab.target.destination === 'page') {
      return tab.title;
    }
    return map[tab.target.destination] ?? tab.title;
  };

  const menuTab = tabMenu.menuState
    ? (tabs.find((tab) => tab.id === tabMenu.menuState?.payload) ?? null)
    : null;
  const closeTabMenu = tabMenu.close;
  const menuTabId = tabMenu.menuState?.payload ?? null;
  useEffect(() => {
    if (menuTabId !== null && !tabs.some((tab) => tab.id === menuTabId)) {
      closeTabMenu();
    }
  }, [menuTabId, tabs, closeTabMenu]);
  const menuTabTitle = menuTab ? labelForTab(menuTab) : '';
  const menuEntries: MenuEntry[] = menuTab
    ? [
        {
          id: 'pin',
          label: menuTab.pinned ? t('unpinTab') : t('pinTab'),
          icon: menuTab.pinned ? <PinOff size={15} /> : <Pin size={15} />,
          run: () => toggleTabPin(client, menuTab),
        },
        // The close button is drawn for the same tabs only.
        ...(tabs.length > 1 && !menuTab.pinned
          ? [
              {
                id: 'close',
                label: t('closeTab'),
                icon: <BrulionIcon name="x" size={15} />,
                run: () => void closeTab(menuTab.id),
              },
            ]
          : []),
        // The extensions' items: a command gets the tab's page (`ctx.page`, "" for a tab that
        // shows no page).
        ...contributionMenuEntries(tabMenuItems, t('extSlotMenuGroup'), (item) => {
          void runContribution(item, {
            pagePath: menuTab.target.destination === 'page' ? (menuTab.target.pageId ?? '') : '',
          });
        }),
      ]
    : [];

  return (
    <header
      className={`shell-tabs ${stackedTabs ? 'shell-tabs--stacked' : ''}`.trim()}
      data-testid="tab-strip"
    >
      <div className="shell-tabs__nav">
        <Button
          variant="icon"
          aria-label={t('back')}
          title={t('back')}
          disabled={historyBack.length === 0}
          onClick={() => void goBack()}
          icon={<BrulionIcon name="arrow-left" size={15} />}
        />
        <Button
          variant="icon"
          aria-label={t('forward')}
          title={t('forward')}
          disabled={historyForward.length === 0}
          onClick={() => void goForward()}
          icon={<BrulionIcon name="arrow-right" size={15} />}
        />
      </div>

      <div className="shell-tabs__scroller">
        {overflow.left ? (
          <button
            type="button"
            className="shell-tabs__scroll shell-tabs__scroll--left"
            data-testid="tabstrip-scroll-left"
            aria-label={t('tabsScrollLeft')}
            title={t('tabsScrollLeft')}
            onClick={() => scrollTabs(-1)}
          >
            <ChevronLeft size={14} aria-hidden="true" />
          </button>
        ) : null}
        <div className="shell-tabs__list" role="tablist" aria-label={t('tabsListAria')} ref={listRef}>
          {tabs.map((tab) => {
            const active = tab.id === activeTabId;
            const title = labelForTab(tab);
            return (
              <div
                key={tab.id}
                className={`shell-tab ${active ? 'shell-tab--active' : ''} ${tab.pinned ? 'shell-tab--pinned' : ''}`.trim()}
                role="tab"
                aria-selected={active}
                data-tab-id={tab.id}
                {...tabMenu.bind(tab.id)}
              >
                <button
                  type="button"
                  className="shell-tab__title"
                  onClick={() => void selectTab(tab.id)}
                >
                  {tab.pinned ? <Pin size={11} aria-hidden="true" /> : null}
                  <span>{title}</span>
                </button>
                <button
                  type="button"
                  className="shell-tab__pin"
                  aria-label={tab.pinned ? t('unpinTab') : t('pinTab')}
                  title={tab.pinned ? t('unpinTab') : t('pinTab')}
                  onClick={(e) => {
                    e.stopPropagation();
                    toggleTabPin(client, tab);
                  }}
                >
                  {tab.pinned ? <PinOff size={11} /> : <Pin size={11} />}
                </button>
                {tabs.length > 1 && !tab.pinned ? (
                  <button
                    type="button"
                    className="shell-tab__close"
                    aria-label={`${t('closeTab')}: ${title}`}
                    onClick={() => void closeTab(tab.id)}
                  >
                    <BrulionIcon name="x" size={12} />
                  </button>
                ) : null}
              </div>
            );
          })}
        </div>
        {overflow.right ? (
          <button
            type="button"
            className="shell-tabs__scroll shell-tabs__scroll--right"
            data-testid="tabstrip-scroll-right"
            aria-label={t('tabsScrollRight')}
            title={t('tabsScrollRight')}
            onClick={() => scrollTabs(1)}
          >
            <ChevronRight size={14} aria-hidden="true" />
          </button>
        ) : null}
      </div>

      <div className="shell-tabs__tools">
        <ExtensionSlot slot="toolbar" />
        {splitPage ? (
          <Button
            variant="icon"
            data-testid="tabstrip-split-dir-btn"
            aria-label={splitDirection === 'vertical' ? t('splitHorizontalBtn') : t('splitVerticalBtn')}
            title={splitDirection === 'vertical' ? t('splitHorizontalBtn') : t('splitVerticalBtn')}
            onClick={toggleSplitDirection}
            icon={splitDirection === 'vertical' ? <Rows2 size={15} /> : <Columns2 size={15} />}
          />
        ) : null}
        <Button
          variant="icon"
          data-testid="tabstrip-stacked-btn"
          aria-label={t('stackedTabsLabel')}
          aria-pressed={stackedTabs}
          title={t('stackedTabsLabel')}
          onClick={toggleStackedTabs}
          icon={<Layers size={15} />}
        />
        {(() => {
          const isAgentsRoute =
            activeDestination === 'agents' || activeDestination === 'projects';
          const sidebarSuppressed = activeDestination === 'settings';
          const inspectorSuppressed = activeDestination === 'settings' || isAgentsRoute;
          return (
            <>
              <Button
                variant="icon"
                aria-label={t('toggleSidebar')}
                aria-pressed={!sidebarSuppressed && sidebarOpen}
                disabled={sidebarSuppressed}
                title={
                  isAgentsRoute
                    ? sidebarOpen
                      ? t('agentsFoldSidebar')
                      : t('agentsUnfoldSidebar')
                    : `${t('toggleSidebar')} (Ctrl+B)`
                }
                onClick={toggleSidebar}
                icon={<BrulionIcon name="panel-left" size={16} />}
              />
              <Button
                variant="icon"
                aria-label={t('toggleInspector')}
                aria-pressed={!inspectorSuppressed && inspectorOpen}
                disabled={inspectorSuppressed}
                title={`${t('toggleInspector')} (Ctrl+\\)`}
                onClick={toggleInspector}
                icon={<BrulionIcon name="panel-right" size={16} />}
              />
            </>
          );
        })()}
        <Button
          variant="icon"
          aria-label={t('focusMode')}
          title={`${t('focusMode')} (F8)`}
          onClick={toggleFocusMode}
          icon={<BrulionIcon name="maximize" size={15} />}
        />
      </div>

      <Menu
        open={menuTab !== null}
        onClose={tabMenu.close}
        anchor={tabMenu.menuState ? { x: tabMenu.menuState.x, y: tabMenu.menuState.y } : null}
        returnFocusTo={tabMenu.menuState?.returnFocusTo ?? null}
        closeOnWindowChange
        aria-label={t('ctxTabMenuAria', { title: menuTabTitle })}
        entries={menuEntries}
        itemTestIdPrefix="tab-ctx-"
        testId="tab-context-menu"
        qaName="tab-context-menu"
      />
    </header>
  );
}
