import { Minus, Plus, Trash2, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { HabitEntry, HabitKind, HabitScheduleKind } from '@/rpc';
import { DiscardConfirm, useDiscardConfirm } from '@/shell/useDiscardConfirm';

type UiScheduleKind = 'note' | 'daily' | 'weekly' | 'days';
type UiTrackingKind = 'check' | 'numeric';

const WEEKDAY_KEYS = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'] as const;
const UNIT_HINTS = ['L', 'min', 'km', 'str.'];

function isNoteOnlySchedule(habit: HabitEntry | null): boolean {
  if (!habit) return false;
  return (
    habit.scheduleKind === 'everyNDays' ||
    habit.scheduleKind === 'monthDay' ||
    habit.scheduleKind === 'timesPerPeriod' ||
    habit.scheduleKind === 'invalid' ||
    (habit.scheduleKind === 'weekdays' && (habit.scheduleInterval ?? 1) > 1)
  );
}

function toUiSchedule(habit: HabitEntry): UiScheduleKind {
  if (isNoteOnlySchedule(habit)) return 'note';
  if (habit.scheduleKind === 'timesPerWeek') return 'weekly';
  if (habit.scheduleKind === 'weekdays') return 'days';
  return 'daily';
}

function toRpcSchedule(kind: Exclude<UiScheduleKind, 'note'>): HabitScheduleKind {
  if (kind === 'weekly') return 'timesPerWeek';
  if (kind === 'days') return 'weekdays';
  return 'daily';
}

function getShortWeekdays(locale: string): string[] {
  // 2024-01-01 is a Monday.
  const fmt = new Intl.DateTimeFormat(locale, { weekday: 'short', timeZone: 'UTC' });
  return Array.from({ length: 7 }, (_, i) => {
    const d = new Date(Date.UTC(2024, 0, 1 + i));
    return fmt.format(d);
  });
}

function normalizedWeekdays(days: readonly number[]): string {
  return [...days].sort((a, b) => a - b).join(',');
}

interface HabitFormBaseline {
  habit: HabitEntry | null;
  name: string;
  schedule: UiScheduleKind;
  targetPerWeek: number;
  weekdaysKey: string;
  tracking: UiTrackingKind;
  goalStr: string;
  unit: string;
}

export interface HabitFormPayload {
  name: string;
  scheduleKind?: HabitScheduleKind;
  targetPerWeek?: number;
  weekdays?: number[];
  kind: HabitKind;
  targetValue?: number;
  unit?: string;
}

export interface HabitFormModalProps {
  open: boolean;
  habit: HabitEntry | null;
  onClose: () => void;
  onSave: (payload: HabitFormPayload) => Promise<boolean>;
  onDelete?: (habitId: string) => Promise<boolean>;
}

export function HabitFormModal({
  open,
  habit,
  onClose,
  onSave,
  onDelete,
}: HabitFormModalProps) {
  const { t, language } = useI18n();
  const locale = language === 'pl' ? 'pl-PL' : language === 'de' ? 'de-DE' : 'en-US';
  const weekdayLabels = useMemo(() => getShortWeekdays(locale), [locale]);

  const [name, setName] = useState('');
  const [schedule, setSchedule] = useState<UiScheduleKind>('daily');
  const [scheduleDirty, setScheduleDirty] = useState(false);
  const [targetPerWeek, setTargetPerWeek] = useState(3);
  const [weekdays, setWeekdays] = useState<number[]>([1, 3, 5]);
  const [tracking, setTracking] = useState<UiTrackingKind>('check');
  const [goalStr, setGoalStr] = useState('2');
  const [unit, setUnit] = useState('');
  const [nameTouched, setNameTouched] = useState(false);
  const [goalTouched, setGoalTouched] = useState(false);
  const [daysError, setDaysError] = useState(false);
  const [saving, setSaving] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [baseline, setBaseline] = useState<HabitFormBaseline | null>(null);

  const hasNoteSchedule = isNoteOnlySchedule(habit);

  const nameInputRef = useRef<HTMLInputElement | null>(null);
  const deleteCancelRef = useRef<HTMLButtonElement | null>(null);

  const title = habit ? t('habitFormTitleEdit') : t('habitFormTitleNew');

  const isDirty = useMemo(() => {
    if (!open || !baseline || baseline.habit !== habit) return false;
    const nameChanged = habit ? name !== baseline.name : name.trim().length > 0;
    const scheduleChanged =
      schedule !== baseline.schedule ||
      (schedule === 'weekly' && targetPerWeek !== baseline.targetPerWeek) ||
      (schedule === 'days' && normalizedWeekdays(weekdays) !== baseline.weekdaysKey);
    const trackingChanged =
      tracking !== baseline.tracking ||
      (tracking === 'numeric' && (goalStr !== baseline.goalStr || unit !== baseline.unit));
    return nameChanged || scheduleChanged || trackingChanged;
  }, [open, baseline, habit, name, schedule, targetPerWeek, weekdays, tracking, goalStr, unit]);

  const busy = saving || deleting;
  const discard = useDiscardConfirm({
    dirty: isDirty,
    open,
    busy,
    formLabel: title,
    fallbackFocusRef: nameInputRef,
    onDiscard: onClose,
  });
  const resetDiscard = discard.reset;

  useEffect(() => {
    if (!open) {
      setBaseline(null);
      resetDiscard();
      return;
    }
    if (habit) {
      const nextName = habit.name;
      const nextSchedule = toUiSchedule(habit);
      const nextTargetPerWeek = Math.max(1, Math.min(7, habit.targetPerWeek || 3));
      const nextWeekdays =
        habit.weekdays && habit.weekdays.length > 0 ? [...habit.weekdays].sort((a, b) => a - b) : [1, 3, 5];
      const nextTracking: UiTrackingKind = habit.kind === 'numeric' ? 'numeric' : 'check';
      const nextGoalStr = habit.targetValue != null ? String(habit.targetValue) : '2';
      const nextUnit = habit.unit ?? '';
      setName(nextName);
      setSchedule(nextSchedule);
      setScheduleDirty(false);
      setTargetPerWeek(nextTargetPerWeek);
      setWeekdays(nextWeekdays);
      setTracking(nextTracking);
      setGoalStr(nextGoalStr);
      setUnit(nextUnit);
      setBaseline({
        habit,
        name: nextName,
        schedule: nextSchedule,
        targetPerWeek: nextTargetPerWeek,
        weekdaysKey: normalizedWeekdays(nextWeekdays),
        tracking: nextTracking,
        goalStr: nextGoalStr,
        unit: nextUnit,
      });
    } else {
      const nextWeekdays = [1, 3, 5];
      setName('');
      setSchedule('daily');
      setScheduleDirty(true);
      setTargetPerWeek(3);
      setWeekdays(nextWeekdays);
      setTracking('check');
      setGoalStr('2');
      setUnit('');
      setBaseline({
        habit: null,
        name: '',
        schedule: 'daily',
        targetPerWeek: 3,
        weekdaysKey: normalizedWeekdays(nextWeekdays),
        tracking: 'check',
        goalStr: '2',
        unit: '',
      });
    }
    setNameTouched(false);
    setGoalTouched(false);
    setDaysError(false);
    setSaving(false);
    setConfirmDelete(false);
    setDeleting(false);
    resetDiscard();
    queueMicrotask(() => {
      nameInputRef.current?.focus();
    });
  }, [open, habit, resetDiscard]);

  useEffect(() => {
    if (confirmDelete) {
      queueMicrotask(() => {
        deleteCancelRef.current?.focus();
      });
    }
  }, [confirmDelete]);

  const parsedGoal = Number.parseFloat(goalStr.replace(',', '.'));
  const nameInvalid = name.trim().length === 0;
  const goalInvalid = tracking === 'numeric' && (!Number.isFinite(parsedGoal) || parsedGoal <= 0);
  const daysInvalid = schedule === 'days' && weekdays.length === 0;

  const previewText = useMemo(() => {
    const parts: string[] = [];
    if (schedule === 'note' && habit) {
      parts.push(
        habit.scheduleKind === 'invalid'
          ? t('habitsScheduleNotUnderstood', { schedule: habit.scheduleRaw ?? '' })
          : (habit.scheduleLabel ?? t('habitFormScheduleFromNote')),
      );
    } else if (schedule === 'daily') {
      parts.push(t('habitsScheduleDaily'));
    } else if (schedule === 'weekly') {
      parts.push(t('habitsSchedulePerWeek', { count: targetPerWeek }));
    } else {
      const sorted = [...weekdays].sort((a, b) => a - b);
      const labels = sorted.map((d) => weekdayLabels[d - 1] ?? String(d));
      parts.push(labels.length > 0 ? labels.join(' · ') : '—');
    }
    if (tracking === 'numeric' && Number.isFinite(parsedGoal) && parsedGoal > 0) {
      parts.push(unit.trim() ? `${parsedGoal} ${unit.trim()}` : String(parsedGoal));
    }
    return parts.join(' · ');
  }, [schedule, habit, targetPerWeek, weekdays, weekdayLabels, tracking, parsedGoal, unit, t]);

  const toggleWeekday = (isoDay: number) => {
    setDaysError(false);
    setScheduleDirty(true);
    setWeekdays((prev) =>
      prev.includes(isoDay) ? prev.filter((d) => d !== isoDay) : [...prev, isoDay].sort((a, b) => a - b),
    );
  };

  const handleSubmit = async (e?: React.FormEvent) => {
    e?.preventDefault();
    setNameTouched(true);
    setGoalTouched(true);
    if (daysInvalid) setDaysError(true);
    if (nameInvalid || goalInvalid || daysInvalid || saving) return;

    const sendSchedule = !habit || (scheduleDirty && schedule !== 'note');
    const rpcScheduleKind =
      sendSchedule && schedule !== 'note' ? toRpcSchedule(schedule) : undefined;

    setSaving(true);
    try {
      const ok = await onSave({
        name: name.trim(),
        ...(sendSchedule && rpcScheduleKind !== undefined
          ? {
              scheduleKind: rpcScheduleKind,
              targetPerWeek:
                schedule === 'daily'
                  ? 7
                  : schedule === 'weekly'
                    ? targetPerWeek
                    : Math.max(1, weekdays.length),
              weekdays: schedule === 'days' ? [...weekdays].sort((a, b) => a - b) : [],
            }
          : {}),
        kind: tracking === 'numeric' ? 'numeric' : 'boolean',
        targetValue: tracking === 'numeric' ? parsedGoal : undefined,
        unit: tracking === 'numeric' ? unit.trim() || undefined : undefined,
      });
      if (ok) {
        discard.reset();
        onClose();
      }
    } finally {
      setSaving(false);
    }
  };

  const handleConfirmDelete = async () => {
    if (!habit || !onDelete || deleting) return;
    setDeleting(true);
    try {
      const ok = await onDelete(habit.id);
      if (ok) {
        discard.reset();
        onClose();
      }
    } finally {
      setDeleting(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={discard.requestClose}
      onEscape={() => {
        if (confirmDelete) {
          if (deleting) return true;
          setConfirmDelete(false);
          return true;
        }
        return discard.handleEscape();
      }}
      ariaLabel={title}
      className="b-modal--habit-form"
    >
      <form
        className="suite-modal habit-form"
        data-testid="habit-form-modal"
        onSubmit={(e) => void handleSubmit(e)}
        noValidate
      >
        <div className="suite-modal__head">
          <h2 className="suite-modal__title">{title}</h2>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-label={t('close')}
            disabled={busy}
            icon={<X size={16} />}
            onClick={discard.requestClose}
          />
        </div>

        <div className="suite-modal__body">
          <div className="suite-field-group">
            <label htmlFor="habit-form-name" className="suite-field-label">
              {t('habitFormName')}
            </label>
            <input
              ref={nameInputRef}
              id="habit-form-name"
              type="text"
              className="b-field"
              data-testid="habit-form-name"
              placeholder={t('habitFormNamePlaceholder')}
              value={name}
              aria-invalid={nameTouched && nameInvalid ? 'true' : undefined}
              aria-describedby={nameTouched && nameInvalid ? 'habit-form-name-error' : undefined}
              onChange={(e) => setName(e.target.value)}
              onBlur={() => setNameTouched(true)}
            />
            {nameTouched && nameInvalid ? (
              <span id="habit-form-name-error" className="suite-field-error" role="alert">
                {t('habitFormNameRequired')}
              </span>
            ) : null}
          </div>

          <div className="suite-field-group">
            <span className="suite-field-label">{t('habitFormSchedule')}</span>
            <SegmentedControl<UiScheduleKind>
              role="radiogroup"
              block
              testIdPrefix="habit-form-schedule"
              ariaLabel={t('habitFormSchedule')}
              value={schedule}
              onChange={(next) => {
                setSchedule(next);
                setScheduleDirty(next !== 'note');
                setDaysError(false);
              }}
              options={[
                ...(hasNoteSchedule
                  ? [{ value: 'note' as const, label: t('habitFormScheduleFromNote') }]
                  : []),
                { value: 'daily', label: t('habitFormScheduleDaily') },
                { value: 'weekly', label: t('habitFormScheduleWeekly') },
                { value: 'days', label: t('habitFormScheduleDays') },
              ]}
            />

            {schedule === 'weekly' ? (
              <div className="suite-inline-row">
                <div className="suite-stepper">
                  <button
                    type="button"
                    className="suite-stepper__btn"
                    data-testid="habit-form-target-dec"
                    aria-label={t('habitsNumericDecAria', { name: t('habitFormTimesPerWeek') })}
                    disabled={targetPerWeek <= 1}
                    onClick={() => {
                      setScheduleDirty(true);
                      setTargetPerWeek((v) => Math.max(1, v - 1));
                    }}
                  >
                    <Minus size={14} />
                  </button>
                  <span
                    className="suite-stepper__value voice-meta"
                    data-testid="habit-form-target-value"
                  >
                    {targetPerWeek}
                  </span>
                  <button
                    type="button"
                    className="suite-stepper__btn"
                    data-testid="habit-form-target-inc"
                    aria-label={t('habitsNumericIncAria', { name: t('habitFormTimesPerWeek') })}
                    disabled={targetPerWeek >= 7}
                    onClick={() => {
                      setScheduleDirty(true);
                      setTargetPerWeek((v) => Math.min(7, v + 1));
                    }}
                  >
                    <Plus size={14} />
                  </button>
                </div>
                <span className="habit-row__schedule">{t('habitFormTimesPerWeek')}</span>
              </div>
            ) : null}

            {schedule === 'days' ? (
              <div className="suite-field-group">
                <div className="habit-form__weekdays" role="group" aria-label={t('habitFormScheduleDays')}>
                  {WEEKDAY_KEYS.map((key, idx) => {
                    const isoDay = idx + 1;
                    const pressed = weekdays.includes(isoDay);
                    return (
                      <button
                        key={key}
                        type="button"
                        className="habit-form__weekday"
                        data-testid={`habit-form-weekday-${key}`}
                        aria-pressed={pressed}
                        onClick={() => toggleWeekday(isoDay)}
                      >
                        {weekdayLabels[idx]}
                      </button>
                    );
                  })}
                </div>
                {daysError && daysInvalid ? (
                  <span className="suite-field-error" role="alert">
                    {t('habitFormDaysRequired')}
                  </span>
                ) : null}
              </div>
            ) : null}
          </div>

          <div className="suite-field-group">
            <span className="suite-field-label">{t('habitFormTracking')}</span>
            <SegmentedControl<UiTrackingKind>
              role="radiogroup"
              testIdPrefix="habit-form-tracking"
              ariaLabel={t('habitFormTracking')}
              value={tracking}
              onChange={(next) => setTracking(next)}
              options={[
                { value: 'check', label: t('habitFormTrackingCheck') },
                { value: 'numeric', label: t('habitFormTrackingNumeric') },
              ]}
            />

            {tracking === 'numeric' ? (
              <div className="habit-form__pair">
                <div className="suite-field-group">
                  <label htmlFor="habit-form-goal" className="suite-field-label">
                    {t('habitFormGoal')}
                  </label>
                  <input
                    id="habit-form-goal"
                    type="text"
                    inputMode="decimal"
                    className="b-field voice-meta"
                    data-testid="habit-form-goal"
                    value={goalStr}
                    aria-invalid={goalTouched && goalInvalid ? 'true' : undefined}
                    aria-describedby={goalTouched && goalInvalid ? 'habit-form-goal-error' : undefined}
                    onChange={(e) => setGoalStr(e.target.value)}
                    onBlur={() => setGoalTouched(true)}
                  />
                  {goalTouched && goalInvalid ? (
                    <span id="habit-form-goal-error" className="suite-field-error" role="alert">
                      {t('habitFormGoalInvalid')}
                    </span>
                  ) : null}
                </div>
                <div className="suite-field-group">
                  <label htmlFor="habit-form-unit" className="suite-field-label">
                    {t('habitFormUnit')}
                  </label>
                  <input
                    id="habit-form-unit"
                    type="text"
                    list="habit-form-unit-hints"
                    className="b-field"
                    data-testid="habit-form-unit"
                    placeholder="L, min, km"
                    value={unit}
                    onChange={(e) => setUnit(e.target.value)}
                  />
                  <datalist id="habit-form-unit-hints">
                    {UNIT_HINTS.map((hint) => (
                      <option key={hint} value={hint}>
                        {hint}
                      </option>
                    ))}
                  </datalist>
                </div>
              </div>
            ) : null}
          </div>

          <div className="habit-form__preview" data-testid="habit-form-preview">
            {previewText}
          </div>
        </div>

        <div className="suite-modal__footer">
          {discard.confirming ? (
            <DiscardConfirm
              discard={discard}
              busy={busy}
              testId="habit-form-discard-confirm"
              confirmTestId="habit-form-discard-btn"
              keepTestId="habit-form-discard-keep"
            />
          ) : confirmDelete && habit && onDelete ? (
            <div className="habit-form__delete-confirm">
              <span className="suite-field-label">{t('habitFormDeleteConfirm')}</span>
              <div className="suite-inline-row">
                <Button
                  ref={deleteCancelRef}
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="habit-form-delete-cancel"
                  onClick={() => setConfirmDelete(false)}
                >
                  {t('commonCancel')}
                </Button>
                <Button
                  type="button"
                  variant="danger"
                  size="sm"
                  data-testid="habit-form-delete-confirm"
                  disabled={deleting}
                  icon={deleting ? <Spinner size={14} /> : <Trash2 size={14} />}
                  onClick={() => void handleConfirmDelete()}
                >
                  {t('commonDelete')}
                </Button>
              </div>
            </div>
          ) : (
            <>
              <div>
                {habit && onDelete ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="suite-danger-text-btn"
                    data-testid="habit-form-delete"
                    icon={<Trash2 size={14} />}
                    onClick={() => setConfirmDelete(true)}
                  >
                    {t('habitFormDelete')}
                  </Button>
                ) : null}
              </div>
              <div className="suite-inline-row">
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="habit-form-cancel"
                  disabled={busy}
                  onClick={discard.requestClose}
                >
                  {t('commonCancel')}
                </Button>
                <Button
                  type="submit"
                  variant="primary"
                  size="sm"
                  data-testid="habit-form-save"
                  disabled={saving || !name.trim()}
                  icon={saving ? <Spinner size={14} /> : undefined}
                >
                  {habit ? t('commonSave') : t('habitsAddBtn')}
                </Button>
              </div>
            </>
          )}
        </div>
      </form>
    </Modal>
  );
}
