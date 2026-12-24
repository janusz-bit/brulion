import {
  AlarmClock,
  AppWindow,
  CheckSquare,
  ChevronLeft,
  ChevronRight,
  ChevronsUpDown,
  FileText,
  Lock,
  Plus,
  RefreshCw,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from 'react';
import { Badge, Button, Chip, EmptyState, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  desktopOpenQuickCapture,
  desktopReturnToMain,
  isTauriRuntime,
  normalizeRpcError,
  type CalendarItem,
  type TaskItem,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useAppLockActivity } from './useAppLockActivity';

type TrayCaptureKind = 'task' | 'note';

function toIsoDate(d: Date): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

function parseIsoDate(iso: string): Date {
  const parts = iso.split('-').map((n) => Number.parseInt(n, 10));
  if (parts.length === 3 && parts.every(Number.isFinite)) {
    return new Date(parts[0]!, parts[1]! - 1, parts[2]!);
  }
  return new Date();
}

function addDays(iso: string, delta: number): string {
  const d = parseIsoDate(iso);
  d.setDate(d.getDate() + delta);
  return toIsoDate(d);
}

function startOfWeek(iso: string): string {
  const d = parseIsoDate(iso);
  const day = d.getDay(); // 0=Sun..6=Sat
  const diff = day === 0 ? -6 : 1 - day; // Monday first
  d.setDate(d.getDate() + diff);
  return toIsoDate(d);
}

function buildWeekDays(iso: string): string[] {
  const start = startOfWeek(iso);
  return Array.from({ length: 7 }, (_, i) => addDays(start, i));
}

function buildMonthGrid(iso: string): Array<Array<{ iso: string; outside: boolean }>> {
  const d = parseIsoDate(iso);
  const year = d.getFullYear();
  const month = d.getMonth();
  const firstOfMonth = toIsoDate(new Date(year, month, 1));
  const gridStart = startOfWeek(firstOfMonth);
  const weeks: Array<Array<{ iso: string; outside: boolean }>> = [];
  for (let w = 0; w < 6; w++) {
    const row: Array<{ iso: string; outside: boolean }> = [];
    for (let day = 0; day < 7; day++) {
      const cellIso = addDays(gridStart, w * 7 + day);
      const cellMonth = parseIsoDate(cellIso).getMonth();
      row.push({ iso: cellIso, outside: cellMonth !== month });
    }
    weeks.push(row);
  }
  return weeks;
}

function dayDiff(fromIso: string, toIso: string): number {
  const a = parseIsoDate(fromIso).getTime();
  const b = parseIsoDate(toIso).getTime();
  return Math.round((a - b) / 86_400_000);
}

async function closeTrayWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().close();
  } catch {
    window.close();
  }
}

export interface TrayCalendarBodyProps {
  host: 'window' | 'modal';
  onClose?: () => void;
}

