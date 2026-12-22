import { ChevronDown, ChevronRight, Info, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { Button, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime, normalizeRpcError } from '@/rpc';
import { DiscardConfirm, useDiscardConfirm } from '@/shell/useDiscardConfirm';
import { useAppStore } from '@/store/appStore';
import {
  CALENDAR_ADD_KIND_STORAGE_KEY,
  CALENDAR_LAST_TARGET_STORAGE_KEY,
  formatDayHeading,
  parseTimeToMinutes,
  safeCalendarColor,
  shiftTimeString,
} from './calendarHelpers';

const REPEAT_PRESETS = [
  { value: '', labelKey: 'calendarRepeatNone' as const },
  { value: 'every day', labelKey: 'calendarRepeatDaily' as const },
  { value: 'every weekday', labelKey: 'calendarRepeatWeekdays' as const },
  { value: 'every week', labelKey: 'calendarRepeatWeekly' as const },
  { value: 'every month', labelKey: 'calendarRepeatMonthly' as const },
  { value: 'every year', labelKey: 'calendarRepeatYearly' as const },
  { value: '__custom__', labelKey: 'calendarRepeatCustom' as const },
] as const;

const ALARM_PRESETS = [
  { value: -1, labelKey: 'calendarAlarmNone' as const },
  { value: 0, labelKey: 'calendarAlarmAtStart' as const },
  { value: 5, labelKey: 'calendarAlarm5m' as const },
  { value: 15, labelKey: 'calendarAlarm15m' as const },
  { value: 30, labelKey: 'calendarAlarm30m' as const },
  { value: 60, labelKey: 'calendarAlarm1h' as const },
  { value: 1440, labelKey: 'calendarAlarm1d' as const },
] as const;

export interface CalendarAddInitial {
  date: string;
  startTime?: string;
  allDay?: boolean;
  defaultKind?: 'event' | 'vault';
}

export interface CalendarAddDialogProps {
  initial: CalendarAddInitial | null;
  onClose: () => void;
  onCreated?: (info: { kind: 'event' | 'vault'; date: string; id?: string }) => void;
}

function parseInvitees(raw: string): { addresses: string[]; invalid: string | null } {
  const parts = raw
    .split(/[,;\n]+/)
    .map((s) => s.trim().replace(/^mailto:/i, '').trim())
    .filter(Boolean);
  const out: string[] = [];
  for (const addr of parts) {
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(addr)) {
      return { addresses: [], invalid: addr };
    }
    const lowered = addr.toLowerCase();
    if (!out.includes(lowered)) out.push(lowered);
  }
  return { addresses: out, invalid: null };
}

