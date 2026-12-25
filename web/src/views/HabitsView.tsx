import { AlertTriangle, Check, ChevronLeft, ChevronRight, Flame, Minus, Pencil, Plus } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button, Chip, EmptyState, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, type HabitEntry, type HabitLogState, type HabitStreakUnit } from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { ReadAgainButton } from '@/shell/ReadAgainButton';
import { useAppStore } from '@/store/appStore';
import { HabitFormModal, type HabitFormPayload } from './HabitFormModal';
import '@/styles/views/HabitsView.css';

type HabitsMode = '14d' | 'month' | 'year';

function dateForDayIndex(todayIso: string, index: number, totalDays: number): string {
  const baseMs = Date.parse(`${todayIso}T00:00:00Z`);
  if (Number.isNaN(baseMs)) return todayIso;
  const offset = totalDays - 1 - index;
  const d = new Date(baseMs - offset * 86_400_000);
  return d.toISOString().slice(0, 10);
}

function parseIsoDate(iso: string): Date {
  const [y, m, d] = iso.split('-').map((n) => Number.parseInt(n, 10));
  return new Date(Date.UTC(y || 2026, (m || 1) - 1, d || 1));
}

function formatIsoUtc(d: Date): string {
  return d.toISOString().slice(0, 10);
}

/**
 * `iso` when it is a real calendar date written `YYYY-MM-DD`, otherwise the device's local date,
 * so a malformed `today` never yields an empty, impossible ("2026-02-30") or NaN day in the grids.
 */
function validTodayIso(iso: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (m && formatIsoUtc(new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3])))) === iso) {
    return iso;
  }
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

function isoWeekday(date: Date): number {
  const day = date.getUTCDay();
  return day === 0 ? 7 : day;
}

function niceNumericStep(targetValue?: number): number {
  const target = targetValue ?? 1;
  if (target <= 0) return 1;
  const raw = target / 4;
  if (raw < 0.5) return 0.25;
  if (raw < 1) return 0.5;
  if (raw < 2) return 1;
  if (raw < 5) return Math.round(raw);
  return Math.max(1, Math.round(raw / 5) * 5);
}

function formatNum(n: number): string {
  return Number.isInteger(n) ? String(n) : Number(n.toFixed(2)).toString();
}

function resolveCompletionRate(habit: HabitEntry): number | null {
  if (habit.completionRate !== undefined) {
    return habit.completionRate;
  }
  return habit.completionRate30d;
}

function getShortWeekdays(locale: string): string[] {
  const fmt = new Intl.DateTimeFormat(locale, { weekday: 'short', timeZone: 'UTC' });
  return Array.from({ length: 7 }, (_, i) => fmt.format(new Date(Date.UTC(2024, 0, 1 + i))));
}

function getNarrowWeekdays(locale: string): string[] {
  const fmt = new Intl.DateTimeFormat(locale, { weekday: 'narrow', timeZone: 'UTC' });
  return Array.from({ length: 7 }, (_, i) => fmt.format(new Date(Date.UTC(2024, 0, 1 + i))));
}

interface ValuePopoverState {
  habit: HabitEntry;
  date: string;
}

