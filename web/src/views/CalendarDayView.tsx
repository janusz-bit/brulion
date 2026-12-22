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
  type TouchEvent,
} from 'react';
import { Badge, Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { BindItemMenu } from '@/shell/itemContextMenu';
import type { ExternalCalendarEventDto } from '@/rpc';
import { markdownToPreviewText } from '@/shell/plainText';
import {
  formatDayHeading,
  getIsoWeekNumber,
  layoutTimedBlocks,
  PHONE_TIMED_LAYOUT,
  pad2,
  parseTimeToMinutes,
  safeCalendarColor,
  type MergedCalendarItem,
  type TimedBlockInput,
} from './calendarHelpers';

const HOURS = Array.from({ length: 24 }, (_, h) => h);

type TimedEntry =
  | { source: 'external'; event: ExternalCalendarEventDto }
  | { source: 'vault'; item: MergedCalendarItem };

export interface CalendarDayViewProps {
  date: string;
  today: string;
  items: MergedCalendarItem[];
  externalEvents: ExternalCalendarEventDto[];
  isMobileShell: boolean;
  activeEventId: string | null;
  onOpenPage: (pageId: string) => void;
  onOpenJournalDay: (date: string) => void;
  onToggleTask: (taskId: string) => void;
  onSelectEvent: (ev: ExternalCalendarEventDto) => void;
  /** Right-click, long-press and keyboard handlers of an event's context menu. */
  bindEventMenu?: BindItemMenu<ExternalCalendarEventDto>;
  onCreateAtSlot: (date: string, startTime?: string, allDay?: boolean) => void;
  onSwipeDay: (deltaDays: number) => void;
}

export function CalendarDayView({
  date,
  today,
  items,
  externalEvents,
  isMobileShell,
  activeEventId,
  onOpenPage,
  onOpenJournalDay,
  onToggleTask,
  onSelectEvent,
  bindEventMenu,
  onCreateAtSlot,
  onSwipeDay,
}: CalendarDayViewProps) {
  const { t, language } = useI18n();
  const timelineRef = useRef<HTMLDivElement | null>(null);
  const swipeStartRef = useRef<{ x: number; y: number } | null>(null);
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

  const dayItems = useMemo(() => items.filter((it) => it.date === date), [items, date]);
  const dayExternal = useMemo(
    () => externalEvents.filter((ev) => ev.date === date),
    [externalEvents, date],
  );

  const allDayExternal = useMemo(
    () => dayExternal.filter((ev) => ev.allDay || parseTimeToMinutes(ev.startTime) === null),
    [dayExternal],
  );
  const allDayVault = useMemo(
    () => dayItems.filter((it) => parseTimeToMinutes(it.reminderTime ?? it.time) === null || it.hasTask),
    [dayItems],
  );

  const [expandedOverflow, setExpandedOverflow] = useState(false);

  useEffect(() => {
    setExpandedOverflow(false);
  }, [date]);

  const timedLayout = useMemo(() => {
    const inputs: Array<TimedBlockInput<TimedEntry>> = [];
    for (const ev of dayExternal) {
      if (ev.allDay) continue;
      const startMins = parseTimeToMinutes(ev.startTime);
      if (startMins === null) continue;
      const parsedEnd = parseTimeToMinutes(ev.endTime);
      const endMins =
        parsedEnd !== null && parsedEnd > startMins ? parsedEnd : Math.min(24 * 60, startMins + 60);
      inputs.push({
        id: `day-ext-${ev.id}`,
        startMinutes: startMins,
        endMinutes: endMins,
        data: { source: 'external', event: ev },
      });
    }
    for (const item of dayItems) {
      const startMins = parseTimeToMinutes(item.reminderTime ?? item.time);
      if (startMins === null) continue;
      inputs.push({
        id: `day-vault-${item.id}`,
        startMinutes: startMins,
        endMinutes: Math.min(24 * 60, startMins + 35),
        data: { source: 'vault', item },
      });
    }
    const maxLanes = expandedOverflow ? Number.POSITIVE_INFINITY : isMobileShell ? 2 : 4;
    return layoutTimedBlocks(inputs, maxLanes, isMobileShell ? PHONE_TIMED_LAYOUT : undefined);
  }, [dayExternal, dayItems, isMobileShell, expandedOverflow]);

  useEffect(() => {
    const el = timelineRef.current;
    if (!el) return;
    const hourPx = 48;
    const isToday = date === today;
    let targetMins = 7 * 60 + 30;
    if (isToday) {
      targetMins = Math.max(0, nowMinutes - 90);
    } else if (timedLayout.visible.length > 0) {
      targetMins = Math.min(7 * 60 + 30, Math.max(0, timedLayout.visible[0]!.startMinutes - 30));
    }
    el.scrollTop = Math.round((targetMins / 60) * hourPx);
    // Scroll only when date switches.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [date]);

  const weekNum = getIsoWeekNumber(date);
  const fullDateLabel = formatDayHeading(date, language);
  const isToday = date === today;
  const nowLabel = `${pad2(Math.floor(nowMinutes / 60))}:${pad2(nowMinutes % 60)}`;
  const topCount = allDayExternal.length + allDayVault.length;

  const handleTouchStart = (e: TouchEvent<HTMLElement>) => {
    const touch = e.touches[0];
    if (!touch) return;
    swipeStartRef.current = { x: touch.clientX, y: touch.clientY };
  };

  const handleTouchEnd = (e: TouchEvent<HTMLElement>) => {
    const start = swipeStartRef.current;
    swipeStartRef.current = null;
    const touch = e.changedTouches[0];
    if (!start || !touch) return;
    const dx = touch.clientX - start.x;
    const dy = touch.clientY - start.y;
    if (Math.abs(dx) >= 56 && Math.abs(dx) > Math.abs(dy) * 1.4) {
      onSwipeDay(dx < 0 ? 1 : -1);
    }
  };

  return (
    <section
      className="calendar-day-view"
      data-testid="calendar-day-view"
      data-date={date}
      aria-label={fullDateLabel}
      onTouchStart={handleTouchStart}
      onTouchEnd={handleTouchEnd}
    >
      <div className="calendar-day-view__meta">
        <span className="voice-meta calendar-day-view__stamp">
          {date} · {t('calendarWeekShort', { n: weekNum })}
        </span>
        {isMobileShell ? (
          <Button
            variant="icon"
            aria-label={t('calendarOpenJournalDay')}
            icon={<BookOpen size={16} />}
            data-testid="calendar-open-journal"
            onClick={() => onOpenJournalDay(date)}
          />
        ) : (
          <Button
            variant="ghost"
            size="sm"
            icon={<BookOpen size={15} />}
            data-testid="calendar-open-journal"
            onClick={() => onOpenJournalDay(date)}
          >
            {t('calendarOpenJournalDay')}
          </Button>
        )}
      </div>

      <div className="calendar-day-view__top">
        <div className="calendar-day-view__section-head">
          <span className="settings-group-label">{t('calendarAllDayTasks')}</span>
          {topCount > 0 ? <span className="voice-meta calendar-day-view__count">{topCount}</span> : null}
        </div>
        {topCount === 0 ? (
          <div className="calendar-day-view__empty">
            <EmptyState
              message={t('calendarDayEmpty')}
              action={
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => onCreateAtSlot(date, undefined, true)}
                >
                  {t('calendarAdd')}
                </Button>
              }
            />
          </div>
        ) : (
          <div className="sheet-list">
            {allDayExternal.map((ev) => {
              const c = safeCalendarColor(ev.color);
              return (
                <button
                  key={ev.id}
                  type="button"
                  className="sheet-row sheet-row--interactive calendar-external-row"
                  data-testid="calendar-external-event"
                  aria-expanded={activeEventId === ev.id}
                  onClick={() => onSelectEvent(ev)}
                  {...bindEventMenu?.(ev)}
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
                      <span className="voice-meta">{t('calendarAllDay')}</span>
                    </Chip>
                  </span>
                </button>
              );
            })}

            {allDayVault.map((entry) => {
              const isMerged = entry.hasTask && entry.hasReminder;
              return (
                <div
                  key={entry.id}
                  className={`sheet-row calendar-day-view__task-row ${isMobileShell ? 'calendar-day-view__task-row--mobile' : ''}`.trim()}
                  style={isMobileShell ? { flexWrap: 'wrap', rowGap: 6, alignItems: 'flex-start' } : undefined}
                  data-testid={isMerged ? 'calendar-merged-entry' : 'calendar-day-entry'}
                >
                  <span
                    className="calendar-day-view__row-lead"
                    style={{ minWidth: 0, flex: isMobileShell ? '1 1 100%' : '1 1 180px' }}
                  >
                    {entry.hasTask ? (
                      <button
                        type="button"
                        className="calendar-day-view__check-btn"
                        aria-label={t('calendarMarkTaskDone')}
                        onClick={() => onToggleTask(entry.taskId ?? entry.id)}
                      >
                        {entry.done ? (
                          <CheckSquare
                            size={15}
                            className="calendar-entry__task-icon calendar-entry__task-icon--done"
                          />
                        ) : entry.isOverdue ? (
                          <AlertCircle
                            size={15}
                            className="calendar-entry__task-icon calendar-entry__task-icon--overdue"
                          />
                        ) : (
                          <Square size={15} className="calendar-entry__task-icon" />
                        )}
                      </button>
                    ) : entry.kind === 'event' && !entry.time ? (
                      <BookOpen size={15} className="calendar-entry__journal-icon" aria-hidden="true" />
                    ) : (
                      <AlarmClock size={15} className="calendar-day-view__rem-icon" aria-hidden="true" />
                    )}
                    <button
                      type="button"
                      className="calendar-day-view__row-link"
                      onClick={() => {
                        if (entry.pageId) onOpenPage(entry.pageId);
                      }}
                    >
                      <span className={entry.done ? 'task-row__text--done' : undefined}>
                        {markdownToPreviewText(entry.title)}
                      </span>
                    </button>
                  </span>
                  <span
                    className="calendar-entry__badges"
                    style={isMobileShell ? { flexBasis: '100%', paddingLeft: entry.hasTask ? 36 : 24 } : undefined}
                  >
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
                    ) : entry.isOverdue ? (
                      <Chip kind="overdue">{t('tasksSectionOverdue')}</Chip>
                    ) : entry.kind === 'event' && !entry.time ? (
                      <Chip kind="neutral">{t('navJournal')}</Chip>
                    ) : null}
                  </span>
                </div>
              );
            })}
          </div>
        )}
      </div>

      {/* Single-column 24-hour timeline */}
      <div
        ref={timelineRef}
        className="calendar-timeline calendar-day-view__timeline"
        style={{ '--cal-days': '1' } as CSSProperties}
        role="grid"
        aria-label={fullDateLabel}
      >
        <div className="calendar-timeline__cols calendar-day-view__cols">
          <div className="calendar-timeline__hours" aria-hidden="true">
            {HOURS.map((hour) => (
              <div key={hour} className="calendar-timeline__hour-label voice-meta">
                {hour > 0 ? `${pad2(hour)}:00` : ''}
              </div>
            ))}
            {isToday ? (
              <div
                className="calendar-now__gutter voice-meta"
                style={{ top: `calc(var(--cal-hour) * ${nowMinutes / 60})` }}
              >
                {nowLabel}
              </div>
            ) : null}
          </div>

          <div
            role="row"
            aria-label={fullDateLabel}
            className={`calendar-timeline__col ${
              isToday ? 'calendar-timeline__col--today' : ''
            }`.trim()}
          >
            {HOURS.map((hour) => (
              <button
                key={hour}
                type="button"
                role="gridcell"
                className="calendar-slot"
                style={{ top: `calc(var(--cal-hour) * ${hour})` }}
                data-testid="calendar-time-slot"
                data-date={date}
                data-hour={hour}
                aria-label={t('calendarAddAt', {
                  date: fullDateLabel,
                  time: `${pad2(hour)}:00`,
                })}
                onClick={(e) => {
                  const rect = e.currentTarget.getBoundingClientRect();
                  const relY = e.clientY - rect.top;
                  const half = rect.height > 0 && relY >= rect.height / 2 ? 30 : 0;
                  onCreateAtSlot(date, `${pad2(hour)}:${pad2(half)}`, false);
                }}
              />
            ))}

            {isToday ? (
              <div
                className="calendar-now"
                data-testid="calendar-now-line"
                aria-hidden="true"
                style={{ top: `calc(var(--cal-hour) * ${nowMinutes / 60})` }}
              />
            ) : null}

            {timedLayout.visible.map((block) => {
              const topHours = block.startMinutes / 60;
              const durHours = Math.max(32 / 48, (block.endMinutes - block.startMinutes) / 60);
              const widthPct = (block.laneSpan / block.totalLanes) * 100;
              const leftPct = (block.lane / block.totalLanes) * 100;
              const posStyle: CSSProperties = {
                top: `calc(var(--cal-hour) * ${topHours})`,
                height: `max(32px, calc(var(--cal-hour) * ${durHours} - 2px))`,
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
                const metaParts = [timeRange, ev.location].filter(Boolean).join(' · ');
                return (
                  <button
                    key={block.id}
                    type="button"
                    className={`calendar-event calendar-event--day ${
                      ev.readOnly ? 'calendar-event--readonly' : ''
                    } ${isNeedsAction ? 'calendar-event--needs-action' : ''} ${
                      isTentative ? 'calendar-event--tentative' : ''
                    } ${isDeclined ? 'calendar-event--declined' : ''}`.trim()}
                    style={posStyle}
                    data-testid="calendar-event-block"
                    aria-expanded={activeEventId === ev.id}
                    onClick={() => onSelectEvent(ev)}
                    {...bindEventMenu?.(ev)}
                  >
                    <div className="calendar-event__line">
                      <span
                        className="calendar-caldot"
                        style={c ? ({ '--cal-color': c } as CSSProperties) : undefined}
                        aria-hidden="true"
                      />
                      {isTentative ? <HelpCircle size={12} aria-hidden="true" /> : null}
                      <span className="calendar-event__title">{ev.title}</span>
                      {ev.readOnly ? <Lock size={11} className="calendar-event__lock" aria-hidden="true" /> : null}
                      {isNeedsAction ? <Badge>{t('calendarRsvpBadge')}</Badge> : null}
                    </div>
                    <div className="calendar-event__meta voice-meta">
                      {metaParts}
                      {ev.calendarName ? `${metaParts ? ' · ' : ''}${ev.calendarName}` : ''}
                    </div>
                  </button>
                );
              }

              const it = block.data.item;
              const isMerged = it.hasTask && it.hasReminder;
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
                  className={`calendar-event calendar-event--day ${variantClass}`.trim()}
                  style={posStyle}
                  data-testid={isMerged ? 'calendar-merged-entry' : 'calendar-day-entry'}
                  onClick={() => {
                    if (it.pageId) onOpenPage(it.pageId);
                  }}
                >
                  <div className="calendar-event__line">
                    {it.hasTask ? (
                      it.done ? (
                        <CheckSquare size={12} aria-hidden="true" />
                      ) : it.isOverdue ? (
                        <AlertCircle size={12} aria-hidden="true" />
                      ) : (
                        <Square size={12} aria-hidden="true" />
                      )
                    ) : it.isAlarm ? (
                      <AlarmClock size={12} aria-hidden="true" />
                    ) : (
                      <Bell size={12} aria-hidden="true" />
                    )}
                    <span
                      className={`calendar-event__title ${
                        it.done ? 'task-row__text--done' : ''
                      }`.trim()}
                    >
                      {markdownToPreviewText(it.title)}
                    </span>
                  </div>
                  {(it.reminderTime ?? it.time) ? (
                    <div className="calendar-event__meta voice-meta">
                      {it.reminderTime ?? it.time}
                    </div>
                  ) : null}
                </button>
              );
            })}

            {timedLayout.overflow.map((ov) => (
              <button
                key={ov.id}
                type="button"
                className="calendar-event calendar-event--more voice-meta"
                data-testid="calendar-day-overflow-chip"
                style={{
                  top: `calc(var(--cal-hour) * ${ov.startMinutes / 60})`,
                  height: '24px',
                  right: '4px',
                }}
                onClick={() => setExpandedOverflow(true)}
              >
                {t('calendarMore', { count: ov.count })}
              </button>
            ))}
          </div>
        </div>
      </div>
    </section>
  );
}
