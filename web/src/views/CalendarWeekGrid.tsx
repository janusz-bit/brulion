import {
  AlarmClock,
  AlertCircle,
  Bell,
  BookOpen,
  CheckSquare,
  HelpCircle,
  Lock,
  Square,
} from 'lucide-react';
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type TouchEvent,
} from 'react';
import { Badge } from '@/components';
import type { BindItemMenu } from '@/shell/itemContextMenu';
import { useI18n } from '@/i18n/useI18n';
import type { ExternalCalendarEventDto } from '@/rpc';
import { markdownToPreviewText } from '@/shell/plainText';
import { findDropTargetAtPoint, usePointerDrag } from '@/utils/pointerDnd';
import { PointerDragGhost } from '@/utils/PointerDragGhost';
import {
  formatDayHeading,
  getIsoWeekNumber,
  layoutTimedBlocks,
  PHONE_TIMED_LAYOUT,
  pad2,
  parseIsoDateParts,
  parseTimeToMinutes,
  safeCalendarColor,
  type MergedCalendarItem,
  type TimedBlockInput,
} from './calendarHelpers';
import { isCalendarItemReschedulable } from './calendarReschedule';

const HOURS = Array.from({ length: 24 }, (_, h) => h);

type TimedEntry =
  | { source: 'external'; event: ExternalCalendarEventDto }
  | { source: 'vault'; item: MergedCalendarItem };

export interface CalendarWeekGridProps {
  weekDays: string[];
  today: string;
  selectedDate: string;
  items: MergedCalendarItem[];
  externalEvents: ExternalCalendarEventDto[];
  weekdayShortLabels: string[];
  isMobileShell: boolean;
  activeEventId: string | null;
  onSelectDate: (date: string) => void;
  onOpenDayView: (date: string) => void;
  onOpenPage: (pageId: string) => void;
  onSelectEvent: (ev: ExternalCalendarEventDto) => void;
  /** Right-click, long-press and keyboard handlers of an event's context menu. */
  bindEventMenu?: BindItemMenu<ExternalCalendarEventDto>;
  onCreateAtSlot: (date: string, startTime?: string, allDay?: boolean) => void;
  onSwipePeriod: (deltaDays: number) => void;
  onRescheduleItem?: (item: MergedCalendarItem, targetDate: string) => void | Promise<void>;
}

