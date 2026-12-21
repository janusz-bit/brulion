import type { CalendarItem, CalendarViewMode, UiLanguage } from '@/rpc';

export interface MergedCalendarItem extends CalendarItem {
  hasTask: boolean;
  hasReminder: boolean;
  isOverdue: boolean;
  isAlarm: boolean;
  reminderTime?: string;
  mergedIds: string[];
}

export interface MonthCell {
  date: string;
  day: number;
  inMonth: boolean;
}

export interface MonthWeek {
  weekNumber: number;
  isoYear: number;
  days: MonthCell[];
}

export interface TimedBlockInput<T> {
  id: string;
  startMinutes: number;
  endMinutes: number;
  data: T;
}

export interface PositionedTimedBlock<T> {
  id: string;
  startMinutes: number;
  endMinutes: number;
  lane: number;
  laneSpan: number;
  totalLanes: number;
  data: T;
}

export interface TimedOverflowPill {
  id: string;
  startMinutes: number;
  endMinutes: number;
  count: number;
}

export function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

export function formatIsoDate(year: number, monthIndex: number, day: number): string {
  return `${year}-${pad2(monthIndex + 1)}-${pad2(day)}`;
}

export function parseIsoDateParts(
  iso: string | undefined | null,
): { year: number; month: number; day: number } | null {
  if (!iso) return null;
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso.trim());
  if (!m) return null;
  const year = Number(m[1]);
  const month = Number(m[2]) - 1;
  const day = Number(m[3]);
  if (!Number.isFinite(year) || month < 0 || month > 11 || day < 1 || day > 31) return null;
  return { year, month, day };
}

export function isoToLocalDate(iso: string): Date {
  const parts = parseIsoDateParts(iso);
  if (!parts) return new Date();
  return new Date(parts.year, parts.month, parts.day);
}

export function localDateToIso(dt: Date): string {
  return formatIsoDate(dt.getFullYear(), dt.getMonth(), dt.getDate());
}

export function addDaysIso(iso: string, deltaDays: number): string {
  const dt = isoToLocalDate(iso);
  dt.setDate(dt.getDate() + deltaDays);
  return localDateToIso(dt);
}

/**
 * True ISO-8601 week number (Monday-first, week 1 contains the first Thursday of the year).
 */
export function getIsoWeekInfo(dt: Date): { weekNumber: number; isoYear: number } {
  const target = new Date(Date.UTC(dt.getFullYear(), dt.getMonth(), dt.getDate()));
  const dayNum = target.getUTCDay() || 7; // Monday = 1 .. Sunday = 7
  target.setUTCDate(target.getUTCDate() + 4 - dayNum);
  const isoYear = target.getUTCFullYear();
  const yearStart = new Date(Date.UTC(isoYear, 0, 1));
  const diffDays = Math.floor((target.getTime() - yearStart.getTime()) / 86_400_000);
  const weekNumber = Math.floor(diffDays / 7) + 1;
  return { weekNumber, isoYear };
}

export function getIsoWeekNumber(isoOrDate: string | Date): number {
  const dt = typeof isoOrDate === 'string' ? isoToLocalDate(isoOrDate) : isoOrDate;
  return getIsoWeekInfo(dt).weekNumber;
}

/**
 * Returns the Monday ISO date of the ISO week containing `iso`.
 */
export function getMondayOfWeek(iso: string): string {
  const dt = isoToLocalDate(iso);
  const offset = (dt.getDay() + 6) % 7; // Monday = 0 .. Sunday = 6
  dt.setDate(dt.getDate() - offset);
  return localDateToIso(dt);
}

/**
 * Returns the 7 ISO dates (Mon..Sun) of the ISO week containing `anchorIso`.
 */
export function buildWeekDays(anchorIso: string): string[] {
  const monday = getMondayOfWeek(anchorIso);
  return Array.from({ length: 7 }, (_, idx) => addDaysIso(monday, idx));
}

