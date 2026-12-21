import {
  AlarmClock,
  AlertCircle,
  BellRing,
  Calendar,
  Hourglass,
  PlaneTakeoff,
  Trash2,
} from 'lucide-react';
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type MutableRefObject,
} from 'react';
import { Button, Chip, Popover } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useOverlay } from './overlayStack';

export type DateChipKind = 'due' | 'scheduled' | 'start' | 'reminder' | 'alarm';

export interface DateChipMenuValue {
  date: string;
  time: string;
  alarm: boolean;
  recurrence: string;
}

export interface DateChipMenuProps {
  open: boolean;
  anchor: { x: number; y: number } | null;
  kind: DateChipKind;
  todayIso: string;
  value: DateChipMenuValue;
  onChange: (next: DateChipMenuValue) => void;
  onRemove: () => void;
  onClose: () => void;
}

const FALLBACK_SELECTORS = [
  '.task-check-btn:not([disabled])',
  '.block-bullet-btn:not([disabled])',
  '.block-actions-btn:not([disabled])',
  'button:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
] as const;

const ASYNC_REMOVE_OBSERVER_MS = 2000;

function isFocusLostOrInside(surface: HTMLElement | null): boolean {
  const current = document.activeElement;
  return (
    current === null ||
    current === document.body ||
    (surface !== null && surface.contains(current)) ||
    (current instanceof HTMLElement && !current.isConnected)
  );
}

/**
 * Moves focus to the highest-priority interactive control remaining in `blockRow` when removing
 * a date chip unmounts the trigger button that opened this menu.
 */
function focusFallbackInBlock(blockRow: HTMLElement | null): boolean {
  if (!blockRow || !blockRow.isConnected) return false;
  for (const selector of FALLBACK_SELECTORS) {
    const fallback = blockRow.querySelector<HTMLElement>(selector);
    if (fallback) {
      fallback.focus({ preventScroll: true });
      return true;
    }
  }
  return false;
}

/**
 * Mounted as the sibling right before `<Popover>` so its layout effect runs BEFORE `<Popover>`
 * moves focus into the surface, capturing the opener chip and enclosing block row for the Remove
 * unmount fallback (both synchronous unmounts in tests and asynchronous RPC unmounts in the app).
 */
function CaptureDateChipOpener({
  open,
  surfaceRef,
  removedRef,
}: {
  open: boolean;
  surfaceRef: MutableRefObject<HTMLDivElement | null>;
  removedRef: MutableRefObject<boolean>;
}) {
  const activeObserverRef = useRef<{ observer: MutationObserver; timer: number } | null>(null);
  const stopObserver = () => {
    if (!activeObserverRef.current) return;
    activeObserverRef.current.observer.disconnect();
    window.clearTimeout(activeObserverRef.current.timer);
    activeObserverRef.current = null;
  };

  useEffect(() => stopObserver, []);

  useLayoutEffect(() => {
    if (!open || typeof document === 'undefined') return;
    stopObserver();

    removedRef.current = false;
    const surface = surfaceRef.current;
    const active = document.activeElement;
    const opener =
      active instanceof HTMLElement && active !== document.body && !surface?.contains(active)
        ? active
        : null;
    const blockRow = opener?.closest<HTMLElement>('[data-block-id]') ?? null;

    return () => {
      const wasRemoved = removedRef.current;
      removedRef.current = false;
      if (!wasRemoved || !blockRow) return;

      if (!opener || !opener.isConnected) {
        if (isFocusLostOrInside(surfaceRef.current)) {
          focusFallbackInBlock(blockRow);
        }
        return;
      }

      if (typeof MutationObserver !== 'undefined') {
        const observer = new MutationObserver(() => {
          if (!opener.isConnected) {
            stopObserver();
            if (isFocusLostOrInside(surfaceRef.current)) {
              focusFallbackInBlock(blockRow);
            }
          }
        });
        observer.observe(blockRow, { childList: true, subtree: true });
        const timer = window.setTimeout(stopObserver, ASYNC_REMOVE_OBSERVER_MS);
        activeObserverRef.current = { observer, timer };
      }
    };
  }, [open, surfaceRef, removedRef]);

  return null;
}

