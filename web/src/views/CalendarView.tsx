import {
  AlarmClock,
  AlertCircle,
  BookOpen,
  CheckSquare,
  ChevronLeft,
  ChevronRight,
  CloudOff,
  Pencil,
  Plus,
  RefreshCw,
  Square,
  SquareArrowOutUpRight,
  Trash2,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
  type TouchEvent,
} from 'react';
import {
  Button,
  Chip,
  EmptyState,
  Menu,
  SegmentedControl,
  Spinner,
  type MenuItemEntry,
} from '@/components';
import { caldavSyncResultText } from '@/i18n/caldavSyncText';
import { useI18n } from '@/i18n/useI18n';
import { type LatestTicket, useLatestWins } from '@/utils/latestWins';
import {
  isTauriRuntime,
  normalizeRpcError,
  type CalendarViewMode,
  type ExternalCalendarEventDto,
} from '@/rpc';
import { useItemContextMenu } from '@/shell/itemContextMenu';
import { markdownToPreviewText } from '@/shell/plainText';
import { useViewport } from '@/shell/useViewport';
import { useAppStore } from '@/store/appStore';
import { findDropTargetAtPoint, usePointerDrag } from '@/utils/pointerDnd';
import { PointerDragGhost } from '@/utils/PointerDragGhost';
import { CalendarAddDialog, type CalendarAddInitial } from './CalendarAddDialog';
import { CalendarDayView } from './CalendarDayView';
import {
  CalendarEventDialog,
  isCalendarEventWritable,
  type CalendarEventDialogMode,
} from './CalendarEventDialog';
import { CalendarWeekGrid } from './CalendarWeekGrid';
import {
  isCalendarItemReschedulable,
  rescheduleCalendarItemViaRpc,
  undoCalendarRescheduleViaRpc,
  type CalendarRescheduleUndoAction,
} from './calendarReschedule';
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
import '@/styles/views/CalendarView.css';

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

const ISO_DATE_IN_TEXT_RE = /\d{4}-\d{2}-\d{2}(?: \d{2}:\d{2})?/g;

/**
 * A cell's narrow pill wraps its text anywhere; a date in it (`2026-12-12`, `2026-12-12 09:00`)
 * stays on one line instead of breaking after `2026-`.
 */
function keepDatesWhole(text: string): ReactNode {
  const parts: ReactNode[] = [];
  let last = 0;
  for (const m of text.matchAll(ISO_DATE_IN_TEXT_RE)) {
    const at = m.index ?? 0;
    if (at > last) parts.push(text.slice(last, at));
    parts.push(
      <span
        key={`d-${at}`}
        className="calendar-pill__date"
        data-testid="calendar-pill-date"
        style={{ whiteSpace: 'nowrap', display: 'inline-block' }}
      >
        {m[0]}
      </span>,
    );
    last = at + m[0].length;
  }
  if (parts.length === 0) return text;
  if (last < text.length) parts.push(text.slice(last));
  return parts;
}