export function buildMonthGrid(year: number, monthIndex: number): MonthWeek[] {
  const firstDay = new Date(year, monthIndex, 1);
  const startDow = (firstDay.getDay() + 6) % 7; // Monday = 0
  const daysInMonth = new Date(year, monthIndex + 1, 0).getDate();
  const prevMonthDays = new Date(year, monthIndex, 0).getDate();

  const cells: MonthCell[] = [];
  for (let i = startDow - 1; i >= 0; i -= 1) {
    const d = prevMonthDays - i;
    const prevDate = new Date(year, monthIndex - 1, d);
    cells.push({
      date: localDateToIso(prevDate),
      day: d,
      inMonth: false,
    });
  }
  for (let d = 1; d <= daysInMonth; d += 1) {
    cells.push({
      date: formatIsoDate(year, monthIndex, d),
      day: d,
      inMonth: true,
    });
  }
  while (cells.length % 7 !== 0) {
    const nextDay = cells.length - (startDow + daysInMonth) + 1;
    const nextDate = new Date(year, monthIndex + 1, nextDay);
    cells.push({
      date: localDateToIso(nextDate),
      day: nextDay,
      inMonth: false,
    });
  }

  const weeks: MonthWeek[] = [];
  for (let i = 0; i < cells.length; i += 7) {
    const slice = cells.slice(i, i + 7);
    const thursday = slice[3] ?? slice[0];
    const info = thursday
      ? getIsoWeekInfo(isoToLocalDate(thursday.date))
      : { weekNumber: 1, isoYear: year };
    weeks.push({
      weekNumber: info.weekNumber,
      isoYear: info.isoYear,
      days: slice,
    });
  }
  return weeks;
}

export function localeForLanguage(language: UiLanguage): string {
  return language === 'de' ? 'de-DE' : language === 'en' ? 'en-US' : 'pl-PL';
}

export function capitalizeFirst(text: string): string {
  return text.length > 0 ? text[0]!.toUpperCase() + text.slice(1) : text;
}

export function formatDayHeading(iso: string, language: UiLanguage, compact = false): string {
  const parts = parseIsoDateParts(iso);
  if (!parts) return iso;
  const dt = new Date(parts.year, parts.month, parts.day);
  const raw = dt.toLocaleDateString(localeForLanguage(language), {
    weekday: compact ? 'short' : 'long',
    day: 'numeric',
    month: 'long',
    ...(compact ? {} : { year: 'numeric' }),
  });
  return capitalizeFirst(raw);
}

export function formatWeekRangeLabel(
  weekDays: string[],
  language: UiLanguage,
  compact = false,
): string {
  const first = weekDays[0];
  const last = weekDays[weekDays.length - 1];
  if (!first || !last) return '';
  const startDt = isoToLocalDate(first);
  const endDt = isoToLocalDate(last);
  const sameYear = startDt.getFullYear() === endDt.getFullYear();
  const fmt = new Intl.DateTimeFormat(localeForLanguage(language), {
    day: 'numeric',
    month: 'short',
    ...(!compact || !sameYear ? { year: 'numeric' } : {}),
  });
  if (typeof fmt.formatRange === 'function') {
    return fmt.formatRange(startDt, endDt);
  }
  return `${fmt.format(startDt)} – ${fmt.format(endDt)}`;
}

export function formatMonthHeading(year: number, monthIndex: number, language: UiLanguage): string {
  const dt = new Date(year, monthIndex, 1);
  return capitalizeFirst(
    dt.toLocaleDateString(localeForLanguage(language), { month: 'long', year: 'numeric' }),
  );
}

export function parseTimeToMinutes(timeStr: string | undefined | null): number | null {
  if (!timeStr) return null;
  const m = /^(\d{1,2}):(\d{2})$/.exec(timeStr.trim());
  if (!m) return null;
  const hh = Number(m[1]);
  const mm = Number(m[2]);
  if (hh < 0 || hh > 23 || mm < 0 || mm > 59) return null;
  return hh * 60 + mm;
}

