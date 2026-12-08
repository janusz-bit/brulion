import {
  AlarmClock,
  AlertCircle,
  ArrowDown,
  ArrowRight,
  ArrowUp,
  Calendar,
  Check,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  Plus,
  RefreshCw,
  Repeat,
  Trash2,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type FormEvent, type TouchEvent } from 'react';
import { Badge, Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  normalizeRpcError,
  type TaskFilter,
  type TaskItem,
  type TaskPriority,
  type TaskSection,
  type TaskSectionKey,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

const SECTION_ORDER: TaskSectionKey[] = ['overdue', 'today', 'tomorrow', 'thisWeek', 'later'];
const SWIPE_OPEN_OFFSET = -156;
const SWIPE_THRESHOLD = -52;
const QUICK_REMINDER_PRESETS = ['09:00', '14:00', '18:00'] as const;

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

function computeOneHourAheadTime(): string {
  const dt = new Date(Date.now() + 60 * 60 * 1000);
  const roundedMin = Math.round(dt.getMinutes() / 5) * 5;
  dt.setMinutes(roundedMin, 0, 0);
  return `${pad2(dt.getHours())}:${pad2(dt.getMinutes())}`;
}

function getTomorrowIsoDate(): string {
  const dt = new Date();
  dt.setDate(dt.getDate() + 1);
  return `${dt.getFullYear()}-${pad2(dt.getMonth() + 1)}-${pad2(dt.getDate())}`;
}

function stripRenderedTags(text: string, tags: string[]): string {
  if (tags.length === 0) return text;
  let cleaned = text;
  for (const tag of tags) {
    const escaped = tag.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    cleaned = cleaned.replace(new RegExp(`(^|\\s)#${escaped}(?=\\s|$)`, 'gu'), '$1');
  }
  const trimmed = cleaned.replace(/\s{2,}/g, ' ').trim();
  return trimmed.length > 0 ? trimmed : text;
}

function triggerHapticTick(): void {
  try {
    if (typeof navigator !== 'undefined' && typeof navigator.vibrate === 'function') {
      navigator.vibrate(10);
    }
  } catch {
    // Ignore environments without Vibration API support.
  }
}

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
  const [newTaskReminder, setNewTaskReminder] = useState<string | null>(null);
  const [reminderPickerOpen, setReminderPickerOpen] = useState(false);
  const [collapsed, setCollapsed] = useState<Partial<Record<TaskSectionKey, boolean>>>({});
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [postponedIds, setPostponedIds] = useState<Record<string, true>>({});
  const [swipedTaskId, setSwipedTaskId] = useState<string | null>(null);
  const [draggingSwipe, setDraggingSwipe] = useState<{ taskId: string; offset: number } | null>(
    null,
  );

  const touchStartRef = useRef<{ taskId: string; x: number; y: number; active: boolean } | null>(
    null,
  );

  useEffect(() => {
    if (!nativeTauri) return;
    void loadCaldavConfig();
  }, [nativeTauri, loadCaldavConfig]);

  const displayedSections = useMemo<TaskSection[]>(() => {
    const postponedSet = new Set(Object.keys(postponedIds));
    if (postponedSet.size === 0) return taskSections;

    const buckets = new Map<TaskSectionKey, { dateRange?: string; items: TaskItem[] }>();
    for (const sec of taskSections) {
      buckets.set(sec.key, { dateRange: sec.dateRange, items: [] });
    }

    const movedToTomorrow: TaskItem[] = [];
    for (const sec of taskSections) {
      const bucket = buckets.get(sec.key)!;
      for (const item of sec.items) {
        if (postponedSet.has(item.id) && !item.done && sec.key !== 'tomorrow') {
          movedToTomorrow.push({
            ...item,
            section: 'tomorrow',
            overdue: false,
            dueLabel: t('tasksDueTomorrow'),
          });
        } else {
          bucket.items.push(item);
        }
      }
    }

    if (movedToTomorrow.length > 0 && taskFilter !== 'overdue' && taskFilter !== 'done') {
      const tomorrowBucket = buckets.get('tomorrow') ?? { items: [] };
      tomorrowBucket.items = [...movedToTomorrow, ...tomorrowBucket.items];
      buckets.set('tomorrow', tomorrowBucket);
    }

    const nextSections: TaskSection[] = [];
    for (const key of SECTION_ORDER) {
      const entry = buckets.get(key);
      if (entry && entry.items.length > 0) {
        nextSections.push({
          key,
          ...(entry.dateRange !== undefined ? { dateRange: entry.dateRange } : {}),
          items: entry.items,
        });
      }
    }
    return nextSections;
  }, [taskSections, postponedIds, taskFilter, t]);

  const allDisplayedTasks = useMemo(
    () => displayedSections.flatMap((sec) => sec.items),
    [displayedSections],
  );

  const selectedTask = useMemo(
    () => (selectedTaskId ? allDisplayedTasks.find((item) => item.id === selectedTaskId) ?? null : null),
    [selectedTaskId, allDisplayedTasks],
  );

  // Clear stale selection if the selected task disappears after filter/toggle
  useEffect(() => {
    if (selectedTaskId && !selectedTask) {
      setSelectedTaskId(null);
    }
  }, [selectedTaskId, selectedTask]);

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

  const renderPriorityChip = (priority: TaskPriority) => {
    const label =
      priority === 'high'
        ? t('tasksPriorityHigh')
        : priority === 'medium'
          ? t('tasksPriorityMedium')
          : t('tasksPriorityLow');
    const icon =
      priority === 'high' ? (
        <ArrowUp size={12} />
      ) : priority === 'medium' ? (
        <ArrowRight size={12} />
      ) : (
        <ArrowDown size={12} />
      );
    return (
      <Chip kind="neutral" className="task-priority-chip" icon={icon}>
        {label}
      </Chip>
    );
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
    const reminderArg = newTaskReminder
      ? newTaskDue === 'tomorrow'
        ? `${getTomorrowIsoDate()} ${newTaskReminder}`
        : newTaskReminder
      : undefined;
    await addTask(newTaskText, newTaskDue, reminderArg);
    setNewTaskText('');
    setNewTaskReminder(null);
    setReminderPickerOpen(false);
  };

  const handleMoveToTomorrow = (item: TaskItem) => {
    triggerHapticTick();
    setPostponedIds((prev) => ({ ...prev, [item.id]: true }));
    setSwipedTaskId(null);
    pushToast({
      id: `task-tomorrow-${item.id}-${Date.now()}`,
      message: t('tasksMovedToTomorrowToast'),
      tone: 'neutral',
    });
  };

  const handleSwipeComplete = (item: TaskItem) => {
    triggerHapticTick();
    setSwipedTaskId(null);
    void toggleTask(item.id);
  };

  const handleRowTouchStart = (taskId: string, event: TouchEvent<HTMLDivElement>) => {
    const touch = event.touches[0];
    if (!touch) return;
    touchStartRef.current = {
      taskId,
      x: touch.clientX,
      y: touch.clientY,
      active: false,
    };
  };

  const handleRowTouchMove = (taskId: string, event: TouchEvent<HTMLDivElement>) => {
    const start = touchStartRef.current;
    if (!start || start.taskId !== taskId) return;
    const touch = event.touches[0];
    if (!touch) return;
    const dx = touch.clientX - start.x;
    const dy = touch.clientY - start.y;
    if (!start.active) {
      if (Math.abs(dx) < 10) return;
      if (Math.abs(dy) > Math.abs(dx)) {
        touchStartRef.current = null;
        return;
      }
      start.active = true;
    }
    const baseOffset = swipedTaskId === taskId ? SWIPE_OPEN_OFFSET : 0;
    const clamped = Math.max(SWIPE_OPEN_OFFSET, Math.min(0, baseOffset + dx));
    setDraggingSwipe({ taskId, offset: clamped });
  };

  const handleRowTouchEnd = (taskId: string, event: TouchEvent<HTMLDivElement>) => {
    const start = touchStartRef.current;
    touchStartRef.current = null;
    if (!start || start.taskId !== taskId) {
      setDraggingSwipe(null);
      return;
    }
    const touch = event.changedTouches[0];
    const dx = touch ? touch.clientX - start.x : 0;
    const finalOffset =
      draggingSwipe && draggingSwipe.taskId === taskId
        ? draggingSwipe.offset
        : swipedTaskId === taskId
          ? SWIPE_OPEN_OFFSET + dx
          : dx;
    setDraggingSwipe(null);

    if (finalOffset <= SWIPE_THRESHOLD) {
      if (swipedTaskId !== taskId) {
        triggerHapticTick();
      }
      setSwipedTaskId(taskId);
    } else if (dx > 24 && swipedTaskId === taskId) {
      setSwipedTaskId(null);
    }
  };

  return (
    <div
      className={`view-container ${selectedTask ? 'tasks-view-container--with-detail' : ''}`.trim()}
      data-testid="tasks-view"
    >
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

      <form className="task-add-form" onSubmit={(e) => void handleAdd(e)}>
        <div className="task-add-bar">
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
          <button
            type="button"
            className={`b-chip ${newTaskReminder ? 'b-chip--reminder' : 'b-chip--neutral'} task-add-bar__reminder-btn`.trim()}
            data-testid="tasks-quick-reminder-btn"
            aria-label={t('tasksReminderChipAria')}
            aria-expanded={reminderPickerOpen}
            onClick={() => setReminderPickerOpen((prev) => !prev)}
          >
            <AlarmClock size={12} aria-hidden="true" />
            {newTaskReminder ? <span className="voice-meta">{newTaskReminder}</span> : null}
          </button>
          <Button
            type="submit"
            variant="primary"
            className="task-add-bar__submit"
            aria-label={t('tasksAddButton')}
            icon={<Plus size={16} />}
          >
            <span className="task-add-bar__submit-label">{t('tasksAddButton')}</span>
          </Button>
        </div>

        {reminderPickerOpen ? (
          <div
            className="task-reminder-presets"
            data-testid="tasks-reminder-presets"
            role="group"
            aria-label={t('tasksReminderChipAria')}
          >
            {QUICK_REMINDER_PRESETS.map((preset) => (
              <Chip
                key={preset}
                kind="reminder"
                active={newTaskReminder === preset}
                icon={<AlarmClock size={11} />}
                onClick={() => {
                  setNewTaskReminder(preset);
                  setReminderPickerOpen(false);
                }}
              >
                <span className="voice-meta">{preset}</span>
              </Chip>
            ))}
            <Chip
              kind="reminder"
              onClick={() => {
                setNewTaskReminder(computeOneHourAheadTime());
                setReminderPickerOpen(false);
              }}
            >
              {t('tasksReminderIn1h')}
            </Chip>
            <label className="task-reminder-presets__time-wrap">
              <span className="task-reminder-presets__time-label">
                {t('tasksReminderCustomTime')}
              </span>
              <input
                type="time"
                className="b-field task-reminder-presets__time"
                data-testid="tasks-reminder-time-input"
                aria-label={t('tasksReminderCustomTime')}
                value={newTaskReminder ?? ''}
                onChange={(e) => {
                  const val = e.target.value.trim();
                  setNewTaskReminder(val || null);
                }}
              />
            </label>
            {newTaskReminder ? (
              <button
                type="button"
                className="task-reminder-presets__clear"
                data-testid="tasks-reminder-clear-btn"
                aria-label={t('tasksReminderNone')}
                onClick={() => {
                  setNewTaskReminder(null);
                  setReminderPickerOpen(false);
                }}
              >
                <X size={13} />
                <span>{t('tasksReminderNone')}</span>
              </button>
            ) : null}
          </div>
        ) : null}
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

      <div
        className={`tasks-workspace ${selectedTask ? 'tasks-workspace--with-detail' : ''}`.trim()}
      >
        <div className="tasks-list-col">
          {displayedSections.length === 0 ? (
            <EmptyState message={t('tasksEmpty')} />
          ) : (
            displayedSections.map((section) => {
              const isCollapsed = Boolean(collapsed[section.key]);
              const isOverdue = section.key === 'overdue';
              const isUndatedOnly =
                section.key === 'later' && section.items.every((item) => !item.dueLabel);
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
                    <span>{isUndatedOnly ? t('tasksSectionNoDue') : sectionLabel(section.key)}</span>
                    <Badge kind={isOverdue ? 'danger' : 'neutral'}>{section.items.length}</Badge>
                    {section.dateRange && !isUndatedOnly ? (
                      <span
                        className="voice-meta"
                        style={{ fontSize: 11, color: 'var(--brulion-fg-faint)', marginLeft: 4 }}
                      >
                        {section.dateRange}
                      </span>
                    ) : null}
                  </button>

                  {!isCollapsed
                    ? section.items.map((item) => {
                        const isSelected = selectedTaskId === item.id;
                        const isSwiped = swipedTaskId === item.id;
                        const translateX =
                          draggingSwipe && draggingSwipe.taskId === item.id
                            ? draggingSwipe.offset
                            : isSwiped
                              ? SWIPE_OPEN_OFFSET
                              : 0;
                        return (
                          <div
                            key={item.id}
                            className="task-swipe-wrap"
                            data-testid={`task-swipe-${item.id}`}
                            data-swiped={isSwiped ? 'true' : 'false'}
                            data-swiping={translateX !== 0 ? 'true' : 'false'}
                          >
                            <div
                              className="task-swipe-actions"
                              aria-hidden={!isSwiped}
                              data-testid={`task-swipe-actions-${item.id}`}
                            >
                              <button
                                type="button"
                                className="task-swipe-btn task-swipe-btn--tomorrow"
                                data-testid={`task-swipe-tomorrow-${item.id}`}
                                tabIndex={isSwiped ? 0 : -1}
                                onClick={() => handleMoveToTomorrow(item)}
                              >
                                <Calendar size={13} aria-hidden="true" />
                                <span>{t('tasksActionTomorrow')}</span>
                              </button>
                              <button
                                type="button"
                                className="task-swipe-btn task-swipe-btn--danger"
                                data-testid={`task-swipe-complete-${item.id}`}
                                tabIndex={isSwiped ? 0 : -1}
                                onClick={() => handleSwipeComplete(item)}
                              >
                                <Trash2 size={13} aria-hidden="true" />
                                <span>{t('tasksSwipeComplete')}</span>
                              </button>
                            </div>

                            <div
                              className={`task-row task-row--swipeable ${isSelected ? 'task-row--selected' : ''}`.trim()}
                              data-testid={`task-row-${item.id}`}
                              data-selected={isSelected ? 'true' : 'false'}
                              style={
                                translateX !== 0
                                  ? { transform: `translateX(${translateX}px)` }
                                  : undefined
                              }
                              onClick={() => {
                                if (swipedTaskId) {
                                  setSwipedTaskId(null);
                                  return;
                                }
                                setSelectedTaskId((prev) => (prev === item.id ? null : item.id));
                              }}
                              onTouchStart={(e) => handleRowTouchStart(item.id, e)}
                              onTouchMove={(e) => handleRowTouchMove(item.id, e)}
                              onTouchEnd={(e) => handleRowTouchEnd(item.id, e)}
                            >
                              <button
                                type="button"
                                className="task-check-btn"
                                role="checkbox"
                                aria-checked={item.done}
                                aria-label={item.text}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  void toggleTask(item.id);
                                }}
                              >
                                <span
                                  className={`task-box ${item.done ? 'task-box--done' : ''}`.trim()}
                                >
                                  {item.done ? <Check size={12} strokeWidth={2.5} /> : null}
                                </span>
                              </button>

                              <div className="task-row__main">
                                <div
                                  className={`task-row__text ${item.done ? 'task-row__text--done' : ''}`.trim()}
                                >
                                  {stripRenderedTags(item.text, item.tags)}
                                </div>

                                <div className="task-row__chips">
                                  {item.dueLabel ? (
                                    <Chip
                                      kind={
                                        item.overdue && !item.done
                                          ? 'overdue'
                                          : item.done
                                            ? 'done'
                                            : 'due'
                                      }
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

                                  {item.priority ? renderPriorityChip(item.priority) : null}

                                  {item.tags.map((tag) => (
                                    <span
                                      key={tag}
                                      onClick={(e) => e.stopPropagation()}
                                    >
                                      <Chip
                                        kind="tag"
                                        onClick={() => void navigate({ destination: 'tags', tag })}
                                      >
                                        #{tag}
                                      </Chip>
                                    </span>
                                  ))}

                                  <button
                                    type="button"
                                    className="voice-meta"
                                    style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}
                                    onClick={(e) => {
                                      e.stopPropagation();
                                      void openPage(item.pageId);
                                    }}
                                  >
                                    {item.pageTitle}
                                  </button>
                                </div>
                              </div>
                            </div>
                          </div>
                        );
                      })
                    : null}
                </section>
              );
            })
          )}
        </div>

        {selectedTask ? (
          <aside
            className="task-detail-card"
            data-testid="task-detail-card"
            aria-label={t('tasksDetailTitle')}
          >
            <div className="task-detail-card__head">
              <span className="task-detail-card__eyebrow">{t('tasksDetailTitle')}</span>
              <Button
                type="button"
                variant="icon"
                size="sm"
                aria-label={t('close')}
                data-testid="task-detail-close"
                icon={<X size={15} />}
                onClick={() => setSelectedTaskId(null)}
              />
            </div>

            <p className="task-detail-card__text" data-testid="task-detail-text">
              {selectedTask.text}
            </p>

            <div className="task-detail-card__meta">
              <div className="task-detail-card__row">
                <span className="task-detail-card__key">{t('tasksDetailSource')}</span>
                <button
                  type="button"
                  className="task-detail-card__source-btn"
                  data-testid="task-detail-source-link"
                  onClick={() => void openPage(selectedTask.pageId)}
                >
                  {selectedTask.pageTitle}
                </button>
              </div>

              <div className="task-detail-card__row">
                <span className="task-detail-card__key">{t('tasksDetailDue')}</span>
                {selectedTask.dueLabel ? (
                  <Chip
                    kind={
                      selectedTask.overdue && !selectedTask.done
                        ? 'overdue'
                        : selectedTask.done
                          ? 'done'
                          : 'due'
                    }
                    icon={
                      selectedTask.overdue && !selectedTask.done ? (
                        <AlertCircle size={12} />
                      ) : (
                        <Calendar size={12} />
                      )
                    }
                  >
                    {selectedTask.dueLabel}
                  </Chip>
                ) : (
                  <span className="settings-field-desc">{t('tasksDetailNone')}</span>
                )}
              </div>

              <div className="task-detail-card__row">
                <span className="task-detail-card__key">{t('tasksDetailReminder')}</span>
                {selectedTask.reminderLabel ? (
                  <Chip kind="reminder" icon={<AlarmClock size={12} />}>
                    <span className="voice-meta">{selectedTask.reminderLabel}</span>
                  </Chip>
                ) : (
                  <span className="settings-field-desc">{t('tasksDetailNone')}</span>
                )}
              </div>

              <div className="task-detail-card__row">
                <span className="task-detail-card__key">{t('tasksDetailPriority')}</span>
                {selectedTask.priority ? (
                  renderPriorityChip(selectedTask.priority)
                ) : (
                  <span className="settings-field-desc">{t('tasksDetailNone')}</span>
                )}
              </div>

              <div className="task-detail-card__row">
                <span className="task-detail-card__key">{t('tasksDetailRecurrence')}</span>
                {selectedTask.recurrenceLabel ? (
                  <Chip kind="recurrence" icon={<Repeat size={12} />}>
                    {selectedTask.recurrenceLabel}
                  </Chip>
                ) : (
                  <span className="settings-field-desc">{t('tasksDetailNone')}</span>
                )}
              </div>
            </div>

            <div className="task-detail-card__actions">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                icon={<Calendar size={13} />}
                data-testid="task-detail-tomorrow-btn"
                disabled={selectedTask.done || selectedTask.section === 'tomorrow'}
                onClick={() => handleMoveToTomorrow(selectedTask)}
              >
                {t('tasksActionTomorrow')}
              </Button>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                icon={<ExternalLink size={13} />}
                data-testid="task-detail-open-note-btn"
                onClick={() => void openPage(selectedTask.pageId)}
              >
                {t('tasksActionOpenNote')}
              </Button>
              <Button
                type="button"
                variant="primary"
                size="sm"
                icon={<Check size={13} />}
                data-testid="task-detail-toggle-btn"
                onClick={() => void toggleTask(selectedTask.id)}
              >
                {selectedTask.done ? t('tasksActionToggleOpen') : t('tasksActionToggleDone')}
              </Button>
            </div>
          </aside>
        ) : null}
      </div>
    </div>
  );
}
