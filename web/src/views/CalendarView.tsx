import {
  AlarmClock,
  AlertCircle,
  Calendar,
  CheckSquare,
  ChevronLeft,
  ChevronRight,
  Square,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type TouchEvent } from 'react';
import { Button, Chip, EmptyState, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime, type CalendarItem } from '@/rpc';
import { useAppStore } from '@/store/appStore';

const WEEKDAYS_PL = ['Pn', 'Wt', 'Śr', 'Cz', 'Pt', 'So', 'Nd'];

export interface MergedCalendarItem extends CalendarItem {
  hasTask: boolean;
  hasReminder: boolean;
  isOverdue: boolean;
  isAlarm: boolean;
  reminderTime?: string;
  mergedIds: string[];
}

function normalizeCalendarTitle(title: string): string {
  return title
    .replace(/^(?:[-*+]\s+)?(?:\[[ xX]\]|[☐☑])\s*/u, '')
    .replace(/\s*(?:📅|⏰!?)[^\n]*/gu, '')
    .replace(/\s+/g, ' ')
    .trim()
    .toLowerCase();
}

function isTaskLike(kind: CalendarItem['kind']): boolean {
  return kind === 'task' || kind === 'overdue';
}

function isReminderLike(kind: CalendarItem['kind']): boolean {
  return kind === 'reminder' || kind === 'alarm';
}

/**
 * Deduplicates same-day entries where a single task/block appears both as a task (or overdue)
 * and as a matching reminder/alarm on the same date (UX Benchmark Round 8 Gap #2).
 */
export function deduplicateCalendarItems(items: CalendarItem[]): MergedCalendarItem[] {
  const result: MergedCalendarItem[] = [];

  for (const item of items) {
    const normTitle = normalizeCalendarTitle(item.title);
    const taskKind = isTaskLike(item.kind);
    const reminderKind = isReminderLike(item.kind);

    const existing = result.find((candidate) => {
      if (candidate.date !== item.date) return false;
      if (normalizeCalendarTitle(candidate.title) !== normTitle) return false;
      if (candidate.pageId && item.pageId && candidate.pageId !== item.pageId) return false;
      // Merge complementary task + reminder/alarm pairs (or identical duplicates)
      return (
        (candidate.hasTask && reminderKind) ||
        (candidate.hasReminder && taskKind) ||
        (candidate.kind === item.kind && candidate.time === item.time)
      );
    });

    if (existing) {
      existing.hasTask = existing.hasTask || taskKind;
      existing.hasReminder = existing.hasReminder || reminderKind;
      existing.isOverdue = existing.isOverdue || item.kind === 'overdue';
      existing.isAlarm = existing.isAlarm || item.kind === 'alarm';
      if (item.done !== undefined && existing.done === undefined) {
        existing.done = item.done;
      }
      if (reminderKind && item.time) {
        existing.reminderTime = item.time;
        existing.time = item.time;
      } else if (!existing.time && item.time) {
        existing.time = item.time;
      }
      if (!existing.pageId && item.pageId) {
        existing.pageId = item.pageId;
      }
      if (existing.isOverdue) {
        existing.kind = 'overdue';
      } else if (existing.hasTask) {
        existing.kind = 'task';
      }
      existing.mergedIds.push(item.id);
    } else {
      result.push({
        ...item,
        hasTask: taskKind,
        hasReminder: reminderKind,
        isOverdue: item.kind === 'overdue',
        isAlarm: item.kind === 'alarm',
        reminderTime: reminderKind ? item.time : undefined,
        mergedIds: [item.id],
      });
    }
  }

  return result;
}

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

function buildMonthGrid(year: number, monthIndex: number) {
  const firstDay = new Date(year, monthIndex, 1);
  const startDow = (firstDay.getDay() + 6) % 7; // Monday = 0
  const daysInMonth = new Date(year, monthIndex + 1, 0).getDate();
  const prevMonthDays = new Date(year, monthIndex, 0).getDate();

  const cells: Array<{ date: string; day: number; inMonth: boolean }> = [];
  for (let i = startDow - 1; i >= 0; i -= 1) {
    const d = prevMonthDays - i;
    const prevDate = new Date(year, monthIndex - 1, d);
    cells.push({
      date: `${prevDate.getFullYear()}-${pad2(prevDate.getMonth() + 1)}-${pad2(d)}`,
      day: d,
      inMonth: false,
    });
  }
  for (let d = 1; d <= daysInMonth; d += 1) {
    cells.push({
      date: `${year}-${pad2(monthIndex + 1)}-${pad2(d)}`,
      day: d,
      inMonth: true,
    });
  }
  while (cells.length % 7 !== 0) {
    const nextDay = cells.length - (startDow + daysInMonth) + 1;
    const nextDate = new Date(year, monthIndex + 1, nextDay);
    cells.push({
      date: `${nextDate.getFullYear()}-${pad2(nextDate.getMonth() + 1)}-${pad2(nextDay)}`,
      day: nextDay,
      inMonth: false,
    });
  }

  const weeks: Array<{ weekNumber: number; days: typeof cells }> = [];
  for (let i = 0; i < cells.length; i += 7) {
    weeks.push({
      weekNumber: 49 + Math.floor(i / 7),
      days: cells.slice(i, i + 7),
    });
  }
  return weeks;
}

