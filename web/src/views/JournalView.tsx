import { AlarmClock, Bell, Check, ImagePlus, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { BrulionIcon, Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, type MarginTick } from '@/rpc';
import { resolveNoteAssetUrl } from '@/shell/assetUrls';
import { BlockOutliner, type BlockOutlinerImageHandle } from '@/shell/BlockOutliner';
import { collectLightboxGallery, ImageLightbox, type LightboxImageItem } from '@/shell/OfmBlocks';
import { markdownToPreviewText } from '@/shell/plainText';
import { mayTakeFocus } from '@/shell/focusGuard';
import { useAppStore } from '@/store/appStore';
import { JournalDaySource } from './JournalDaySource';
import { useJournalRichBlocks } from './journalRichBlocks';

function localTodayIso(): string {
  const now = new Date();
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
}

function shiftIsoDate(baseIso: string, daysDelta: number): string {
  const d = new Date(`${baseIso}T12:00:00Z`);
  if (!Number.isFinite(d.getTime())) return baseIso;
  d.setUTCDate(d.getUTCDate() + daysDelta);
  return `${d.getUTCFullYear()}-${String(d.getUTCMonth() + 1).padStart(2, '0')}-${String(d.getUTCDate()).padStart(2, '0')}`;
}

export function shiftIsoMonths(baseIso: string, monthsDelta: number): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(baseIso);
  if (!m) return baseIso;
  const year = Number(m[1]);
  const monthIdx = Number(m[2]) - 1 + monthsDelta;
  const day = Number(m[3]);
  const targetStart = new Date(Date.UTC(year, monthIdx, 1));
  const targetYear = targetStart.getUTCFullYear();
  const targetMonth = targetStart.getUTCMonth();
  const lastDay = new Date(Date.UTC(targetYear, targetMonth + 1, 0)).getUTCDate();
  const clampedDay = Math.min(day, lastDay);
  return `${targetYear}-${String(targetMonth + 1).padStart(2, '0')}-${String(clampedDay).padStart(2, '0')}`;
}

export function shiftIsoYears(baseIso: string, yearsDelta: number): string {
  return shiftIsoMonths(baseIso, yearsDelta * 12);
}

export interface JournalViewProps {
  compact?: boolean;
  focusMode?: boolean;
}

const JOURNAL_TODAY_FOCUS_TTL_MS = 5_000;
let pendingJournalTodayFocusUntil = 0;
/** The request wants a caret in a field (a keyboard shortcut), not the add-a-block button. */
let pendingJournalTodayEditable = false;
/** Counts requests, so that each one opens today's add-a-block field once. */
let journalTodayFocusRequestId = 0;
/** What had the focus when the request was made (a shortcut pressed in a search field). */
let requestOrigin: Element | null = null;
/** Stops listening for what ends a request (a click, Esc, the lock, another view…). */
let stopWatchingRequest: (() => void) | null = null;

function hasPendingJournalTodayFocus(): boolean {
  if (pendingJournalTodayFocusUntil === 0) return false;
  if (Date.now() > pendingJournalTodayFocusUntil) {
    cancelJournalTodayFocus();
    return false;
  }
  return true;
}

/** Gives up a request for today's field, for good. */
export function cancelJournalTodayFocus(): void {
  pendingJournalTodayFocusUntil = 0;
  requestOrigin = null;
  stopWatchingRequest?.();
  stopWatchingRequest = null;
}

/**
 * Ends the request when the person does something else before the journal is there: a click,
 * Esc, the window left or hidden, the lock, another view or notebook. Nothing waits for these to
 * pass: the request is over.
 */
function watchRequest(): () => void {
  const end = () => cancelJournalTodayFocus();
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') end();
  };
  const onVisibility = () => {
    if (document.visibilityState === 'hidden') end();
  };
  window.addEventListener('pointerdown', end, true);
  window.addEventListener('keydown', onKeyDown, true);
  window.addEventListener('blur', end);
  document.addEventListener('visibilitychange', onVisibility);
  const startedAt = useAppStore.getState().activeDestination;
  let seenJournal = startedAt === 'journal';
  const unsubscribe = useAppStore.subscribe((state, prev) => {
    if (state.lockStatus.locked) end();
    else if (state.vaultPath !== prev.vaultPath && prev.vaultPath !== null) end();
    else if (state.activeDestination !== prev.activeDestination) {
      if (state.activeDestination === 'journal') seenJournal = true;
      else if (seenJournal || state.activeDestination !== startedAt) end();
    }
  });
  return () => {
    window.removeEventListener('pointerdown', end, true);
    window.removeEventListener('keydown', onKeyDown, true);
    window.removeEventListener('blur', end);
    document.removeEventListener('visibilitychange', onVisibility);
    unsubscribe();
  };
}