function addLocalDays(iso: string, days: number): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  const base = m ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])) : new Date();
  base.setDate(base.getDate() + days);
  const y = base.getFullYear();
  const mo = String(base.getMonth() + 1).padStart(2, '0');
  const d = String(base.getDate()).padStart(2, '0');
  return `${y}-${mo}-${d}`;
}

// The head of a recurrence rule in English, Polish or German (docs/SYNTAX.md §7, §8); what follows
// it — `on Monday, Friday`, `on the 15th`, `on the last`, `w poniedziałek`, `15.`, `ostatniego`,
// `am Montag`, `when done`, `po wykonaniu`, `nach Erledigung` — is checked loosely (words, numbers,
// commas, dots) and normalised by the core when the line is written.
const EN_UNITS =
  'day|days|weekday|weekdays|week|weeks|month|months|year|years|monday|tuesday|wednesday|thursday|friday|saturday|sunday|mon|tue|wed|thu|fri|sat|sun';
const PL_UNITS =
  'dzień|dni|tydzień|tygodnie|tygodni|miesiąc|miesiące|miesięcy|rok|lata|lat|poniedziałek|wtorek|środę|środa|czwartek|piątek|sobotę|sobota|niedzielę|niedziela|dzień roboczy|dni robocze';
const DE_UNITS =
  'tag|tage|tagen|werktag|werktage|woche|wochen|monat|monate|monaten|jahr|jahre|jahren|montag|dienstag|mittwoch|donnerstag|freitag|samstag|sonntag';
const RECURRENCE_HEAD_RE = new RegExp(
  `^(?:every\\s+(?:other\\s+)?(?:\\d+\\s+)?(?:${EN_UNITS})` +
    `|daily|weekly|monthly|yearly|annually|weekdays` +
    `|co\\s+(?:\\d+\\s+)?(?:${PL_UNITS})|codziennie|w\\s+dni\\s+robocze|w\\s+każd[yąe]\\s+\\p{L}+` +
    `|(?:jeden|jede|jedes|jeder|alle)\\s+(?:\\d+\\s+)?(?:${DE_UNITS})` +
    `|täglich|wöchentlich|monatlich|jährlich|werktags|montags|dienstags|mittwochs|donnerstags|freitags|samstags|sonntags)` +
    `(?![\\p{L}\\p{N}])`,
  'iu',
);
const RECURRENCE_TAIL_RE = /^[\p{L}\p{N}\s.,;:'-]*$/u;

/** Whether `rule` reads as a recurrence rule the core understands (§7). */
export function isValidRecurrenceRule(rule: string): boolean {
  const trimmed = rule.trim().replace(/\s+/g, ' ');
  if (!trimmed) return true;
  const head = RECURRENCE_HEAD_RE.exec(trimmed);
  if (!head) return false;
  return RECURRENCE_TAIL_RE.test(trimmed.slice(head[0].length));
}

/** A whole `YYYY-MM-DD` that names a real day (a date field mid-typing gives `0002-03-04`). */
function isCompleteIsoDate(value: string): boolean {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!m) return false;
  const y = Number(m[1]);
  const mo = Number(m[2]);
  const d = Number(m[3]);
  if (y < 1000 || mo < 1 || mo > 12 || d < 1) return false;
  return d <= new Date(y, mo, 0).getDate();
}

function isCompleteTime(value: string): boolean {
  return /^([01]\d|2[0-3]):[0-5]\d$/.test(value);
}

const RECURRENCE_PRESETS: Array<{ id: 'daily' | 'weekly' | 'monthly' | 'yearly'; rule: string }> = [
  { id: 'daily', rule: 'every day' },
  { id: 'weekly', rule: 'every week' },
  { id: 'monthly', rule: 'every month' },
  { id: 'yearly', rule: 'every year' },
];

