import { Columns2, Layers, Pin, PinOff, Rows2 } from 'lucide-react';
import { BrulionIcon, Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { DestinationKind, TabItem } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export function TabStrip() {
  const { t } = useI18n();
  const tabs = useAppStore((s) => s.tabs);
  const activeTabId = useAppStore((s) => s.activeTabId);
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

      <div className="shell-tabs__list" role="tablist" aria-label="Tabs">
        {tabs.map((tab) => {
          const active = tab.id === activeTabId;
          const title = labelForTab(tab);
          return (
            <div
              key={tab.id}
              className={`shell-tab ${active ? 'shell-tab--active' : ''} ${tab.pinned ? 'shell-tab--pinned' : ''}`.trim()}
              role="tab"
              aria-selected={active}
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
                  if (!client) return;
                  void client
                    .call('tabs.pin', { tabId: tab.id, pinned: !tab.pinned })
                    .then((next) =>
                      useAppStore.setState({ tabs: next.tabs, activeTabId: next.activeTabId }),
                    );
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

      <div className="shell-tabs__tools">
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
        <Button
          variant="icon"
          aria-label={t('toggleSidebar')}
          aria-pressed={sidebarOpen}
          title={t('toggleSidebar')}
          onClick={toggleSidebar}
          icon={<BrulionIcon name="panel-left" size={16} />}
        />
        <Button
          variant="icon"
          aria-label={t('toggleInspector')}
          aria-pressed={inspectorOpen}
          title={`${t('toggleInspector')} (Ctrl+\\)`}
          onClick={toggleInspector}
          icon={<BrulionIcon name="panel-right" size={16} />}
        />
        <Button
          variant="icon"
          aria-label={t('focusMode')}
          title={`${t('focusMode')} (F8)`}
          onClick={toggleFocusMode}
          icon={<BrulionIcon name="maximize" size={15} />}
        />
      </div>
    </header>
  );
}