export function formatMinutesToTime(totalMinutes: number): string {
  const clamped = Math.max(0, Math.min(23 * 60 + 59, Math.round(totalMinutes)));
  return `${pad2(Math.floor(clamped / 60))}:${pad2(clamped % 60)}`;
}

export function shiftTimeString(timeStr: string, deltaMinutes: number): string {
  const mins = parseTimeToMinutes(timeStr);
  if (mins === null) return timeStr;
  return formatMinutesToTime(mins + deltaMinutes);
}

export interface TimedLayoutOptions {
  /** No block counts as shorter than this: what is drawn taller than its time needs the room. */
  minMinutes?: number;
  /** "+N" gets the last lane for itself, instead of lying over the blocks in it. */
  overflowLane?: boolean;
}

/**
 * The phone's Week and Day timelines: every block and "+N" is a 44 px touch target, which is 55
 * minutes of the 48 px hour (`--cal-hour`), so none may lie over another.
 */
export const PHONE_TIMED_LAYOUT: TimedLayoutOptions = { minMinutes: 55, overflowLane: true };

/**
 * Greedy lane layout for overlapping timed events on a single day column.
 * Expands blocks rightward into adjacent free lanes and collapses excess beyond `maxLanes`
 * into overflow indicators.
 */
export function layoutTimedBlocks<T>(
  inputs: Array<TimedBlockInput<T>>,
  maxLanes: number,
  { minMinutes = 25, overflowLane = false }: TimedLayoutOptions = {},
): {
  visible: Array<PositionedTimedBlock<T>>;
  overflow: TimedOverflowPill[];
} {
  if (inputs.length === 0) return { visible: [], overflow: [] };

  const sorted = [...inputs]
    .map((item) => ({
      ...item,
      endMinutes: Math.max(item.startMinutes + minMinutes, item.endMinutes),
    }))
    .sort((a, b) => a.startMinutes - b.startMinutes || b.endMinutes - a.endMinutes);

  // Partition into overlapping clusters.
  const clusters: Array<typeof sorted> = [];
  let current: typeof sorted = [];
  let clusterEnd = -1;

  for (const item of sorted) {
    if (current.length === 0 || item.startMinutes < clusterEnd) {
      current.push(item);
      clusterEnd = Math.max(clusterEnd, item.endMinutes);
    } else {
      clusters.push(current);
      current = [item];
      clusterEnd = item.endMinutes;
    }
  }
  if (current.length > 0) clusters.push(current);

  const visible: Array<PositionedTimedBlock<T>> = [];
  const overflow: TimedOverflowPill[] = [];

  const place = (cluster: typeof sorted, lanes: number) => {
    const laneEnds: number[] = [];
    const placed: Array<{ item: (typeof sorted)[number]; lane: number }> = [];
    const hidden: Array<(typeof sorted)[number]> = [];

    for (const item of cluster) {
      let assigned = -1;
      for (let i = 0; i < laneEnds.length; i += 1) {
        if (laneEnds[i]! <= item.startMinutes) {
          assigned = i;
          break;
        }
      }
      if (assigned === -1) {
        if (laneEnds.length < lanes) {
          assigned = laneEnds.length;
          laneEnds.push(item.endMinutes);
        } else {
          hidden.push(item);
          continue;
        }
      } else {
        laneEnds[assigned] = item.endMinutes;
      }
      placed.push({ item, lane: assigned });
    }
    return { placed, hidden, usedLanes: Math.max(1, laneEnds.length) };
  };

  for (const cluster of clusters) {
    let { placed, hidden, usedLanes } = place(cluster, maxLanes);
    let totalLanes = usedLanes;
    if (overflowLane && hidden.length > 0 && maxLanes > 1) {
      ({ placed, hidden, usedLanes } = place(cluster, maxLanes - 1));
      totalLanes = usedLanes + 1;
    }
    for (const entry of placed) {
      let span = 1;
      while (entry.lane + span < usedLanes) {
        const nextLane = entry.lane + span;
        const collides = placed.some(
          (other) =>
            other.lane === nextLane &&
            other.item.startMinutes < entry.item.endMinutes &&
            other.item.endMinutes > entry.item.startMinutes,
        );
        if (collides) break;
        span += 1;
      }
      visible.push({
        id: entry.item.id,
        startMinutes: entry.item.startMinutes,
        endMinutes: entry.item.endMinutes,
        lane: entry.lane,
        laneSpan: span,
        totalLanes,
        data: entry.item.data,
      });
    }

    if (hidden.length > 0) {
      const firstHidden = hidden[0]!;
      overflow.push({
        id: `overflow-${firstHidden.id}`,
        startMinutes: firstHidden.startMinutes,
        endMinutes: Math.min(24 * 60, firstHidden.startMinutes + 30),
        count: hidden.length,
      });
    }
  }

  return { visible, overflow };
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
 * and as a matching reminder/alarm on the same date.
 */
export function deduplicateCalendarItems(items: CalendarItem[]): MergedCalendarItem[] {
  const result: MergedCalendarItem[] = [];

  for (const item of items) {
    const normTitle = normalizeCalendarTitle(item.title);
    const taskKind = isTaskLike(item.kind) || item.done !== undefined || Boolean(item.taskId);
    const reminderKind = isReminderLike(item.kind) || Boolean(item.hasReminder);
    const alarmKind = item.kind === 'alarm' || Boolean(item.isAlarm);
    const resolvedTaskId =
      item.taskId ??
      (taskKind && item.pageId && typeof item.line === 'number' && item.line > 0
        ? `${item.pageId}#L${Math.floor(item.line) - 1}`
        : undefined);

    const existing = result.find((candidate) => {
      if (candidate.date !== item.date) return false;
      if (normalizeCalendarTitle(candidate.title) !== normTitle) return false;
      if (candidate.pageId && item.pageId && candidate.pageId !== item.pageId) return false;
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
      existing.isAlarm = existing.isAlarm || alarmKind;
      if (!existing.taskId && resolvedTaskId) {
        existing.taskId = resolvedTaskId;
      }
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
        ...(resolvedTaskId ? { taskId: resolvedTaskId } : {}),
        hasTask: taskKind,
        hasReminder: reminderKind,
        isOverdue: item.kind === 'overdue',
        isAlarm: alarmKind,
        reminderTime: reminderKind ? item.time : undefined,
        mergedIds: [item.id],
      });
    }
  }

  return result;
}

export const CALENDAR_MODE_STORAGE_KEY = 'brulion.calendar.mode';
export const CALENDAR_ADD_KIND_STORAGE_KEY = 'brulion.calendar.addKind';
export const CALENDAR_LAST_TARGET_STORAGE_KEY = 'brulion.calendar.lastTargetCal';

export function readStoredCalendarMode(): CalendarViewMode {
  try {
    const raw = window.localStorage.getItem(CALENDAR_MODE_STORAGE_KEY);
    if (raw === 'month' || raw === 'week' || raw === 'day' || raw === 'agenda') {
      return raw;
    }
  } catch {
    // ignore storage errors
  }
  return 'month';
}

export function writeStoredCalendarMode(mode: CalendarViewMode): void {
  try {
    window.localStorage.setItem(CALENDAR_MODE_STORAGE_KEY, mode);
  } catch {
    // ignore storage errors
  }
}

export function safeCalendarColor(raw: string | undefined | null): string | undefined {
  if (!raw) return undefined;
  const trimmed = raw.trim();
  return /^#[0-9a-fA-F]{6}$/.test(trimmed) ? trimmed : undefined;
}
