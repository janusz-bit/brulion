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
  const goBack = useAppStore((s) => s.goBack);
  const goForward = useAppStore((s) => s.goForward);
  const selectTab = useAppStore((s) => s.selectTab);
  const closeTab = useAppStore((s) => s.closeTab);
  const toggleSidebar = useAppStore((s) => s.toggleSidebar);
  const toggleInspector = useAppStore((s) => s.toggleInspector);
  const toggleFocusMode = useAppStore((s) => s.toggleFocusMode);

  const labelForTab = (tab: TabItem): string => {
    const map: Partial<Record<DestinationKind, string>> = {
      journal: t('navJournal'),
      calendar: t('navCalendar'),
      tasks: t('navTasks'),
      flashcards: t('navFlashcards'),
      habits: t('navHabits'),
      canvas: t('navCanvas'),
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
    <header className="shell-tabs" data-testid="tab-strip">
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
              className={`shell-tab ${active ? 'shell-tab--active' : ''}`.trim()}
              role="tab"
              aria-selected={active}
            >
              <button
                type="button"
                className="shell-tab__title"
                onClick={() => void selectTab(tab.id)}
              >
                {title}
              </button>
              {tabs.length > 1 ? (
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
