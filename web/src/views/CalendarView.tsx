import {
  AlarmClock,
  AlertCircle,
  BookOpen,
  CheckSquare,
  ChevronLeft,
  ChevronRight,
  CloudOff,
  Plus,
  RefreshCw,
  Square,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type TouchEvent,
} from 'react';
import { Button, Chip, EmptyState, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  normalizeRpcError,
  type CalendarViewMode,
  type ExternalCalendarEventDto,
} from '@/rpc';
import { markdownToPreviewText } from '@/shell/plainText';
import { useAppStore } from '@/store/appStore';
import { CalendarAddDialog, type CalendarAddInitial } from './CalendarAddDialog';
import { CalendarDayView } from './CalendarDayView';
import { CalendarEventDialog } from './CalendarEventDialog';
import { CalendarWeekGrid } from './CalendarWeekGrid';
import {
  addDaysIso,
  buildMonthGrid,
  buildWeekDays,
  deduplicateCalendarItems,
  formatDayHeading,
  formatMonthHeading,
  formatWeekRangeLabel,
  getIsoWeekNumber,
  localDateToIso,
  pad2,
  parseIsoDateParts,
  readStoredCalendarMode,
  safeCalendarColor,
  writeStoredCalendarMode,
  type MergedCalendarItem,
} from './calendarHelpers';

export { deduplicateCalendarItems, type MergedCalendarItem } from './calendarHelpers';

function initialCursorFromIso(iso: string | undefined): { year: number; month: number } {
  const parts = parseIsoDateParts(iso);
  if (parts) return { year: parts.year, month: parts.month };
  const now = new Date();
  return { year: now.getFullYear(), month: now.getMonth() };
}

function nextWholeHourTime(): string {
  const now = new Date();
  const nextHour = (now.getHours() + 1) % 24;
  return `${pad2(nextHour)}:00`;
}

/**
 * A day's journal entry: `calendar.range` reports it as an all-day `event` titled with the day's
 * date. It is neither a task nor a reminder, so it gets the Journal look.
 */
export function isJournalCalendarItem(item: MergedCalendarItem): boolean {
  return item.kind === 'event' && !item.time && !item.hasTask && !item.hasReminder;
}