export function CalendarAddDialog({ initial, onClose, onCreated }: CalendarAddDialogProps) {
  const { t, language } = useI18n();
  const externalCalendars = useAppStore((s) => s.externalCalendarSummaries);
  const createCaldavEvent = useAppStore((s) => s.createCaldavEvent);
  const addTask = useAppStore((s) => s.addTask);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const pushToast = useAppStore((s) => s.pushToast);

  const writableCalendars = useMemo(
    () => externalCalendars.filter((c) => !c.readOnly && c.showEvents),
    [externalCalendars],
  );
  const hasWritableCaldav = isTauriRuntime() && writableCalendars.length > 0;

  const [kind, setKind] = useState<'event' | 'vault'>('vault');
  const [targetCalId, setTargetCalId] = useState('');
  const [title, setTitle] = useState('');
  const [allDay, setAllDay] = useState(false);
  const [startDate, setStartDate] = useState('');
  const [startTime, setStartTime] = useState('09:00');
  const [endDate, setEndDate] = useState('');
  const [endTime, setEndTime] = useState('10:00');
  const [repeatPreset, setRepeatPreset] = useState('');
  const [customRule, setCustomRule] = useState('');
  const [reminderMinutes, setReminderMinutes] = useState(15);
  const [showMore, setShowMore] = useState(false);
  const [location, setLocation] = useState('');
  const [inviteesText, setInviteesText] = useState('');
  const [description, setDescription] = useState('');

  // Vault task / reminder / alarm fields
  const [vaultKind, setVaultKind] = useState<'task' | 'reminder' | 'alarm'>('task');
  const [vaultTime, setVaultTime] = useState('');

  const [error, setError] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const [baseline, setBaseline] = useState<{
    initial: CalendarAddInitial | null;
    targetCalId: string;
    allDay: boolean;
    startDate: string;
    endDate: string;
    startTime: string;
    endTime: string;
    repeatPreset: string;
    reminderMinutes: number;
    vaultKind: 'task' | 'reminder' | 'alarm';
    vaultTime: string;
  } | null>(null);

  const isDirty = useMemo(() => {
    if (!initial || !baseline || baseline.initial !== initial) return false;
    if (
      title.trim().length > 0 ||
      location.trim().length > 0 ||
      inviteesText.trim().length > 0 ||
      description.trim().length > 0 ||
      customRule.trim().length > 0
    ) {
      return true;
    }
    if (kind === 'event' && hasWritableCaldav) {
      const defaultRemForAllDay = allDay ? -1 : 15;
      const expectedRem = allDay === baseline.allDay ? baseline.reminderMinutes : defaultRemForAllDay;
      return (
        targetCalId !== baseline.targetCalId ||
        allDay !== baseline.allDay ||
        startDate !== baseline.startDate ||
        endDate !== baseline.endDate ||
        (!allDay && (startTime !== baseline.startTime || endTime !== baseline.endTime)) ||
        repeatPreset !== baseline.repeatPreset ||
        reminderMinutes !== expectedRem
      );
    }
    return (
      vaultKind !== baseline.vaultKind ||
      startDate !== baseline.startDate ||
      vaultTime !== baseline.vaultTime
    );
  }, [
    initial,
    baseline,
    title,
    location,
    inviteesText,
    description,
    customRule,
    kind,
    hasWritableCaldav,
    targetCalId,
    allDay,
    startDate,
    endDate,
    startTime,
    endTime,
    repeatPreset,
    reminderMinutes,
    vaultKind,
    vaultTime,
  ]);

  const discard = useDiscardConfirm({
    dirty: isDirty,
    onDiscard: onClose,
  });
  const resetDiscard = discard.reset;

  useEffect(() => {
    if (!initial) {
      setBaseline(null);
      resetDiscard();
      return;
    }
    const nextStartTime = initial.startTime || '09:00';
    const nextAllDay = Boolean(initial.allDay);
    let storedKind: 'event' | 'vault' | null = null;
    try {
      const k = window.localStorage.getItem(CALENDAR_ADD_KIND_STORAGE_KEY);
      if (k === 'event' || k === 'vault') storedKind = k;
    } catch {
      // ignore
    }
    const chosenKind: 'event' | 'vault' = hasWritableCaldav
      ? (initial.defaultKind ?? storedKind ?? 'event')
      : 'vault';

    let storedCal = '';
    try {
      storedCal = window.localStorage.getItem(CALENDAR_LAST_TARGET_STORAGE_KEY) || '';
    } catch {
      // ignore
    }
    const defaultCal =
      writableCalendars.find((c) => c.id === storedCal)?.id ?? writableCalendars[0]?.id ?? '';
    const nextEndTime = shiftTimeString(nextStartTime, 60);
    const nextRem = nextAllDay ? -1 : 15;
    const nextVaultKind: 'task' | 'reminder' | 'alarm' = initial.startTime ? 'reminder' : 'task';
    const nextVaultTime = initial.startTime || '';

    setKind(chosenKind);
    setTargetCalId(defaultCal);
    setTitle('');
    setAllDay(nextAllDay);
    setStartDate(initial.date);
    setEndDate(initial.date);
    setStartTime(nextStartTime);
    setEndTime(nextEndTime);
    setRepeatPreset('');
    setCustomRule('');
    setReminderMinutes(nextRem);
    setShowMore(false);
    setLocation('');
    setInviteesText('');
    setDescription('');
    setVaultKind(nextVaultKind);
    setVaultTime(nextVaultTime);
    setError('');
    setSubmitting(false);
    setBaseline({
      initial,
      targetCalId: defaultCal,
      allDay: nextAllDay,
      startDate: initial.date,
      endDate: initial.date,
      startTime: nextStartTime,
      endTime: nextEndTime,
      repeatPreset: '',
      reminderMinutes: nextRem,
      vaultKind: nextVaultKind,
      vaultTime: nextVaultTime,
    });
    resetDiscard();
    requestAnimationFrame(() => titleInputRef.current?.focus());
  }, [initial, hasWritableCaldav, writableCalendars, resetDiscard]);

  const groupedCalendars = useMemo(() => {
    const groups = new Map<string, typeof writableCalendars>();
    for (const cal of writableCalendars) {
      const key = cal.accountLabel || 'CalDAV';
      const arr = groups.get(key) ?? [];
      arr.push(cal);
      groups.set(key, arr);
    }
    return Array.from(groups.entries());
  }, [writableCalendars]);

  const selectedCalendar = useMemo(
    () => writableCalendars.find((c) => c.id === targetCalId) ?? writableCalendars[0] ?? null,
    [writableCalendars, targetCalId],
  );

  if (!initial) return null;

  const handleKindChange = (next: 'event' | 'vault') => {
    setKind(next);
    setError('');
    try {
      window.localStorage.setItem(CALENDAR_ADD_KIND_STORAGE_KEY, next);
    } catch {
      // ignore
    }
  };

  const handleStartTimeChange = (nextStart: string) => {
    const prevStartMins = parseTimeToMinutes(startTime);
    const prevEndMins = parseTimeToMinutes(endTime);
    setStartTime(nextStart);
    if (prevStartMins !== null && prevEndMins !== null && prevEndMins > prevStartMins) {
      setEndTime(shiftTimeString(nextStart, prevEndMins - prevStartMins));
    }
  };

  const handleSubmit = async () => {
    if (submitting) return;
    setError('');
    const trimmedTitle = title.trim();
    if (!trimmedTitle) {
      setError(t('calendarErrTitle'));
      return;
    }

    if (kind === 'event' && hasWritableCaldav) {
      if (endDate && endDate < startDate) {
        setError(t('calendarErrEnd'));
        return;
      }
      const effectiveEndDate = endDate || startDate;
      if (!allDay) {
        const sMins = parseTimeToMinutes(startTime);
        const eMins = parseTimeToMinutes(endTime);
        if (
          effectiveEndDate === startDate &&
          sMins !== null &&
          eMins !== null &&
          eMins <= sMins
        ) {
          setError(t('calendarErrEnd'));
          return;
        }
      }

      const inv = parseInvitees(inviteesText);
      if (inv.invalid) {
        setError(t('calendarErrEmail', { address: inv.invalid }));
        return;
      }

      const rule = repeatPreset === '__custom__' ? customRule.trim() : repeatPreset;
      const chosenCal = targetCalId || writableCalendars[0]?.id || '';
      setSubmitting(true);
      try {
        const res = await createCaldavEvent({
          calendarId: chosenCal,
          title: trimmedTitle,
          date: startDate,
          endDate: effectiveEndDate,
          allDay,
          ...(allDay ? {} : { startTime, endTime }),
          location: location.trim(),
          description: description.trim(),
          recurrenceRule: rule,
          reminderMinutes,
          invitees: inv.addresses,
        });
        if (!res.ok) {
          setError(res.message || t('calendarSyncFailed'));
          setSubmitting(false);
          return;
        }
        try {
          window.localStorage.setItem(CALENDAR_LAST_TARGET_STORAGE_KEY, chosenCal);
        } catch {
          // ignore
        }
        pushToast({
          id: `caldav-add-${Date.now()}`,
          message: t('calendarEventAdded'),
          tone: 'success',
        });
        onCreated?.({ kind: 'event', date: startDate, id: res.uid });
        discard.reset();
        onClose();
      } catch (err) {
        setError(normalizeRpcError(err).message);
        setSubmitting(false);
      }
      return;
    }

    // Vault task / reminder / alarm
    const trimmedTime = vaultTime.trim();
    if ((vaultKind === 'reminder' || vaultKind === 'alarm') && !trimmedTime) {
      setError(t('calendarErrTime'));
      return;
    }
    const reminderArg =
      vaultKind === 'reminder' || vaultKind === 'alarm'
        ? `${startDate} ${trimmedTime}`
        : trimmedTime
          ? `${startDate} ${trimmedTime}`
          : undefined;

    setSubmitting(true);
    try {
      await addTask(trimmedTitle, startDate, reminderArg, {
        alarm: vaultKind === 'alarm',
        journalDate: startDate,
      });
      pushToast({
        id: `calendar-vault-add-${Date.now()}`,
        message: t('calendarAddedToJournal'),
        tone: 'success',
      });
      onCreated?.({ kind: 'vault', date: startDate });
      discard.reset();
      onClose();
    } catch (err) {
      setError(normalizeRpcError(err).message);
      setSubmitting(false);
    }
  };

  const selectedCalColor = safeCalendarColor(selectedCalendar?.color);
  const selectedCalDotStyle = selectedCalColor
    ? ({ '--cal-color': selectedCalColor } as CSSProperties)
    : undefined;

  return (
    <Modal
      open={Boolean(initial)}
      onClose={discard.requestClose}
      onEscape={discard.handleEscape}
      ariaLabel={t('calendarAddDialogTitle')}
      className="b-modal--calendar-add"
    >
      <div
        role="presentation"
        className="calendar-event-dialog"
        data-testid="calendar-add-dialog"
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
            e.preventDefault();
            void handleSubmit();
          }
        }}
      >
        <div className="calendar-event-dialog__header">
          <span className="calendar-event-dialog__head-title">{t('calendarAddDialogTitle')}</span>
          <Button
            type="button"
            variant="icon"
            aria-label={t('close')}
            data-testid="calendar-add-close-btn"
            icon={<X size={16} />}
            onClick={discard.requestClose}
          />
        </div>

        <form
          className="calendar-event-dialog__body calendar-form"
          onSubmit={(e) => {
            e.preventDefault();
            void handleSubmit();
          }}
        >
          {hasWritableCaldav ? (
            <div data-testid="calendar-add-kind">
              <SegmentedControl
                ariaLabel={t('calendarAddDialogTitle')}
                value={kind}
                onChange={handleKindChange}
                block
                options={[
                  { value: 'event', label: t('calendarAddKindEvent') },
                  { value: 'vault', label: t('calendarAddKindVault') },
                ]}
              />
            </div>
          ) : null}

          {kind === 'event' && hasWritableCaldav ? (
            <>
              <label className="settings-sync-field" htmlFor="cal-add-target">
                <span className="settings-sync-label">{t('calendarFieldCalendar')}</span>
                <select
                  id="cal-add-target"
                  className="b-field"
                  value={targetCalId}
                  data-testid="calendar-add-target"
                  onChange={(e) => setTargetCalId(e.target.value)}
                >
                  {groupedCalendars.length > 1
                    ? groupedCalendars.map(([acctLabel, cals]) => (
                        <optgroup key={acctLabel} label={acctLabel}>
                          {cals.map((cal) => (
                            <option key={cal.id} value={cal.id}>
                              {cal.name}
                            </option>
                          ))}
                        </optgroup>
                      ))
                    : writableCalendars.map((cal) => (
                        <option key={cal.id} value={cal.id}>
                          {cal.name}
                        </option>
                      ))}
                </select>
                {selectedCalendar ? (
                  <span className="calendar-add__cal-meta">
                    <span className="calendar-caldot" style={selectedCalDotStyle} aria-hidden="true" />
                    <span>
                      {selectedCalendar.accountLabel} · {selectedCalendar.name}
                    </span>
                  </span>
                ) : null}
              </label>

              <label className="settings-sync-field" htmlFor="cal-add-title">
                <span className="settings-sync-label">{t('calendarFieldTitle')}</span>
                <input
                  ref={titleInputRef}
                  id="cal-add-title"
                  className="b-field"
                  type="text"
                  value={title}
                  aria-invalid={error === t('calendarErrTitle') || undefined}
                  data-testid="calendar-add-title-input"
                  onChange={(e) => setTitle(e.target.value)}
                />
              </label>

              <div className="calendar-form__switch-row">
                <span className="settings-sync-label">{t('calendarAllDay')}</span>
                <button
                  type="button"
                  role="switch"
                  aria-checked={allDay}
                  aria-label={t('calendarAllDay')}
                  className={`b-switch ${allDay ? 'b-switch--on' : ''}`.trim()}
                  data-testid="calendar-add-allday-switch"
                  onClick={() => {
                    setAllDay((prev) => {
                      const next = !prev;
                      setReminderMinutes(next ? -1 : 15);
                      return next;
                    });
                  }}
                >
                  <span className="b-switch__track" aria-hidden="true">
                    <span className="b-switch__thumb" />
                  </span>
                </button>
              </div>

              <div className="calendar-form__row">
                <label className="settings-sync-field" htmlFor="cal-add-start-date">
                  <span className="settings-sync-label">{t('calendarFieldStart')}</span>
                  <div className="calendar-form__pair">
                    <input
                      id="cal-add-start-date"
                      className="b-field voice-meta"
                      type="date"
                      value={startDate}
                      onChange={(e) => {
                        const next = e.target.value;
                        setStartDate(next);
                        if (endDate < next) setEndDate(next);
                      }}
                    />
                    {!allDay ? (
                      <input
                        aria-label={t('calendarFieldStartTime')}
                        className="b-field voice-meta"
                        type="time"
                        value={startTime}
                        onChange={(e) => handleStartTimeChange(e.target.value)}
                      />
                    ) : null}
                  </div>
                </label>

                <label className="settings-sync-field" htmlFor="cal-add-end-date">
                  <span className="settings-sync-label">{t('calendarFieldEnd')}</span>
                  <div className="calendar-form__pair">
                    <input
                      id="cal-add-end-date"
                      className="b-field voice-meta"
                      type="date"
                      value={endDate}
                      onChange={(e) => setEndDate(e.target.value)}
                    />
                    {!allDay ? (
                      <input
                        aria-label={t('calendarFieldEndTime')}
                        className="b-field voice-meta"
                        type="time"
                        value={endTime}
                        onChange={(e) => setEndTime(e.target.value)}
                      />
                    ) : null}
                  </div>
                </label>
              </div>

              <div className="calendar-form__row">
                <label className="settings-sync-field" htmlFor="cal-add-repeat">
                  <span className="settings-sync-label">{t('calendarFieldRepeat')}</span>
                  <select
                    id="cal-add-repeat"
                    className="b-field"
                    value={repeatPreset}
                    onChange={(e) => setRepeatPreset(e.target.value)}
                  >
                    {REPEAT_PRESETS.map((p) => (
                      <option key={p.value || 'none'} value={p.value}>
                        {t(p.labelKey)}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="settings-sync-field" htmlFor="cal-add-reminder">
                  <span className="settings-sync-label">{t('calendarFieldReminder')}</span>
                  <select
                    id="cal-add-reminder"
                    className="b-field"
                    value={String(reminderMinutes)}
                    onChange={(e) => setReminderMinutes(Number(e.target.value))}
                  >
                    {ALARM_PRESETS.map((p) => (
                      <option key={p.value} value={String(p.value)}>
                        {t(p.labelKey)}
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              {repeatPreset === '__custom__' ? (
                <label className="settings-sync-field" htmlFor="cal-add-custom-rule">
                  <span className="settings-sync-label">{t('calendarFieldCustomRule')}</span>
                  <input
                    id="cal-add-custom-rule"
                    className="b-field"
                    type="text"
                    value={customRule}
                    placeholder={t('dateChipRecurPlaceholder')}
                    onChange={(e) => setCustomRule(e.target.value)}
                  />
                </label>
              ) : null}

              <div>
                <Button
                  variant="ghost"
                  size="sm"
                  aria-expanded={showMore}
                  icon={showMore ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                  onClick={() => setShowMore((v) => !v)}
                >
                  {t('calendarAddMoreDetails')}
                </Button>
              </div>

              {showMore ? (
                <div className="calendar-form">
                  <label className="settings-sync-field" htmlFor="cal-add-location">
                    <span className="settings-sync-label">{t('calendarFieldLocation')}</span>
                    <input
                      id="cal-add-location"
                      className="b-field"
                      type="text"
                      value={location}
                      onChange={(e) => setLocation(e.target.value)}
                    />
                  </label>
                  <label className="settings-sync-field" htmlFor="cal-add-invitees">
                    <span className="settings-sync-label">{t('calendarFieldInvitees')}</span>
                    <input
                      id="cal-add-invitees"
                      className="b-field"
                      type="text"
                      value={inviteesText}
                      placeholder="anna@example.org, jan@example.org"
                      onChange={(e) => setInviteesText(e.target.value)}
                    />
                    <span className="calendar-form__hint">{t('calendarInviteesHint')}</span>
                  </label>
                  <label className="settings-sync-field" htmlFor="cal-add-desc">
                    <span className="settings-sync-label">{t('calendarFieldDescription')}</span>
                    <textarea
                      id="cal-add-desc"
                      className="b-field"
                      rows={3}
                      value={description}
                      onChange={(e) => setDescription(e.target.value)}
                    />
                  </label>
                </div>
              ) : null}
            </>
          ) : (
            <>
              <label className="settings-sync-field" htmlFor="cal-add-vault-title">
                <span className="settings-sync-label">{t('calendarFieldTitle')}</span>
                <input
                  ref={titleInputRef}
                  id="cal-add-vault-title"
                  className="b-field"
                  type="text"
                  value={title}
                  aria-invalid={error === t('calendarErrTitle') || undefined}
                  data-testid="calendar-add-title-input"
                  onChange={(e) => setTitle(e.target.value)}
                />
              </label>

              <div data-testid="calendar-add-vault-kind">
                <SegmentedControl
                  ariaLabel={t('calendarAddKindVault')}
                  value={vaultKind}
                  onChange={setVaultKind}
                  block
                  options={[
                    { value: 'task', label: t('calendarVaultKindTask') },
                    { value: 'reminder', label: t('calendarVaultKindReminder') },
                    { value: 'alarm', label: t('calendarVaultKindAlarm') },
                  ]}
                />
                {vaultKind === 'alarm' ? (
                  <p className="calendar-form__hint">{t('calendarVaultAlarmHint')}</p>
                ) : null}
              </div>

              <div className="calendar-form__row">
                <label className="settings-sync-field" htmlFor="cal-add-vault-date">
                  <span className="settings-sync-label">{t('calendarFieldStart')}</span>
                  <input
                    id="cal-add-vault-date"
                    className="b-field voice-meta"
                    type="date"
                    value={startDate}
                    onChange={(e) => setStartDate(e.target.value)}
                  />
                </label>

                <label className="settings-sync-field" htmlFor="cal-add-vault-time">
                  <span className="settings-sync-label">
                    {vaultKind === 'task'
                      ? t('calendarAddTimeOptional')
                      : t('calendarAddTimeRequired')}
                  </span>
                  <input
                    id="cal-add-vault-time"
                    className="b-field voice-meta"
                    type="time"
                    value={vaultTime}
                    onChange={(e) => setVaultTime(e.target.value)}
                  />
                </label>
              </div>

              <p className="calendar-form__hint">
                {t('calendarAddGoesToJournal', { date: formatDayHeading(startDate, language) })}
              </p>

              {!hasWritableCaldav ? (
                <div className="calendar-add__hint">
                  <Info size={15} className="calendar-add__hint-icon" aria-hidden="true" />
                  <span>
                    {isTauriRuntime() ? (
                      <>
                        {t('calendarAddNoCaldavHint')}{' '}
                        <button
                          type="button"
                          className="calendar-add__hint-link"
                          onClick={() => {
                            discard.guardAction(() => {
                              onClose();
                              void openSettingsSection('integrations');
                            });
                          }}
                        >
                          {t('calendarAddNoCaldavLink')}
                        </button>
                      </>
                    ) : (
                      t('calendarAddCaldavNativeOnly')
                    )}
                  </span>
                </div>
              ) : null}
            </>
          )}

          {error ? (
            <div className="calendar-form__error" role="alert">
              {error}
            </div>
          ) : null}

          {discard.confirming ? (
            <div className="calendar-event-dialog__footer calendar-event-dialog__footer--end">
              <DiscardConfirm
                discard={discard}
                prompt={t('calendarEventDiscardConfirm')}
                confirmLabel={t('calendarEventDiscard')}
                keepLabel={t('calendarEventKeepEditing')}
                testId="calendar-add-discard-confirm"
                keepTestId="calendar-add-discard-keep"
                confirmTestId="calendar-add-discard-btn"
              />
            </div>
          ) : (
            <div className="calendar-event-dialog__footer calendar-event-dialog__footer--end">
              <Button
                variant="secondary"
                size="sm"
                data-testid="calendar-add-cancel-btn"
                onClick={discard.requestClose}
              >
                {t('calendarEventCancel')}
              </Button>
              <Button
                variant="primary"
                size="sm"
                type="submit"
                disabled={submitting || title.trim().length === 0}
                data-testid="calendar-add-submit-btn"
              >
                {submitting ? <Spinner size={13} /> : t('calendarAdd')}
              </Button>
            </div>
          )}
        </form>
      </div>
    </Modal>
  );
}