export function DateChipMenu({
  open,
  anchor,
  kind,
  todayIso,
  value,
  onChange,
  onRemove,
  onClose,
}: DateChipMenuProps) {
  const { t } = useI18n();
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const removedRef = useRef(false);
  const openRef = useRef(open);
  openRef.current = open;
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  const [date, setDate] = useState(value.date || todayIso);
  const [time, setTime] = useState(value.time || '');
  const [alarm, setAlarm] = useState(value.alarm || kind === 'alarm');
  const [recurrence, setRecurrence] = useState(value.recurrence || '');
  // The rule is checked only once its own field was edited: a rule already in the note never
  // stops the date or the time from being changed.
  const [recurrenceEdited, setRecurrenceEdited] = useState(false);
  const commitDraftsRef = useRef<() => void>(() => {});

  useEffect(() => {
    if (!open) return;
    setDate(value.date || todayIso);
    setTime(value.time || '');
    setAlarm(value.alarm || kind === 'alarm');
    setRecurrence(value.recurrence || '');
    setRecurrenceEdited(false);
  }, [open, value.date, value.time, value.alarm, value.recurrence, kind, todayIso]);

  // Registered in the parent so it sits above Popover's own non-blocking Escape entry on the
  // overlay stack: Escape (including events dispatched straight on `window`) cancels without
  // committing unfinished drafts, while outside presses, focus-out, and Done commit drafts first.
  useOverlay(open, {
    blocking: false,
    onEscape: () => {
      if (!openRef.current) return false;
      openRef.current = false;
      onCloseRef.current();
      return true;
    },
  });

  const tomorrowIso = useMemo(() => addLocalDays(todayIso, 1), [todayIso]);
  const nextWeekIso = useMemo(() => addLocalDays(todayIso, 7), [todayIso]);

  const recurrenceTrimmed = recurrence.trim();
  const recurrenceInvalid = recurrenceEdited && !isValidRecurrenceRule(recurrenceTrimmed);
  const isReminderKind = kind === 'reminder' || kind === 'alarm';

  // The fields are drafts: a value is written when it is complete and the field is left (blur,
  // Enter, Done), never per keystroke. A draft that is not a whole value yet keeps the value
  // the note has.
  const committedDate = value.date || todayIso;
  const committedTime = value.time || '';
  const committedRecurrence = value.recurrence || '';
  const resolvedDate = (d: string) => (isCompleteIsoDate(d) ? d : committedDate);
  const resolvedTime = (tm: string) =>
    tm === '' ? (isReminderKind ? committedTime : '') : isCompleteTime(tm) ? tm : committedTime;
  const resolvedRecurrence = (rule: string, edited: boolean) =>
    !edited || isValidRecurrenceRule(rule) ? rule : committedRecurrence;

  const commit = (patch: Partial<DateChipMenuValue>, recurrenceTouched = recurrenceEdited) => {
    const next: DateChipMenuValue = {
      date: resolvedDate(patch.date ?? date),
      time: resolvedTime(patch.time ?? time),
      alarm: patch.alarm ?? alarm,
      recurrence: resolvedRecurrence(patch.recurrence ?? recurrence, recurrenceTouched),
    };
    if (patch.date !== undefined) setDate(patch.date);
    if (patch.time !== undefined) setTime(patch.time);
    if (patch.recurrence !== undefined) setRecurrence(patch.recurrence);
    setAlarm(next.alarm);
    if (
      next.date === committedDate &&
      next.time === committedTime &&
      next.alarm === (value.alarm || kind === 'alarm') &&
      next.recurrence.trim() === committedRecurrence.trim()
    ) {
      return;
    }
    onChange(next);
  };

  /** Writes what the fields hold (on blur, Enter and Done); an unfinished date or time goes back. */
  const commitDrafts = () => {
    if (!isCompleteIsoDate(date)) setDate(committedDate);
    if (time !== '' && !isCompleteTime(time)) setTime(committedTime);
    commit({});
  };

  commitDraftsRef.current = commitDrafts;

  const handlePopoverClose = () => {
    if (!openRef.current) return;
    openRef.current = false;
    commitDraftsRef.current();
    onClose();
  };

  const handlePopoverKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      if (!openRef.current) return;
      openRef.current = false;
      onClose();
      return;
    }
    // Windows AltGr reports ctrlKey + altKey; contain typed diacritics so they never bubble
    // through the portal to the underlying outliner.
    if (event.getModifierState?.('AltGraph')) {
      event.stopPropagation();
      return;
    }
    if (!event.ctrlKey && !event.metaKey && !event.altKey && Array.from(event.key).length === 1) {
      event.stopPropagation();
    }
  };

  const onFieldKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
      event.preventDefault();
      commitDrafts();
    }
  };

  const kindLabel = (): string => {
    switch (kind) {
      case 'due':
        return t('dateChipKindDue');
      case 'scheduled':
        return t('dateChipKindScheduled');
      case 'start':
        return t('dateChipKindStart');
      case 'alarm':
        return t('dateChipKindAlarm');
      default:
        return t('dateChipKindReminder');
    }
  };

  // The kind's icon is drawn: the note's own emoji are never the interface's (DESIGN.md).
  const kindIcon = () => {
    switch (kind) {
      case 'due':
        return <Calendar size={14} aria-hidden="true" />;
      case 'scheduled':
        return <Hourglass size={14} aria-hidden="true" />;
      case 'start':
        return <PlaneTakeoff size={14} aria-hidden="true" />;
      case 'alarm':
        return <BellRing size={14} aria-hidden="true" />;
      default:
        return <AlarmClock size={14} aria-hidden="true" />;
    }
  };

  const presetLabel = (id: 'daily' | 'weekly' | 'monthly' | 'yearly'): string => {
    switch (id) {
      case 'daily':
        return t('dateChipRecurDaily');
      case 'weekly':
        return t('dateChipRecurWeekly');
      case 'monthly':
        return t('dateChipRecurMonthly');
      case 'yearly':
        return t('dateChipRecurYearly');
    }
  };

  return (
    <>
      <CaptureDateChipOpener open={open} surfaceRef={dialogRef} removedRef={removedRef} />
      <Popover
        open={open}
        onClose={handlePopoverClose}
        anchor={anchor}
        aria-label={t('dateChipMenuAria', { kind: kindLabel() })}
        phone="sheet"
        look="editor"
        className="date-chip-menu"
        testId="date-chip-menu"
        qaName="date-chip-menu"
        estimatedSize={{ width: 292, height: 420 }}
        surfaceRef={dialogRef}
        onKeyDown={handlePopoverKeyDown}
      >
        <div className="date-chip-menu__head" data-kind={kind}>
          <span className="date-chip-menu__head-kind">
            {kindIcon()}
            <span>{kindLabel()}</span>
          </span>
          <span className="date-chip-menu__head-value">
            {date}
            {time ? ` ${time}` : ''}
          </span>
        </div>

        <div className="date-chip-menu__quick">
          <button
            type="button"
            className="date-chip-menu__quick-btn"
            data-testid="date-chip-today"
            onClick={() => commit({ date: todayIso })}
          >
            <span>{t('dateChipToday')}</span>
            <span className="date-chip-menu__quick-date">{todayIso}</span>
          </button>
          <button
            type="button"
            className="date-chip-menu__quick-btn"
            data-testid="date-chip-tomorrow"
            onClick={() => commit({ date: tomorrowIso })}
          >
            <span>{t('dateChipTomorrow')}</span>
            <span className="date-chip-menu__quick-date">{tomorrowIso}</span>
          </button>
          <button
            type="button"
            className="date-chip-menu__quick-btn"
            data-testid="date-chip-next-week"
            onClick={() => commit({ date: nextWeekIso })}
          >
            <span>{t('dateChipNextWeek')}</span>
            <span className="date-chip-menu__quick-date">{nextWeekIso}</span>
          </button>
        </div>

        <div className="date-chip-menu__fields">
          <label className="date-chip-menu__field">
            <span className="date-chip-menu__field-label">{t('dateChipDateLabel')}</span>
            <input
              type="date"
              className="b-field"
              value={date}
              data-testid="date-chip-date"
              onChange={(e) => setDate(e.target.value)}
              onBlur={commitDrafts}
              onKeyDown={onFieldKeyDown}
            />
          </label>

          <label className="date-chip-menu__field">
            <span className="date-chip-menu__field-label">
              <span>{t('dateChipTimeLabel')}</span>
              {!isReminderKind && time ? (
                <button
                  type="button"
                  className="date-chip-menu__time-clear"
                  data-testid="date-chip-time-clear"
                  onClick={(e) => {
                    e.preventDefault();
                    commit({ time: '' });
                  }}
                >
                  {t('dateChipTimeClear')}
                </button>
              ) : null}
            </span>
            <input
              type="time"
              className="b-field"
              value={time}
              required={isReminderKind}
              data-testid="date-chip-time"
              onChange={(e) => setTime(e.target.value)}
              onBlur={commitDrafts}
              onKeyDown={onFieldKeyDown}
            />
          </label>
        </div>

        {isReminderKind ? (
          <button
            type="button"
            role="switch"
            aria-checked={alarm}
            aria-label={t('dateChipAlarmLabel')}
            className="date-chip-menu__alarm"
            data-testid="date-chip-alarm-toggle"
            onClick={() => commit({ alarm: !alarm })}
          >
            <div>
              <div className="date-chip-menu__alarm-title">
                <span>{t('dateChipAlarmLabel')}</span>
                <BellRing size={14} className="eo-menu__hint" aria-hidden="true" />
              </div>
              <div className="date-chip-menu__alarm-desc">{t('dateChipAlarmDesc')}</div>
            </div>
            <span className="date-chip-menu__switch" aria-hidden="true" />
          </button>
        ) : null}

        <div className="date-chip-menu__recur">
          <span className="date-chip-menu__field-label">{t('dateChipRecurLabel')}</span>
          <div className="date-chip-menu__recur-chips">
            {RECURRENCE_PRESETS.map((preset) => {
              const pressed = recurrenceTrimmed.toLowerCase() === preset.rule;
              return (
                <Chip
                  key={preset.id}
                  kind={pressed ? 'tag' : 'neutral'}
                  ariaPressed={pressed}
                  data-testid={`date-chip-recur-${preset.id}`}
                  onClick={() => {
                    setRecurrenceEdited(false);
                    commit({ recurrence: pressed ? '' : preset.rule }, false);
                  }}
                >
                  {presetLabel(preset.id)}
                </Chip>
              );
            })}
          </div>
          <input
            type="text"
            className="b-field"
            value={recurrence}
            placeholder={t('dateChipRecurPlaceholder')}
            aria-invalid={recurrenceInvalid || undefined}
            data-testid="date-chip-recur-input"
            onChange={(e) => {
              setRecurrence(e.target.value);
              setRecurrenceEdited(true);
            }}
            onBlur={commitDrafts}
            onKeyDown={onFieldKeyDown}
          />
          {recurrenceInvalid ? (
            <div className="date-chip-menu__recur-error" role="alert" data-testid="date-chip-recur-error">
              <AlertCircle size={13} aria-hidden="true" />
              <span>{t('dateChipRecurInvalid')}</span>
            </div>
          ) : null}
        </div>

        <div className="date-chip-menu__footer">
          <button
            type="button"
            className="eo-menu__item eo-menu__item--danger"
            style={{ width: 'auto' }}
            data-testid="date-chip-remove"
            onClick={() => {
              openRef.current = false;
              removedRef.current = true;
              onRemove();
              onClose();
            }}
          >
            <span className="eo-menu__icon" aria-hidden="true">
              <Trash2 size={15} />
            </span>
            <span>{t('dateChipRemove')}</span>
          </button>

          <Button
            variant="secondary"
            size="sm"
            data-testid="date-chip-done"
            onClick={() => {
              openRef.current = false;
              commitDrafts();
              onClose();
            }}
          >
            {t('dateChipDone')}
          </Button>
        </div>
      </Popover>
    </>
  );
}