export function CalendarView() {
  const { t, language } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const rawItems = useAppStore((s) => s.calendarItems);
  const externalEvents = useAppStore((s) => s.externalCalendarEvents);
  const today = useAppStore((s) => s.calendarToday);
  const selectedDate = useAppStore((s) => s.selectedCalendarDate);
  const setSelectedDate = useAppStore((s) => s.setSelectedCalendarDate);
  const loadCalendar = useAppStore((s) => s.loadCalendar);
  const caldavConfig = useAppStore((s) => s.caldavConfig);
  const caldavSyncing = useAppStore((s) => s.caldavSyncing);
  const caldavLastSyncError = useAppStore((s) => s.caldavLastSyncError);
  const syncCaldavNow = useAppStore((s) => s.syncCaldavNow);
  const openPage = useAppStore((s) => s.openPage);
  const openJournalDay = useAppStore((s) => s.openJournalDay);
  const toggleTask = useAppStore((s) => s.toggleTask);
  const pushToast = useAppStore((s) => s.pushToast);

  const [mode, setModeState] = useState<CalendarViewMode>(() => readStoredCalendarMode());
  const [cursor, setCursor] = useState<{ year: number; month: number }>(() =>
    initialCursorFromIso(selectedDate || today),
  );
  const [activeEvent, setActiveEvent] = useState<ExternalCalendarEventDto | null>(null);
  const [addInitial, setAddInitial] = useState<CalendarAddInitial | null>(null);
  const [isMobileShell, setIsMobileShell] = useState<boolean>(
    () =>
      typeof document !== 'undefined' &&
      document.documentElement.getAttribute('data-mobile-shell') === 'true',
  );
  const swipeStartRef = useRef<{ x: number; y: number } | null>(null);
  const viewRef = useRef<HTMLDivElement | null>(null);
  const prevTodayRef = useRef<string>(today);

  // Sync cursor if `today` or `selectedDate` updates from bootstrap / external navigation (e.g. VALARM click).
  useEffect(() => {
    const parts = parseIsoDateParts(selectedDate);
    if (parts) {
      setCursor((prev) =>
        prev.year === parts.year && prev.month === parts.month
          ? prev
          : { year: parts.year, month: parts.month },
      );
    } else if (today && today !== prevTodayRef.current) {
      setCursor(initialCursorFromIso(today));
    }
    prevTodayRef.current = today;
  }, [selectedDate, today]);

  useEffect(() => {
    if (typeof document === 'undefined' || typeof MutationObserver === 'undefined') return;
    const read = () =>
      setIsMobileShell(document.documentElement.getAttribute('data-mobile-shell') === 'true');
    read();
    const obs = new MutationObserver(read);
    obs.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-mobile-shell'],
    });
    return () => obs.disconnect();
  }, []);

  const setMode = useCallback((next: CalendarViewMode) => {
    setModeState(next);
    writeStoredCalendarMode(next);
  }, []);

  const items = useMemo(() => deduplicateCalendarItems(rawItems), [rawItems]);
  const weeks = useMemo(() => buildMonthGrid(cursor.year, cursor.month), [cursor.year, cursor.month]);
  const weekDays = useMemo(
    () => buildWeekDays(selectedDate || today || localDateToIso(new Date())),
    [selectedDate, today],
  );

  const weekdayShortLabels = useMemo(
    () => [
      t('calendarWeekdayMon'),
      t('calendarWeekdayTue'),
      t('calendarWeekdayWed'),
      t('calendarWeekdayThu'),
      t('calendarWeekdayFri'),
      t('calendarWeekdaySat'),
      t('calendarWeekdaySun'),
    ],
    [t],
  );

  // Active visible date range for external CalDAV loading.
  const activeRange = useMemo(() => {
    if (mode === 'week') {
      return {
        start: weekDays[0] ?? selectedDate,
        end: weekDays[6] ?? selectedDate,
      };
    }
    if (mode === 'day') {
      return { start: selectedDate, end: selectedDate };
    }
    const firstCell = weeks[0]?.days[0]?.date;
    const lastWeek = weeks[weeks.length - 1];
    const lastCell = lastWeek?.days[lastWeek.days.length - 1]?.date;
    return {
      start: firstCell ?? `${cursor.year}-${pad2(cursor.month + 1)}-01`,
      end: lastCell ?? `${cursor.year}-${pad2(cursor.month + 1)}-28`,
    };
  }, [mode, weekDays, selectedDate, weeks, cursor.year, cursor.month]);

  useEffect(() => {
    if (!vaultPath || !activeRange.start || !activeRange.end) return;
    void loadCalendar(activeRange.start, activeRange.end, mode);
  }, [vaultPath, activeRange.start, activeRange.end, mode, loadCalendar]);

  // Keep activeEvent in sync when externalEvents refreshes (e.g. after RSVP).
  useEffect(() => {
    if (!activeEvent) return;
    const updated = externalEvents.find(
      (ev) =>
        ev.id === activeEvent.id ||
        (activeEvent.uid &&
          ev.uid === activeEvent.uid &&
          ev.calendarId === activeEvent.calendarId &&
          ev.date === activeEvent.date),
    );
    if (updated && updated !== activeEvent) {
      setActiveEvent(updated);
    }
  }, [externalEvents, activeEvent]);

  const monthHeading = useMemo(
    () => formatMonthHeading(cursor.year, cursor.month, language),
    [cursor.year, cursor.month, language],
  );

  const selectedDateHeading = useMemo(
    () => formatDayHeading(selectedDate, language, false),
    [selectedDate, language],
  );

  const weekNumber = useMemo(
    () => (weekDays[3] ? getIsoWeekNumber(weekDays[3]) : getIsoWeekNumber(selectedDate)),
    [weekDays, selectedDate],
  );

  const weekRangeLabel = useMemo(
    () => formatWeekRangeLabel(weekDays, language, isMobileShell),
    [weekDays, language, isMobileShell],
  );

  const shiftMonth = useCallback(
    (delta: number) => {
      const next = new Date(cursor.year, cursor.month + delta, 1);
      const year = next.getFullYear();
      const month = next.getMonth();
      setCursor({ year, month });
      const start = `${year}-${pad2(month + 1)}-01`;
      const lastDay = new Date(year, month + 1, 0).getDate();
      const end = `${year}-${pad2(month + 1)}-${pad2(lastDay)}`;
      void loadCalendar(start, end, mode);
    },
    [cursor.year, cursor.month, loadCalendar, mode],
  );

  const shiftDays = useCallback(
    (deltaDays: number) => {
      const nextIso = addDaysIso(selectedDate || today, deltaDays);
      setSelectedDate(nextIso);
      const parts = parseIsoDateParts(nextIso);
      if (parts) {
        setCursor({ year: parts.year, month: parts.month });
      }
      if (mode === 'week') {
        const nextWeek = buildWeekDays(nextIso);
        void loadCalendar(nextWeek[0] ?? nextIso, nextWeek[6] ?? nextIso, 'week');
      } else {
        const start = addDaysIso(nextIso, -7);
        const end = addDaysIso(nextIso, 7);
        void loadCalendar(start, end, 'day');
      }
    },
    [selectedDate, today, setSelectedDate, mode, loadCalendar],
  );

  const shiftPeriod = useCallback(
    (direction: -1 | 1) => {
      if (mode === 'week') {
        shiftDays(direction * 7);
      } else if (mode === 'day') {
        shiftDays(direction);
      } else {
        shiftMonth(direction);
      }
    },
    [mode, shiftDays, shiftMonth],
  );

  const jumpToToday = useCallback(() => {
    const targetToday = today || localDateToIso(new Date());
    const parts = parseIsoDateParts(targetToday);
    if (parts) {
      setCursor({ year: parts.year, month: parts.month });
    }
    setSelectedDate(targetToday);
    if (mode === 'week') {
      const w = buildWeekDays(targetToday);
      void loadCalendar(w[0] ?? targetToday, w[6] ?? targetToday, 'week');
    } else if (mode === 'day') {
      void loadCalendar(addDaysIso(targetToday, -7), addDaysIso(targetToday, 7), 'day');
    } else if (parts) {
      const start = `${parts.year}-${pad2(parts.month + 1)}-01`;
      const lastDay = new Date(parts.year, parts.month + 1, 0).getDate();
      const end = `${parts.year}-${pad2(parts.month + 1)}-${pad2(lastDay)}`;
      void loadCalendar(start, end, mode);
    }
  }, [today, setSelectedDate, mode, loadCalendar]);

  const handleOpenAddFromHeader = useCallback(() => {
    setAddInitial({
      date: selectedDate || today || localDateToIso(new Date()),
      startTime: nextWholeHourTime(),
      allDay: false,
    });
  }, [selectedDate, today]);

  // Keyboard shortcuts when Calendar is active and focus is outside inputs/modals.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (activeEvent || addInitial) return;
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return;
      }
      if (target instanceof Element && target.closest('[role="dialog"]')) return;
      const key = e.key.toLowerCase();
      if (key === 'm') {
        e.preventDefault();
        setMode('month');
      } else if (key === 'w') {
        e.preventDefault();
        setMode('week');
      } else if (key === 'd') {
        e.preventDefault();
        setMode('day');
      } else if (key === 'a') {
        e.preventDefault();
        setMode('agenda');
      } else if (key === 't') {
        e.preventDefault();
        jumpToToday();
      } else if (key === 'n') {
        e.preventDefault();
        handleOpenAddFromHeader();
      } else if (e.key === 'PageUp') {
        e.preventDefault();
        shiftPeriod(-1);
      } else if (e.key === 'PageDown') {
        e.preventDefault();
        shiftPeriod(1);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [activeEvent, addInitial, setMode, jumpToToday, handleOpenAddFromHeader, shiftPeriod]);

  const handleGridTouchStart = (event: TouchEvent<HTMLDivElement>) => {
    const touch = event.touches[0];
    if (!touch) return;
    swipeStartRef.current = { x: touch.clientX, y: touch.clientY };
  };

  const handleGridTouchEnd = (event: TouchEvent<HTMLDivElement>) => {
    const start = swipeStartRef.current;
    swipeStartRef.current = null;
    const touch = event.changedTouches[0];
    if (!start || !touch) return;
    const dx = touch.clientX - start.x;
    const dy = touch.clientY - start.y;
    if (Math.abs(dx) >= 56 && Math.abs(dx) > Math.abs(dy) * 1.4) {
      shiftMonth(dx < 0 ? 1 : -1);
    }
  };

  // The day as its page, also when it has no note yet: it is written by the first change
  // there, not by opening it.
  const handleOpenJournalDay = useCallback(
    (dateIso: string) => {
      void openJournalDay(dateIso);
    },
    [openJournalDay],
  );

  const handleTriggerCaldavSync = useCallback(async () => {
    if (caldavSyncing) return;
    try {
      const res = await syncCaldavNow();
      if (!res.ok) {
        pushToast({
          id: `cal-sync-err-${Date.now()}`,
          message: res.message || t('calendarSyncFailed'),
          tone: 'danger',
        });
      }
    } catch (err) {
      pushToast({
        id: `cal-sync-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    }
  }, [caldavSyncing, syncCaldavNow, pushToast, t]);

  const caldavConfigured = useMemo(() => {
    if (!isTauriRuntime()) return false;
    return Boolean(
      caldavConfig.enabled &&
        (caldavConfig.calendarUrl ||
          caldavConfig.taskListUrl ||
          caldavConfig.icsFeedUrls.length > 0 ||
          (caldavConfig.extraAccounts ?? []).some((a) => a.enabled && (a.calendarUrl || a.taskListUrl))),
    );
  }, [caldavConfig]);

  const selectedItems = items.filter((item) => item.date === selectedDate);
  const selectedExternalEvents = externalEvents.filter((ev) => ev.date === selectedDate);

  const agendaEntries = useMemo(() => {
    const combined: Array<
      | { source: 'vault'; date: string; time: string; item: MergedCalendarItem }
      | { source: 'external'; date: string; time: string; event: ExternalCalendarEventDto }
    > = [
      ...items.map((item) => ({
        source: 'vault' as const,
        date: item.date,
        time: item.time ?? '',
        item,
      })),
      ...externalEvents.map((event) => ({
        source: 'external' as const,
        date: event.date,
        time: event.allDay ? '' : (event.startTime ?? ''),
        event,
      })),
    ];
    combined.sort((a, b) => a.date.localeCompare(b.date) || a.time.localeCompare(b.time));
    return combined;
  }, [items, externalEvents]);

  const onToday = useMemo(() => {
    if (mode === 'week') return weekDays.includes(today);
    if (mode === 'day') return selectedDate === today;
    const todayParts = parseIsoDateParts(today);
    return (
      selectedDate === today &&
      (!todayParts || (cursor.year === todayParts.year && cursor.month === todayParts.month))
    );
  }, [mode, weekDays, today, selectedDate, cursor.year, cursor.month]);

  const prevLabel =
    mode === 'week'
      ? t('calendarPrevWeek')
      : mode === 'day'
        ? t('calendarPrevDay')
        : t('calendarPrevMonth');
  const nextLabel =
    mode === 'week'
      ? t('calendarNextWeek')
      : mode === 'day'
        ? t('calendarNextDay')
        : t('calendarNextMonth');

  const renderEntryLeadingIcon = (entry: MergedCalendarItem) => {
    if (entry.hasTask) {
      if (entry.done) {
        return <CheckSquare size={15} className="calendar-entry__task-icon calendar-entry__task-icon--done" />;
      }
      if (entry.isOverdue) {
        return <AlertCircle size={15} className="calendar-entry__task-icon calendar-entry__task-icon--overdue" />;
      }
      return <Square size={15} className="calendar-entry__task-icon" />;
    }
    if (entry.hasReminder) {
      return <AlarmClock size={15} className="calendar-day-view__rem-icon" />;
    }
    if (isJournalCalendarItem(entry)) {
      return (
        <BookOpen
          size={15}
          className="calendar-entry__task-icon"
          data-testid="calendar-journal-icon"
          aria-hidden="true"
        />
      );
    }
    return null;
  };

  return (
    <div ref={viewRef} className="view-container view-container--wide" data-testid="calendar-view">
      <div className="view-header calendar-header">
        <div className="calendar-header__nav">
          <h1
            className="view-title calendar-header__title"
            data-testid="calendar-title"
            aria-live="polite"
          >
            {mode === 'week' ? (
              <>
                <span className="voice-meta calendar-header__week-prefix">
                  {t('calendarWeekTitle', { n: weekNumber })} ·{' '}
                </span>
                <span>{weekRangeLabel}</span>
              </>
            ) : mode === 'day' ? (
              formatDayHeading(selectedDate, language, isMobileShell)
            ) : mode === 'agenda' ? (
              `${t('calendarAgenda')} · ${monthHeading}`
            ) : (
              monthHeading
            )}
          </h1>
          <Button
            variant="icon"
            aria-label={prevLabel}
            data-testid="calendar-prev"
            onClick={() => shiftPeriod(-1)}
            icon={<ChevronLeft size={16} />}
          />
          <Button
            variant="icon"
            aria-label={nextLabel}
            data-testid="calendar-next"
            onClick={() => shiftPeriod(1)}
            icon={<ChevronRight size={16} />}
          />
          <Button
            variant="secondary"
            size="sm"
            data-testid="calendar-today-btn"
            aria-current={onToday ? 'date' : undefined}
            className={onToday ? 'calendar-header__today--active' : undefined}
            onClick={jumpToToday}
          >
            {t('calendarToday')}
          </Button>
        </div>

        <div className="calendar-header__tools">
          {caldavConfigured ? (
            <button
              type="button"
              className={`calendar-sync ${caldavLastSyncError ? 'calendar-sync--error' : ''}`.trim()}
              data-testid="calendar-sync-indicator"
              aria-label={t('calendarSyncNow')}
              aria-busy={caldavSyncing}
              title={
                caldavLastSyncError ||
                (caldavConfig.lastSyncedAt
                  ? `${t('calendarSyncNow')} (${caldavConfig.lastSyncedAt})`
                  : t('calendarNeverSynced'))
              }
              onClick={() => void handleTriggerCaldavSync()}
            >
              {caldavSyncing ? (
                <Spinner size={14} />
              ) : caldavLastSyncError ? (
                <AlertCircle size={14} aria-hidden="true" />
              ) : !caldavConfig.lastSyncedAt ? (
                <CloudOff size={14} aria-hidden="true" />
              ) : (
                <RefreshCw size={14} aria-hidden="true" />
              )}
              {!isMobileShell ? (
                <span className="voice-meta calendar-sync__text">
                  {caldavSyncing
                    ? ''
                    : caldavLastSyncError
                      ? t('calendarSyncFailed')
                      : caldavConfig.lastSyncedAt || t('calendarNeverSynced')}
                </span>
              ) : null}
            </button>
          ) : null}

          <div className="calendar-mode-switch">
            <SegmentedControl
              ariaLabel={t('navCalendar')}
              value={mode}
              onChange={setMode}
              block={isMobileShell}
              options={[
                { value: 'month', label: t('calendarMonth') },
                { value: 'week', label: t('calendarWeek') },
                { value: 'day', label: t('calendarDay') },
                { value: 'agenda', label: t('calendarAgenda') },
              ]}
            />
          </div>

          {isMobileShell ? (
            <Button
              variant="icon"
              aria-label={t('calendarAdd')}
              data-testid="calendar-add-btn"
              icon={<Plus size={17} />}
              onClick={handleOpenAddFromHeader}
            />
          ) : (
            <Button
              variant="secondary"
              size="sm"
              data-testid="calendar-add-btn"
              icon={<Plus size={15} />}
              onClick={handleOpenAddFromHeader}
            >
              {t('calendarAdd')}
            </Button>
          )}
        </div>
      </div>

      {mode === 'month' ? (
        <>
          <div
            className="calendar-grid"
            data-testid="calendar-grid"
            onTouchStart={handleGridTouchStart}
            onTouchEnd={handleGridTouchEnd}
          >
            <div className="calendar-weekday" />
            {weekdayShortLabels.map((dayName) => (
              <div key={dayName} className="calendar-weekday">
                {dayName}
              </div>
            ))}
            {weeks.map((week) => (
              <div key={`${week.isoYear}-W${week.weekNumber}`} style={{ display: 'contents' }}>
                <div className="calendar-weeknum voice-meta">{week.weekNumber}</div>
                {week.days.map((cell) => {
                  const dayItems = items.filter((it) => it.date === cell.date);
                  const dayExternal = externalEvents.filter((ev) => ev.date === cell.date);
                  const combinedPills: Array<{
                    id: string;
                    title: string;
                    tooltip: string;
                    className: string;
                    reminderBadge?: string;
                    calColor?: string;
                    testId?: string;
                  }> = [
                    ...dayItems.map((entry) => {
                      const isTaskWithReminder = entry.hasTask && entry.hasReminder;
                      const pillModifier = entry.isOverdue
                        ? 'calendar-pill--overdue'
                        : isTaskWithReminder
                          ? 'calendar-pill--task-reminder'
                          : entry.hasReminder
                            ? 'calendar-pill--alarm'
                            : '';
                      return {
                        id: entry.id,
                        title: entry.title,
                        tooltip: entry.time ? `${entry.title} · ${entry.time}` : entry.title,
                        className: `calendar-pill ${pillModifier}`.trim(),
                        reminderBadge: isTaskWithReminder ? entry.reminderTime ?? entry.time : undefined,
                        testId: isTaskWithReminder ? 'calendar-merged-pill' : undefined,
                      };
                    }),
                    ...dayExternal.map((ev) => ({
                      id: `ext-${ev.id}`,
                      title: ev.title,
                      tooltip: `${ev.calendarName ? `[${ev.calendarName}] ` : ''}${ev.startTime ? `${ev.startTime} ` : ''}${ev.title}`,
                      className: 'calendar-pill calendar-pill--external',
                      calColor: safeCalendarColor(ev.color),
                      testId: 'calendar-external-pill',
                    })),
                  ];
                  const isToday = cell.date === today;
                  const isSelected = cell.date === selectedDate;
                  return (
                    <button
                      key={cell.date}
                      type="button"
                      className={`calendar-cell ${isSelected ? 'calendar-cell--selected' : ''} ${!cell.inMonth ? 'calendar-cell--outside' : ''}`.trim()}
                      data-date={cell.date}
                      onClick={() => setSelectedDate(cell.date)}
                      onDoubleClick={() => {
                        setSelectedDate(cell.date);
                        setMode('day');
                      }}
                    >
                      <span
                        className={`calendar-cell__num ${isToday ? 'calendar-cell__num--today' : ''}`.trim()}
                      >
                        {cell.day}
                      </span>
                      {combinedPills.length > 0 ? (
                        <span className="calendar-cell__dots" aria-hidden="true">
                          {combinedPills.slice(0, 3).map((pill) => {
                            const dotKind = pill.className.includes('--overdue')
                              ? 'overdue'
                              : pill.className.includes('--alarm') ||
                                  pill.className.includes('--task-reminder')
                                ? 'reminder'
                                : pill.className.includes('--external')
                                  ? 'external'
                                  : 'task';
                            return (
                              <span
                                key={`dot-${pill.id}`}
                                className={`calendar-dot calendar-dot--${dotKind}`}
                              />
                            );
                          })}
                        </span>
                      ) : null}
                      {combinedPills.slice(0, 2).map((pill) => (
                        <span
                          key={pill.id}
                          className={pill.className}
                          title={pill.tooltip}
                          data-testid={pill.testId}
                        >
                          <span className="calendar-pill__inner">
                            {pill.calColor ? (
                              <span
                                className="calendar-caldot calendar-caldot--xs"
                                style={{ '--cal-color': pill.calColor } as CSSProperties}
                                aria-hidden="true"
                              />
                            ) : null}
                            {pill.reminderBadge ? (
                              <span className="calendar-pill__badge">
                                <AlarmClock size={10} aria-hidden="true" />
                                {pill.reminderBadge}
                              </span>
                            ) : null}
                            {markdownToPreviewText(pill.title)}
                          </span>
                        </span>
                      ))}
                      {combinedPills.length > 2 ? (
                        <span className="calendar-cell__more voice-meta">
                          {t('calendarMore', { count: combinedPills.length - 2 })}
                        </span>
                      ) : null}
                    </button>
                  );
                })}
              </div>
            ))}
          </div>

          <section
            className="calendar-day-panel"
            aria-label={selectedDateHeading}
            data-testid="calendar-day-panel"
          >
            <div className="calendar-day-panel__head">
              <span className="calendar-day-panel__title" data-testid="calendar-day-heading">
                {selectedDateHeading}
              </span>
              <span className="voice-meta calendar-day-panel__iso">{selectedDate}</span>
            </div>
            {selectedItems.length === 0 && selectedExternalEvents.length === 0 ? (
              <EmptyState message={t('calendarDayEmpty')} />
            ) : (
              <div className="sheet-list">
                {selectedItems.map((entry) => {
                  const isMerged = entry.hasTask && entry.hasReminder;
                  return (
                    <button
                      key={entry.id}
                      type="button"
                      className="sheet-row sheet-row--interactive"
                      data-testid={isMerged ? 'calendar-merged-entry' : 'calendar-day-entry'}
                      title={entry.time ? `${entry.title} · ${entry.time}` : entry.title}
                      onClick={() => {
                        if (entry.pageId) void openPage(entry.pageId);
                      }}
                    >
                      <span className="calendar-day-view__row-lead">
                        {renderEntryLeadingIcon(entry)}
                        <span className={entry.done ? 'task-row__text--done' : undefined}>
                          {markdownToPreviewText(entry.title)}
                        </span>
                      </span>
                      <span className="calendar-entry__badges">
                        {isMerged ? (
                          <Chip kind={entry.isOverdue ? 'overdue' : entry.done ? 'done' : 'due'}>
                            {t('calendarKindTaskReminder')}
                          </Chip>
                        ) : null}
                        {entry.hasReminder ? (
                          <Chip kind="reminder" icon={<AlarmClock size={12} />}>
                            <span className="voice-meta">
                              {entry.reminderTime ?? entry.time ?? t('addReminder')}
                            </span>
                          </Chip>
                        ) : isJournalCalendarItem(entry) ? (
                          <Chip kind="neutral" data-testid="calendar-journal-badge">
                            {t('navJournal')}
                          </Chip>
                        ) : entry.time ? (
                          <Chip kind={entry.isOverdue ? 'overdue' : 'due'}>
                            <span className="voice-meta">{entry.time}</span>
                          </Chip>
                        ) : null}
                      </span>
                    </button>
                  );
                })}
                {selectedExternalEvents.map((ev) => {
                  const timeLabel = ev.allDay
                    ? t('calendarAllDay')
                    : ev.startTime && ev.endTime
                      ? `${ev.startTime}–${ev.endTime}`
                      : (ev.startTime ?? t('calendarAllDay'));
                  const c = safeCalendarColor(ev.color);
                  return (
                    <button
                      key={ev.id}
                      type="button"
                      className="sheet-row sheet-row--interactive calendar-external-row"
                      data-testid="calendar-external-event"
                      aria-expanded={activeEvent?.id === ev.id}
                      onClick={() => setActiveEvent(ev)}
                    >
                      <span className="calendar-day-view__row-lead">
                        <span
                          className="calendar-caldot"
                          style={c ? ({ '--cal-color': c } as CSSProperties) : undefined}
                          aria-hidden="true"
                        />
                        <span className="calendar-external-meta">
                          <span className={ev.myStatus === 'declined' ? 'task-row__text--done' : undefined}>
                            {ev.title}
                          </span>
                          {ev.location ? (
                            <span className="calendar-external-details">{ev.location}</span>
                          ) : null}
                        </span>
                      </span>
                      <span className="calendar-external-chips">
                        {ev.calendarName ? <Chip kind="neutral">{ev.calendarName}</Chip> : null}
                        <Chip kind="scheduled">
                          <span className="voice-meta">{timeLabel}</span>
                        </Chip>
                      </span>
                    </button>
                  );
                })}
              </div>
            )}
          </section>
        </>
      ) : mode === 'week' ? (
        <CalendarWeekGrid
          weekDays={weekDays}
          today={today}
          selectedDate={selectedDate}
          items={items}
          externalEvents={externalEvents}
          weekdayShortLabels={weekdayShortLabels}
          isMobileShell={isMobileShell}
          activeEventId={activeEvent?.id ?? null}
          onSelectDate={setSelectedDate}
          onOpenDayView={(dayIso) => {
            setSelectedDate(dayIso);
            setMode('day');
          }}
          onOpenPage={(pageId) => void openPage(pageId)}
          onSelectEvent={setActiveEvent}
          onCreateAtSlot={(dateIso, startTime, allDay) =>
            setAddInitial({
              date: dateIso,
              startTime,
              allDay,
              defaultKind: allDay ? 'vault' : 'event',
            })
          }
          onSwipePeriod={shiftDays}
        />
      ) : mode === 'day' ? (
        <CalendarDayView
          date={selectedDate || today}
          today={today}
          items={items}
          externalEvents={externalEvents}
          isMobileShell={isMobileShell}
          activeEventId={activeEvent?.id ?? null}
          onOpenPage={(pageId) => void openPage(pageId)}
          onOpenJournalDay={handleOpenJournalDay}
          onToggleTask={(taskId) => void toggleTask(taskId)}
          onSelectEvent={setActiveEvent}
          onCreateAtSlot={(dateIso, startTime, allDay) =>
            setAddInitial({
              date: dateIso,
              startTime,
              allDay,
              defaultKind: allDay ? 'vault' : 'event',
            })
          }
          onSwipeDay={shiftDays}
        />
      ) : (
        <div className="sheet-list" data-testid="calendar-agenda-list">
          {agendaEntries.length === 0 ? (
            <EmptyState message={t('calendarDayEmpty')} />
          ) : (
            agendaEntries.map((row) =>
              row.source === 'vault' ? (
                <button
                  key={row.item.id}
                  type="button"
                  className="sheet-row sheet-row--interactive"
                  data-testid={
                    row.item.hasTask && row.item.hasReminder
                      ? 'calendar-merged-agenda-entry'
                      : 'calendar-agenda-entry'
                  }
                  onClick={() => {
                    if (row.item.pageId) void openPage(row.item.pageId);
                  }}
                >
                  <span className="calendar-day-view__row-lead">
                    {renderEntryLeadingIcon(row.item)}
                    <span className="voice-meta calendar-agenda__date">
                      {row.item.date} {row.item.time ?? ''}
                    </span>
                    <span>{markdownToPreviewText(row.item.title)}</span>
                  </span>
                  <span className="calendar-entry__badges">
                    {row.item.hasTask && row.item.hasReminder ? (
                      <Chip kind="reminder" icon={<AlarmClock size={12} />}>
                        <span className="voice-meta">
                          {row.item.reminderTime ?? row.item.time ?? t('calendarKindTaskReminder')}
                        </span>
                      </Chip>
                    ) : isJournalCalendarItem(row.item) ? (
                      <Chip kind="neutral" data-testid="calendar-journal-badge">
                        {t('navJournal')}
                      </Chip>
                    ) : (
                      <Chip
                        kind={
                          row.item.isOverdue
                            ? 'overdue'
                            : row.item.hasReminder
                              ? 'reminder'
                              : 'due'
                        }
                      >
                        {row.item.kind === 'overdue'
                          ? t('tasksSectionOverdue')
                          : row.item.kind === 'reminder'
                            ? t('calendarVaultKindReminder')
                            : row.item.kind === 'task'
                              ? t('calendarVaultKindTask')
                              : t('calendarAddKindEvent')}
                      </Chip>
                    )}
                  </span>
                </button>
              ) : (
                <button
                  key={`agenda-${row.event.id}`}
                  type="button"
                  className="sheet-row sheet-row--interactive calendar-external-row"
                  data-testid="calendar-external-event"
                  aria-expanded={activeEvent?.id === row.event.id}
                  onClick={() => setActiveEvent(row.event)}
                >
                  <span className="calendar-day-view__row-lead">
                    <span
                      className="calendar-caldot"
                      style={
                        safeCalendarColor(row.event.color)
                          ? ({ '--cal-color': safeCalendarColor(row.event.color) } as CSSProperties)
                          : undefined
                      }
                      aria-hidden="true"
                    />
                    <span className="voice-meta calendar-agenda__date">
                      {row.event.date}{' '}
                      {row.event.allDay ? t('calendarAllDay') : (row.event.startTime ?? '')}
                    </span>
                    <span>{row.event.title}</span>
                  </span>
                  <Chip kind="scheduled">
                    {row.event.calendarName || t('calendarExternalBadge')}
                  </Chip>
                </button>
              ),
            )
          )}
        </div>
      )}

      <CalendarEventDialog event={activeEvent} onClose={() => setActiveEvent(null)} />
      <CalendarAddDialog
        initial={addInitial}
        onClose={() => setAddInitial(null)}
        onCreated={({ date }) => {
          setSelectedDate(date);
        }}
      />
    </div>
  );
}