export function CalendarView() {
  const { t, language } = useI18n();
  const viewport = useViewport();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const client = useAppStore((s) => s.client);
  const rawItems = useAppStore((s) => s.calendarItems);
  const externalEvents = useAppStore((s) => s.externalCalendarEvents);
  const today = useAppStore((s) => s.calendarToday);
  const selectedDate = useAppStore((s) => s.selectedCalendarDate);
  const setSelectedDate = useAppStore((s) => s.setSelectedCalendarDate);
  const loadCalendar = useAppStore((s) => s.loadCalendar);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const taskSections = useAppStore((s) => s.taskSections);
  const caldavConfig = useAppStore((s) => s.caldavConfig);
  const caldavSyncing = useAppStore((s) => s.caldavSyncing);
  const caldavLastSyncError = useAppStore((s) => s.caldavLastSyncError);
  const syncCaldavNow = useAppStore((s) => s.syncCaldavNow);
  const openPage = useAppStore((s) => s.openPage);
  const openJournalDay = useAppStore((s) => s.openJournalDay);
  const openPeriodicNote = useAppStore((s) => s.openPeriodicNote);
  const toggleTask = useAppStore((s) => s.toggleTask);
  const updateTask = useAppStore((s) => s.updateTask);
  const pushToast = useAppStore((s) => s.pushToast);
  const dismissToast = useAppStore((s) => s.dismissToast);

  const [mode, setModeState] = useState<CalendarViewMode>(() => readStoredCalendarMode());
  const [cursor, setCursor] = useState<{ year: number; month: number }>(() =>
    initialCursorFromIso(selectedDate || today),
  );
  const [activeEvent, setActiveEvent] = useState<ExternalCalendarEventDto | null>(null);
  const [activeEventMode, setActiveEventMode] = useState<CalendarEventDialogMode>('inspect');
  const openEvent = useCallback(
    (ev: ExternalCalendarEventDto, dialogMode: CalendarEventDialogMode = 'inspect') => {
      setActiveEventMode(dialogMode);
      setActiveEvent(ev);
    },
    [],
  );
  // Only an event the user can change has actions beyond opening it: the others get no menu.
  const eventMenu = useItemContextMenu<ExternalCalendarEventDto>(isCalendarEventWritable);
  const [addInitial, setAddInitial] = useState<CalendarAddInitial | null>(null);
  const [dndLiveMsg, setDndLiveMsg] = useState('');
  const [isMobileShell, setIsMobileShell] = useState<boolean>(
    () =>
      typeof document !== 'undefined' &&
      document.documentElement.getAttribute('data-mobile-shell') === 'true',
  );
  const swipeStartRef = useRef<{ x: number; y: number } | null>(null);
  const viewRef = useRef<HTMLDivElement | null>(null);
  const prevTodayRef = useRef<string>(today);
  const rescheduleUndoStackRef = useRef<CalendarRescheduleUndoAction[]>([]);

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
      // The day view's neighbours too, so a swipe to the next day already has its items.
      return selectedDate
        ? { start: addDaysIso(selectedDate, -7), end: addDaysIso(selectedDate, 7) }
        : { start: selectedDate, end: selectedDate };
    }
    const firstCell = weeks[0]?.days[0]?.date;
    const lastWeek = weeks[weeks.length - 1];
    const lastCell = lastWeek?.days[lastWeek.days.length - 1]?.date;
    return {
      start: firstCell ?? `${cursor.year}-${pad2(cursor.month + 1)}-01`,
      end: lastCell ?? `${cursor.year}-${pad2(cursor.month + 1)}-28`,
    };
  }, [mode, weekDays, selectedDate, weeks, cursor.year, cursor.month]);

  // The one place the calendar is loaded: each change of the range shown asks once. Answers can
  // land out of order (the store writes whatever arrives); when an older request finishes after
  // the newest one already did, its range overwrote the shown one, so the shown range is asked
  // for again.
  const rangeLoads = useLatestWins({ keepAfterUnmount: true });
  const doneTicketRef = useRef<LatestTicket | null>(null);
  const shownRangeRef = useRef({ start: '', end: '', mode });
  useEffect(() => {
    if (!vaultPath || !activeRange.start || !activeRange.end) return;
    shownRangeRef.current = { start: activeRange.start, end: activeRange.end, mode };
    const request = () => {
      const ticket = rangeLoads.begin();
      const range = shownRangeRef.current;
      void loadCalendar(range.start, range.end, range.mode)
        .catch(() => undefined)
        .then(() => {
          if (ticket.isCurrent()) {
            doneTicketRef.current = ticket;
          } else if (doneTicketRef.current?.isCurrent()) {
            request();
          }
        });
    };
    request();
  }, [vaultPath, activeRange.start, activeRange.end, mode, loadCalendar, rangeLoads]);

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
      const todayParts = parseIsoDateParts(today);
      const nextSelected =
        todayParts && todayParts.year === year && todayParts.month === month
          ? today
          : `${year}-${pad2(month + 1)}-01`;
      // The range effect loads the new month; choosing a day inside it keeps the day panel
      // in step with the loaded range (today when returning to today's month, else the 1st).
      setCursor({ year, month });
      setSelectedDate(nextSelected);
    },
    [cursor.year, cursor.month, today, setSelectedDate],
  );

  const shiftDays = useCallback(
    (deltaDays: number) => {
      const nextIso = addDaysIso(selectedDate || today, deltaDays);
      setSelectedDate(nextIso);
      const parts = parseIsoDateParts(nextIso);
      if (parts) {
        setCursor({ year: parts.year, month: parts.month });
      }
    },
    [selectedDate, today, setSelectedDate],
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
  }, [today, setSelectedDate]);

  const handleOpenAddFromHeader = useCallback(() => {
    setAddInitial({
      date: selectedDate || today || localDateToIso(new Date()),
      startTime: nextWholeHourTime(),
      allDay: false,
    });
  }, [selectedDate, today]);

  const reloadShownCalendar = useCallback(async () => {
    const range = shownRangeRef.current;
    if (range.start && range.end) {
      await loadCalendar(range.start, range.end, range.mode);
    }
  }, [loadCalendar]);

  const handleUndoReschedule = useCallback(
    async (onlyAction?: CalendarRescheduleUndoAction) => {
      if (!client) return;
      const stack = rescheduleUndoStackRef.current;
      let action: CalendarRescheduleUndoAction | undefined;
      if (onlyAction) {
        if (onlyAction.undone) return;
        action = onlyAction;
        const idx = stack.indexOf(onlyAction);
        if (idx >= 0) stack.splice(idx, 1);
      } else {
        while (stack.length > 0) {
          const candidate = stack.pop();
          if (candidate && !candidate.undone) {
            action = candidate;
            break;
          }
        }
      }
      if (!action) return;
      action.undone = true;
      try {
        await undoCalendarRescheduleViaRpc({ client, updateTask }, action);
        if (action.kind === 'block-reminder' || action.startBlock) {
          await refreshCoreData();
        }
        await reloadShownCalendar();
        setDndLiveMsg(
          t('calendarRescheduleUndone', { title: action.title, date: action.fromDate }),
        );
      } catch (err) {
        action.undone = false;
        pushToast({
          id: `cal-undo-err-${Date.now()}`,
          message: normalizeRpcError(err).message || t('calendarRescheduleFailed'),
          tone: 'danger',
        });
      }
    },
    [client, pushToast, refreshCoreData, reloadShownCalendar, t, updateTask],
  );

  const handleRescheduleItem = useCallback(
    async (item: MergedCalendarItem, targetDate: string) => {
      if (!client || !targetDate || targetDate === item.date) return;
      try {
        const undoAction = await rescheduleCalendarItemViaRpc(
          { client, updateTask, taskSections },
          item,
          targetDate,
        );
        if (!undoAction) return;
        if (undoAction.kind === 'block-reminder' || undoAction.startBlock) {
          await refreshCoreData();
        }
        await reloadShownCalendar();
        rescheduleUndoStackRef.current.push(undoAction);
        if (rescheduleUndoStackRef.current.length > 50) {
          rescheduleUndoStackRef.current.shift();
        }
        const message = t('calendarRescheduled', {
          title: undoAction.title,
          date: targetDate,
        });
        setDndLiveMsg(message);
        const toastId = `cal-reschedule-${Date.now()}`;
        pushToast({
          id: toastId,
          message,
          actionLabel: t('baseGridUndo'),
          onAction: () => {
            dismissToast(toastId);
            void handleUndoReschedule(undoAction);
          },
        });
      } catch (err) {
        pushToast({
          id: `cal-reschedule-err-${Date.now()}`,
          message: normalizeRpcError(err).message || t('calendarRescheduleFailed'),
          tone: 'danger',
        });
      }
    },
    [
      client,
      dismissToast,
      handleUndoReschedule,
      pushToast,
      refreshCoreData,
      reloadShownCalendar,
      t,
      taskSections,
      updateTask,
    ],
  );

  const monthDnd = usePointerDrag<MergedCalendarItem, string>({
    disabled: mode !== 'month' || !client,
    resolveDropTarget: (x, y) =>
      findDropTargetAtPoint(
        x,
        y,
        '[data-dnd-cal-day]',
        (el) => el.dataset.dndCalDay ?? null,
        viewRef.current,
      ),
    onDragStart: () => {
      swipeStartRef.current = null;
    },
    onDrop: (item, targetDate) => {
      if (targetDate !== item.date) {
        void handleRescheduleItem(item, targetDate);
      }
    },
    onCancel: () => {
      setDndLiveMsg(t('calendarRescheduleCancelled'));
    },
  });

  // Keyboard shortcuts when Calendar is active and focus is outside inputs/modals.
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (activeEvent || addInitial) return;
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
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'z') {
        if (rescheduleUndoStackRef.current.length > 0) {
          e.preventDefault();
          void handleUndoReschedule();
        }
        return;
      }
      if (e.metaKey || e.ctrlKey || e.altKey) return;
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
  }, [
    activeEvent,
    addInitial,
    setMode,
    jumpToToday,
    handleOpenAddFromHeader,
    shiftPeriod,
    handleUndoReschedule,
  ]);

  const handleGridTouchStart = (event: TouchEvent<HTMLDivElement>) => {
    if (monthDnd.isDragging) {
      swipeStartRef.current = null;
      return;
    }
    const touch = event.touches[0];
    if (!touch) return;
    swipeStartRef.current = { x: touch.clientX, y: touch.clientY };
  };

  const handleGridTouchEnd = (event: TouchEvent<HTMLDivElement>) => {
    const start = swipeStartRef.current;
    swipeStartRef.current = null;
    if (monthDnd.isDragging) return;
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
          message: caldavSyncResultText(res, language),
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
  }, [caldavSyncing, syncCaldavNow, pushToast, t, language]);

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

  const menuEvent = eventMenu.menuState?.payload ?? null;
  const eventMenuEntries: MenuItemEntry[] = menuEvent
    ? [
        {
          id: 'open',
          label: t('ctxOpen'),
          icon: <SquareArrowOutUpRight size={15} />,
          run: () => openEvent(menuEvent),
        },
        {
          id: 'edit',
          label: t('calendarEventEdit'),
          icon: <Pencil size={15} />,
          run: () => openEvent(menuEvent, 'edit'),
        },
        {
          // Opens the event's own confirmation (with its scope for a series): nothing is deleted here.
          id: 'delete',
          label: t('calendarEventDelete'),
          icon: <Trash2 size={15} />,
          danger: true,
          run: () => openEvent(menuEvent, 'confirm-delete'),
        },
      ]
    : [];

  return (
    <div ref={viewRef} className="view-container view-container--wide" data-testid="calendar-view">
      <div className="rbv-sr-only" aria-live="polite" data-testid="calendar-dnd-live">
        {dndLiveMsg}
      </div>
      <div className="view-header calendar-header">
        <div className="calendar-header__nav">
          <h1
            className="view-title calendar-header__title"
            data-testid="calendar-title"
            aria-live="polite"
          >
            {mode === 'week' ? (
              <>
                <button
                  type="button"
                  className="calendar-header__period-btn voice-meta calendar-header__week-prefix"
                  data-testid="calendar-week-note-btn"
                  title={t('lifecyclePeriodicThisWeek')}
                  onClick={() => void openPeriodicNote('weekly', selectedDate)}
                >
                  {t('calendarWeekTitle', { n: weekNumber })}
                </button>
                <span className="voice-meta calendar-header__week-prefix"> · </span>
                <span>{weekRangeLabel}</span>
              </>
            ) : mode === 'day' ? (
              formatDayHeading(selectedDate, language, isMobileShell)
            ) : mode === 'agenda' ? (
              <>
                <span>{t('calendarAgenda')} · </span>
                <button
                  type="button"
                  className="calendar-header__period-btn"
                  data-testid="calendar-month-note-btn"
                  title={t('lifecyclePeriodicThisMonth')}
                  onClick={() =>
                    void openPeriodicNote('monthly', `${cursor.year}-${pad2(cursor.month + 1)}-01`)
                  }
                >
                  {monthHeading}
                </button>
              </>
            ) : (
              <button
                type="button"
                className="calendar-header__period-btn"
                data-testid="calendar-month-note-btn"
                title={t('lifecyclePeriodicThisMonth')}
                onClick={() =>
                  void openPeriodicNote('monthly', `${cursor.year}-${pad2(cursor.month + 1)}-01`)
                }
              >
                {monthHeading}
              </button>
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
          {isMobileShell && caldavConfigured ? (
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
            </button>
          ) : null}
          {isMobileShell ? (
            <Button
              variant="icon"
              aria-label={t('calendarAdd')}
              data-testid="calendar-add-btn"
              className="calendar-header__add-btn"
              icon={<Plus size={17} />}
              onClick={handleOpenAddFromHeader}
            />
          ) : null}
        </div>

        <div className="calendar-header__tools">
          {!isMobileShell && caldavConfigured ? (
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
              <span className="voice-meta calendar-sync__text">
                {caldavSyncing
                  ? ''
                  : caldavLastSyncError
                    ? t('calendarSyncFailed')
                    : caldavConfig.lastSyncedAt || t('calendarNeverSynced')}
              </span>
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

          {!isMobileShell ? (
            <Button
              variant="secondary"
              size="sm"
              data-testid="calendar-add-btn"
              className="calendar-header__add-btn"
              icon={<Plus size={15} />}
              onClick={handleOpenAddFromHeader}
            >
              {t('calendarAdd')}
            </Button>
          ) : null}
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
                <button
                  type="button"
                  className="calendar-weeknum voice-meta"
                  data-testid={`calendar-weeknum-${week.weekNumber}`}
                  title={t('lifecyclePeriodicThisWeek')}
                  aria-label={`${t('calendarWeekTitle', { n: week.weekNumber })} — ${t('lifecyclePeriodicThisWeek')}`}
                  onClick={() =>
                    void openPeriodicNote('weekly', week.days[3]?.date ?? week.days[0]?.date)
                  }
                >
                  {week.weekNumber}
                </button>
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
                    vaultItem?: MergedCalendarItem;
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
                      const previewTitle = markdownToPreviewText(entry.title);
                      return {
                        id: entry.id,
                        title: previewTitle,
                        tooltip: entry.time ? `${previewTitle} · ${entry.time}` : previewTitle,
                        className: `calendar-pill ${pillModifier}`.trim(),
                        reminderBadge: isTaskWithReminder ? entry.reminderTime ?? entry.time : undefined,
                        testId: isTaskWithReminder ? 'calendar-merged-pill' : undefined,
                        vaultItem: entry,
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
                  const isDropTarget =
                    monthDnd.isDragging &&
                    monthDnd.overTarget === cell.date &&
                    monthDnd.activeDrag?.item.date !== cell.date;
                  return (
                    <button
                      key={cell.date}
                      type="button"
                      className={`calendar-cell ${isSelected ? 'calendar-cell--selected' : ''} ${!cell.inMonth ? 'calendar-cell--outside' : ''}`.trim()}
                      data-date={cell.date}
                      data-dnd-cal-day={cell.date}
                      data-drop-target={isDropTarget ? 'true' : 'false'}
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
                      {combinedPills.slice(0, 2).map((pill) => {
                        const draggableItem =
                          pill.vaultItem && isCalendarItemReschedulable(pill.vaultItem)
                            ? pill.vaultItem
                            : null;
                        const isDraggingPill =
                          Boolean(draggableItem) && monthDnd.activeDrag?.item.id === draggableItem!.id;
                        return (
                          <span
                            key={pill.id}
                            className={pill.className}
                            title={pill.tooltip}
                            data-testid={pill.testId}
                            data-dnd-draggable={draggableItem ? 'true' : undefined}
                            data-dragging={draggableItem ? (isDraggingPill ? 'true' : 'false') : undefined}
                            onPointerDown={
                              draggableItem
                                ? (e) =>
                                    monthDnd.startPointerDrag(e, draggableItem, {
                                      label: pill.title,
                                      meta: draggableItem.reminderTime ?? draggableItem.time,
                                    })
                                : undefined
                            }
                          >
                            <span className="calendar-pill__inner">
                              {pill.calColor ? (
                                <span
                                  className="calendar-caldot calendar-caldot--xs"
                                  style={{ '--cal-color': pill.calColor } as CSSProperties}
                                  aria-hidden="true"
                                />
                              ) : null}
                              {pill.reminderBadge && viewport.mode === 'desktop' ? (
                                <span className="calendar-pill__badge">
                                  <AlarmClock size={10} aria-hidden="true" />
                                  {pill.reminderBadge}
                                </span>
                              ) : null}
                              {keepDatesWhole(pill.title)}
                            </span>
                          </span>
                        );
                      })}
                      {combinedPills.length > 2 ? (
                        <span className="calendar-cell__more">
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
                  const canDragEntry = isCalendarItemReschedulable(entry);
                  const isDraggingRow = canDragEntry && monthDnd.activeDrag?.item.id === entry.id;
                  const previewTitle = markdownToPreviewText(entry.title);
                  return (
                    <button
                      key={entry.id}
                      type="button"
                      className="sheet-row sheet-row--interactive"
                      data-testid={isMerged ? 'calendar-merged-entry' : 'calendar-day-entry'}
                      data-dnd-draggable={canDragEntry ? 'true' : undefined}
                      data-dragging={canDragEntry ? (isDraggingRow ? 'true' : 'false') : undefined}
                      title={entry.time ? `${entry.title} · ${entry.time}` : entry.title}
                      onPointerDown={
                        canDragEntry
                          ? (e) =>
                              monthDnd.startPointerDrag(e, entry, {
                                label: previewTitle,
                                meta: entry.reminderTime ?? entry.time,
                              })
                          : undefined
                      }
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
                      onClick={() => openEvent(ev)}
                      {...eventMenu.bind(ev)}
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
          <PointerDragGhost drag={monthDnd.activeDrag} targetHint={monthDnd.overTarget} />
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
          onSelectEvent={openEvent}
          bindEventMenu={eventMenu.bind}
          onCreateAtSlot={(dateIso, startTime, allDay) =>
            setAddInitial({
              date: dateIso,
              startTime,
              allDay,
              defaultKind: allDay ? 'vault' : 'event',
            })
          }
          onSwipePeriod={shiftDays}
          onRescheduleItem={handleRescheduleItem}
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
          onToggleTask={(taskId) => {
            void toggleTask(taskId).catch((err) => {
              pushToast({
                id: `calendar-toggle-task-err-${Date.now()}`,
                message: normalizeRpcError(err).message,
                tone: 'danger',
              });
            });
          }}
          onSelectEvent={openEvent}
          bindEventMenu={eventMenu.bind}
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
                  <span className="calendar-day-view__row-lead calendar-agenda__lead">
                    {renderEntryLeadingIcon(row.item)}
                    <span className="voice-meta calendar-agenda__date">
                      {row.item.date} {row.item.time ?? ''}
                    </span>
                    <span className="calendar-agenda__title">
                      {markdownToPreviewText(row.item.title)}
                    </span>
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
                  onClick={() => openEvent(row.event)}
                  {...eventMenu.bind(row.event)}
                >
                  <span className="calendar-day-view__row-lead calendar-agenda__lead">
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
                    <span className="calendar-agenda__title">{row.event.title}</span>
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

      <CalendarEventDialog
        event={activeEvent}
        initialMode={activeEventMode}
        onClose={() => setActiveEvent(null)}
      />
      <Menu
        open={eventMenu.menuState !== null}
        onClose={eventMenu.close}
        anchor={eventMenu.menuState ? { x: eventMenu.menuState.x, y: eventMenu.menuState.y } : null}
        returnFocusTo={eventMenu.menuState?.returnFocusTo ?? null}
        closeOnWindowChange
        aria-label={t('ctxCalendarEventMenuAria', {
          title: eventMenu.menuState?.payload.title ?? '',
        })}
        entries={eventMenuEntries}
        itemTestIdPrefix="calendar-ctx-"
        testId="calendar-event-context-menu"
        qaName="calendar-event-context-menu"
      />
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