export function HabitsView() {
  const { t, tp, language } = useI18n();
  const locale = language === 'pl' ? 'pl-PL' : language === 'de' ? 'de-DE' : 'en-US';
  const habits = useAppStore((s) => s.habits);
  const storeToday = useAppStore((s) => s.habitsToday);
  const today = useMemo(() => validTodayIso(storeToday), [storeToday]);
  const extensions = useAppStore((s) => s.extensions);
  const toggleExtension = useAppStore((s) => s.toggleExtension);
  const fileProblem = useAppStore((s) => s.habitsFileProblem);
  const loadHabits = useAppStore((s) => s.loadHabits);
  const toggleHabit = useAppStore((s) => s.toggleHabit);
  const createHabit = useAppStore((s) => s.createHabit);
  const updateHabit = useAppStore((s) => s.updateHabit);
  const deleteHabit = useAppStore((s) => s.deleteHabit);
  const logHabit = useAppStore((s) => s.logHabit);
  const pushToast = useAppStore((s) => s.pushToast);
  const paletteOpen = useAppStore((s) => s.paletteOpen);
  const switcherOpen = useAppStore((s) => s.switcherOpen);
  const shortcutsOpen = useAppStore((s) => s.shortcutsOpen);

  const habitsExtension = useMemo(
    () =>
      extensions.find(
        (ext) =>
          ext.id === 'nawyki' ||
          ext.id === 'ext-habits' ||
          ext.id === 'habits' ||
          /^(nawyki|habits|gewohnheiten)$/i.test(ext.name.trim()),
      ) ?? null,
    [extensions],
  );
  const pluginDisabled = habitsExtension !== null && !habitsExtension.enabled;

  const [mode, setMode] = useState<HabitsMode>('14d');
  const [formOpen, setFormOpen] = useState(false);
  const [editingHabit, setEditingHabit] = useState<HabitEntry | null>(null);
  const [inlineNumericId, setInlineNumericId] = useState<string | null>(null);
  const [inlineNumericVal, setInlineNumericVal] = useState('');
  const [valuePopover, setValuePopover] = useState<ValuePopoverState | null>(null);
  const [popoverInput, setPopoverInput] = useState('');
  const [popoverError, setPopoverError] = useState<string | null>(null);
  const valuePopoverRef = useRef<HTMLDivElement | null>(null);
  const titleRef = useRef<HTMLHeadingElement | null>(null);

  useAndroidBackHandler(Boolean(valuePopover), BACK_PRIORITY.POPOVER, () => {
    setValuePopover(null);
  });

  useEffect(() => {
    if (!valuePopover) return;
    const onPointerDown = (event: MouseEvent) => {
      if (valuePopoverRef.current && !valuePopoverRef.current.contains(event.target as Node)) {
        setValuePopover(null);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setValuePopover(null);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [valuePopover]);

  const todayDate = useMemo(() => parseIsoDate(today), [today]);
  const [monthYear, setMonthYear] = useState(() => ({
    year: todayDate.getUTCFullYear(),
    month: todayDate.getUTCMonth(),
  }));

  useEffect(() => {
    setMonthYear({
      year: todayDate.getUTCFullYear(),
      month: todayDate.getUTCMonth(),
    });
  }, [todayDate]);

  const yearScrollRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  useEffect(() => {
    if (mode !== 'year') return;
    for (const el of yearScrollRefs.current.values()) {
      el.scrollLeft = el.scrollWidth;
    }
  }, [mode, habits.length]);

  const weekdayShort = useMemo(() => getShortWeekdays(locale), [locale]);
  const weekdayNarrow = useMemo(() => getNarrowWeekdays(locale), [locale]);

  const formatStreak = useCallback(
    (count: number, unit?: HabitStreakUnit): string => {
      switch (unit) {
        case 'times':
          return tp('habitsStreakTime', count);
        case 'weeks':
          return tp('habitsStreakWeek', count);
        case 'months':
          return tp('habitsStreakMonth', count);
        case 'years':
          return tp('habitsStreakYear', count);
        case 'days':
        default:
          return tp('habitsStreakDay', count);
      }
    },
    [tp],
  );

  const formatScheduleSubtitle = useCallback(
    (habit: HabitEntry): string => {
      if (habit.scheduleKind === 'invalid') {
        return t('habitsScheduleNotUnderstood', { schedule: habit.scheduleRaw ?? '' });
      }
      const parts: string[] = [];
      if (habit.scheduleLabel) {
        parts.push(habit.scheduleLabel);
      } else {
        const sched = habit.scheduleKind ?? (habit.targetPerWeek >= 7 ? 'daily' : 'timesPerWeek');
        if (sched === 'daily') {
          parts.push(t('habitsScheduleDaily'));
        } else if (sched === 'weekdays' && habit.weekdays && habit.weekdays.length > 0) {
          parts.push(
            [...habit.weekdays]
              .sort((a, b) => a - b)
              .map((d) => weekdayShort[d - 1] ?? String(d))
              .join(' · '),
          );
        } else {
          parts.push(t('habitsSchedulePerWeek', { count: habit.targetPerWeek }));
        }
      }
      if (habit.kind === 'numeric' && habit.targetValue != null) {
        if (habit.scheduleKind === 'daily' && !habit.scheduleLabel) {
          return t('habitsSchedulePerDay', {
            target: formatNum(habit.targetValue),
            unit: habit.unit ?? '',
          }).trim();
        }
        parts.push(`${formatNum(habit.targetValue)} ${habit.unit ?? ''}`.trim());
      }
      return parts.join(' · ');
    },
    [t, weekdayShort],
  );

  const isCurrentMonth =
    monthYear.year === todayDate.getUTCFullYear() &&
    monthYear.month === todayDate.getUTCMonth();

  const shiftMonth = useCallback(
    (delta: number) => {
      setMonthYear((prev) => {
        const next = new Date(Date.UTC(prev.year, prev.month + delta, 1));
        const curY = todayDate.getUTCFullYear();
        const curM = todayDate.getUTCMonth();
        if (
          next.getUTCFullYear() > curY ||
          (next.getUTCFullYear() === curY && next.getUTCMonth() > curM)
        ) {
          return prev;
        }
        return { year: next.getUTCFullYear(), month: next.getUTCMonth() };
      });
    },
    [todayDate],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        pluginDisabled ||
        formOpen ||
        valuePopover ||
        paletteOpen ||
        switcherOpen ||
        shortcutsOpen ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey
      ) {
        return;
      }
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable ||
          target.closest('[role="dialog"], [role="alertdialog"]'))
      ) {
        return;
      }
      if (event.key === 'n' || event.key === 'N') {
        // No new habit can be written to a file that cannot be read: the button is not there either.
        if (fileProblem) return;
        event.preventDefault();
        setEditingHabit(null);
        setFormOpen(true);
      } else if (event.key === '1') {
        setMode('14d');
      } else if (event.key === '2') {
        setMode('month');
      } else if (event.key === '3') {
        setMode('year');
      } else if (mode === 'month' && event.key === '[') {
        event.preventDefault();
        shiftMonth(-1);
      } else if (mode === 'month' && event.key === ']') {
        event.preventDefault();
        shiftMonth(1);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    pluginDisabled,
    fileProblem,
    formOpen,
    valuePopover,
    paletteOpen,
    switcherOpen,
    shortcutsOpen,
    mode,
    shiftMonth,
  ]);

  const stats = useMemo(() => {
    const validHabits = habits.filter((h) => h.scheduleKind !== 'invalid');
    const doneToday = validHabits.filter((h) => h.completedToday).length;
    let bestStreak = 0;
    let bestStreakUnit: HabitStreakUnit = 'days';
    for (const h of validHabits) {
      const candidate = h.bestStreak ?? h.streak;
      if (candidate > bestStreak) {
        bestStreak = candidate;
        bestStreakUnit = h.streakUnit ?? 'days';
      }
    }
    const ratios: number[] = [];
    for (const h of validHabits) {
      if (h.targetPerWeek > 0) {
        const last7 = h.last14Days.slice(-7).filter(Boolean).length;
        ratios.push(Math.min(1, last7 / h.targetPerWeek));
      } else {
        const rate = resolveCompletionRate(h);
        if (rate !== null) {
          ratios.push(Math.min(1, rate / 100));
        }
      }
    }
    const weeklyPct =
      validHabits.length === 0
        ? 0
        : ratios.length === 0
          ? null
          : Math.round((ratios.reduce((acc, r) => acc + r, 0) / ratios.length) * 100);
    return { doneToday, bestStreak, bestStreakUnit, weeklyPct, totalValid: validHabits.length };
  }, [habits]);

  // A change that the file of the habits refused (`store_unreadable`, `store_too_large`,
  // `store_changed`) says so in the shell's words; the view then shows what is in the file.
  const sayNotSaved = (err?: unknown) => {
    const refused = err === undefined ? null : normalizeRpcError(err);
    pushToast({
      id: `habit-err-${Date.now()}`,
      message: refused?.code?.startsWith('store_') ? refused.message : t('habitsSaveFailed'),
      tone: 'warning',
    });
    if (refused) void loadHabits();
  };

  const tickHabit = async (habitId: string, date?: string) => {
    try {
      await toggleHabit(habitId, date);
    } catch (err) {
      sayNotSaved(err);
    }
  };

  const handleOpenCreate = () => {
    setEditingHabit(null);
    setFormOpen(true);
  };

  const handleOpenEdit = (habit: HabitEntry) => {
    setEditingHabit(habit);
    setFormOpen(true);
  };

  const handleSaveHabit = async (payload: HabitFormPayload): Promise<boolean> => {
    try {
      if (editingHabit) {
        const updated = await updateHabit({
          habitId: editingHabit.id,
          // The name as it stood when the form was opened is no new one, whatever tags the habit is
          // shown with by now.
          ...(payload.name !== editingHabit.name ? { name: payload.name } : {}),
          ...(payload.scheduleKind !== undefined ? { scheduleKind: payload.scheduleKind } : {}),
          ...(payload.targetPerWeek !== undefined ? { targetPerWeek: payload.targetPerWeek } : {}),
          ...(payload.weekdays !== undefined ? { weekdays: payload.weekdays } : {}),
          kind: payload.kind,
          targetValue: payload.targetValue,
          unit: payload.unit,
        });
        if (!updated) {
          sayNotSaved();
          return false;
        }
      } else {
        const created = await createHabit({
          name: payload.name,
          scheduleKind: payload.scheduleKind ?? 'daily',
          targetPerWeek: payload.targetPerWeek ?? 7,
          weekdays: payload.weekdays ?? [],
          kind: payload.kind,
          targetValue: payload.targetValue,
          unit: payload.unit,
          writeToMarkdown: true,
        });
        if (!created) {
          sayNotSaved();
          return false;
        }
      }
      pushToast({ id: `habit-saved-${Date.now()}`, message: t('habitFormSavedToast'), tone: 'success' });
      return true;
    } catch (err) {
      sayNotSaved(err);
      return false;
    }
  };

  const handleDeleteHabit = async (habitId: string): Promise<boolean> => {
    try {
      const ok = await deleteHabit(habitId);
      if (ok) {
        pushToast({
          id: `habit-del-${Date.now()}`,
          message: t('habitFormDeletedToast'),
          tone: 'neutral',
        });
      } else {
        sayNotSaved();
      }
      return ok;
    } catch (err) {
      sayNotSaved(err);
      return false;
    }
  };

  const handleStepNumeric = async (habit: HabitEntry, delta: number) => {
    const current = habit.todayValue ?? (habit.valuesByDate?.[today] ?? 0);
    const next = Math.max(0, Number((current + delta).toFixed(2)));
    try {
      const res = await logHabit({
        habitId: habit.id,
        date: today,
        state: next > 0 ? 'done' : 'clear',
        value: next,
      });
      if (!res) {
        sayNotSaved();
      }
    } catch (err) {
      sayNotSaved(err);
    }
  };

  const commitInlineNumeric = async (habit: HabitEntry) => {
    const parsed = Number.parseFloat(inlineNumericVal.replace(',', '.'));
    setInlineNumericId(null);
    if (!Number.isFinite(parsed) || parsed < 0) return;
    try {
      const res = await logHabit({
        habitId: habit.id,
        date: today,
        state: parsed > 0 ? 'done' : 'clear',
        value: parsed,
      });
      if (!res) {
        sayNotSaved();
      }
    } catch (err) {
      sayNotSaved(err);
    }
  };

  const cycleBooleanCell = async (habit: HabitEntry, date: string) => {
    const doneSet = new Set(habit.completedDates ?? []);
    const skipSet = new Set(habit.skippedDates ?? []);
    const nextState: HabitLogState = doneSet.has(date)
      ? 'skipped'
      : skipSet.has(date)
        ? 'clear'
        : 'done';
    try {
      const res = await logHabit({ habitId: habit.id, date, state: nextState });
      if (!res) {
        sayNotSaved();
      }
    } catch (err) {
      sayNotSaved(err);
    }
  };

  const openNumericPopover = (habit: HabitEntry, date: string) => {
    const current = habit.valuesByDate?.[date];
    setPopoverInput(current != null ? String(current) : String(habit.targetValue ?? 1));
    setPopoverError(null);
    setValuePopover({ habit, date });
  };

  const handlePopoverAction = async (state: HabitLogState) => {
    if (!valuePopover) return;
    const { habit, date } = valuePopover;
    const parsed = Number.parseFloat(popoverInput.replace(',', '.'));
    if (state === 'done' && (!Number.isFinite(parsed) || parsed <= 0)) {
      setPopoverError(t('habitFormGoalInvalid'));
      return;
    }
    const value = state === 'done' ? parsed : undefined;
    setPopoverError(null);
    setValuePopover(null);
    try {
      const res = await logHabit({ habitId: habit.id, date, state, value });
      if (!res) {
        sayNotSaved();
      }
    } catch (err) {
      sayNotSaved(err);
    }
  };

  const monthMeta = useMemo(() => {
    const first = new Date(Date.UTC(monthYear.year, monthYear.month, 1));
    const daysInMonth = new Date(Date.UTC(monthYear.year, monthYear.month + 1, 0)).getUTCDate();
    const leadPad = isoWeekday(first) - 1;
    const title = new Intl.DateTimeFormat(locale, {
      month: 'long',
      year: 'numeric',
      timeZone: 'UTC',
    }).format(first);
    const cells: Array<{ iso: string; day: number; weekday: number; isFuture: boolean } | null> = [];
    for (let i = 0; i < leadPad; i++) cells.push(null);
    for (let d = 1; d <= daysInMonth; d++) {
      const dt = new Date(Date.UTC(monthYear.year, monthYear.month, d));
      const iso = formatIsoUtc(dt);
      cells.push({
        iso,
        day: d,
        weekday: isoWeekday(dt),
        isFuture: iso > today,
      });
    }
    return { title, cells };
  }, [monthYear, locale, today]);

  const yearDays = useMemo(() => {
    // 53 weeks ending on the Sunday of today's week, capped at today for future cells.
    const todayWday = isoWeekday(todayDate);
    const endDate = new Date(todayDate.getTime() + (7 - todayWday) * 86_400_000);
    const total = 53 * 7;
    const startMs = endDate.getTime() - (total - 1) * 86_400_000;
    return Array.from({ length: total }, (_, idx) => {
      const d = new Date(startMs + idx * 86_400_000);
      const iso = formatIsoUtc(d);
      return { iso, isFuture: iso > today };
    });
  }, [todayDate, today]);

  if (pluginDisabled && habitsExtension) {
    return (
      <div className="view-container view-container--wide" data-testid="habits-view">
        <div className="habits-empty-wrap" data-testid="habits-plugin-disabled">
          <EmptyState message={t('habitsPluginDisabled')} />
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid="habits-plugin-enable-btn"
            onClick={() => {
              void toggleExtension(habitsExtension.id, true).catch((err) => {
                pushToast({
                  id: `habits-plugin-enable-err-${Date.now()}`,
                  message: err instanceof Error ? err.message : String(err),
                  tone: 'danger',
                });
              });
            }}
          >
            {t('gymPluginEnable')}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="view-container view-container--wide" data-testid="habits-view">
      <header className="view-header">
        <div>
          <h1 ref={titleRef} className="view-title" tabIndex={-1}>
            {t('navHabits')}
          </h1>
          <p className="view-subtitle">{t('habitsSubtitle')}</p>
        </div>
        <div className="habits-header-controls">
          <span className="voice-meta view-count-summary">{today}</span>
          {/* Of a file that cannot be read nothing is known: no "0 of 0", here and below. */}
          {fileProblem ? null : (
            <Chip
              kind={stats.doneToday === stats.totalValid && stats.totalValid > 0 ? 'done' : 'accent'}
            >
              <span className="voice-meta" data-testid="habits-today-summary">
                {t('habitsCompletedSummary', { done: stats.doneToday, total: stats.totalValid })}
              </span>
            </Chip>
          )}
          {habits.length > 0 ? (
            <SegmentedControl<HabitsMode>
              role="tablist"
              className="habits-view-switch"
              testIdPrefix="habits-mode"
              ariaLabel={t('habitsModeAria')}
              value={mode}
              onChange={setMode}
              options={[
                { value: '14d', label: t('habitsMode14d') },
                { value: 'month', label: t('habitsModeMonth') },
                { value: 'year', label: t('habitsModeYear') },
              ]}
            />
          ) : null}
          {fileProblem ? null : (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              className="habits-add-btn"
              data-testid="habits-add-btn"
              icon={<Plus size={15} />}
              onClick={handleOpenCreate}
            >
              {t('habitsAddBtn')}
            </Button>
          )}
        </div>
      </header>

      {fileProblem ? null : (
        <div className="habits-kpi-strip" data-testid="habits-kpi-strip">
          <div className="habits-kpi">
            <span className="habits-kpi__label">{t('habitsStatToday')}</span>
            <span className="habits-kpi__value voice-meta">
              {stats.doneToday}/{stats.totalValid}
            </span>
          </div>
          <div className="habits-kpi">
            <span className="habits-kpi__label">{t('habitsStatBestStreak')}</span>
            <span className="habits-kpi__value voice-meta">
              {formatStreak(stats.bestStreak, stats.bestStreakUnit)}
            </span>
          </div>
          <div className="habits-kpi">
            <span className="habits-kpi__label">{t('habitsStatWeeklyAvg')}</span>
            <span className="habits-kpi__value voice-meta">
              {stats.weeklyPct === null ? '—' : `${stats.weeklyPct}%`}
            </span>
          </div>
        </div>
      )}

      {fileProblem ? (
        <div className="habits-empty-wrap" role="alert" data-testid="habits-file-problem">
          <EmptyState message={fileProblem} />
          <ReadAgainButton
            read={loadHabits}
            isUnread={() => useAppStore.getState().habitsFileProblem !== null}
            focusWhenRead={titleRef}
            testId="habits-file-retry-btn"
          />
        </div>
      ) : habits.length === 0 ? (
        <div className="habits-empty-wrap" data-testid="habits-empty-state">
          <EmptyState message={t('habitsEmpty')} />
          <Button
            type="button"
            variant="primary"
            size="sm"
            data-testid="habits-empty-add-btn"
            icon={<Plus size={15} />}
            onClick={handleOpenCreate}
          >
            {t('habitsAddFirstBtn')}
          </Button>
        </div>
      ) : mode === '14d' ? (
        <div className="habits-table" data-testid="habits-list" role="region" aria-label={t('navHabits')}>
          <div className="habits-table__head habit-row--with-edit" aria-hidden="true">
            <span>{t('habitsColHabit')}</span>
            <span>{t('habitsColHeatmap')}</span>
            <span>{t('habitsColWeekly')}</span>
            <span>{t('habitsColStreak')}</span>
            <span />
          </div>

          {habits.map((habit, index) => {
            const isInvalid = habit.scheduleKind === 'invalid';
            const hasWeeklyTarget = habit.targetPerWeek > 0;
            const last7Done = habit.last14Days.slice(-7).filter(Boolean).length;
            const rate = resolveCompletionRate(habit);
            const progressRatio = hasWeeklyTarget
              ? Math.min(100, Math.round((last7Done / habit.targetPerWeek) * 100))
              : rate === null
                ? 0
                : Math.min(100, rate);
            const isNumeric = habit.kind === 'numeric';
            const step = niceNumericStep(habit.targetValue);
            const todayVal = habit.todayValue ?? habit.valuesByDate?.[today] ?? 0;
            const targetVal = habit.targetValue ?? 1;
            const metNumeric = isNumeric && todayVal >= targetVal;
            const skippedSet = new Set(habit.skippedDates ?? []);

            return (
              <div key={habit.id} data-habit-id={habit.id}>
                {index > 0 ? <div className="sheet-divider" /> : null}
                <div
                  className={`habit-row habit-row--with-edit ${isInvalid ? 'habit-row--problem' : ''}`.trim()}
                  data-testid={isInvalid ? `habit-problem-${habit.id}` : undefined}
                >
                  <div className="habit-row__name-cell">
                    {isInvalid ? (
                      <span className="habit-row__problem-icon" aria-hidden="true">
                        <AlertTriangle size={15} />
                      </span>
                    ) : isNumeric ? (
                      <div
                        className={`suite-stepper habit-numeric ${metNumeric ? 'habit-numeric--met' : ''}`.trim()}
                        data-testid={`habit-numeric-${habit.id}`}
                      >
                        <button
                          type="button"
                          className="suite-stepper__btn"
                          data-testid={`habit-numeric-dec-${habit.id}`}
                          aria-label={t('habitsNumericDecAria', { name: habit.name })}
                          onClick={() => void handleStepNumeric(habit, -step)}
                        >
                          <Minus size={13} />
                        </button>
                        {inlineNumericId === habit.id ? (
                          <input
                            type="text"
                            inputMode="decimal"
                            className="b-field b-field--page voice-meta habit-numeric__input"
                            data-testid={`habit-numeric-input-${habit.id}`}
                            value={inlineNumericVal}
                            // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                            autoFocus
                            onChange={(e) => setInlineNumericVal(e.target.value)}
                            onBlur={() => void commitInlineNumeric(habit)}
                            onKeyDown={(e) => {
                              if (e.key === 'Enter') {
                                e.preventDefault();
                                void commitInlineNumeric(habit);
                              } else if (e.key === 'Escape') {
                                setInlineNumericId(null);
                              }
                            }}
                          />
                        ) : (
                          <button
                            type="button"
                            className="suite-stepper__value voice-meta"
                            data-testid={`habit-numeric-value-${habit.id}`}
                            onClick={() => {
                              setInlineNumericId(habit.id);
                              setInlineNumericVal(formatNum(todayVal));
                            }}
                          >
                            {t('habitsNumericValue', {
                              value: formatNum(todayVal),
                              target: formatNum(targetVal),
                              unit: habit.unit ?? '',
                            }).trim()}
                            {metNumeric ? <Check size={12} aria-hidden="true" /> : null}
                          </button>
                        )}
                        <button
                          type="button"
                          className="suite-stepper__btn"
                          data-testid={`habit-numeric-inc-${habit.id}`}
                          aria-label={t('habitsNumericIncAria', { name: habit.name })}
                          onClick={() => void handleStepNumeric(habit, step)}
                        >
                          <Plus size={13} />
                        </button>
                      </div>
                    ) : (
                      <button
                        type="button"
                        role="checkbox"
                        aria-checked={habit.completedToday}
                        aria-label={habit.name}
                        className="task-check-btn"
                        onClick={() => void tickHabit(habit.id)}
                      >
                        <span
                          className={`task-box ${habit.completedToday ? 'task-box--done' : ''}`.trim()}
                        >
                          {habit.completedToday ? <Check size={12} strokeWidth={2.5} /> : null}
                        </span>
                      </button>
                    )}

                    <div className="habit-row__title-wrap">
                      {isInvalid ? (
                        <span className="habit-row__title habit-row__title--problem">
                          {habit.name}
                        </span>
                      ) : (
                        <button
                          type="button"
                          className={`habit-row__title ${habit.completedToday ? 'habit-row__title--done' : ''}`.trim()}
                          onClick={() =>
                            isNumeric
                              ? openNumericPopover(habit, today)
                              : void tickHabit(habit.id)
                          }
                        >
                          {habit.name}
                        </button>
                      )}
                      <span
                        className={`habit-row__schedule ${isInvalid ? 'habit-row__schedule--error' : ''}`.trim()}
                        data-testid={`habit-schedule-${habit.id}`}
                      >
                        {formatScheduleSubtitle(habit)}
                      </span>
                    </div>
                  </div>

                  {isInvalid ? (
                    <div className="habit-row__problem-badge">
                      <Badge kind="danger">{t('habitsScheduleProblemBadge')}</Badge>
                    </div>
                  ) : (
                    <>
                      <div
                        className="habit-heatmap"
                        data-testid={`habit-heatmap-${habit.id}`}
                        role="group"
                        aria-label={`${habit.name} — ${t('habitsColHeatmap')}`}
                      >
                        {habit.last14Days.map((done, dayIdx) => {
                          const iso = dateForDayIndex(today, dayIdx, habit.last14Days.length);
                          const isToday = dayIdx === habit.last14Days.length - 1;
                          const isSkipped = skippedSet.has(iso);
                          const dayVal = habit.valuesByDate?.[iso] ?? 0;
                          const isPartial = isNumeric && !done && dayVal > 0;
                          const statusText = done
                            ? t('habitsStatusDone')
                            : isSkipped
                              ? t('habitsStatusSkipped')
                              : isPartial
                                ? `${formatNum(dayVal)} / ${formatNum(targetVal)}`
                                : t('habitsStatusMissed');
                          const label = t('habitsToggleDayAria', {
                            name: habit.name,
                            date: iso,
                            status: statusText,
                          });
                          const dotClass = isSkipped
                            ? 'habit-heatmap__dot--skipped'
                            : done
                              ? isToday
                                ? 'habit-heatmap__dot--today'
                                : 'habit-heatmap__dot--done'
                              : isPartial
                                ? 'habit-heatmap__dot--partial'
                                : isToday
                                  ? 'habit-heatmap__dot--today-empty'
                                  : '';
                          return (
                            <button
                              key={iso}
                              type="button"
                              className={`habit-heatmap__dot ${dotClass}`.trim()}
                              title={label}
                              aria-label={label}
                              aria-pressed={done}
                              onClick={() =>
                                isNumeric
                                  ? openNumericPopover(habit, iso)
                                  : void tickHabit(habit.id, iso)
                              }
                            />
                          );
                        })}
                      </div>

                      <div className="habit-row__weekly">
                        <div className="habit-weekly-bar" aria-hidden="true">
                          <div
                            className={`habit-weekly-bar__fill ${(hasWeeklyTarget ? last7Done >= habit.targetPerWeek : rate !== null && rate >= 100) ? 'habit-weekly-bar__fill--met' : ''}`.trim()}
                            style={{ width: `${progressRatio}%` }}
                          />
                        </div>
                        <span className="voice-meta habit-row__weekly-text">
                          {hasWeeklyTarget
                            ? t('habitsWeeklyProgress', {
                                done: last7Done,
                                target: habit.targetPerWeek,
                              })
                            : rate === null
                              ? '—'
                              : `${rate}%`}
                        </span>
                      </div>

                      <div className="habit-row__streak">
                        <Chip
                          kind={habit.completedToday && habit.streak > 0 ? 'accent' : 'neutral'}
                          icon={<Flame size={12} />}
                        >
                          <span className="voice-meta" data-testid={`habit-streak-${habit.id}`}>
                            {formatStreak(habit.streak, habit.streakUnit)}
                          </span>
                        </Chip>
                      </div>
                    </>
                  )}

                  <button
                    type="button"
                    className="habit-row__edit"
                    data-testid={`habit-edit-${habit.id}`}
                    aria-label={t('habitsEditAria', { name: habit.name })}
                    title={t('habitsEditAria', { name: habit.name })}
                    onClick={() => handleOpenEdit(habit)}
                  >
                    <Pencil size={14} />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      ) : mode === 'month' ? (
        <div data-testid="habits-month-view">
          <div className="habits-month-pager">
            <div className="habits-month-pager__nav">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="habits-month-prev"
                aria-label={t('habitsMonthPrev')}
                icon={<ChevronLeft size={16} />}
                onClick={() => shiftMonth(-1)}
              />
              <h2 className="habits-month-pager__title" data-testid="habits-month-title">
                {monthMeta.title}
              </h2>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="habits-month-next"
                aria-label={t('habitsMonthNext')}
                disabled={isCurrentMonth}
                icon={<ChevronRight size={16} />}
                onClick={() => shiftMonth(1)}
              />
            </div>
            {!isCurrentMonth ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="habits-month-today"
                onClick={() =>
                  setMonthYear({
                    year: todayDate.getUTCFullYear(),
                    month: todayDate.getUTCMonth(),
                  })
                }
              >
                {t('commonToday')}
              </Button>
            ) : null}
          </div>

          <div className="habits-month-grid">
            {habits.map((habit) => {
              const isInvalid = habit.scheduleKind === 'invalid';
              const isTimesHabit =
                habit.scheduleKind === 'timesPerWeek' || habit.scheduleKind === 'timesPerPeriod';
              const doneSet = new Set(habit.completedDates ?? []);
              const skippedSet = new Set(habit.skippedDates ?? []);
              const scheduledSet =
                !isTimesHabit && habit.scheduledDates !== undefined
                  ? new Set(habit.scheduledDates)
                  : null;
              const isNumeric = habit.kind === 'numeric';
              const targetVal = habit.targetValue ?? 1;
              const daysInMonth = monthMeta.cells.filter(Boolean).length;
              const monthDayTarget =
                habit.scheduleKind === 'monthDay'
                  ? (habit.monthDay ?? 0) === 0
                    ? daysInMonth
                    : Math.min(habit.monthDay!, daysInMonth)
                  : null;
              const plannedDays = isTimesHabit
                ? []
                : monthMeta.cells.filter((c) => {
                    if (!c || c.isFuture) return false;
                    if (scheduledSet !== null) {
                      return scheduledSet.has(c.iso);
                    }
                    if (habit.scheduleKind === 'weekdays' && habit.weekdays?.length) {
                      return habit.weekdays.includes(c.weekday);
                    }
                    if (monthDayTarget !== null) {
                      return c.day === monthDayTarget;
                    }
                    return true;
                  });
              const doneCount = monthMeta.cells.filter((c) => c && doneSet.has(c.iso)).length;
              const monthScoreText = isTimesHabit
                ? habit.scheduleKind === 'timesPerPeriod' &&
                  habit.schedulePeriod === 'month' &&
                  (habit.scheduleInterval ?? 1) === 1 &&
                  (habit.scheduleTimes ?? 0) > 0
                  ? t('habitsMonthScore', { done: doneCount, planned: habit.scheduleTimes! })
                  : tp('habitsStreakTime', doneCount)
                : plannedDays.length === 0
                  ? doneCount > 0
                    ? tp('habitsStreakTime', doneCount)
                    : '—'
                  : t('habitsMonthScore', {
                      done: doneCount,
                      planned: Math.max(doneCount, plannedDays.length),
                    });

              return (
                <section
                  key={habit.id}
                  className="habit-month-card"
                  data-testid={isInvalid ? `habit-problem-${habit.id}` : `habit-month-card-${habit.id}`}
                >
                  <div className="habit-month-card__head">
                    <div className="habit-row__title-wrap">
                      <strong>{habit.name}</strong>
                      <span
                        className={`habit-row__schedule ${isInvalid ? 'habit-row__schedule--error' : ''}`.trim()}
                        data-testid={`habit-schedule-${habit.id}`}
                      >
                        {formatScheduleSubtitle(habit)}
                      </span>
                    </div>
                    <div className="habit-month-card__score">
                      {isInvalid ? (
                        <Badge kind="danger">{t('habitsScheduleProblemBadge')}</Badge>
                      ) : (
                        <span className="voice-meta" data-testid={`habit-month-score-${habit.id}`}>
                          {monthScoreText}
                        </span>
                      )}
                      <button
                        type="button"
                        className="habit-row__edit"
                        data-testid={`habit-edit-${habit.id}`}
                        aria-label={t('habitsEditAria', { name: habit.name })}
                        onClick={() => handleOpenEdit(habit)}
                      >
                        <Pencil size={14} />
                      </button>
                    </div>
                  </div>

                  {isInvalid ? null : (
                    <div className="habit-month" role="grid" aria-label={habit.name}>
                      {weekdayNarrow.map((w, idx) => (
                        <div key={idx} className="habit-month__weekday" aria-hidden="true">
                          {w}
                        </div>
                      ))}
                      {monthMeta.cells.map((cell, idx) => {
                        if (!cell) {
                          return (
                            <div
                              key={`pad-${idx}`}
                              className="habit-month__cell habit-month__cell--pad"
                              aria-hidden="true"
                            />
                          );
                        }
                        const isDone = doneSet.has(cell.iso);
                        const isSkipped = skippedSet.has(cell.iso);
                        const val = habit.valuesByDate?.[cell.iso] ?? 0;
                        const isPartial = isNumeric && !isDone && val > 0;
                        const isToday = cell.iso === today;
                        const isOffday = isTimesHabit
                          ? false
                          : scheduledSet !== null
                            ? !scheduledSet.has(cell.iso)
                            : (habit.scheduleKind === 'weekdays' &&
                                Boolean(habit.weekdays?.length) &&
                                !habit.weekdays?.includes(cell.weekday)) ||
                              (monthDayTarget !== null && cell.day !== monthDayTarget);
                        const classes = [
                          'habit-month__cell',
                          'voice-meta',
                          isDone ? 'habit-month__cell--done' : '',
                          isSkipped ? 'habit-month__cell--skipped' : '',
                          isPartial ? 'habit-month__cell--partial' : '',
                          isToday ? 'habit-month__cell--today' : '',
                          isOffday ? 'habit-month__cell--offday' : '',
                          cell.isFuture ? 'habit-month__cell--future' : '',
                        ]
                          .filter(Boolean)
                          .join(' ');
                        const statusText = isDone
                          ? t('habitsStatusDone')
                          : isSkipped
                            ? t('habitsStatusSkipped')
                            : isPartial
                              ? `${formatNum(val)} / ${formatNum(targetVal)}`
                              : t('habitsStatusMissed');
                        const aria = t('habitsToggleDayAria', {
                          name: habit.name,
                          date: cell.iso,
                          status: statusText,
                        });
                        return (
                          <button
                            key={cell.iso}
                            type="button"
                            disabled={cell.isFuture}
                            className={classes}
                            data-testid={`habit-month-cell-${habit.id}-${cell.iso}`}
                            title={aria}
                            aria-label={aria}
                            onClick={() => {
                              if (cell.isFuture) return;
                              if (isNumeric) {
                                openNumericPopover(habit, cell.iso);
                              } else {
                                void cycleBooleanCell(habit, cell.iso);
                              }
                            }}
                          >
                            {isSkipped ? '–' : cell.day}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </section>
              );
            })}
          </div>
        </div>
      ) : (
        <div className="habits-year-list" data-testid="habits-year-view">
          {habits.map((habit, index) => {
            const isInvalid = habit.scheduleKind === 'invalid';
            const doneSet = new Set(habit.completedDates ?? []);
            const skippedSet = new Set(habit.skippedDates ?? []);
            const isNumeric = habit.kind === 'numeric';
            const targetVal = habit.targetValue ?? 1;
            const best = habit.bestStreak ?? habit.streak;
            const rate = resolveCompletionRate(habit);

            return (
              <div key={habit.id}>
                {index > 0 ? <div className="sheet-divider" /> : null}
                <section
                  className="habit-year"
                  data-testid={isInvalid ? `habit-problem-${habit.id}` : `habit-year-${habit.id}`}
                >
                  <div className="habit-year__head">
                    <div className="habit-row__title-wrap">
                      <strong>{habit.name}</strong>
                      <span
                        className={`habit-row__schedule ${isInvalid ? 'habit-row__schedule--error' : ''}`.trim()}
                        data-testid={`habit-schedule-${habit.id}`}
                      >
                        {formatScheduleSubtitle(habit)}
                      </span>
                    </div>
                    <div className="habit-year__stats">
                      {isInvalid ? (
                        <Badge kind="danger">{t('habitsScheduleProblemBadge')}</Badge>
                      ) : (
                        <>
                          <span className="voice-meta" data-testid={`habit-year-best-streak-${habit.id}`}>
                            {t('habitsYearBestStreak')}: {formatStreak(best, habit.streakUnit)}
                          </span>
                          <span className="voice-meta" data-testid={`habit-year-rate30-${habit.id}`}>
                            {t('habitsYearRate')}: {rate === null ? '—' : `${rate}%`}
                          </span>
                        </>
                      )}
                      <button
                        type="button"
                        className="habit-row__edit"
                        data-testid={`habit-edit-${habit.id}`}
                        aria-label={t('habitsEditAria', { name: habit.name })}
                        onClick={() => handleOpenEdit(habit)}
                      >
                        <Pencil size={14} />
                      </button>
                    </div>
                  </div>

                  {isInvalid ? null : (
                    <>
                      <div
                        className="habit-year__scroll"
                        ref={(el) => {
                          if (el) yearScrollRefs.current.set(habit.id, el);
                          else yearScrollRefs.current.delete(habit.id);
                        }}
                      >
                        <div className="habit-year__grid" role="grid" aria-label={habit.name}>
                          {yearDays.map((day) => {
                            const isDone = doneSet.has(day.iso);
                            const isSkipped = skippedSet.has(day.iso);
                            const val = habit.valuesByDate?.[day.iso] ?? 0;
                            let levelClass = 'habit-year__cell--l0';
                            if (isSkipped) {
                              levelClass = 'habit-year__cell--skipped';
                            } else if (isNumeric && targetVal > 0) {
                              const pct = val / targetVal;
                              if (pct >= 1 || isDone) levelClass = 'habit-year__cell--l4';
                              else if (pct >= 0.75) levelClass = 'habit-year__cell--l3';
                              else if (pct >= 0.5) levelClass = 'habit-year__cell--l2';
                              else if (pct > 0) levelClass = 'habit-year__cell--l1';
                            } else if (isDone) {
                              levelClass = 'habit-year__cell--l4';
                            }
                            const statusText = isDone
                              ? t('habitsStatusDone')
                              : isSkipped
                                ? t('habitsStatusSkipped')
                                : val > 0
                                  ? `${formatNum(val)} / ${formatNum(targetVal)}`
                                  : t('habitsStatusMissed');
                            const title = t('habitsToggleDayAria', {
                              name: habit.name,
                              date: day.iso,
                              status: statusText,
                            });
                            return (
                              <button
                                key={day.iso}
                                type="button"
                                disabled={day.isFuture}
                                className={`habit-year__cell ${levelClass}`.trim()}
                                data-testid={`habit-year-cell-${habit.id}-${day.iso}`}
                                title={title}
                                aria-label={title}
                                onClick={() => {
                                  if (day.isFuture) return;
                                  if (isNumeric) {
                                    openNumericPopover(habit, day.iso);
                                  } else {
                                    void cycleBooleanCell(habit, day.iso);
                                  }
                                }}
                              />
                            );
                          })}
                        </div>
                      </div>

                      <div className="habit-year__legend" aria-hidden="true">
                        <span>{t('habitsYearLegendLess')}</span>
                        <span className="habit-year__cell habit-year__cell--l0" />
                        <span className="habit-year__cell habit-year__cell--l1" />
                        <span className="habit-year__cell habit-year__cell--l2" />
                        <span className="habit-year__cell habit-year__cell--l3" />
                        <span className="habit-year__cell habit-year__cell--l4" />
                        <span>{t('habitsYearLegendMore')}</span>
                      </div>
                    </>
                  )}
                </section>
              </div>
            );
          })}
        </div>
      )}

      {valuePopover ? (
        <div
          ref={valuePopoverRef}
          className="suite-popover habit-value-popover"
          data-testid="habit-value-popover"
          role="dialog"
          aria-label={`${valuePopover.habit.name} · ${valuePopover.date}`}
        >
          <div className="suite-popover__head">
            <strong className="suite-field-label">
              {valuePopover.habit.name} · {valuePopover.date}
            </strong>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setValuePopover(null)}
            >
              {t('close')}
            </Button>
          </div>
          <div className="suite-inline-row">
            <input
              type="text"
              inputMode="decimal"
              className="b-field voice-meta"
              data-testid="habit-value-input"
              value={popoverInput}
              aria-invalid={popoverError ? 'true' : undefined}
              autoFocus
              onChange={(e) => {
                setPopoverInput(e.target.value);
                if (popoverError) setPopoverError(null);
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void handlePopoverAction('done');
                } else if (e.key === 'Escape') {
                  setValuePopover(null);
                }
              }}
            />
            {valuePopover.habit.unit ? (
              <span className="habit-row__schedule">{valuePopover.habit.unit}</span>
            ) : null}
          </div>
          {popoverError ? (
            <span className="suite-field-error" role="alert" data-testid="habit-value-error">
              {popoverError}
            </span>
          ) : null}
          <div className="suite-inline-row">
            <Button
              type="button"
              variant="primary"
              size="sm"
              data-testid="habit-value-save"
              onClick={() => void handlePopoverAction('done')}
            >
              {t('commonSave')}
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              data-testid="habit-value-skip"
              onClick={() => void handlePopoverAction('skipped')}
            >
              {t('habitsValueSkipDay')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="habit-value-clear"
              onClick={() => void handlePopoverAction('clear')}
            >
              {t('habitsValueClear')}
            </Button>
          </div>
        </div>
      ) : null}

      <HabitFormModal
        open={formOpen}
        habit={editingHabit}
        onClose={() => setFormOpen(false)}
        onSave={handleSaveHabit}
        onDelete={handleDeleteHabit}
      />
    </div>
  );
}
