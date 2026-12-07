import { AlarmClock, ChevronLeft, ChevronRight } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Button, Chip, EmptyState, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

const WEEKDAYS_PL = ['Pn', 'Wt', 'Śr', 'Cz', 'Pt', 'So', 'Nd'];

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
  const items = useAppStore((s) => s.calendarItems);
  const today = useAppStore((s) => s.calendarToday);
  const selectedDate = useAppStore((s) => s.selectedCalendarDate);
  const setSelectedDate = useAppStore((s) => s.setSelectedCalendarDate);
  const loadCalendar = useAppStore((s) => s.loadCalendar);
  const openPage = useAppStore((s) => s.openPage);

  const [mode, setMode] = useState<'month' | 'agenda'>('month');
  const [cursor, setCursor] = useState({ year: 2026, month: 11 }); // December 2026

  const weeks = useMemo(() => buildMonthGrid(cursor.year, cursor.month), [cursor.year, cursor.month]);

  const monthHeading = useMemo(() => {
    const dt = new Date(cursor.year, cursor.month, 1);
    const locale = language === 'de' ? 'de-DE' : language === 'en' ? 'en-US' : 'pl-PL';
    return dt.toLocaleDateString(locale, { month: 'long', year: 'numeric' });
  }, [cursor.year, cursor.month, language]);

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
  const onToday = selectedDate === today;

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
          <div className="calendar-grid">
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
                  const isToday = cell.date === today;
                  const isSelected = cell.date === selectedDate;
                  return (
                    <button
                      key={cell.date}
                      type="button"
                      className={`calendar-cell ${isSelected ? 'calendar-cell--selected' : ''} ${!cell.inMonth ? 'calendar-cell--outside' : ''}`.trim()}
                      onClick={() => setSelectedDate(cell.date)}
                    >
                      <span
                        className={`calendar-cell__num ${isToday ? 'calendar-cell__num--today' : ''}`.trim()}
                      >
                        {cell.day}
                      </span>
                      {dayItems.slice(0, 2).map((entry) => (
                        <span
                          key={entry.id}
                          className={`calendar-pill ${entry.kind === 'alarm' || entry.kind === 'reminder' ? 'calendar-pill--alarm' : entry.kind === 'overdue' ? 'calendar-pill--overdue' : ''}`.trim()}
                          title={entry.time ? `${entry.time} ${entry.title}` : entry.title}
                        >
                          {entry.title}
                        </span>
                      ))}
                      {dayItems.length > 2 ? (
                        <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-fg-muted)' }}>
                          {t('calendarMore', { count: dayItems.length - 2 })}
                        </span>
                      ) : null}
                    </button>
                  );
                })}
              </div>
            ))}
          </div>

          <section className="calendar-day-panel" aria-label={selectedDate}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 10 }}>
              <span className="voice-meta" style={{ fontSize: 13, fontWeight: 600 }}>
                {selectedDate}
              </span>
            </div>
            {selectedItems.length === 0 ? (
              <EmptyState message={t('calendarDayEmpty')} />
            ) : (
              <div className="sheet-list">
                {selectedItems.map((entry) => (
                  <button
                    key={entry.id}
                    type="button"
                    className="sheet-row sheet-row--interactive"
                    onClick={() => {
                      if (entry.pageId) void openPage(entry.pageId);
                    }}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                      {entry.kind === 'alarm' || entry.kind === 'reminder' ? (
                        <AlarmClock size={15} style={{ color: 'var(--brulion-reminder)' }} />
                      ) : null}
                      <span>{entry.title}</span>
                    </span>
                    {entry.time ? (
                      <Chip kind={entry.kind === 'alarm' ? 'reminder' : 'due'}>
                        <span className="voice-meta">{entry.time}</span>
                      </Chip>
                    ) : null}
                  </button>
                ))}
              </div>
            )}
          </section>
        </>
      ) : (
        <div className="sheet-list">
          {items.length === 0 ? (
            <EmptyState message={t('calendarDayEmpty')} />
          ) : (
            items.map((entry) => (
              <button
                key={entry.id}
                type="button"
                className="sheet-row sheet-row--interactive"
                onClick={() => {
                  if (entry.pageId) void openPage(entry.pageId);
                }}
              >
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: 10 }}>
                  <span className="voice-meta" style={{ color: 'var(--brulion-fg-muted)', fontSize: 12 }}>
                    {entry.date} {entry.time ?? ''}
                  </span>
                  <span>{entry.title}</span>
                </span>
                <Chip
                  kind={
                    entry.kind === 'overdue'
                      ? 'overdue'
                      : entry.kind === 'alarm' || entry.kind === 'reminder'
                        ? 'reminder'
                        : 'due'
                  }
                >
                  {entry.kind}
                </Chip>
              </button>
            ))
          )}
        </div>
      )}
    </div>
  );
}