export function TrayCalendarBody({ host, onClose }: TrayCalendarBodyProps) {
  const { t, tp, language } = useI18n();
  const ready = useAppStore((s) => s.ready);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const calendarToday = useAppStore((s) => s.calendarToday);
  const calendarItems = useAppStore((s) => s.calendarItems);
  const taskSections = useAppStore((s) => s.taskSections);
  const syncStatus = useAppStore((s) => s.syncStatus);
  const toggleTask = useAppStore((s) => s.toggleTask);
  const addTask = useAppStore((s) => s.addTask);
  const captureToToday = useAppStore((s) => s.captureToToday);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const openPage = useAppStore((s) => s.openPage);
  const openQuickCapture = useAppStore((s) => s.openQuickCapture);
  const loadCalendar = useAppStore((s) => s.loadCalendar);

  const todayIso = calendarToday || toIsoDate(new Date());
  const [selectedDate, setSelectedDate] = useState<string>(todayIso);
  const [monthExpanded, setMonthExpanded] = useState(false);
  const [captureKind, setCaptureKind] = useState<TrayCaptureKind>('task');
  const [captureInput, setCaptureInput] = useState('');
  const [captureError, setCaptureError] = useState<string | null>(null);
  const [liveStatus, setLiveStatus] = useState('');
  const [showAllTasks, setShowAllTasks] = useState(false);
  const [pendingUndoTasks, setPendingUndoTasks] = useState<Record<string, number>>({});
  const [hiddenDoneIds, setHiddenDoneIds] = useState<Set<string>>(() => new Set());

  const captureInputRef = useRef<HTMLInputElement | null>(null);
  const syncedTodayRef = useRef(false);
  const userPickedDateRef = useRef(false);
  const pendingUndoTimersRef = useRef<Record<string, number>>({});
  const locale = language === 'pl' ? 'pl-PL' : language === 'de' ? 'de-DE' : 'en-GB';

  const selectDateByUser = useCallback((next: string | ((prev: string) => string)) => {
    userPickedDateRef.current = true;
    setSelectedDate(next);
  }, []);

  // Sync initial selectedDate to the live calendarToday once bootstrap finishes, without
  // overwriting a date the user manually picked.
  useEffect(() => {
    if (!ready || syncedTodayRef.current || !calendarToday) return;
    syncedTodayRef.current = true;
    if (!userPickedDateRef.current) {
      setSelectedDate(calendarToday);
    }
  }, [ready, calendarToday]);

  const isLocked = lockStatus.locked;
  useEffect(() => {
    if (!ready || isLocked) return;
    const start = addDays(selectedDate, -14);
    const end = addDays(selectedDate, 35);
    void loadCalendar(start, end, 'month');
  }, [ready, isLocked, selectedDate, loadCalendar]);

  // Hide OS popup on blur
  useEffect(() => {
    if (host !== 'window') return;
    const onBlur = () => {
      void closeTrayWindow();
    };
    window.addEventListener('blur', onBlur);
    return () => window.removeEventListener('blur', onBlur);
  }, [host]);

  // Clear pending undo timeouts ONLY on unmount so checking a 2nd task never cancels the 1st task's
  // timer — and when another notebook is open: its task may have the id of one checked before.
  const vaultPath = useAppStore((s) => s.vaultPath);
  useEffect(() => {
    return () => {
      Object.values(pendingUndoTimersRef.current).forEach((timerId) => window.clearTimeout(timerId));
      pendingUndoTimersRef.current = {};
      setPendingUndoTasks({});
      setHiddenDoneIds(new Set());
    };
  }, [vaultPath]);

  const allTasks = useMemo<TaskItem[]>(
    () => taskSections.flatMap((sec) => sec.items),
    [taskSections],
  );

  const itemsByDate = useMemo(() => {
    const map = new Map<string, { events: number; reminders: number; tasks: number; overdue: number }>();
    const bump = (iso: string, key: 'events' | 'reminders' | 'tasks' | 'overdue') => {
      const cur = map.get(iso) ?? { events: 0, reminders: 0, tasks: 0, overdue: 0 };
      cur[key] += 1;
      map.set(iso, cur);
    };
    for (const item of calendarItems) {
      if (item.kind === 'reminder') bump(item.date, 'reminders');
      else bump(item.date, 'events');
    }
    for (const task of allTasks) {
      if (task.done || hiddenDoneIds.has(task.id)) continue;
      const d = task.dueDate || todayIso;
      if (task.dueDate && task.dueDate < todayIso) bump(task.dueDate, 'overdue');
      else bump(d, 'tasks');
    }
    return map;
  }, [calendarItems, allTasks, hiddenDoneIds, todayIso]);

  const dayAgenda = useMemo<CalendarItem[]>(
    () =>
      calendarItems
        .filter((it) => it.date === selectedDate && it.kind !== 'task')
        .sort((a, b) => (a.time ?? '99:99').localeCompare(b.time ?? '99:99')),
    [calendarItems, selectedDate],
  );

  const upcomingReminders = useMemo<CalendarItem[]>(() => {
    const limitDate = addDays(selectedDate, 7);
    return calendarItems
      .filter(
        (it) =>
          it.date > selectedDate &&
          it.date <= limitDate &&
          it.kind === 'reminder',
      )
      .sort((a, b) => `${a.date} ${a.time ?? ''}`.localeCompare(`${b.date} ${b.time ?? ''}`))
      .slice(0, 5);
  }, [calendarItems, selectedDate]);

  const dayTasks = useMemo<TaskItem[]>(() => {
    const openOrUndoing = allTasks.filter((task) => {
      if (hiddenDoneIds.has(task.id)) return false;
      if (task.done && !(task.id in pendingUndoTasks)) return false;
      if (!task.dueDate) return selectedDate === todayIso;
      if (selectedDate === todayIso && task.dueDate < todayIso) return true;
      return task.dueDate === selectedDate;
    });
    return openOrUndoing.sort((a, b) => {
      const aOver = Boolean(a.dueDate && a.dueDate < todayIso);
      const bOver = Boolean(b.dueDate && b.dueDate < todayIso);
      if (aOver !== bOver) return aOver ? -1 : 1;
      return (a.dueDate ?? '').localeCompare(b.dueDate ?? '');
    });
  }, [allTasks, hiddenDoneIds, pendingUndoTasks, selectedDate, todayIso]);

  const overdueCount = useMemo(
    () => dayTasks.filter((tk) => tk.dueDate && tk.dueDate < todayIso && !tk.done).length,
    [dayTasks, todayIso],
  );

  const visibleTasks = showAllTasks ? dayTasks : dayTasks.slice(0, 8);
  const moreTaskCount = Math.max(0, dayTasks.length - visibleTasks.length);

  const weekDays = useMemo(() => buildWeekDays(selectedDate), [selectedDate]);
  const monthRows = useMemo(() => buildMonthGrid(selectedDate), [selectedDate]);

  const headingDate = useMemo(
    () =>
      new Intl.DateTimeFormat(locale, {
        weekday: 'long',
        day: 'numeric',
        month: 'long',
      }).format(parseIsoDate(selectedDate)),
    [locale, selectedDate],
  );

  const weekdayLetter = useCallback(
    (iso: string) =>
      new Intl.DateTimeFormat(locale, { weekday: 'narrow' }).format(parseIsoDate(iso)),
    [locale],
  );

  const handleOpenInMain = useCallback(
    (pageId?: string) => {
      if (host === 'window') {
        void desktopReturnToMain(pageId, 'tray-calendar');
      } else {
        if (pageId) void openPage(pageId);
        onClose?.();
      }
    },
    [host, onClose, openPage],
  );

  const handleOpenQuickCapture = useCallback(
    (prefill?: string) => {
      if (host === 'window') {
        void desktopOpenQuickCapture(prefill);
        void closeTrayWindow();
      } else {
        onClose?.();
        openQuickCapture(prefill);
      }
    },
    [host, onClose, openQuickCapture],
  );

  const handleToggleTask = (task: TaskItem) => {
    if (task.id in pendingUndoTimersRef.current) {
      window.clearTimeout(pendingUndoTimersRef.current[task.id]);
      delete pendingUndoTimersRef.current[task.id];
      setPendingUndoTasks((prev) => {
        const next = { ...prev };
        delete next[task.id];
        return next;
      });
      void toggleTask(task.id);
      return;
    }

    void toggleTask(task.id);
    setLiveStatus(t('trayTaskDoneStatus', { title: task.text }));
    const timerId = window.setTimeout(() => {
      delete pendingUndoTimersRef.current[task.id];
      setPendingUndoTasks((prev) => {
        const next = { ...prev };
        delete next[task.id];
        return next;
      });
      setHiddenDoneIds((prev) => new Set(prev).add(task.id));
    }, 2000);
    pendingUndoTimersRef.current[task.id] = timerId;
    setPendingUndoTasks((prev) => ({ ...prev, [task.id]: timerId }));
  };

  const handleUndoTask = (task: TaskItem) => {
    const timerId = pendingUndoTimersRef.current[task.id];
    if (timerId !== undefined) {
      window.clearTimeout(timerId);
      delete pendingUndoTimersRef.current[task.id];
    }
    setPendingUndoTasks((prev) => {
      const next = { ...prev };
      delete next[task.id];
      return next;
    });
    setHiddenDoneIds((prev) => {
      const next = new Set(prev);
      next.delete(task.id);
      return next;
    });
    void toggleTask(task.id);
  };

  const handleCaptureSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = captureInput.trim();
    if (!trimmed) return;
    setCaptureError(null);
    try {
      if (captureKind === 'task') {
        await addTask(trimmed, selectedDate, undefined, { journalDate: selectedDate });
      } else {
        await captureToToday(trimmed);
      }
      setCaptureInput('');
      setLiveStatus(t('trayCaptureAddedStatus', { date: selectedDate }));
      captureInputRef.current?.focus();
    } catch (err) {
      const { code, message } = normalizeRpcError(err);
      const isEncrypted = code === 'note_locked' || code === 'note_encrypted';
      setCaptureError(isEncrypted ? message : t('trayCaptureError'));
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const target = event.target as HTMLElement | null;
    const isInput = target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA';

    if (event.key === 'Escape') {
      if (isInput && captureInput.length > 0) {
        event.preventDefault();
        setCaptureInput('');
        return;
      }
      if (host === 'window') {
        event.preventDefault();
        void closeTrayWindow();
      }
      return;
    }

    if (isInput) return;

    if (event.key === 'n' || event.key === 'N') {
      event.preventDefault();
      captureInputRef.current?.focus();
    } else if (event.key === 't' || event.key === 'T') {
      event.preventDefault();
      selectDateByUser(todayIso);
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      selectDateByUser((d) => addDays(d, -1));
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      selectDateByUser((d) => addDays(d, 1));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      setMonthExpanded(true);
      selectDateByUser((d) => addDays(d, -7));
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      setMonthExpanded(true);
      selectDateByUser((d) => addDays(d, 7));
    }
  };

  if (lockStatus.locked) {
    return (
      <div className="tray" data-testid="tray-popup" style={{ padding: 20, gap: 12, alignItems: 'center' }}>
        <Lock size={22} aria-hidden="true" />
        <p style={{ margin: 0 }}>{t('trayLocked')}</p>
        <Button
          type="button"
          variant="primary"
          size="sm"
          data-testid="tray-unlock-btn"
          onClick={() => handleOpenInMain()}
        >
          {t('trayUnlock')}
        </Button>
      </div>
    );
  }

  if (!ready) {
    return (
      <div className="tray" data-testid="tray-popup" style={{ alignItems: 'center', justifyContent: 'center', padding: 24 }}>
        <Spinner size={20} label={t('loading')} />
      </div>
    );
  }

  const renderDayButton = (iso: string, outside = false, showWeekday = true) => {
    const counts = itemsByDate.get(iso) ?? { events: 0, reminders: 0, tasks: 0, overdue: 0 };
    const selected = iso === selectedDate;
    const isToday = iso === todayIso;
    const dayNum = Number.parseInt(iso.slice(8, 10), 10);
    const cellLabel = t('trayDayAria', {
      date: iso,
      events: tp('countEvents', counts.events + counts.reminders),
      tasks: tp('tasksResultsCount', counts.tasks),
      overdue: counts.overdue,
    });

    return (
      <button
        key={iso}
        type="button"
        role="gridcell"
        aria-selected={selected}
        aria-current={isToday ? 'date' : undefined}
        aria-label={cellLabel}
        className={`tray-day ${outside ? 'tray-day--outside' : ''}`.trim()}
        data-testid={`tray-day-${iso}`}
        onClick={() => selectDateByUser(iso)}
      >
        {showWeekday ? <span className="tray-day__wd">{weekdayLetter(iso)}</span> : null}
        <span className="tray-day__num">{dayNum}</span>
        <span className="tray-day__dots" aria-hidden="true">
          {counts.reminders > 0 ? <span className="tray-day__dot tray-day__dot--reminder" /> : null}
          {counts.events + counts.tasks > 0 ? <span className="tray-day__dot" /> : null}
          {counts.overdue > 0 ? <span className="tray-day__dot tray-day__dot--overdue" /> : null}
        </span>
      </button>
    );
  };

  const syncConfigured = syncStatus.provider !== 'none';

  return (
    <div role="presentation" className="tray" data-testid="tray-popup" onKeyDown={handleKeyDown}>
      <span className="sr-only" role="status" aria-live="polite">
        {liveStatus}
      </span>

      <header className="tray__head" data-tauri-drag-region={host === 'window' ? '' : undefined}>
        <div className="tray__head-row">
          <h1 className="tray__date" aria-live="polite" data-testid="tray-date-heading">
            {headingDate}
          </h1>
          <div style={{ display: 'flex', alignItems: 'center', gap: 2 }}>
            {selectedDate !== todayIso ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="tray-today-btn"
                onClick={() => selectDateByUser(todayIso)}
              >
                {t('trayToday')}
              </Button>
            ) : null}
            <Button
              type="button"
              variant="icon"
              size="sm"
              aria-label={monthExpanded ? t('trayPrevMonth') : t('trayPrevWeek')}
              title={monthExpanded ? t('trayPrevMonth') : t('trayPrevWeek')}
              data-testid="tray-prev-btn"
              icon={<ChevronLeft size={15} />}
              onClick={() => selectDateByUser((d) => addDays(d, monthExpanded ? -30 : -7))}
            />
            <Button
              type="button"
              variant="icon"
              size="sm"
              aria-label={monthExpanded ? t('trayNextMonth') : t('trayNextWeek')}
              title={monthExpanded ? t('trayNextMonth') : t('trayNextWeek')}
              data-testid="tray-next-btn"
              icon={<ChevronRight size={15} />}
              onClick={() => selectDateByUser((d) => addDays(d, monthExpanded ? 30 : 7))}
            />
            <Button
              type="button"
              variant="icon"
              size="sm"
              aria-expanded={monthExpanded}
              aria-controls="tray-month-grid"
              aria-label={monthExpanded ? t('trayShowWeek') : t('trayShowMonth')}
              title={monthExpanded ? t('trayShowWeek') : t('trayShowMonth')}
              data-testid="tray-month-toggle"
              icon={<ChevronsUpDown size={15} />}
              onClick={() => setMonthExpanded((v) => !v)}
            />
          </div>
        </div>

        <div className="tray-week" role="grid" aria-label={t('trayTitle')} data-testid="tray-week">
          {weekDays.map((iso) => renderDayButton(iso, false, true))}
        </div>

        {monthExpanded ? (
          <div id="tray-month-grid" className="tray-month" role="grid" data-testid="tray-month">
            {monthRows.map((row, idx) => (
              <div key={idx} className="tray-month__row" role="row">
                {row.map((cell) => renderDayButton(cell.iso, cell.outside, false))}
              </div>
            ))}
          </div>
        ) : null}
      </header>

      <div className="tray__scroll">
        <section data-testid="tray-agenda">
          <div className="tray__label">
            <span>{t('trayAgendaLabel')}</span>
          </div>
          {dayAgenda.length === 0 ? (
            <EmptyState message={t('trayAgendaEmpty')} className="b-empty--tight" />
          ) : (
            dayAgenda.map((item) => (
              <button
                key={item.id}
                type="button"
                className="tray-row"
                data-testid={`tray-agenda-row-${item.id}`}
                onClick={() => handleOpenInMain(item.pageId)}
              >
                <span
                  className="tray-row__time"
                  style={{ whiteSpace: 'nowrap', width: 'auto', minWidth: 48 }}
                >
                  {item.time || t('trayAllDay')}
                </span>
                <span className="tray-row__title">{item.title}</span>
                {item.kind === 'reminder' ? (
                  <AlarmClock size={14} className="tray-row__reminder-icon" aria-hidden="true" />
                ) : null}
              </button>
            ))
          )}

          {upcomingReminders.length > 0 ? (
            <>
              <div className="tray__label">
                <span>{t('trayUpcomingLabel')}</span>
              </div>
              {upcomingReminders.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className="tray-row"
                  data-testid={`tray-agenda-row-${item.id}`}
                  onClick={() => handleOpenInMain(item.pageId)}
                >
                  <span className="tray-row__time">{item.date.slice(5)}</span>
                  <span className="tray-row__title">{item.title}</span>
                  <AlarmClock size={14} className="tray-row__reminder-icon" aria-hidden="true" />
                </button>
              ))}
            </>
          ) : null}
        </section>

        <section data-testid="tray-tasks">
          <div className="tray__label">
            <span>{t('trayTasksLabel')}</span>
            {overdueCount > 0 ? (
              <Badge kind="danger" data-testid="tray-overdue-badge">
                {t('trayOverdueBadge', { count: overdueCount })}
              </Badge>
            ) : null}
          </div>

          {visibleTasks.length === 0 ? (
            <EmptyState message={t('trayTasksEmpty')} className="b-empty--tight" />
          ) : (
            visibleTasks.map((task) => {
              const isUndoing = task.id in pendingUndoTasks;
              const overdueDays =
                task.dueDate && task.dueDate < todayIso ? dayDiff(task.dueDate, todayIso) : 0;
              return (
                <div
                  key={task.id}
                  className={`tray-row ${isUndoing || task.done ? 'tray-row--done' : ''}`.trim()}
                  data-testid={`tray-task-${task.id}`}
                >
                  <label className="tray-check-wrap">
                    <input
                      type="checkbox"
                      className="tray-check"
                      checked={isUndoing || task.done}
                      aria-label={task.text}
                      data-testid={`tray-task-toggle-${task.id}`}
                      onChange={() => handleToggleTask(task)}
                    />
                  </label>
                  <button
                    type="button"
                    className="tray-row__title"
                    style={{ textAlign: 'left', background: 'none', border: 'none', padding: 0, color: 'inherit', cursor: 'pointer' }}
                    onClick={() => handleOpenInMain(task.pageId)}
                  >
                    {task.text}
                  </button>
                  {isUndoing ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-testid={`tray-task-undo-${task.id}`}
                      onClick={() => handleUndoTask(task)}
                    >
                      {t('trayTaskUndo')}
                    </Button>
                  ) : overdueDays < 0 ? (
                    <Chip kind="overdue">{overdueDays} d</Chip>
                  ) : null}
                </div>
              );
            })
          )}

          {moreTaskCount > 0 ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="tray-tasks-more"
              onClick={() => setShowAllTasks(true)}
            >
              {t('trayTasksMore', { count: moreTaskCount })}
            </Button>
          ) : null}
        </section>
      </div>

      <form
        className="tray__capture"
        data-testid="tray-capture"
        onSubmit={(e) => void handleCaptureSubmit(e)}
      >
        <SegmentedControl<TrayCaptureKind>
          role="radiogroup"
          ariaLabel={t('trayCaptureKindAria')}
          testIdPrefix="tray-capture-kind"
          value={captureKind}
          onChange={setCaptureKind}
          options={[
            {
              value: 'task',
              label: t('trayCaptureKindTask'),
              icon: <CheckSquare size={12} aria-hidden="true" />,
              title: t('trayCaptureKindTask'),
            },
            {
              value: 'note',
              label: t('trayCaptureKindNote'),
              icon: <FileText size={12} aria-hidden="true" />,
              title: t('trayCaptureKindNote'),
            },
          ]}
        />
        <div
          className="tray__capture-row"
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 'var(--brulion-space-2)',
            flex: '1 1 180px',
            minWidth: 0,
          }}
        >
          <input
            ref={captureInputRef}
            type="text"
            className="b-field tray__capture-input"
            placeholder={t('trayCapturePlaceholder')}
            aria-label={t('trayCapturePlaceholder')}
            data-testid="tray-capture-input"
            value={captureInput}
            onChange={(e) => setCaptureInput(e.target.value)}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                e.preventDefault();
                handleOpenQuickCapture(captureInput);
              }
            }}
          />
          <Button
            type="submit"
            variant="primary"
            size="sm"
            icon={<Plus size={13} />}
            disabled={!captureInput.trim()}
            aria-label={t('captureSave')}
            data-testid="tray-capture-submit"
          />
        </div>
      </form>
      {captureError ? (
        <div className="capture__error" role="alert" style={{ padding: '0 var(--brulion-space-3) var(--brulion-space-2)' }}>
          {captureError}
        </div>
      ) : null}

      <footer className="tray__foot" data-testid="tray-foot">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          icon={<AppWindow size={14} />}
          data-testid="tray-open-app-btn"
          onClick={() => handleOpenInMain()}
        >
          {t('trayOpenApp')}
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          icon={<Plus size={14} />}
          data-testid="tray-quick-capture-btn"
          onClick={() => handleOpenQuickCapture()}
        >
          {t('trayQuickCapture')}
        </Button>
        <span className="tray__foot-spacer" />
        {syncConfigured ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            loading={syncStatus.state === 'syncing'}
            icon={<RefreshCw size={13} />}
            data-testid="tray-sync-btn"
            onClick={() => void triggerSync()}
          >
            {syncStatus.state === 'syncing' ? t('traySyncing') : t('traySyncNow')}
          </Button>
        ) : null}
      </footer>
    </div>
  );
}

export function TrayCalendarPreviewModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.trayPreviewOpen);
  const setOpen = useAppStore((s) => s.setTrayPreviewOpen);

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('trayTitle')}
      className="b-modal--tray-preview"
    >
      <TrayCalendarBody host="modal" onClose={() => setOpen(false)} />
    </Modal>
  );
}

export function TrayCalendarWindow() {
  useAppLockActivity(true);
  return (
    <div
      className="window-root window-root--tray-calendar"
      data-testid="window-root"
      data-window="tray-calendar"
    >
      <TrayCalendarBody host="window" />
    </div>
  );
}
