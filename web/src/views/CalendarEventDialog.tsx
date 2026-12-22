import {
  ArrowLeft,
  Bell,
  Check,
  CircleDashed,
  HelpCircle,
  Lock,
  MapPin,
  Repeat,
  Trash2,
  Users,
  X,
} from 'lucide-react';
import {
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { Button, Chip, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  normalizeRpcError,
  type CalendarParticipationStatus,
  type ExternalCalendarEventDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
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

function parseInviteesInput(raw: string): { addresses: string[]; invalid: string | null } {
  const parts = raw
    .split(/[,;\n]+/)
    .map((s) => s.trim().replace(/^mailto:/i, '').trim())
    .filter(Boolean);
  const deduped: string[] = [];
  for (const addr of parts) {
    if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(addr)) {
      return { addresses: [], invalid: addr };
    }
    const lowered = addr.toLowerCase();
    if (!deduped.includes(lowered)) deduped.push(lowered);
  }
  return { addresses: deduped, invalid: null };
}

function classifyRepeatPreset(rule: string): { preset: string; custom: string } {
  const norm = rule.trim().toLowerCase();
  if (!norm) return { preset: '', custom: '' };
  const exact = REPEAT_PRESETS.find((p) => p.value !== '__custom__' && p.value === norm);
  if (exact) return { preset: exact.value, custom: '' };
  return { preset: '__custom__', custom: rule.trim() };
}

/** Whether the event can be changed or deleted: Edit and Delete exist only for such an event. */
export function isCalendarEventWritable(ev: ExternalCalendarEventDto): boolean {
  return Boolean(!ev.readOnly && ev.calendarId && ev.uid);
}

/**
 * How the dialog opens: `inspect` (the default), the edit form, or the inspect view with the
 * delete confirmation already asked for. A delete is never done without that confirmation.
 */
export type CalendarEventDialogMode = 'inspect' | 'edit' | 'confirm-delete';

export interface CalendarEventDialogProps {
  event: ExternalCalendarEventDto | null;
  /** Read when `event` changes; an event that cannot be written always opens as `inspect`. */
  initialMode?: CalendarEventDialogMode;
  onClose: () => void;
}

export function CalendarEventDialog({
  event,
  initialMode = 'inspect',
  onClose,
}: CalendarEventDialogProps) {
  const { t, language } = useI18n();
  const updateCaldavEvent = useAppStore((s) => s.updateCaldavEvent);
  const deleteCaldavEvent = useAppStore((s) => s.deleteCaldavEvent);
  const rsvpCaldavEvent = useAppStore((s) => s.rsvpCaldavEvent);
  const caldavConfig = useAppStore((s) => s.caldavConfig);
  const pushToast = useAppStore((s) => s.pushToast);

  const [viewMode, setViewMode] = useState<'inspect' | 'edit'>('inspect');
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleteScope, setDeleteScope] = useState<'this' | 'series'>('this');
  const [deleting, setDeleting] = useState(false);
  const [showAllAttendees, setShowAllAttendees] = useState(false);
  const [expandDesc, setExpandDesc] = useState(false);

  // RSVP state
  const [rsvpStatus, setRsvpStatus] = useState<CalendarParticipationStatus | undefined>(undefined);
  const [rsvpScope, setRsvpScope] = useState<'this' | 'series'>('this');
  const [rsvpBusy, setRsvpBusy] = useState<'accepted' | 'tentative' | 'declined' | null>(null);
  const [rsvpError, setRsvpError] = useState('');

  // Edit form state
  const [title, setTitle] = useState('');
  const [allDay, setAllDay] = useState(false);
  const [startDate, setStartDate] = useState('');
  const [startTime, setStartTime] = useState('09:00');
  const [endDate, setEndDate] = useState('');
  const [endTime, setEndTime] = useState('10:00');
  const [location, setLocation] = useState('');
  const [description, setDescription] = useState('');
  const [repeatPreset, setRepeatPreset] = useState('');
  const [customRule, setCustomRule] = useState('');
  const [reminderMinutes, setReminderMinutes] = useState<number>(-1);
  const [inviteesText, setInviteesText] = useState('');
  const [editScope, setEditScope] = useState<'this' | 'series'>('this');
  const [formError, setFormError] = useState('');
  const [saving, setSaving] = useState(false);
  const [confirmDiscard, setConfirmDiscard] = useState(false);

  const closeBtnRef = useRef<HTMLButtonElement | null>(null);
  const titleInputRef = useRef<HTMLInputElement | null>(null);
  const cancelDeleteBtnRef = useRef<HTMLButtonElement | null>(null);
  const keepEditingBtnRef = useRef<HTMLButtonElement | null>(null);

  const initialSnapshotRef = useRef<string>('');

  const initialModeRef = useRef<CalendarEventDialogMode>(initialMode);
  initialModeRef.current = initialMode;

  const hydrateFromEvent = useCallback((ev: ExternalCalendarEventDto) => {
    const mode = isCalendarEventWritable(ev) ? initialModeRef.current : 'inspect';
    setViewMode(mode === 'edit' ? 'edit' : 'inspect');
    setConfirmDelete(mode === 'confirm-delete');
    setDeleteScope(ev.recurring && ev.instance ? 'this' : 'series');
    setDeleting(false);
    setShowAllAttendees(false);
    setExpandDesc(false);
    setRsvpStatus(ev.myStatus);
    setRsvpScope(ev.recurring && ev.instance ? 'this' : 'series');
    setRsvpBusy(null);
    setRsvpError('');
    setFormError('');
    // A successful save closes the dialog without clearing `saving`, and CalendarView keeps the
    // dialog mounted with `event={null}`: without this the next opening's Save stays disabled.
    setSaving(false);
    setConfirmDiscard(false);

    const nextTitle = ev.title;
    const nextAllDay = ev.allDay;
    const nextStartDate = ev.date;
    const nextEndDate = ev.endDate && ev.endDate >= ev.date ? ev.endDate : ev.date;
    const nextStartTime = ev.startTime || '09:00';
    const nextEndTime = ev.endTime || shiftTimeString(nextStartTime, 60);
    const nextLocation = ev.location || '';
    const nextDescription = ev.description || '';
    const { preset, custom } = classifyRepeatPreset(ev.recurrenceRule || '');
    const nextRem = typeof ev.reminderMinutes === 'number' ? ev.reminderMinutes : -1;
    const nextInv = (ev.attendees ?? []).map((a) => a.address).join(', ');

    setTitle(nextTitle);
    setAllDay(nextAllDay);
    setStartDate(nextStartDate);
    setStartTime(nextStartTime);
    setEndDate(nextEndDate);
    setEndTime(nextEndTime);
    setLocation(nextLocation);
    setDescription(nextDescription);
    setRepeatPreset(preset);
    setCustomRule(custom);
    setReminderMinutes(nextRem);
    setInviteesText(nextInv);
    setEditScope(ev.recurring && ev.instance ? 'this' : 'series');

    initialSnapshotRef.current = JSON.stringify({
      nextTitle,
      nextAllDay,
      nextStartDate,
      nextEndDate,
      nextStartTime,
      nextEndTime,
      nextLocation,
      nextDescription,
      preset,
      custom,
      nextRem,
      nextInv,
    });
  }, []);

  const hydratedEventIdRef = useRef<string | null>(null);
  const eventId = event?.id ?? null;

  useEffect(() => {
    if (!event) {
      hydratedEventIdRef.current = null;
      setViewMode('inspect');
      setConfirmDelete(false);
      return;
    }
    if (hydratedEventIdRef.current !== event.id) {
      hydratedEventIdRef.current = event.id;
      hydrateFromEvent(event);
    } else if (rsvpBusy === null) {
      setRsvpStatus(event.myStatus);
    }
  }, [event, hydrateFromEvent, rsvpBusy]);

  useEffect(() => {
    if (!eventId) return;
    const rafId = requestAnimationFrame(() => {
      if (viewMode === 'edit') {
        titleInputRef.current?.focus();
      } else if (confirmDelete) {
        cancelDeleteBtnRef.current?.focus();
      } else {
        closeBtnRef.current?.focus();
      }
    });
    return () => cancelAnimationFrame(rafId);
  }, [eventId, viewMode, confirmDelete]);

  useEffect(() => {
    if (!confirmDiscard) return;
    keepEditingBtnRef.current?.focus();
  }, [confirmDiscard]);

  const isDirty = useMemo(() => {
    if (viewMode !== 'edit') return false;
    return (
      JSON.stringify({
        nextTitle: title,
        nextAllDay: allDay,
        nextStartDate: startDate,
        nextEndDate: endDate,
        nextStartTime: startTime,
        nextEndTime: endTime,
        nextLocation: location,
        nextDescription: description,
        preset: repeatPreset,
        custom: customRule,
        nextRem: reminderMinutes,
        nextInv: inviteesText,
      }) !== initialSnapshotRef.current
    );
  }, [
    viewMode,
    title,
    allDay,
    startDate,
    endDate,
    startTime,
    endTime,
    location,
    description,
    repeatPreset,
    customRule,
    reminderMinutes,
    inviteesText,
  ]);

  const handleEscape = useCallback(() => {
    if (confirmDelete) {
      setConfirmDelete(false);
      return true;
    }
    if (confirmDiscard) {
      setConfirmDiscard(false);
      return true;
    }
    if (viewMode === 'edit' && isDirty) {
      setConfirmDiscard(true);
      return true;
    }
    if (viewMode === 'edit') {
      setViewMode('inspect');
      return true;
    }
    return false;
  }, [confirmDelete, confirmDiscard, viewMode, isDirty]);

  const myEmailSet = useMemo(() => {
    const set = new Set<string>();
    for (const addr of caldavConfig.emailAddresses ?? []) {
      set.add(addr.trim().toLowerCase());
    }
    if (caldavConfig.username.includes('@')) {
      set.add(caldavConfig.username.trim().toLowerCase());
    }
    for (const acct of caldavConfig.extraAccounts ?? []) {
      for (const addr of acct.emailAddresses ?? []) {
        set.add(addr.trim().toLowerCase());
      }
      if (acct.username.includes('@')) {
        set.add(acct.username.trim().toLowerCase());
      }
    }
    return set;
  }, [caldavConfig]);

  if (!event) return null;

  const isWritable = isCalendarEventWritable(event);
  const isSubscription = Boolean(event.calendarId?.startsWith('s-'));
  const isRecurringWithInstance = Boolean(event.recurring && event.instance);
  const canRsvp = Boolean(isWritable && event.myStatus);
  const calColor = safeCalendarColor(event.color);
  const dotStyle = calColor ? ({ '--cal-color': calColor } as CSSProperties) : undefined;

  const dateTimeSummary = (() => {
    const dayLabel = formatDayHeading(event.date, language);
    if (event.allDay) {
      if (event.endDate && event.endDate > event.date) {
        return `${dayLabel} – ${formatDayHeading(event.endDate, language)} · ${t('calendarAllDay')}`;
      }
      return `${dayLabel} · ${t('calendarAllDay')}`;
    }
    const range =
      event.startTime && event.endTime
        ? `${event.startTime}–${event.endTime}`
        : (event.startTime ?? '');
    return range ? `${dayLabel} · ${range}` : dayLabel;
  })();

  const alarmLabel = (() => {
    if (typeof event.reminderMinutes !== 'number' || event.reminderMinutes < 0) return '';
    const match = ALARM_PRESETS.find((p) => p.value === event.reminderMinutes);
    if (match) return t(match.labelKey);
    return `${event.reminderMinutes} min`;
  })();

  const handleStartTimeChange = (nextStart: string) => {
    const prevStartMins = parseTimeToMinutes(startTime);
    const prevEndMins = parseTimeToMinutes(endTime);
    setStartTime(nextStart);
    if (prevStartMins !== null && prevEndMins !== null && prevEndMins > prevStartMins) {
      const duration = prevEndMins - prevStartMins;
      setEndTime(shiftTimeString(nextStart, duration));
    }
  };

  const handleRsvp = async (choice: 'accepted' | 'tentative' | 'declined') => {
    if (!event.calendarId || !event.uid || rsvpBusy) return;
    const prev = rsvpStatus;
    setRsvpBusy(choice);
    setRsvpError('');
    setRsvpStatus(choice);
    try {
      const res = await rsvpCaldavEvent({
        calendarId: event.calendarId,
        uid: event.uid,
        ...(isRecurringWithInstance && rsvpScope === 'this' && event.instance
          ? { instance: event.instance }
          : {}),
        status: choice,
      });
      if (!res.ok) {
        setRsvpStatus(prev);
        setRsvpError(res.message || t('calendarSyncFailed'));
        return;
      }
      pushToast({
        id: `caldav-rsvp-${Date.now()}`,
        message: t('calendarRsvpSent'),
        tone: 'success',
      });
    } catch (err) {
      setRsvpStatus(prev);
      setRsvpError(normalizeRpcError(err).message);
    } finally {
      setRsvpBusy(null);
    }
  };

  const handleRsvpKeyDown = (
    e: ReactKeyboardEvent<HTMLButtonElement>,
    idx: number,
    choices: Array<'accepted' | 'tentative' | 'declined'>,
  ) => {
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      const nextIdx = (idx + (e.key === 'ArrowRight' ? 1 : -1) + choices.length) % choices.length;
      const parent = e.currentTarget.parentElement;
      const buttons = parent?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
      buttons?.[nextIdx]?.focus();
    }
  };

  const handleDelete = async () => {
    if (!event.calendarId || !event.uid || deleting) return;
    setDeleting(true);
    setFormError('');
    try {
      const res = await deleteCaldavEvent({
        calendarId: event.calendarId,
        uid: event.uid,
        ...(isRecurringWithInstance && deleteScope === 'this' && event.instance
          ? { instance: event.instance }
          : {}),
      });
      if (!res.ok) {
        setFormError(res.message || t('calendarSyncFailed'));
        setDeleting(false);
        return;
      }
      pushToast({
        id: `caldav-del-${Date.now()}`,
        message: t('calendarEventDeleted'),
        tone: 'neutral',
      });
      onClose();
    } catch (err) {
      setFormError(normalizeRpcError(err).message);
      setDeleting(false);
    }
  };

  const handleSave = async () => {
    if (!event.calendarId || !event.uid || saving) return;
    setFormError('');
    const trimmedTitle = title.trim();
    if (!trimmedTitle) {
      setFormError(t('calendarErrTitle'));
      return;
    }
    if (endDate && endDate < startDate) {
      setFormError(t('calendarErrEnd'));
      return;
    }
    const effectiveEndDate = endDate || startDate;
    if (!allDay) {
      const sMins = parseTimeToMinutes(startTime);
      const eMins = parseTimeToMinutes(endTime);
      if (effectiveEndDate === startDate && sMins !== null && eMins !== null && eMins <= sMins) {
        setFormError(t('calendarErrEnd'));
        return;
      }
    }

    let parsedInvitees: string[] | undefined;
    if (event.isOrganizer) {
      const inv = parseInviteesInput(inviteesText);
      if (inv.invalid) {
        setFormError(t('calendarErrEmail', { address: inv.invalid }));
        return;
      }
      parsedInvitees = inv.addresses;
    }

    const editingSingleOccurrence = isRecurringWithInstance && editScope === 'this';
    const nextRule = editingSingleOccurrence
      ? undefined
      : repeatPreset === '__custom__'
        ? customRule.trim()
        : repeatPreset;

    setSaving(true);
    try {
      const res = await updateCaldavEvent({
        calendarId: event.calendarId,
        uid: event.uid,
        ...(editingSingleOccurrence && event.instance ? { instance: event.instance } : {}),
        title: trimmedTitle,
        date: startDate,
        endDate: effectiveEndDate,
        allDay,
        ...(allDay ? {} : { startTime, endTime }),
        location: location.trim(),
        description: description.trim(),
        ...(nextRule !== undefined ? { recurrenceRule: nextRule } : {}),
        reminderMinutes,
        ...(parsedInvitees !== undefined ? { invitees: parsedInvitees } : {}),
      });
      if (!res.ok) {
        setFormError(res.message || t('calendarSyncFailed'));
        setSaving(false);
        return;
      }
      pushToast({
        id: `caldav-save-${Date.now()}`,
        message: t('calendarEventSaved'),
        tone: 'success',
      });
      onClose();
    } catch (err) {
      setFormError(normalizeRpcError(err).message);
      setSaving(false);
    }
  };

  const renderStatusChip = (status: CalendarParticipationStatus) => {
    switch (status) {
      case 'accepted':
        return (
          <Chip kind="done" icon={<Check size={12} />}>
            {t('calendarRsvpAccepted')}
          </Chip>
        );
      case 'tentative':
        return (
          <Chip kind="scheduled" icon={<HelpCircle size={12} />}>
            {t('calendarRsvpStatusTentative')}
          </Chip>
        );
      case 'declined':
        return (
          <Chip kind="neutral" icon={<X size={12} />}>
            {t('calendarRsvpDeclined')}
          </Chip>
        );
      default:
        return (
          <Chip kind="neutral" icon={<CircleDashed size={12} />}>
            {t('calendarRsvpNeedsAction')}
          </Chip>
        );
    }
  };

  const attendees = event.attendees ?? [];
  const visibleAttendees = showAllAttendees ? attendees : attendees.slice(0, 6);
  const descLines = event.description ? event.description.split('\n') : [];
  const descTooLong = descLines.length > 8 || event.description.length > 480;

  const rsvpOptions: Array<{
    value: 'accepted' | 'tentative' | 'declined';
    label: string;
    icon: ReactNode;
    testId: string;
  }> = [
    {
      value: 'accepted',
      label: t('calendarRsvpAccept'),
      icon: <Check size={14} />,
      testId: 'calendar-rsvp-accept',
    },
    {
      value: 'tentative',
      label: t('calendarRsvpTentative'),
      icon: <HelpCircle size={14} />,
      testId: 'calendar-rsvp-tentative',
    },
    {
      value: 'declined',
      label: t('calendarRsvpDecline'),
      icon: <X size={14} />,
      testId: 'calendar-rsvp-decline',
    },
  ];

  return (
    <Modal
      open={Boolean(event)}
      onClose={onClose}
      onEscape={handleEscape}
      ariaLabel={viewMode === 'edit' ? t('calendarEventEditTitle') : event.title}
      className="b-modal--calendar-event"
    >
      <div className="calendar-event-dialog" data-testid="calendar-event-dialog">
        <div className="calendar-event-dialog__header">
          {viewMode === 'edit' ? (
            <div className="calendar-event-dialog__head-left">
              <Button
                variant="icon"
                aria-label={t('calendarEventCancel')}
                icon={<ArrowLeft size={16} />}
                onClick={() => {
                  if (isDirty) setConfirmDiscard(true);
                  else setViewMode('inspect');
                }}
              />
              <span className="calendar-event-dialog__head-title">{t('calendarEventEditTitle')}</span>
            </div>
          ) : (
            <div className="calendar-event-dialog__head-left">
              <span className="calendar-caldot" style={dotStyle} aria-hidden="true" />
              <span className="calendar-event-dialog__calname">
                {event.calendarName || 'CalDAV'}
              </span>
              {!isWritable ? (
                <Chip kind="neutral" icon={<Lock size={11} />}>
                  {isSubscription ? t('calendarSubscription') : t('calendarReadOnly')}
                </Chip>
              ) : null}
            </div>
          )}
          <button
            ref={closeBtnRef}
            type="button"
            className="b-btn b-btn--icon"
            aria-label={t('close')}
            onClick={() => {
              if (viewMode === 'edit' && isDirty) setConfirmDiscard(true);
              else onClose();
            }}
          >
            <X size={16} />
          </button>
        </div>

        {viewMode === 'inspect' ? (
          <div className="calendar-event-dialog__body calendar-event-dialog__fade">
            <h2 className="calendar-event-dialog__title" data-testid="calendar-event-dialog-title">
              {event.title}
            </h2>
            <p className="voice-meta calendar-event-dialog__when">{dateTimeSummary}</p>

            {(event.recurrenceRule || alarmLabel) ? (
              <div className="calendar-event-dialog__chips">
                {event.recurrenceRule ? (
                  <Chip kind="neutral" icon={<Repeat size={12} />}>
                    {event.recurrenceRule}
                  </Chip>
                ) : null}
                {alarmLabel ? (
                  <Chip kind="reminder" icon={<Bell size={12} />}>
                    {alarmLabel}
                  </Chip>
                ) : null}
              </div>
            ) : null}

            {event.location ? (
              <div className="calendar-event-dialog__meta-row">
                <MapPin size={15} className="calendar-event-dialog__meta-icon" aria-hidden="true" />
                <span>{event.location}</span>
              </div>
            ) : null}

            {event.description ? (
              <div className="calendar-event-dialog__desc-wrap">
                <div
                  className={`calendar-event-dialog__desc ${
                    descTooLong && !expandDesc ? 'calendar-event-dialog__desc--clamped' : ''
                  }`.trim()}
                >
                  {event.description}
                </div>
                {descTooLong ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => setExpandDesc((v) => !v)}
                  >
                    {expandDesc ? t('calendarShowLess') : t('calendarShowMore')}
                  </Button>
                ) : null}
              </div>
            ) : null}

            {(event.organizer || attendees.length > 0) ? (
              <div className="calendar-event-dialog__participants">
                <div className="settings-group-label calendar-event-dialog__participants-head">
                  <Users size={13} aria-hidden="true" />
                  <span>
                    {t('calendarAttendees', {
                      count: attendees.length + (event.organizer ? 1 : 0),
                    })}
                  </span>
                </div>
                <div className="sheet-list">
                  {event.organizer ? (
                    <div className="sheet-row">
                      <span className="calendar-event-dialog__person">
                        <span>{event.organizer.name || event.organizer.address}</span>
                        <span className="calendar-event-dialog__person-role">
                          ({t('calendarOrganizer')})
                        </span>
                      </span>
                    </div>
                  ) : null}
                  {visibleAttendees.map((att) => {
                    const isSelf = myEmailSet.has(att.address.toLowerCase());
                    return (
                      <div key={att.address} className="sheet-row">
                        <span className="calendar-event-dialog__person">
                          <span>
                            {isSelf ? t('calendarYou') : att.name || att.address}
                          </span>
                          {!isSelf && att.name ? (
                            <span className="voice-meta calendar-event-dialog__person-email">
                              {att.address}
                            </span>
                          ) : null}
                        </span>
                        {renderStatusChip(
                          isSelf && rsvpStatus ? rsvpStatus : att.status,
                        )}
                      </div>
                    );
                  })}
                </div>
                {attendees.length > 6 && !showAllAttendees ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => setShowAllAttendees(true)}
                  >
                    {t('calendarShowAllAttendees', { count: attendees.length })}
                  </Button>
                ) : null}
              </div>
            ) : null}

            {canRsvp ? (
              <div className="calendar-rsvp" data-testid="calendar-rsvp-bar">
                <div className="settings-group-label">{t('calendarRsvpYourReply')}</div>
                <div
                  className="calendar-rsvp__group b-segmented b-segmented--block"
                  role="radiogroup"
                  aria-label={t('calendarRsvpYourReply')}
                  aria-busy={rsvpBusy !== null}
                >
                  {rsvpOptions.map((opt, idx) => {
                    const checked = rsvpStatus === opt.value;
                    return (
                      <button
                        key={opt.value}
                        type="button"
                        role="radio"
                        aria-checked={checked}
                        disabled={rsvpBusy !== null}
                        data-testid={opt.testId}
                        className={`b-segmented__btn ${checked ? 'b-segmented__btn--active' : ''}`.trim()}
                        onClick={() => void handleRsvp(opt.value)}
                        onKeyDown={(e) =>
                          handleRsvpKeyDown(
                            e,
                            idx,
                            rsvpOptions.map((o) => o.value),
                          )
                        }
                      >
                        {rsvpBusy === opt.value ? <Spinner size={13} /> : opt.icon}
                        <span>{opt.label}</span>
                      </button>
                    );
                  })}
                </div>
                {isRecurringWithInstance ? (
                  <div className="calendar-rsvp__scope" data-testid="calendar-rsvp-scope">
                    <span className="settings-sync-label">{t('calendarScopeApplies')}</span>
                    <SegmentedControl
                      ariaLabel={t('calendarScopeApplies')}
                      value={rsvpScope}
                      onChange={setRsvpScope}
                      options={[
                        { value: 'this', label: t('calendarScopeThis') },
                        { value: 'series', label: t('calendarScopeSeries') },
                      ]}
                    />
                  </div>
                ) : null}
                {rsvpError ? (
                  <div className="settings-sync-test-result settings-sync-test-result--error" role="alert">
                    {rsvpError}
                  </div>
                ) : null}
              </div>
            ) : null}

            {formError ? (
              <div className="calendar-form__error" role="alert">
                {formError}
              </div>
            ) : null}

            {isWritable ? (
              confirmDelete ? (
                <div
                  className="calendar-confirm"
                  role="alertdialog"
                  aria-label={t('calendarEventDeleteConfirm')}
                  data-testid="calendar-delete-confirm"
                >
                  <div className="calendar-confirm__text">
                    <strong>{t('calendarEventDeleteConfirm')}</strong>
                    {event.isOrganizer && attendees.length > 0 ? (
                      <span className="calendar-confirm__sub">{t('calendarEventDeleteNotify')}</span>
                    ) : null}
                  </div>
                  {isRecurringWithInstance ? (
                    <SegmentedControl
                      ariaLabel={t('calendarScopeApplies')}
                      value={deleteScope}
                      onChange={setDeleteScope}
                      options={[
                        { value: 'this', label: t('calendarScopeThis') },
                        { value: 'series', label: t('calendarScopeSeries') },
                      ]}
                    />
                  ) : null}
                  <div className="calendar-confirm__actions">
                    <button
                      ref={cancelDeleteBtnRef}
                      type="button"
                      className="b-btn b-btn--secondary b-btn--sm"
                      onClick={() => setConfirmDelete(false)}
                    >
                      {t('calendarEventCancel')}
                    </button>
                    <Button
                      variant="danger"
                      size="sm"
                      disabled={deleting}
                      data-testid="calendar-delete-confirm-btn"
                      onClick={() => void handleDelete()}
                    >
                      {deleting ? <Spinner size={13} /> : t('calendarEventDelete')}
                    </Button>
                  </div>
                </div>
              ) : (
                <div className="calendar-event-dialog__footer">
                  <Button
                    variant="ghost"
                    size="sm"
                    className="calendar-event-dialog__delete-btn"
                    icon={<Trash2 size={14} />}
                    data-testid="calendar-event-delete-btn"
                    onClick={() => setConfirmDelete(true)}
                  >
                    {t('calendarEventDelete')}
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    data-testid="calendar-event-edit-btn"
                    onClick={() => setViewMode('edit')}
                  >
                    {t('calendarEventEdit')}
                  </Button>
                </div>
              )
            ) : null}
          </div>
        ) : (
          <form
            className="calendar-event-dialog__body calendar-event-dialog__fade calendar-form"
            onSubmit={(e) => {
              e.preventDefault();
              void handleSave();
            }}
          >
            <label className="settings-sync-field" htmlFor="cal-edit-title">
              <span className="settings-sync-label">{t('calendarFieldTitle')}</span>
              <input
                ref={titleInputRef}
                id="cal-edit-title"
                className="b-field"
                type="text"
                value={title}
                aria-invalid={formError === t('calendarErrTitle') || undefined}
                data-testid="calendar-edit-title-input"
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
                data-testid="calendar-edit-allday-switch"
                onClick={() => setAllDay((v) => !v)}
              >
                <span className="b-switch__track" aria-hidden="true">
                  <span className="b-switch__thumb" />
                </span>
              </button>
            </div>

            <div className="calendar-form__row">
              <label className="settings-sync-field" htmlFor="cal-edit-start-date">
                <span className="settings-sync-label">{t('calendarFieldStart')}</span>
                <div className="calendar-form__pair">
                  <input
                    id="cal-edit-start-date"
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

              <label className="settings-sync-field" htmlFor="cal-edit-end-date">
                <span className="settings-sync-label">{t('calendarFieldEnd')}</span>
                <div className="calendar-form__pair">
                  <input
                    id="cal-edit-end-date"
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

            <label className="settings-sync-field" htmlFor="cal-edit-location">
              <span className="settings-sync-label">{t('calendarFieldLocation')}</span>
              <input
                id="cal-edit-location"
                className="b-field"
                type="text"
                value={location}
                onChange={(e) => setLocation(e.target.value)}
              />
            </label>

            <div className="calendar-form__row">
              <label className="settings-sync-field" htmlFor="cal-edit-repeat">
                <span className="settings-sync-label">{t('calendarFieldRepeat')}</span>
                <select
                  id="cal-edit-repeat"
                  className="b-field"
                  value={repeatPreset}
                  disabled={isRecurringWithInstance && editScope === 'this'}
                  onChange={(e) => setRepeatPreset(e.target.value)}
                >
                  {REPEAT_PRESETS.map((p) => (
                    <option key={p.value || 'none'} value={p.value}>
                      {t(p.labelKey)}
                    </option>
                  ))}
                </select>
                {isRecurringWithInstance && editScope === 'this' ? (
                  <span className="calendar-form__hint">
                    {t('calendarEventOccurrenceRuleHint')}
                  </span>
                ) : null}
              </label>

              <label className="settings-sync-field" htmlFor="cal-edit-reminder">
                <span className="settings-sync-label">{t('calendarFieldReminder')}</span>
                <select
                  id="cal-edit-reminder"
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

            {repeatPreset === '__custom__' && !(isRecurringWithInstance && editScope === 'this') ? (
              <label className="settings-sync-field" htmlFor="cal-edit-custom-rule">
                <span className="settings-sync-label">{t('calendarFieldCustomRule')}</span>
                <input
                  id="cal-edit-custom-rule"
                  className="b-field"
                  type="text"
                  value={customRule}
                  placeholder={t('dateChipRecurPlaceholder')}
                  onChange={(e) => setCustomRule(e.target.value)}
                />
              </label>
            ) : null}

            {event.isOrganizer ? (
              <label className="settings-sync-field" htmlFor="cal-edit-invitees">
                <span className="settings-sync-label">{t('calendarFieldInvitees')}</span>
                <input
                  id="cal-edit-invitees"
                  className="b-field"
                  type="text"
                  value={inviteesText}
                  placeholder="anna@example.org, jan@example.org"
                  onChange={(e) => setInviteesText(e.target.value)}
                />
                <span className="calendar-form__hint">{t('calendarInviteesHint')}</span>
              </label>
            ) : null}

            <label className="settings-sync-field" htmlFor="cal-edit-desc">
              <span className="settings-sync-label">{t('calendarFieldDescription')}</span>
              <textarea
                id="cal-edit-desc"
                className="b-field"
                rows={4}
                value={description}
                onChange={(e) => setDescription(e.target.value)}
              />
            </label>

            {isRecurringWithInstance ? (
              <div className="calendar-rsvp__scope">
                <span className="settings-sync-label">{t('calendarScopeApplies')}</span>
                <SegmentedControl
                  ariaLabel={t('calendarScopeApplies')}
                  value={editScope}
                  onChange={setEditScope}
                  options={[
                    { value: 'this', label: t('calendarScopeThis') },
                    { value: 'series', label: t('calendarScopeSeries') },
                  ]}
                />
              </div>
            ) : null}

            {formError ? (
              <div className="calendar-form__error" role="alert">
                {formError}
              </div>
            ) : null}

            {confirmDiscard ? (
              <div className="calendar-confirm" role="alertdialog" aria-label={t('calendarEventDiscardConfirm')}>
                <strong>{t('calendarEventDiscardConfirm')}</strong>
                <div className="calendar-confirm__actions">
                  <Button
                    ref={keepEditingBtnRef}
                    variant="secondary"
                    size="sm"
                    onClick={() => {
                      setConfirmDiscard(false);
                      requestAnimationFrame(() => titleInputRef.current?.focus());
                    }}
                  >
                    {t('calendarEventKeepEditing')}
                  </Button>
                  <Button
                    variant="danger"
                    size="sm"
                    onClick={() => {
                      setConfirmDiscard(false);
                      hydrateFromEvent(event);
                    }}
                  >
                    {t('calendarEventDiscard')}
                  </Button>
                </div>
              </div>
            ) : (
              <div className="calendar-event-dialog__footer calendar-event-dialog__footer--end">
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    if (isDirty) setConfirmDiscard(true);
                    else setViewMode('inspect');
                  }}
                >
                  {t('calendarEventCancel')}
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  type="submit"
                  disabled={saving || title.trim().length === 0}
                  data-testid="calendar-edit-save-btn"
                >
                  {saving ? <Spinner size={13} /> : t('calendarEventSave')}
                </Button>
              </div>
            )}
          </form>
        )}
      </div>
    </Modal>
  );
}