export function CalendarView() {
  const { t, language } = useI18n();
  const rawItems = useAppStore((s) => s.calendarItems);
  const externalEvents = useAppStore((s) => s.externalCalendarEvents);
  const today = useAppStore((s) => s.calendarToday);
  const selectedDate = useAppStore((s) => s.selectedCalendarDate);
  const setSelectedDate = useAppStore((s) => s.setSelectedCalendarDate);
  const loadCalendar = useAppStore((s) => s.loadCalendar);
  const loadExternalCalendarEvents = useAppStore((s) => s.loadExternalCalendarEvents);
  const openPage = useAppStore((s) => s.openPage);

  const [mode, setMode] = useState<'month' | 'agenda'>('month');
  const [cursor, setCursor] = useState({ year: 2026, month: 11 }); // December 2026
  const swipeStartRef = useRef<{ x: number; y: number } | null>(null);

  const items = useMemo(() => deduplicateCalendarItems(rawItems), [rawItems]);
  const weeks = useMemo(() => buildMonthGrid(cursor.year, cursor.month), [cursor.year, cursor.month]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const firstCell = weeks[0]?.days[0]?.date;
    const lastWeek = weeks[weeks.length - 1];
    const lastCell = lastWeek?.days[lastWeek.days.length - 1]?.date;
    if (firstCell && lastCell) {
      void loadExternalCalendarEvents(firstCell, lastCell);
    }
  }, [weeks, loadExternalCalendarEvents]);

  const monthHeading = useMemo(() => {
    const dt = new Date(cursor.year, cursor.month, 1);
    const locale = language === 'de' ? 'de-DE' : language === 'en' ? 'en-US' : 'pl-PL';
    return dt.toLocaleDateString(locale, { month: 'long', year: 'numeric' });
  }, [cursor.year, cursor.month, language]);

  const selectedDateHeading = useMemo(() => {
    const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(selectedDate);
    if (!match) return selectedDate;
    const dt = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
    const locale = language === 'de' ? 'de-DE' : language === 'en' ? 'en-US' : 'pl-PL';
    const raw = dt.toLocaleDateString(locale, {
      weekday: 'long',
      day: 'numeric',
      month: 'long',
      year: 'numeric',
    });
    return raw.length > 0 ? raw[0]!.toUpperCase() + raw.slice(1) : raw;
  }, [selectedDate, language]);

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

  const shiftMonth = (delta: number) => {
    const next = new Date(cursor.year, cursor.month + delta, 1);
    const year = next.getFullYear();
    const month = next.getMonth();
    setCursor({ year, month });
    const start = `${year}-${pad2(month + 1)}-01`;
    const lastDay = new Date(year, month + 1, 0).getDate();
    const end = `${year}-${pad2(month + 1)}-${pad2(lastDay)}`;
    void loadCalendar(start, end, mode);
  };

  const selectedItems = items.filter((item) => item.date === selectedDate);
  const selectedExternalEvents = externalEvents.filter((ev) => ev.date === selectedDate);
  const agendaEntries = useMemo(() => {
    const combined: Array<
      | { source: 'vault'; date: string; time: string; item: MergedCalendarItem }
      | { source: 'external'; date: string; time: string; event: (typeof externalEvents)[number] }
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
  const onToday = selectedDate === today;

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
      return <AlarmClock size={15} style={{ color: 'var(--brulion-reminder)' }} />;
    }
    return null;
  };

  return (
    <div className="view-container view-container--wide" data-testid="calendar-view">
      <div className="view-header">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <h1 className="view-title" style={{ textTransform: 'capitalize' }}>
            {monthHeading}
          </h1>
          <Button
            variant="icon"
            aria-label={t('calendarPrevMonth')}
            onClick={() => shiftMonth(-1)}
            icon={<ChevronLeft size={16} />}
          />
          <Button
            variant="icon"
            aria-label={t('calendarNextMonth')}
            onClick={() => shiftMonth(1)}
            icon={<ChevronRight size={16} />}
          />
          <Button
            variant="secondary"
            size="sm"
            style={onToday ? { color: 'var(--brulion-accent-text)' } : undefined}
            onClick={() => {
              setCursor({ year: 2026, month: 11 });
              setSelectedDate(today);
            }}
          >
            {t('calendarToday')}
          </Button>
        </div>

        <SegmentedControl
          ariaLabel={t('navCalendar')}
          value={mode}
          onChange={setMode}
          options={[
            { value: 'month', label: t('calendarMonth') },
            { value: 'agenda', label: t('calendarAgenda') },
          ]}
        />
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
            {WEEKDAYS_PL.map((dayName) => (
              <div key={dayName} className="calendar-weekday">
                {dayName}
              </div>
            ))}
            {weeks.map((week) => (
              <div key={week.weekNumber} style={{ display: 'contents' }}>
                <div className="calendar-weeknum">{week.weekNumber}</div>
                {week.days.map((cell) => {
                  const dayItems = items.filter((it) => it.date === cell.date);
                  const dayExternal = externalEvents.filter((ev) => ev.date === cell.date);
                  const combinedPills: Array<{
                    id: string;
                    title: string;
                    tooltip: string;
                    className: string;
                    reminderBadge?: string;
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
                            {pill.reminderBadge ? (
                              <span className="calendar-pill__badge">
                                <AlarmClock size={10} aria-hidden="true" />
                                {pill.reminderBadge}
                              </span>
                            ) : null}
                            {pill.title}
                          </span>
                        </span>
                      ))}
                      {combinedPills.length > 2 ? (
                        <span
                          className="calendar-cell__more voice-meta"
                          style={{ fontSize: 11, color: 'var(--brulion-fg-muted)' }}
                        >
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
                      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                        {renderEntryLeadingIcon(entry)}
                        <span
                          className={entry.done ? 'task-row__text--done' : undefined}
                        >
                          {entry.title}
                        </span>
                      </span>
                      <span className="calendar-entry__badges">
                        {isMerged ? (
                          <Chip kind={entry.isOverdue ? 'overdue' : entry.done ? 'done' : 'due'}>
                            {t('calendarKindTaskReminder')}
                          </Chip>
                        ) : null}
                        {entry.hasReminder ? (
                          <Chip
                            kind="reminder"
                            icon={<AlarmClock size={12} />}
                          >
                            <span className="voice-meta">
                              {entry.reminderTime ?? entry.time ?? t('addReminder')}
                            </span>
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
                  return (
                    <div
                      key={ev.id}
                      className="sheet-row calendar-external-row"
                      data-testid="calendar-external-event"
                    >
                      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                        <Calendar size={15} style={{ color: 'var(--brulion-accent-text)' }} />
                        <span className="calendar-external-meta">
                          <span>{ev.title}</span>
                          {ev.location ? (
                            <span className="calendar-external-details">{ev.location}</span>
                          ) : null}
                        </span>
                      </span>
                      <span className="calendar-external-chips">
                        {ev.calendarName ? (
                          <Chip kind="neutral">{ev.calendarName}</Chip>
                        ) : null}
                        <Chip kind="scheduled">
                          <span className="voice-meta">{timeLabel}</span>
                        </Chip>
                      </span>
                    </div>
                  );
                })}
              </div>
            )}
          </section>
        </>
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
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 10 }}>
                    {renderEntryLeadingIcon(row.item)}
                    <span className="voice-meta" style={{ color: 'var(--brulion-fg-muted)', fontSize: 12 }}>
                      {row.item.date} {row.item.time ?? ''}
                    </span>
                    <span>{row.item.title}</span>
                  </span>
                  <span className="calendar-entry__badges">
                    {row.item.hasTask && row.item.hasReminder ? (
                      <Chip kind="reminder" icon={<AlarmClock size={12} />}>
                        <span className="voice-meta">
                          {row.item.reminderTime ?? row.item.time ?? t('calendarKindTaskReminder')}
                        </span>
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
                        {row.item.kind}
                      </Chip>
                    )}
                  </span>
                </button>
              ) : (
                <div
                  key={`agenda-${row.event.id}`}
                  className="sheet-row calendar-external-row"
                  data-testid="calendar-external-event"
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 10 }}>
                    <span className="voice-meta" style={{ color: 'var(--brulion-fg-muted)', fontSize: 12 }}>
                      {row.event.date}{' '}
                      {row.event.allDay ? t('calendarAllDay') : (row.event.startTime ?? '')}
                    </span>
                    <span>{row.event.title}</span>
                  </span>
                  <Chip kind="scheduled">
                    {row.event.calendarName || t('calendarExternalBadge')}
                  </Chip>
                </div>
              ),
            )
          )}
        </div>
      )}
    </div>
  );
}