/**
 * Asks the journal view to place keyboard focus on today's write entry point as soon as the
 * journal stream is interactive. Without `editable` that is the add-a-block button (active
 * editor, append trigger, or empty-day block): no soft keyboard comes up on a phone for it.
 * With `editable` — a keyboard shortcut, so a keyboard is there — it is a field with a caret
 * (today's add-a-block field in Outline, its source in Source). Nothing typed before the field
 * is there is held for it: those keys are lost, as in any window that is still opening.
 *
 * The focus is placed only if `mayTakeFocus` allows it at that moment; a click, Esc, the lock,
 * a window left, another view or notebook end the request for good (`watchRequest`).
 */
export function requestJournalTodayFocus(options?: { editable?: boolean }): void {
  cancelJournalTodayFocus();
  if (typeof window === 'undefined') return;
  if (useAppStore.getState().lockStatus.locked) return;
  pendingJournalTodayFocusUntil = Date.now() + JOURNAL_TODAY_FOCUS_TTL_MS;
  pendingJournalTodayEditable = options?.editable === true;
  requestOrigin = document.activeElement;
  journalTodayFocusRequestId += 1;
  stopWatchingRequest = watchRequest();
  window.dispatchEvent(new CustomEvent('brulion:focus-journal-today'));
}

/**
 * Whether a keyboard is the way of typing here, so that opening today's field (and the soft
 * keyboard with it) is wanted: not a touch screen, not the phone's shell. The shortcut paths
 * ask without this (a key was pressed); the flows a finger reaches (the end of the introduction)
 * ask with it.
 */
export function journalFieldFocusWanted(): boolean {
  if (typeof document === 'undefined') return false;
  if (document.documentElement.dataset.mobileShell === 'true') return false;
  const coarse = typeof window.matchMedia === 'function' && window.matchMedia('(pointer: coarse)').matches;
  return !coarse;
}

function splitDayHeading(heading: string): { weekday: string; dateText: string } {
  const commaIdx = heading.indexOf(', ');
  if (commaIdx <= 0) {
    return { weekday: '', dateText: heading };
  }
  return {
    weekday: heading.slice(0, commaIdx).trim(),
    dateText: heading.slice(commaIdx + 2).trim(),
  };
}

function isYesterdayIso(dayDate: string, todayDate: string | undefined): boolean {
  if (!todayDate) return false;
  const dayMs = Date.parse(`${dayDate}T00:00:00Z`);
  const todayMs = Date.parse(`${todayDate}T00:00:00Z`);
  if (!Number.isFinite(dayMs) || !Number.isFinite(todayMs)) return false;
  return Math.round((todayMs - dayMs) / 86_400_000) === 1;
}

function formatMissedSnoozeDuration(minutes: number, language: 'en' | 'pl' | 'de'): string {
  const clamped = Math.max(1, Math.min(120, Math.round(Number.isFinite(minutes) ? minutes : 10)));
  if (clamped % 60 === 0) {
    const hours = clamped / 60;
    if (language === 'pl') return `${hours} godz.`;
    if (language === 'de') return `${hours} Std.`;
    return `${hours} h`;
  }
  if (language === 'de') return `${clamped} Min.`;
  return `${clamped} min`;
}

function resolveMissedReminderLine(item: { id: string; line?: number }): number {
  if (typeof item.line === 'number' && Number.isFinite(item.line) && item.line >= 0) {
    return Math.floor(item.line);
  }
  const match = /:L(\d+)(?::|$)/.exec(item.id);
  if (match) return Number(match[1]);
  return 0;
}

