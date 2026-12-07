import {
  AlarmClock,
  AlertCircle,
  ArrowUp,
  Calendar,
  Check,
  ChevronDown,
  ChevronRight,
  Plus,
  RefreshCw,
  Repeat,
} from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Badge, Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime, normalizeRpcError, type TaskFilter, type TaskSectionKey } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export function TasksView() {
  const { t } = useI18n();
  const taskFilter = useAppStore((s) => s.taskFilter);
  const taskSections = useAppStore((s) => s.taskSections);
  const taskCounts = useAppStore((s) => s.taskCounts);
  const loadTasks = useAppStore((s) => s.loadTasks);
  const toggleTask = useAppStore((s) => s.toggleTask);
  const addTask = useAppStore((s) => s.addTask);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const caldavConfig = useAppStore((s) => s.caldavConfig);
  const caldavSyncing = useAppStore((s) => s.caldavSyncing);
  const loadCaldavConfig = useAppStore((s) => s.loadCaldavConfig);
  const syncCaldavNow = useAppStore((s) => s.syncCaldavNow);
  const pushToast = useAppStore((s) => s.pushToast);

  const nativeTauri = isTauriRuntime();
  const [newTaskText, setNewTaskText] = useState('');
  const [newTaskDue, setNewTaskDue] = useState<'today' | 'tomorrow'>('today');
  const [collapsed, setCollapsed] = useState<Partial<Record<TaskSectionKey, boolean>>>({});

  useEffect(() => {
    if (!nativeTauri) return;
    void loadCaldavConfig();
  }, [nativeTauri, loadCaldavConfig]);

  const handleSyncCaldavTasks = async () => {
    if (caldavSyncing) return;
    try {
      const res = await syncCaldavNow();
      pushToast({
        id: `tasks-caldav-sync-${Date.now()}`,
        message: res.ok
          ? t('tasksCaldavSyncSuccessToast', {
              pulled: res.tasksPulled,
              pushed: res.tasksPushed,
            })
          : res.message,
        tone: res.ok ? 'success' : 'danger',
      });
    } catch (err) {
      pushToast({
        id: `tasks-caldav-sync-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  };

  const sectionLabel = (key: TaskSectionKey): string => {
    switch (key) {
      case 'overdue':
        return t('tasksSectionOverdue');
      case 'today':
        return t('tasksSectionToday');
      case 'tomorrow':
        return t('tasksSectionTomorrow');
      case 'thisWeek':
        return t('tasksSectionThisWeek');
      case 'later':
        return t('tasksSectionLater');
    }
  };

  const filters: Array<{ id: TaskFilter; label: string; count: number; kind?: 'overdue' | 'reminder' }> = [
    { id: 'all', label: t('tasksFilterAll'), count: taskCounts.open },
    { id: 'overdue', label: t('tasksFilterOverdue'), count: taskCounts.overdue, kind: 'overdue' },
    { id: 'today', label: t('tasksFilterToday'), count: taskCounts.today },
    { id: 'reminder', label: t('tasksFilterReminder'), count: taskCounts.reminder, kind: 'reminder' },
    { id: 'done', label: t('tasksFilterDone'), count: taskCounts.done },
  ];

  const handleAdd = async (event: FormEvent) => {
    event.preventDefault();
    if (!newTaskText.trim()) return;
    await addTask(newTaskText, newTaskDue);
    setNewTaskText('');
  };

  return (
    <div className="view-container" data-testid="tasks-view">
      <div className="view-header">
        <h1 className="view-title">{t('navTasks')}</h1>
        <div className="tasks-header-right">
          {nativeTauri && caldavConfig.syncTasksBidirectional ? (
            <>
              {caldavConfig.lastSyncedAt ? (
                <span data-testid="tasks-caldav-last-sync">
                  <Chip kind="neutral" className="voice-meta">
                    {t('tasksCaldavSyncedPill', { time: caldavConfig.lastSyncedAt })}
                  </Chip>
                </span>
              ) : null}
              <Button
                type="button"
                variant="secondary"
                size="sm"
                loading={caldavSyncing}
                icon={<RefreshCw size={13} />}
                data-testid="tasks-caldav-sync-btn"
                onClick={() => void handleSyncCaldavTasks()}
              >
                {t('tasksCaldavSyncBtn')}
              </Button>
            </>
          ) : null}
          <Badge>{taskCounts.open}</Badge>
        </div>
      </div>

      <form className="task-add-bar" onSubmit={(e) => void handleAdd(e)}>
        <input
          type="text"
          className="b-field"
          placeholder={t('tasksQuickAddPlaceholder')}
          aria-label={t('tasksQuickAddPlaceholder')}
          value={newTaskText}
          onChange={(e) => setNewTaskText(e.target.value)}
        />
        <Chip
          kind="due"
          onClick={() => setNewTaskDue((prev) => (prev === 'today' ? 'tomorrow' : 'today'))}
          icon={<Calendar size={12} />}
        >
          {newTaskDue === 'today' ? t('tasksDueToday') : t('tasksDueTomorrow')}
        </Chip>
        <Button type="submit" variant="primary" icon={<Plus size={15} />}>
          {t('tasksAddButton')}
        </Button>
      </form>

      <div className="filter-row" role="group" aria-label={t('navTasks')}>
        {filters.map((filter) => (
          <Chip
            key={filter.id}
            kind={filter.kind ?? 'neutral'}
            active={taskFilter === filter.id}
            onClick={() => void loadTasks(filter.id)}
          >
            {filter.label} <span className="voice-meta">{filter.count}</span>
          </Chip>
        ))}
      </div>

      {taskSections.length === 0 ? (
        <EmptyState message={t('tasksEmpty')} />
      ) : (
        taskSections.map((section) => {
          const isCollapsed = Boolean(collapsed[section.key]);
          const isOverdue = section.key === 'overdue';
          return (
            <section key={section.key} className="task-section">
              <button
                type="button"
                className={`task-section__head ${isOverdue ? 'task-section__head--overdue' : ''}`.trim()}
                aria-expanded={!isCollapsed}
                onClick={() =>
                  setCollapsed((prev) => ({ ...prev, [section.key]: !prev[section.key] }))
                }
              >
                {isCollapsed ? <ChevronRight size={15} /> : <ChevronDown size={15} />}
                <span>{sectionLabel(section.key)}</span>
                <Badge kind={isOverdue ? 'danger' : 'neutral'}>{section.items.length}</Badge>
                {section.dateRange ? (
                  <span
                    className="voice-meta"
                    style={{ fontSize: 11, color: 'var(--brulion-fg-faint)', marginLeft: 4 }}
                  >
                    {section.dateRange}
                  </span>
                ) : null}
              </button>

              {!isCollapsed
                ? section.items.map((item) => (
                    <div key={item.id} className="task-row" data-testid={`task-row-${item.id}`}>
                      <button
                        type="button"
                        className="task-check-btn"
                        role="checkbox"
                        aria-checked={item.done}
                        aria-label={item.text}
                        onClick={() => void toggleTask(item.id)}
                      >
                        <span className={`task-box ${item.done ? 'task-box--done' : ''}`.trim()}>
                          {item.done ? <Check size={12} strokeWidth={2.5} /> : null}
                        </span>
                      </button>

                      <div className="task-row__main">
                        <div className={`task-row__text ${item.done ? 'task-row__text--done' : ''}`.trim()}>
                          {item.text}
                        </div>

                        <div className="task-row__chips">
                          {item.dueLabel ? (
                            <Chip
                              kind={item.overdue && !item.done ? 'overdue' : item.done ? 'done' : 'due'}
                              icon={
                                item.overdue && !item.done ? (
                                  <AlertCircle size={12} />
                                ) : (
                                  <Calendar size={12} />
                                )
                              }
                            >
                              {item.dueLabel}
                            </Chip>
                          ) : null}

                          {item.reminderLabel ? (
                            <Chip kind="reminder" icon={<AlarmClock size={12} />}>
                              <span className="voice-meta">{item.reminderLabel}</span>
                            </Chip>
                          ) : null}

                          {item.recurrenceLabel ? (
                            <Chip kind="recurrence" icon={<Repeat size={12} />}>
                              {item.recurrenceLabel}
                            </Chip>
                          ) : null}

                          {item.priority === 'high' ? (
                            <Chip kind="neutral" icon={<ArrowUp size={12} />}>
                              {t('tasksPriorityHigh')}
                            </Chip>
                          ) : null}

                          {item.tags.map((tag) => (
                            <Chip
                              key={tag}
                              kind="tag"
                              onClick={() => void navigate({ destination: 'tags', tag })}
                            >
                              #{tag}
                            </Chip>
                          ))}

                          <button
                            type="button"
                            className="voice-meta"
                            style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}
                            onClick={() => void openPage(item.pageId)}
                          >
                            {item.pageTitle}
                          </button>
                        </div>
                      </div>
                    </div>
                  ))
                : null}
            </section>
          );
        })
      )}
    </div>
  );
}