export function CalendarWeekGrid({
  weekDays,
  today,
  selectedDate,
  items,
  externalEvents,
  weekdayShortLabels,
  isMobileShell,
  activeEventId,
  onSelectDate,
  onOpenDayView,
  onOpenPage,
  onSelectEvent,
  bindEventMenu,
  onCreateAtSlot,
  onSwipePeriod,
  onRescheduleItem,
}: CalendarWeekGridProps) {
  const { t, language } = useI18n();
  const weekRootRef = useRef<HTMLElement | null>(null);
  const timelineRef = useRef<HTMLDivElement | null>(null);
  const swipeStartRef = useRef<{ x: number; y: number } | null>(null);
  const [focusedSlot, setFocusedSlot] = useState<{ col: number; hour: number }>({
    col: 0,
    hour: 9,
  });
  const [nowMinutes, setNowMinutes] = useState<number>(() => {
    const d = new Date();
    return d.getHours() * 60 + d.getMinutes();
  });

  useEffect(() => {
    const timer = window.setInterval(() => {
      const d = new Date();
      setNowMinutes(d.getHours() * 60 + d.getMinutes());
    }, 60_000);
    return () => window.clearInterval(timer);
  }, []);

  const weekNumber = useMemo(
    () => (weekDays[3] ? getIsoWeekNumber(weekDays[3]) : getIsoWeekNumber(selectedDate)),
    [weekDays, selectedDate],
  );

  // Mobile shows a 3-day sliding window clamped to the week boundaries.
  const visibleDays = useMemo(() => {
    if (!isMobileShell) return weekDays;
    const selectedIdx = weekDays.indexOf(selectedDate);
    const startIdx = Math.max(0, Math.min(weekDays.length - 3, selectedIdx >= 0 ? selectedIdx : 0));
    return weekDays.slice(startIdx, startIdx + 3);
  }, [isMobileShell, weekDays, selectedDate]);

  const visibleDaySet = useMemo(() => new Set(visibleDays), [visibleDays]);

  // Auto-scroll timeline on initial mount / week change.
  useEffect(() => {
    const el = timelineRef.current;
    if (!el) return;
    const hourPx = 48;
    const containsToday = visibleDays.includes(today);
    let targetMinutes = 7 * 60 + 30;
    if (containsToday) {
      targetMinutes = Math.max(0, nowMinutes - 90);
    } else {
      let earliest = 24 * 60;
      for (const ev of externalEvents) {
        if (!ev.allDay && visibleDaySet.has(ev.date)) {
          const m = parseTimeToMinutes(ev.startTime);
          if (m !== null && m < earliest) earliest = m;
        }
      }
      for (const item of items) {
        if (visibleDaySet.has(item.date)) {
          const m = parseTimeToMinutes(item.reminderTime ?? item.time);
          if (m !== null && m < earliest) earliest = m;
        }
      }
      if (earliest < 24 * 60) {
        targetMinutes = Math.min(7 * 60 + 30, Math.max(0, earliest - 30));
      }
    }
    el.scrollTop = Math.round((targetMinutes / 60) * hourPx);
    // Run only when the displayed week range changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [weekDays[0], isMobileShell]);

  // Partition all-day / untimed vs timed per day.
  const perDayData = useMemo(() => {
    const maxLanes = isMobileShell ? 2 : 3;
    return visibleDays.map((dayIso) => {
      const dayExternal = externalEvents.filter((ev) => ev.date === dayIso);
      const dayVault = items.filter((it) => it.date === dayIso);

      const allDayExternal = dayExternal.filter(
        (ev) => ev.allDay || parseTimeToMinutes(ev.startTime) === null,
      );
      const allDayVault = dayVault.filter((it) => parseTimeToMinutes(it.reminderTime ?? it.time) === null);

      const timedInputs: Array<TimedBlockInput<TimedEntry>> = [];
      for (const ev of dayExternal) {
        if (ev.allDay) continue;
        const startMins = parseTimeToMinutes(ev.startTime);
        if (startMins === null) continue;
        const parsedEnd = parseTimeToMinutes(ev.endTime);
        const endMins =
          parsedEnd !== null && parsedEnd > startMins ? parsedEnd : Math.min(24 * 60, startMins + 60);
        timedInputs.push({
          id: `ext-${ev.id}`,
          startMinutes: startMins,
          endMinutes: endMins,
          data: { source: 'external', event: ev },
        });
      }
      for (const item of dayVault) {
        const startMins = parseTimeToMinutes(item.reminderTime ?? item.time);
        if (startMins === null) continue;
        timedInputs.push({
          id: `vault-${item.id}`,
          startMinutes: startMins,
          endMinutes: Math.min(24 * 60, startMins + 30),
          data: { source: 'vault', item },
        });
      }

      const layout = layoutTimedBlocks(timedInputs, maxLanes, isMobileShell ? PHONE_TIMED_LAYOUT : undefined);
      return {
        date: dayIso,
        allDayExternal,
        allDayVault,
        timedVisible: layout.visible,
        timedOverflow: layout.overflow,
      };
    });
  }, [visibleDays, externalEvents, items, isMobileShell]);

  const maxAllDayRows = isMobileShell ? 2 : 3;
  const nowLabel = `${pad2(Math.floor(nowMinutes / 60))}:${pad2(nowMinutes % 60)}`;
  const showNowInVisible = visibleDays.includes(today);

  const weekDnd = usePointerDrag<MergedCalendarItem, string>({
    disabled: !onRescheduleItem,
    resolveDropTarget: (x, y) =>
      findDropTargetAtPoint(
        x,
        y,
        '[data-dnd-week-day]',
        (el) => el.dataset.dndWeekDay ?? null,
        weekRootRef.current,
      ),
    onDragStart: () => {
      swipeStartRef.current = null;
    },
    onDrop: (item, targetDate) => {
      if (targetDate !== item.date) {
        void onRescheduleItem?.(item, targetDate);
      }
    },
  });

  const isDayDropTarget = (dayIso: string): boolean =>
    weekDnd.isDragging &&
    weekDnd.overTarget === dayIso &&
    weekDnd.activeDrag?.item.date !== dayIso;

  const handleTouchStart = (e: TouchEvent<HTMLElement>) => {
    if (weekDnd.isDragging) {
      swipeStartRef.current = null;
      return;
    }
    const touch = e.touches[0];
    if (!touch) return;
    swipeStartRef.current = { x: touch.clientX, y: touch.clientY };
  };

  const handleTouchEnd = (e: TouchEvent<HTMLElement>) => {
    const start = swipeStartRef.current;
    swipeStartRef.current = null;
    if (weekDnd.isDragging) return;
    const touch = e.changedTouches[0];
    if (!start || !touch) return;
    const dx = touch.clientX - start.x;
    const dy = touch.clientY - start.y;
    if (Math.abs(dx) >= 56 && Math.abs(dx) > Math.abs(dy) * 1.4) {
      const step = isMobileShell ? 3 : 7;
      onSwipePeriod(dx < 0 ? step : -step);
    }
  };

  const handleSlotKeyDown = (
    e: ReactKeyboardEvent<HTMLButtonElement>,
    col: number,
    hour: number,
    dateIso: string,
  ) => {
    let nextCol = col;
    let nextHour = hour;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      nextHour = Math.min(23, hour + 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      nextHour = Math.max(0, hour - 1);
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      nextCol = Math.min(visibleDays.length - 1, col + 1);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      nextCol = Math.max(0, col - 1);
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      onCreateAtSlot(dateIso, `${pad2(hour)}:00`, false);
      return;
    } else {
      return;
    }
    setFocusedSlot({ col: nextCol, hour: nextHour });
    const container = timelineRef.current;
    const target = container?.querySelector<HTMLButtonElement>(
      `[data-col="${nextCol}"][data-hour="${nextHour}"]`,
    );
    target?.focus();
  };

  return (
    <section
      ref={weekRootRef}
      className="calendar-week"
      data-testid="calendar-week-grid"
      style={{ '--cal-days': String(visibleDays.length) } as CSSProperties}
      onTouchStart={handleTouchStart}
      onTouchEnd={handleTouchEnd}
    >
      {isMobileShell ? (
        <div className="calendar-week__strip" role="tablist" aria-label={t('calendarWeek')}>
          {weekDays.map((dayIso, idx) => {
            const parts = parseIsoDateParts(dayIso);
            const isToday = dayIso === today;
            const isSelected = dayIso === selectedDate;
            const inWindow = visibleDaySet.has(dayIso);
            const hasExt = externalEvents.some((ev) => ev.date === dayIso);
            const dayVault = items.filter((it) => it.date === dayIso);
            const hasOverdue = dayVault.some((it) => it.isOverdue);
            const hasRem = dayVault.some((it) => it.hasReminder);
            const hasTask = dayVault.some((it) => it.hasTask && !it.isOverdue);
            return (
              <button
                key={dayIso}
                type="button"
                className={`calendar-week__strip-day ${
                  inWindow ? 'calendar-week__strip-day--window' : ''
                } ${isSelected ? 'calendar-week__strip-day--selected' : ''}`.trim()}
                aria-pressed={isSelected}
                data-date={dayIso}
                data-dnd-week-day={dayIso}
                data-drop-target={isDayDropTarget(dayIso) ? 'true' : 'false'}
                onClick={() => onSelectDate(dayIso)}
              >
                <span className="calendar-week__strip-dow">{weekdayShortLabels[idx]}</span>
                <span
                  className={`calendar-cell__num ${isToday ? 'calendar-cell__num--today' : ''}`.trim()}
                >
                  {parts?.day ?? ''}
                </span>
                <span className="calendar-cell__dots" aria-hidden="true">
                  {hasOverdue ? <span className="calendar-dot calendar-dot--overdue" /> : null}
                  {hasRem ? <span className="calendar-dot calendar-dot--reminder" /> : null}
                  {hasTask ? <span className="calendar-dot calendar-dot--task" /> : null}
                  {hasExt ? <span className="calendar-dot calendar-dot--external" /> : null}
                </span>
              </button>
            );
          })}
        </div>
      ) : null}

      <div className="calendar-week__scroll">
        <div className="calendar-week__inner">
          <div className="calendar-week__head">
            <div className="calendar-week__weekbadge voice-meta">
              {t('calendarWeekShort', { n: weekNumber })}
            </div>
            {visibleDays.map((dayIso) => {
              const parts = parseIsoDateParts(dayIso);
              const dowIdx = weekDays.indexOf(dayIso);
              const isToday = dayIso === today;
              const isSelected = dayIso === selectedDate;
              return (
                <button
                  key={dayIso}
                  type="button"
                  className={`calendar-week__dayhead ${
                    isSelected ? 'calendar-week__dayhead--selected' : ''
                  }`.trim()}
                  aria-pressed={isSelected}
                  aria-label={formatDayHeading(dayIso, language)}
                  data-date={dayIso}
                  data-dnd-week-day={dayIso}
                  data-drop-target={isDayDropTarget(dayIso) ? 'true' : 'false'}
                  data-testid="calendar-week-dayhead"
                  onClick={() => {
                    if (isSelected && !isMobileShell) {
                      onOpenDayView(dayIso);
                    } else {
                      onSelectDate(dayIso);
                    }
                  }}
                  onDoubleClick={() => onOpenDayView(dayIso)}
                >
                  <span className="calendar-week__dayhead-dow">
                    {weekdayShortLabels[dowIdx >= 0 ? dowIdx : 0]}
                  </span>
                  <span
                    className={`calendar-cell__num ${isToday ? 'calendar-cell__num--today' : ''}`.trim()}
                  >
                    {parts?.day ?? ''}
                  </span>
                </button>
              );
            })}
          </div>

          {/* All-day & untimed tasks strip */}
          <div className="calendar-allday">
            <div className="calendar-allday__label">{t('calendarAllDay')}</div>
            {perDayData.map((col) => {
              const entries: Array<
                | { key: string; kind: 'ext'; ev: ExternalCalendarEventDto }
                | { key: string; kind: 'vault'; item: MergedCalendarItem }
              > = [
                ...col.allDayExternal.map((ev) => ({ key: `ad-ext-${ev.id}`, kind: 'ext' as const, ev })),
                ...col.allDayVault
                  .slice()
                  .sort((a, b) => Number(b.isOverdue) - Number(a.isOverdue))
                  .map((item) => ({ key: `ad-v-${item.id}`, kind: 'vault' as const, item })),
              ];
              const shown = entries.slice(0, maxAllDayRows);
              const extra = entries.length - shown.length;

              return (
                <div
                  key={`ad-${col.date}`}
                  className="calendar-allday__col"
                  data-dnd-week-day={col.date}
                  data-drop-target={isDayDropTarget(col.date) ? 'true' : 'false'}
                >
                  {shown.length === 0 ? (
                    <button
                      type="button"
                      className="calendar-allday__empty-slot"
                      aria-label={t('calendarAddAt', {
                        date: formatDayHeading(col.date, language),
                        time: t('calendarAllDay'),
                      })}
                      onClick={() => onCreateAtSlot(col.date, undefined, true)}
                    />
                  ) : (
                    <>
                      {shown.map((entry) => {
                        if (entry.kind === 'ext') {
                          const c = safeCalendarColor(entry.ev.color);
                          return (
                            <button
                              key={entry.key}
                              type="button"
                              className={`calendar-allday__pill ${
                                entry.ev.myStatus === 'declined' ? 'calendar-event--declined' : ''
                              }`.trim()}
                              data-testid="calendar-external-event"
                              aria-expanded={activeEventId === entry.ev.id}
                              onClick={() => onSelectEvent(entry.ev)}
                              {...bindEventMenu?.(entry.ev)}
                            >
                              <span
                                className="calendar-caldot"
                                style={c ? ({ '--cal-color': c } as CSSProperties) : undefined}
                                aria-hidden="true"
                              />
                              <span className="calendar-allday__pill-text">{entry.ev.title}</span>
                              {entry.ev.readOnly ? <Lock size={10} aria-hidden="true" /> : null}
                            </button>
                          );
                        }
                        const it = entry.item;
                        const isMerged = it.hasTask && it.hasReminder;
                        const canDrag = Boolean(onRescheduleItem && isCalendarItemReschedulable(it));
                        const isDraggingItem = canDrag && weekDnd.activeDrag?.item.id === it.id;
                        const previewTitle = markdownToPreviewText(it.title);
                        return (
                          <button
                            key={entry.key}
                            type="button"
                            className={`calendar-allday__pill ${
                              it.isOverdue
                                ? 'calendar-allday__pill--overdue'
                                : it.hasReminder
                                  ? 'calendar-allday__pill--reminder'
                                  : ''
                            }`.trim()}
                            data-testid={isMerged ? 'calendar-merged-entry' : 'calendar-day-entry'}
                            data-dnd-draggable={canDrag ? 'true' : undefined}
                            data-dragging={canDrag ? (isDraggingItem ? 'true' : 'false') : undefined}
                            onPointerDown={
                              canDrag
                                ? (e) =>
                                    weekDnd.startPointerDrag(e, it, {
                                      label: previewTitle,
                                    })
                                : undefined
                            }
                            onClick={() => {
                              if (it.pageId) onOpenPage(it.pageId);
                            }}
                          >
                            {it.hasTask ? (
                              it.done ? (
                                <CheckSquare size={11} aria-hidden="true" />
                              ) : it.isOverdue ? (
                                <AlertCircle size={11} aria-hidden="true" />
                              ) : (
                                <Square size={11} aria-hidden="true" />
                              )
                            ) : it.kind === 'event' && !it.time ? (
                              <BookOpen size={11} aria-hidden="true" />
                            ) : (
                              <AlarmClock size={11} aria-hidden="true" />
                            )}
                            <span
                              className={`calendar-allday__pill-text ${
                                it.done ? 'task-row__text--done' : ''
                              }`.trim()}
                            >
                              {markdownToPreviewText(it.title)}
                            </span>
                          </button>
                        );
                      })}
                      {extra > 0 ? (
                        <button
                          type="button"
                          className="calendar-allday__more"
                          onClick={() => onOpenDayView(col.date)}
                        >
                          {t('calendarMore', { count: extra })}
                        </button>
                      ) : null}
                    </>
                  )}
                </div>
              );
            })}
          </div>

          {/* 24-hour scrollable timeline */}
          <div
            ref={timelineRef}
            className="calendar-timeline"
            role="grid"
            aria-label={t('calendarWeekTitle', { n: weekNumber })}
          >
            <div className="calendar-timeline__cols">
              <div className="calendar-timeline__hours" aria-hidden="true">
                {HOURS.map((hour) => (
                  <div key={hour} className="calendar-timeline__hour-label voice-meta">
                    {hour > 0 ? `${pad2(hour)}:00` : ''}
                  </div>
                ))}
                {showNowInVisible ? (
                  <div
                    className="calendar-now__gutter voice-meta"
                    style={{ top: `calc(var(--cal-hour) * ${nowMinutes / 60})` }}
                  >
                    {nowLabel}
                  </div>
                ) : null}
              </div>

              {perDayData.map((col, colIdx) => {
                const isToday = col.date === today;
                const fullDateLabel = formatDayHeading(col.date, language);
                return (
                  <div
                    key={col.date}
                    role="row"
                    aria-label={fullDateLabel}
                    data-dnd-week-day={col.date}
                    data-drop-target={isDayDropTarget(col.date) ? 'true' : 'false'}
                    className={`calendar-timeline__col ${
                      isToday ? 'calendar-timeline__col--today' : ''
                    }`.trim()}
                  >
                    {HOURS.map((hour) => {
                      const isTabTarget = focusedSlot.col === colIdx && focusedSlot.hour === hour;
                      return (
                        <button
                          key={hour}
                          type="button"
                          role="gridcell"
                          tabIndex={isTabTarget ? 0 : -1}
                          className="calendar-slot"
                          style={{ top: `calc(var(--cal-hour) * ${hour})` }}
                          data-testid="calendar-time-slot"
                          data-date={col.date}
                          data-hour={hour}
                          data-col={colIdx}
                          aria-label={t('calendarAddAt', {
                            date: fullDateLabel,
                            time: `${pad2(hour)}:00`,
                          })}
                          onFocus={() => setFocusedSlot({ col: colIdx, hour })}
                          onKeyDown={(e) => handleSlotKeyDown(e, colIdx, hour, col.date)}
                          onClick={(e) => {
                            const rect = e.currentTarget.getBoundingClientRect();
                            const relY = e.clientY - rect.top;
                            const half = rect.height > 0 && relY >= rect.height / 2 ? 30 : 0;
                            onCreateAtSlot(col.date, `${pad2(hour)}:${pad2(half)}`, false);
                          }}
                        />
                      );
                    })}

                    {isToday ? (
                      <div
                        className="calendar-now"
                        data-testid="calendar-now-line"
                        aria-hidden="true"
                        style={{ top: `calc(var(--cal-hour) * ${nowMinutes / 60})` }}
                      />
                    ) : null}

                    {col.timedVisible.map((block) => {
                      const topHours = block.startMinutes / 60;
                      const durHours = Math.max(22 / 48, (block.endMinutes - block.startMinutes) / 60);
                      const heightPxApprox = durHours * 48;
                      const widthPct = (block.laneSpan / block.totalLanes) * 100;
                      const leftPct = (block.lane / block.totalLanes) * 100;
                      const posStyle: CSSProperties = {
                        top: `calc(var(--cal-hour) * ${topHours})`,
                        height: `max(22px, calc(var(--cal-hour) * ${durHours} - 2px))`,
                        left: `calc(${leftPct}% + 1px)`,
                        width: `calc(${widthPct}% - 2px)`,
                      };

                      if (block.data.source === 'external') {
                        const ev = block.data.event;
                        const c = safeCalendarColor(ev.color);
                        const isNeedsAction = ev.myStatus === 'needsAction';
                        const isTentative = ev.myStatus === 'tentative';
                        const isDeclined = ev.myStatus === 'declined';
                        const timeRange =
                          ev.startTime && ev.endTime
                            ? `${ev.startTime}–${ev.endTime}`
                            : (ev.startTime ?? '');
                        return (
                          <button
                            key={block.id}
                            type="button"
                            className={`calendar-event ${
                              ev.readOnly ? 'calendar-event--readonly' : ''
                            } ${isNeedsAction ? 'calendar-event--needs-action' : ''} ${
                              isTentative ? 'calendar-event--tentative' : ''
                            } ${isDeclined ? 'calendar-event--declined' : ''}`.trim()}
                            style={posStyle}
                            data-testid="calendar-event-block"
                            aria-expanded={activeEventId === ev.id}
                            aria-label={`${ev.title}, ${timeRange}${
                              ev.calendarName ? `, ${ev.calendarName}` : ''
                            }`}
                            onClick={() => onSelectEvent(ev)}
                            {...bindEventMenu?.(ev)}
                          >
                            <div className="calendar-event__line">
                              <span
                                className="calendar-caldot"
                                style={c ? ({ '--cal-color': c } as CSSProperties) : undefined}
                                aria-hidden="true"
                              />
                              {isTentative ? <HelpCircle size={11} aria-hidden="true" /> : null}
                              <span className="calendar-event__title">
                                {heightPxApprox < 34 && ev.startTime
                                  ? `${ev.startTime} ${ev.title}`
                                  : ev.title}
                              </span>
                              {ev.readOnly ? (
                                <Lock size={11} className="calendar-event__lock" aria-hidden="true" />
                              ) : null}
                              {isNeedsAction && !isMobileShell ? (
                                <Badge>{t('calendarRsvpBadge')}</Badge>
                              ) : null}
                            </div>
                            {heightPxApprox >= 34 && (!isMobileShell || heightPxApprox >= 44) && timeRange ? (
                              <div className="calendar-event__meta voice-meta">{timeRange}</div>
                            ) : null}
                            {heightPxApprox >= 56 && !isMobileShell && ev.location ? (
                              <div className="calendar-event__loc">{ev.location}</div>
                            ) : null}
                          </button>
                        );
                      }

                      const it = block.data.item;
                      const isMerged = it.hasTask && it.hasReminder;
                      const canDrag = Boolean(onRescheduleItem && isCalendarItemReschedulable(it));
                      const isDraggingItem = canDrag && weekDnd.activeDrag?.item.id === it.id;
                      const previewTitle = markdownToPreviewText(it.title);
                      const variantClass = it.isOverdue
                        ? 'calendar-event--overdue'
                        : it.isAlarm
                          ? 'calendar-event--alarm'
                          : it.hasReminder && !it.hasTask
                            ? 'calendar-event--reminder'
                            : 'calendar-event--task';
                      return (
                        <button
                          key={block.id}
                          type="button"
                          className={`calendar-event ${variantClass}`.trim()}
                          style={posStyle}
                          data-testid={isMerged ? 'calendar-merged-entry' : 'calendar-day-entry'}
                          data-dnd-draggable={canDrag ? 'true' : undefined}
                          data-dragging={canDrag ? (isDraggingItem ? 'true' : 'false') : undefined}
                          onPointerDown={
                            canDrag
                              ? (e) =>
                                  weekDnd.startPointerDrag(e, it, {
                                    label: previewTitle,
                                    meta: it.reminderTime ?? it.time,
                                  })
                              : undefined
                          }
                          onClick={() => {
                            if (it.pageId) onOpenPage(it.pageId);
                          }}
                        >
                          <div className="calendar-event__line">
                            {it.hasTask ? (
                              it.done ? (
                                <CheckSquare size={11} aria-hidden="true" />
                              ) : it.isOverdue ? (
                                <AlertCircle size={11} aria-hidden="true" />
                              ) : (
                                <Square size={11} aria-hidden="true" />
                              )
                            ) : it.isAlarm ? (
                              <AlarmClock size={11} aria-hidden="true" />
                            ) : (
                              <Bell size={11} aria-hidden="true" />
                            )}
                            <span
                              className={`calendar-event__title ${
                                it.done ? 'task-row__text--done' : ''
                              }`.trim()}
                            >
                              {markdownToPreviewText(it.title)}
                            </span>
                          </div>
                          {heightPxApprox >= 34 && (it.reminderTime ?? it.time) ? (
                            <div className="calendar-event__meta voice-meta">
                              {it.reminderTime ?? it.time}
                            </div>
                          ) : null}
                        </button>
                      );
                    })}

                    {col.timedOverflow.map((ov) => (
                      <button
                        key={ov.id}
                        type="button"
                        className="calendar-event calendar-event--more voice-meta"
                        data-testid="calendar-week-overflow-chip"
                        style={{
                          top: `calc(var(--cal-hour) * ${ov.startMinutes / 60})`,
                          height: '22px',
                          right: '2px',
                        }}
                        onClick={() => onOpenDayView(col.date)}
                      >
                        +{ov.count}
                      </button>
                    ))}
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </div>
      <PointerDragGhost drag={weekDnd.activeDrag} targetHint={weekDnd.overTarget} />
    </section>
  );
}
