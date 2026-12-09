import { AlertCircle, Trash2 } from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react';
import { Button, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { useViewport } from './useViewport';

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

function addLocalDays(iso: string, days: number): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  const base = m ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])) : new Date();
  base.setDate(base.getDate() + days);
  const y = base.getFullYear();
  const mo = String(base.getMonth() + 1).padStart(2, '0');
  const d = String(base.getDate()).padStart(2, '0');
  return `${y}-${mo}-${d}`;
}

const VALID_RECURRENCE_RE =
  /^(?:every\s+(?:\d+\s+)?(?:day|days|week|weeks|month|months|year|years|weekday|weekdays|monday|tuesday|wednesday|thursday|friday|saturday|sunday)|co\s+(?:\d+\s+)?(?:dzień|dni|tydzień|tygodnie|tygodni|miesiąc|miesiące|miesięcy|rok|lata|lat)|alle\s+(?:\d+\s+)?(?:tag|tage|woche|wochen|monat|monate|jahr|jahre)|daily|weekly|monthly|yearly|codziennie|co tydzień|co miesiąc|co rok|täglich|wöchentlich|monatlich|jährlich)$/i;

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
  const viewport = useViewport();
  const isMobile = viewport.mode === 'phone';
  const dialogRef = useRef<HTMLDivElement | null>(null);

  const [date, setDate] = useState(value.date || todayIso);
  const [time, setTime] = useState(value.time || '');
  const [alarm, setAlarm] = useState(value.alarm || kind === 'alarm');
  const [recurrence, setRecurrence] = useState(value.recurrence || '');

  useAndroidBackHandler(open && isMobile, BACK_PRIORITY.MODAL, onClose);

  useEffect(() => {
    if (!open) return;
    setDate(value.date || todayIso);
    setTime(value.time || '');
    setAlarm(value.alarm || kind === 'alarm');
    setRecurrence(value.recurrence || '');
  }, [open, value.date, value.time, value.alarm, value.recurrence, kind, todayIso]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (dialogRef.current && !dialogRef.current.contains(event.target as Node)) {
        onClose();
      }
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
    };
  }, [open, onClose]);

  const tomorrowIso = useMemo(() => addLocalDays(todayIso, 1), [todayIso]);
  const nextWeekIso = useMemo(() => addLocalDays(todayIso, 7), [todayIso]);

  const recurrenceTrimmed = recurrence.trim();
  const recurrenceInvalid =
    recurrenceTrimmed.length > 0 && !VALID_RECURRENCE_RE.test(recurrenceTrimmed);

  if (!open) return null;

  const isReminderKind = kind === 'reminder' || kind === 'alarm';

  const commit = (patch: Partial<DateChipMenuValue>) => {
    const next: DateChipMenuValue = {
      date: patch.date ?? date,
      time: patch.time ?? time,
      alarm: patch.alarm ?? alarm,
      recurrence: patch.recurrence ?? recurrence,
    };
    setDate(next.date);
    setTime(next.time);
    setAlarm(next.alarm);
    setRecurrence(next.recurrence);
    const trimmedRec = next.recurrence.trim();
    if (!trimmedRec || VALID_RECURRENCE_RE.test(trimmedRec)) {
      onChange(next);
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

  const kindGlyph = (): string => {
    switch (kind) {
      case 'due':
        return '📅';
      case 'scheduled':
        return '⏳';
      case 'start':
        return '🛫';
      case 'alarm':
        return '⏰!';
      default:
        return '⏰';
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

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  };

  const style: CSSProperties | undefined =
    !isMobile && anchor
      ? {
          left: Math.max(8, Math.min(anchor.x, (typeof window !== 'undefined' ? window.innerWidth : 1200) - 300)),
          top: Math.max(8, Math.min(anchor.y, (typeof window !== 'undefined' ? window.innerHeight : 800) - 420)),
        }
      : undefined;

  const content = (
    <div
      ref={dialogRef}
      className={isMobile ? 'eo-sheet date-chip-menu' : 'eo-popover date-chip-menu'}
      role="dialog"
      aria-label={t('dateChipMenuAria', { kind: kindLabel() })}
      data-testid="date-chip-menu"
      data-kind={kind}
      style={style}
      onKeyDown={handleKeyDown}
    >
      {isMobile ? <div className="eo-sheet__grabber" aria-hidden="true" /> : null}

      <div className="date-chip-menu__head">
        <span>
          {kindGlyph()} {kindLabel()}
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
            onChange={(e) => commit({ date: e.target.value })}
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
            onChange={(e) => commit({ time: e.target.value })}
          />
        </label>
      </div>

      {isReminderKind ? (
        <button
          type="button"
          role="switch"
          aria-checked={alarm}
          className="date-chip-menu__alarm"
          data-testid="date-chip-alarm-toggle"
          onClick={() => commit({ alarm: !alarm })}
        >
          <div>
            <div className="date-chip-menu__alarm-title">
              <span>{t('dateChipAlarmLabel')}</span>
              <span className="eo-menu__hint">⏰!</span>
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
                onClick={() => commit({ recurrence: pressed ? '' : preset.rule })}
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
          onChange={(e) => commit({ recurrence: e.target.value })}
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
            onRemove();
            onClose();
          }}
        >
          <span className="eo-menu__icon" aria-hidden="true">
            <Trash2 size={15} />
          </span>
          <span>{t('dateChipRemove')}</span>
        </button>

        <Button variant="secondary" size="sm" data-testid="date-chip-done" onClick={onClose}>
          {t('dateChipDone')}
        </Button>
      </div>
    </div>
  );

  if (isMobile) {
    return (
      <div
        className="eo-sheet-backdrop"
        onClick={(e) => {
          if (e.target === e.currentTarget) onClose();
        }}
      >
        {content}
      </div>
    );
  }

  return content;
}