export function JournalView({ compact = false, focusMode = false }: JournalViewProps) {
  const { t, tp } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const language = useAppStore((s) => s.language);
  const introOpen = useAppStore((s) => s.introOpen);
  const startScreenOpen = useAppStore((s) => s.startScreenOpen);
  const days = useAppStore((s) => s.journalDays);
  const totalDaysWithNotes = useAppStore((s) => s.totalDaysWithNotes);
  const journalDayContext = useAppStore((s) => s.journalDayContext);
  const attachments = useAppStore((s) => s.attachments);
  const attachmentsHydrated = useAppStore((s) => s.attachmentsHydrated);
  const pushToast = useAppStore((s) => s.pushToast);
  // The shared fullscreen viewer, with every picture the stream shows as its gallery.
  const [lightbox, setLightbox] = useState<{ images: LightboxImageItem[]; index: number } | null>(
    null,
  );
  const streamRef = useRef<HTMLDivElement | null>(null);
  // The picture last clicked: tells two embeds of one file apart when the gallery opens.
  const clickedImageRef = useRef<Element | null>(null);
  const dayImageHandlesRef = useRef<Map<string, BlockOutlinerImageHandle>>(new Map());
  const resolveAssetUrl = (target: string): string | null =>
    resolveNoteAssetUrl(target, vaultPath, attachments, { attachmentsHydrated });
  const openPage = useAppStore((s) => s.openPage);
  const openJournalDay = useAppStore((s) => s.openJournalDay);
  const captureToToday = useAppStore((s) => s.captureToToday);
  const followLink = useAppStore((s) => s.followLink);
  const navigate = useAppStore((s) => s.navigate);
  const toggleTask = useAppStore((s) => s.toggleTask);
  const snoozeReminder = useAppStore((s) => s.snoozeReminder);
  const dismissMissedReminders = useAppStore((s) => s.dismissMissedReminders);
  const snoozeMinutes = useAppStore((s) => s.settings?.snoozeMinutes ?? 10);
  // Settings → Editor → Source mode: each day shows the Markdown written in its file.
  const editorSourceMode = useAppStore((s) => Boolean(s.settings?.editorSourceMode));
  const loadJournalDayContext = useAppStore((s) => s.loadJournalDayContext);
  const parseNaturalDate = useAppStore((s) => s.parseNaturalDate);
  const fetchPageRichBlocks = useAppStore((s) => s.fetchPageRichBlocks);
  const dayRichBlocks = useJournalRichBlocks(days, fetchPageRichBlocks);

  const [missedReviewOpen, setMissedReviewOpen] = useState(false);
  const [dismissedMissedIds, setDismissedMissedIds] = useState<Set<string>>(() => new Set());
  const [missedBannerDismissed, setMissedBannerDismissed] = useState(false);
  const [jumpOpen, setJumpOpen] = useState(false);
  const [jumpDate, setJumpDate] = useState('');
  const [jumpText, setJumpText] = useState('');
  const [jumpPreview, setJumpPreview] = useState<{ iso: string | null; error: boolean }>({
    iso: null,
    error: false,
  });
  const [journalFocusTick, setJournalFocusTick] = useState(0);
  // The request whose add-a-block field today's outliner opens (`activateAppendRequest`).
  const [appendRequest, setAppendRequest] = useState(0);
  const appendHandedOffRef = useRef(0);

  const todayIso = days.find((d) => d.isToday)?.date;

  useEffect(() => {
    const onFocusToday = () => setJournalFocusTick((n) => n + 1);
    window.addEventListener('brulion:focus-journal-today', onFocusToday);
    return () => {
      window.removeEventListener('brulion:focus-journal-today', onFocusToday);
    };
  }, []);

  useEffect(() => {
    if (!hasPendingJournalTodayFocus() || introOpen || startScreenOpen) return;
    const attempt = () => {
      const stream = streamRef.current;
      if (!stream) return;
      const todaySection = stream.querySelector<HTMLElement>('[data-testid="journal-day-today"]');
      if (!todaySection) return;
      // Asked at the moment the focus would move, not when it was requested: the lock, a window,
      // a field the person went to meanwhile (a password, a search) or a hidden window end the
      // request for good.
      if (!mayTakeFocus(todaySection, { from: requestOrigin })) {
        cancelJournalTodayFocus();
        return;
      }

      const activeInput = todaySection.querySelector<
        HTMLTextAreaElement | HTMLInputElement
      >(
        '[data-testid="outliner-append-input"], textarea.block-input, textarea.journal-day__source:not(:disabled)',
      );
      if (activeInput) {
        const wasFocused = document.activeElement === activeInput;
        activeInput.focus();
        if (todaySection.contains(document.activeElement)) {
          // Today's Markdown source opens with the caret at its start: the journal's end is where
          // the next line goes (a field that already had the focus keeps its caret).
          if (!wasFocused && activeInput.classList.contains('journal-day__source')) {
            const end = activeInput.value.length;
            activeInput.setSelectionRange(end, end);
          }
          cancelJournalTodayFocus();
          return;
        }
      }

      const appendTrigger = todaySection.querySelector<HTMLElement>(
        '[data-testid="outliner-append-trigger"]',
      );
      if (appendTrigger && pendingJournalTodayEditable) {
        // The button is no place to type: today's outliner opens its field (once per request),
        // and the stream's change brings the next attempt, which gives it the focus.
        if (appendHandedOffRef.current !== journalTodayFocusRequestId) {
          appendHandedOffRef.current = journalTodayFocusRequestId;
          setAppendRequest(journalTodayFocusRequestId);
        }
        return;
      }
      if (appendTrigger) {
        appendTrigger.focus();
        if (todaySection.contains(document.activeElement)) {
          cancelJournalTodayFocus();
          return;
        }
      }

      // A caret in a field is asked for and the day has none yet (its source is still disabled,
      // its outliner not mounted): wait for it, never settle for another control.
      if (pendingJournalTodayEditable) return;

      const clickableBlocks = todaySection.querySelectorAll<HTMLElement>('.block-content--clickable');
      const lastClickable =
        clickableBlocks.length > 0 ? clickableBlocks[clickableBlocks.length - 1] : null;
      if (lastClickable) {
        lastClickable.click();
        const mountedInput = todaySection.querySelector<HTMLElement>('textarea.block-input');
        mountedInput?.focus();
        if (todaySection.contains(document.activeElement)) {
          cancelJournalTodayFocus();
          return;
        }
      }

      const fallbackControl = todaySection.querySelector<HTMLElement>(
        'button:not([disabled]), [tabindex]:not([tabindex="-1"])',
      );
      if (fallbackControl) {
        fallbackControl.focus();
        if (todaySection.contains(document.activeElement)) {
          cancelJournalTodayFocus();
        }
      }
    };
    attempt();
    const stream = streamRef.current;
    if (!stream || !hasPendingJournalTodayFocus()) return;
    // Not placed yet — the journal is still loading, its field still disabled or not mounted:
    // try again as the stream changes (the request ends by itself after a few seconds, by a
    // click, or when the caret is placed).
    const observer = new MutationObserver(() => {
      if (!hasPendingJournalTodayFocus()) {
        observer.disconnect();
        return;
      }
      attempt();
    });
    observer.observe(stream, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['disabled'],
    });
    return () => observer.disconnect();
  }, [days, journalFocusTick, introOpen, startScreenOpen]);

  useEffect(() => {
    if (!vaultPath) return;
    void loadJournalDayContext(todayIso);
  }, [vaultPath, todayIso, language, loadJournalDayContext]);

  useEffect(() => {
    setDismissedMissedIds(new Set());
    setMissedBannerDismissed(false);
    setMissedReviewOpen(false);
  }, [vaultPath]);

  useEffect(() => {
    const onDictationInsert = (ev: Event) => {
      const detail = (
        ev as CustomEvent<{ text?: string; target?: string; handled?: boolean }>
      ).detail;
      const text = detail?.text?.trim();
      if (!text || detail?.target !== 'editor' || detail.handled || ev.defaultPrevented) {
        return;
      }
      const today = days.find((d) => d.isToday) ?? days[0];
      if (!today) return;
      detail.handled = true;
      ev.preventDefault();
      void captureToToday(text).catch((err) => {
        pushToast({
          id: `journal-dictation-err-${Date.now()}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
      });
    };
    window.addEventListener('brulion:dictation-insert', onDictationInsert);
    return () => window.removeEventListener('brulion:dictation-insert', onDictationInsert);
  }, [days, captureToToday, pushToast]);

  useEffect(() => {
    const onKey = (ev: globalThis.KeyboardEvent) => {
      if ((ev.ctrlKey || ev.metaKey) && !ev.shiftKey && !ev.altKey && ev.key.toLowerCase() === 'g') {
        ev.preventDefault();
        setJumpDate(todayIso ?? localTodayIso());
        setJumpText('');
        setJumpPreview({ iso: null, error: false });
        setJumpOpen(true);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [todayIso]);

  useEffect(() => {
    const trimmed = jumpText.trim();
    if (!trimmed) {
      setJumpPreview({ iso: null, error: false });
      return;
    }
    let cancelled = false;
    void parseNaturalDate(trimmed)
      .then((res) => {
        if (cancelled) return;
        if (res?.matched && res.isoDate) {
          setJumpPreview({ iso: res.isoDate, error: false });
          setJumpDate(res.isoDate);
        } else {
          setJumpPreview({ iso: null, error: true });
        }
      })
      .catch(() => {
        if (!cancelled) setJumpPreview({ iso: null, error: true });
      });
    return () => {
      cancelled = true;
    };
  }, [jumpText, parseNaturalDate]);

  const openJumpDialog = () => {
    setJumpDate(todayIso ?? localTodayIso());
    setJumpText('');
    setJumpPreview({ iso: null, error: false });
    setJumpOpen(true);
  };

  // The day opens as its page whether it has a note or not: the shell knows where a day's note
  // is (the journal's own file names, a note under another accepted name), and a day without
  // one is written by the first change there, never by going to it.
  const handleConfirmJump = async (targetIsoOverride?: string) => {
    const target = (targetIsoOverride ?? jumpPreview.iso ?? jumpDate).trim();
    if (!target || !/^\d{4}-\d{2}-\d{2}$/.test(target)) return;
    setJumpOpen(false);
    await openJournalDay(target, {
      title: t('navJournal'),
      target: { destination: 'journal' },
    });
  };

  const openLinkedTitle = (title: string, originHeading: string, originPageId: string) => {
    void followLink(title, {
      fromPageId: originPageId,
      origin: {
        title: originHeading,
        target: { destination: 'journal', pageId: originPageId },
        fromLink: true,
      },
    });
  };

  const openDayAsPage = (pageId: string) => {
    void openPage(pageId, {
      title: t('navJournal'),
      target: { destination: 'journal' },
    });
  };

  const handleTickClick = (tick: MarginTick) => {
    if (tick.kind === 'overdue') {
      void navigate({ destination: 'tasks' });
    } else if (tick.kind === 'reminder') {
      void navigate({ destination: 'calendar' });
    } else if (tick.kind === 'agent') {
      void navigate({ destination: 'agents', threadId: tick.targetId });
    }
  };

  const visibleMissed = (journalDayContext?.missedReminders ?? []).filter(
    (m) => !dismissedMissedIds.has(m.id),
  );
  const snoozeDurationLabel = formatMissedSnoozeDuration(snoozeMinutes, language);
  const daysWithNotesLabel = tp('daysWithNotes', totalDaysWithNotes);

  const canvasClass = [
    'note-canvas',
    'journal-stream',
    compact ? 'note-canvas--mobile' : '',
    focusMode ? 'note-canvas--focus' : '',
  ]
    .filter(Boolean)
    .join(' ');

  // The stream as in v0.38: the missed reminders, "N days with notes" with "Go to day…", then
  // every day newest first — its date (a "Today" / "Yesterday" badge, "Open as page") and its
  // blocks, a thin line between days. Nothing else stands between a date and its blocks: the
  // day's plan and tasks are in the side panel's "Day" tab, the weekly and monthly notes and
  // the quick capture in the command palette.
  return (
    <div
      ref={streamRef}
      className={canvasClass}
      data-testid="journal-view"
      data-focus-scope="journal"
      onClickCapture={(e) => {
        clickedImageRef.current = e.target instanceof HTMLImageElement ? e.target : null;
      }}
    >
      {!missedBannerDismissed && visibleMissed.length > 0 ? (
        <div
          className="jv-missed"
          role="status"
          aria-live="polite"
          data-severity={visibleMissed.some((m) => m.alarm) ? 'overdue' : 'missed'}
          data-testid="journal-missed-banner"
        >
          <div className="jv-missed__row">
            {visibleMissed.some((m) => m.alarm) ? (
              <AlarmClock size={15} aria-hidden="true" />
            ) : (
              <Bell size={15} aria-hidden="true" />
            )}
            <span className="jv-missed__text">
              {tp('journalMissed', visibleMissed.length)}
            </span>
            <button
              type="button"
              className="b-btn b-btn--ghost b-btn--sm"
              data-testid="journal-missed-review"
              aria-expanded={missedReviewOpen}
              onClick={() => setMissedReviewOpen((v) => !v)}
            >
              {t('journalMissedReview')}
            </button>
            <button
              type="button"
              className="rbv-icon-btn"
              data-testid="journal-missed-dismiss"
              aria-label={t('journalMissedDismiss')}
              onClick={() => {
                const ids = visibleMissed.map((m) => m.id);
                setMissedBannerDismissed(true);
                setDismissedMissedIds((prev) => {
                  const next = new Set(prev);
                  for (const id of ids) next.add(id);
                  return next;
                });
                void dismissMissedReminders({ ids });
              }}
            >
              <X size={14} aria-hidden="true" />
            </button>
          </div>
          {missedReviewOpen ? (
            <div className="jv-missed__list" data-testid="journal-missed-list">
              {visibleMissed.map((item) => {
                const itemLine = resolveMissedReminderLine(item);
                return (
                  <div
                    key={item.id}
                    className="jv-missed__item"
                    data-testid={`journal-missed-item-${item.id}`}
                  >
                    <div className="jv-missed__item-main">
                      {item.alarm ? (
                        <AlarmClock size={14} className="jv-missed__icon" aria-hidden="true" />
                      ) : (
                        <Bell size={14} className="jv-missed__icon" aria-hidden="true" />
                      )}
                      <span className="jv-missed__time">{item.when}</span>
                      <button
                        type="button"
                        className="jv-missed__item-title"
                        data-testid={`journal-missed-open-${item.id}`}
                        title={item.pageTitle}
                        onClick={() => {
                          void openPage(item.pageId, {
                            title: t('navJournal'),
                            target: { destination: 'journal' },
                            line: itemLine,
                          });
                        }}
                      >
                        {markdownToPreviewText(item.text)}
                      </button>
                    </div>
                    <div className="jv-missed__actions">
                      {item.taskId ? (
                        <button
                          type="button"
                          className="b-btn b-btn--ghost b-btn--sm jv-missed__action-btn jv-missed__action-btn--primary"
                          data-testid={`journal-missed-done-${item.id}`}
                          onClick={() => {
                            const targetTaskId = item.taskId;
                            if (!targetTaskId) return;
                            void (async () => {
                              try {
                                await toggleTask(targetTaskId, true);
                                setDismissedMissedIds((prev) => new Set(prev).add(item.id));
                              } catch (err) {
                                pushToast({
                                  id: `journal-missed-done-err-${Date.now()}`,
                                  message: normalizeRpcError(err).message,
                                  tone: 'danger',
                                });
                              }
                            })();
                          }}
                        >
                          <Check size={13} aria-hidden="true" />
                          <span>{t('journalMissedDone')}</span>
                        </button>
                      ) : null}
                      <button
                        type="button"
                        className="b-btn b-btn--ghost b-btn--sm jv-missed__action-btn"
                        data-testid={`journal-missed-snooze-${item.id}`}
                        onClick={() => {
                          void (async () => {
                            const ok = await snoozeReminder(item.pageId, itemLine, snoozeMinutes);
                            if (ok) {
                              setDismissedMissedIds((prev) => new Set(prev).add(item.id));
                            } else {
                              pushToast({
                                id: `journal-missed-snooze-err-${Date.now()}`,
                                message: t('journalMissedSnoozeFailed'),
                                tone: 'danger',
                              });
                            }
                          })();
                        }}
                      >
                        {t('journalMissedSnooze', { duration: snoozeDurationLabel })}
                      </button>
                      <button
                        type="button"
                        className="rbv-icon-btn jv-missed__item-dismiss"
                        data-testid={`journal-missed-dismiss-${item.id}`}
                        aria-label={t('journalMissedDismiss')}
                        onClick={() => {
                          setDismissedMissedIds((prev) => new Set(prev).add(item.id));
                          void dismissMissedReminders({ id: item.id });
                        }}
                      >
                        <X size={13} aria-hidden="true" />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          ) : null}
        </div>
      ) : null}

      <div className="journal-stream__meta" data-testid="journal-stream-meta">
        <span className="journal-stream__count">{daysWithNotesLabel}</span>
        <button
          type="button"
          className="journal-stream__jump"
          data-testid="journal-jump-btn"
          onClick={openJumpDialog}
        >
          <BrulionIcon name="calendar-days" size={14} />
          <span>{t('goToDay')}</span>
        </button>
      </div>

      {days.map((day) => {
        const { weekday, dateText } = splitDayHeading(day.heading);
        const isYesterday = !day.isToday && isYesterdayIso(day.date, todayIso);
        const relative = day.isToday
          ? t('todayLabel')
          : isYesterday
            ? t('yesterdayLabel')
            : '';
        const eyebrow = [relative, weekday].filter(Boolean).join(' · ');

        return (
          <section
            key={day.date}
            className={`journal-day${day.isToday ? ' journal-day--today' : ''}`}
            aria-label={day.heading}
            data-testid={day.isToday ? 'journal-day-today' : `journal-day-${day.date}`}
          >
            <div className="journal-day__head">
              {compact ? (
                <div className="journal-day__mobile-row">
                  <div className="journal-day__mobile-titles">
                    {eyebrow ? (
                      <div
                        className={`journal-day__eyebrow ${day.isToday ? 'journal-day__eyebrow--today' : ''}`.trim()}
                      >
                        {eyebrow}
                      </div>
                    ) : null}
                    <h1 className="day-heading">
                      <button
                        type="button"
                        className="day-heading__link"
                        onClick={() => openDayAsPage(day.pageId)}
                      >
                        {dateText}
                      </button>
                    </h1>
                  </div>
                  <button
                    type="button"
                    className="journal-day__open-btn"
                    aria-label={t('openAsPage')}
                    title={t('openAsPage')}
                    onClick={() => openDayAsPage(day.pageId)}
                  >
                    <BrulionIcon name="external-link" size={16} />
                  </button>
                </div>
              ) : (
                <div className="journal-day__title-row">
                  <h1 className="day-heading">
                    <button
                      type="button"
                      className="day-heading__link"
                      onClick={() => openDayAsPage(day.pageId)}
                    >
                      {day.heading}
                    </button>
                  </h1>
                  {relative ? (
                    <span
                      className={`journal-day__badge${day.isToday ? ' journal-day__badge--today' : ''}`}
                    >
                      {relative}
                    </span>
                  ) : null}
                  {editorSourceMode ? null : (
                    <Button
                      type="button"
                      variant="icon"
                      size="sm"
                      className="journal-day__open"
                      aria-label={t('editorInsertImageBtn')}
                      title={t('editorInsertImageBtn')}
                      data-testid={
                        day.isToday
                          ? 'journal-today-insert-image-btn'
                          : `journal-day-${day.date}-insert-image-btn`
                      }
                      icon={<ImagePlus size={14} />}
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={() => dayImageHandlesRef.current.get(day.pageId)?.openImagePicker()}
                    />
                  )}
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="journal-day__open"
                    icon={<BrulionIcon name="external-link" size={14} />}
                    onClick={() => openDayAsPage(day.pageId)}
                  >
                    {t('openAsPage')}
                  </Button>
                </div>
              )}
            </div>

            {editorSourceMode ? (
              <JournalDaySource
                pageId={day.pageId}
                heading={day.heading}
                revision={day.blocks.map((b) => `${b.id}:${b.text}`).join('\n')}
              />
            ) : (
              <BlockOutliner
                pageId={day.pageId}
                pageTitle={day.heading}
                blocks={day.blocks}
                richBlocks={dayRichBlocks[day.pageId] ?? null}
                onOpenLink={(title) => openLinkedTitle(title, day.heading, day.pageId)}
                onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                onOpenImage={(src, alt, imgVaultPath) =>
                  setLightbox(
                    collectLightboxGallery(
                      streamRef.current,
                      { src, alt, ...(imgVaultPath ? { vaultPath: imgVaultPath } : {}) },
                      clickedImageRef.current,
                    ),
                  )
                }
                resolveAssetUrl={resolveAssetUrl}
                onClickTick={handleTickClick}
                activateAppendRequest={day.isToday ? appendRequest : 0}
                onImageHandleChange={(handle) => {
                  if (handle) {
                    dayImageHandlesRef.current.set(day.pageId, handle);
                  } else {
                    dayImageHandlesRef.current.delete(day.pageId);
                  }
                }}
              />
            )}
          </section>
        );
      })}

      {lightbox ? (
        <ImageLightbox
          images={lightbox.images}
          initialIndex={lightbox.index}
          onClose={() => setLightbox(null)}
        />
      ) : null}

      <Modal
        open={jumpOpen}
        onClose={() => setJumpOpen(false)}
        ariaLabel={t('journalJumpTitle')}
      >
        <form
          className="jv-jump"
          data-testid="journal-jump-dialog"
          onSubmit={(e) => {
            e.preventDefault();
            void handleConfirmJump();
          }}
        >
          <h2 className="jv-jump__title">{t('journalJumpTitle')}</h2>

          <label className="jv-jump__field">
            <span className="voice-meta">{t('journalJumpDateLabel')}</span>
            <input
              type="date"
              className="b-field"
              // oxlint-disable-next-line jsx-a11y/no-autofocus -- the first control of a dialog the user has just opened: focus moves into it (WAI-ARIA APG dialog)
              autoFocus
              data-testid="journal-jump-date-input"
              value={jumpDate}
              onChange={(e) => {
                setJumpDate(e.target.value);
                setJumpText('');
                setJumpPreview({ iso: null, error: false });
              }}
            />
          </label>

          <div className="jv-jump__presets" data-testid="journal-jump-presets">
            {[
              { id: 'today', label: t('journalJumpToday'), iso: todayIso ?? jumpDate },
              {
                id: 'yesterday',
                label: t('journalJumpYesterday'),
                iso: shiftIsoDate(todayIso ?? jumpDate, -1),
              },
              {
                id: 'tomorrow',
                label: t('journalJumpTomorrow'),
                iso: shiftIsoDate(todayIso ?? jumpDate, 1),
              },
              {
                id: 'last-week',
                label: t('journalJumpLastWeek'),
                iso: shiftIsoDate(todayIso ?? jumpDate, -7),
              },
              {
                id: 'last-month',
                label: t('journalJumpLastMonth'),
                iso: shiftIsoMonths(todayIso ?? jumpDate, -1),
              },
              {
                id: 'year-ago',
                label: t('journalJumpYearAgo'),
                iso: shiftIsoYears(todayIso ?? jumpDate, -1),
              },
            ].map((sc) => (
              <button
                key={sc.id}
                type="button"
                className="b-chip b-chip--interactive"
                data-testid={`journal-jump-shortcut-${sc.id}`}
                onClick={() => {
                  setJumpDate(sc.iso);
                  setJumpPreview({ iso: sc.iso, error: false });
                }}
              >
                {sc.label}
              </button>
            ))}
          </div>

          <input
            type="text"
            className="b-field"
            data-testid="journal-jump-text-input"
            placeholder={t('journalJumpTextPlaceholder')}
            aria-label={t('journalJumpTextPlaceholder')}
            value={jumpText}
            onChange={(e) => setJumpText(e.target.value)}
          />

          {(jumpPreview.iso || jumpPreview.error) ? (
            <div
              className="jv-jump__preview"
              data-error={jumpPreview.error ? 'true' : 'false'}
              data-testid="journal-jump-preview"
            >
              {jumpPreview.error
                ? t('journalJumpInvalid')
                : t('journalJumpPreview', { date: jumpPreview.iso ?? '' })}
            </div>
          ) : null}

          <div className="jv-jump__foot">
            <Button
              type="button"
              variant="ghost"
              data-testid="journal-jump-cancel"
              onClick={() => setJumpOpen(false)}
            >
              {t('journalJumpCancel')}
            </Button>
            <Button
              type="submit"
              variant="primary"
              data-testid="journal-jump-go"
            >
              {t('journalJumpGo')}
            </Button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
