import { AlertCircle, X } from 'lucide-react';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent,
} from 'react';
import { Button, Kbd, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  diagLogEvent,
  isTauriRuntime,
  normalizeRpcError,
  RpcCallError,
  type BrulionClient,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { refuseLockedPage } from './androidShareSave';
import {
  addCaptureText,
  captureText,
  captureTitle,
  endCaptureDraft,
  hiddenCaptureDraftPages,
  openCaptureDraft,
  secretCaptureDraftPage,
  setCaptureText,
  setCaptureTitle,
  setEarlyCaptureText,
  settleCaptureDraft,
  showCaptureDrafts,
  startCaptureSave,
  storeEarlyCaptureText,
  watchCaptureDrafts,
  type CaptureDay,
} from './captureDraft';
import { useEncryptedTextOnScreen } from './encryptedTextOnScreen';
import { localTodayIso } from './localDay';
import { LockScreenOverlay } from './LockScreenOverlay';
import { UnsavedSourceQuestion } from './UnsavedSourceQuestion';
import { useAppLockActivity } from './useAppLockActivity';
import { useEncryptedNotesLock } from './useEncryptedNotesLock';
import {
  formatVoiceDuration,
  VoiceNoteStrip,
  type RecordedVoiceNote,
  type VoiceNoteStripHandle,
} from './VoiceNoteStrip';

export type CaptureTarget = 'journal' | 'page' | 'task';

const CAPTURE_TARGET_KEY = 'brulion.quickCapture.target.v1';

function readStoredTarget(): CaptureTarget {
  try {
    const raw = localStorage.getItem(CAPTURE_TARGET_KEY);
    if (raw === 'journal' || raw === 'page' || raw === 'task') return raw;
  } catch {
    // ignore
  }
  return 'journal';
}

/** "pon., 14 gru, 18:00": the day and the time a captured line was given, in the UI's language. */
function formatCapturedWhen(date: string, time: string, language: string): string {
  const [year, month, day] = date.split('-').map(Number);
  if (!year || !month || !day) return time ? `${date} ${time}` : date;
  // A local date: a reminder's day is wall-clock time and never goes through UTC.
  const label = new Intl.DateTimeFormat(
    language === 'pl' ? 'pl-PL' : language === 'de' ? 'de-DE' : 'en-GB',
    { weekday: 'short', day: 'numeric', month: 'short' },
  ).format(new Date(year, month - 1, day));
  return time ? `${label}, ${time}` : label;
}

function isMacOs(): boolean {
  return typeof navigator !== 'undefined' && /mac/i.test(navigator.platform || navigator.userAgent);
}

/**
 * The capture window hides instead of closing: made again it would load the page and the
 * notebook anew, and what the user types in that time is lost — kept, it shows at once.
 */
async function closeOrHideWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().hide();
  } catch {
    window.close();
  }
}

/** The draft stays in memory, or out of sight, then: the window goes on as if nothing were known. */
function logUnknownToday(what: string, err: unknown): void {
  const reason = normalizeRpcError(err).message;
  void diagLogEvent('app', 'warning', `quick capture: whether today's page ${what} is unknown: ${reason}`);
}

/** The day is over since the days were read: what is known of today is of yesterday. */
function isDayOver(): boolean {
  const { journalReadOn } = useAppStore.getState();
  return journalReadOn !== '' && journalReadOn !== localTodayIso();
}

let isReadingDays = false;

function readDaysAgain(): void {
  const { ready, lockStatus, refreshCoreData } = useAppStore.getState();
  if (!ready || lockStatus.locked || isReadingDays) return;
  isReadingDays = true;
  void refreshCoreData()
    .catch((err: unknown) => logUnknownToday('is another', err))
    .finally(() => (isReadingDays = false));
}

/** Whether these encrypted pages are unlocked now; one that is brings its hidden draft back. */
function useOpenPages(vaultPath: string, asked: string): ReadonlySet<string> {
  const client = useAppStore((s) => s.client);
  // Any answer about the keys is a reason to ask about these.
  const keys = useAppStore(
    ({ encryptionLockRevision, lockStatus: l }) =>
      `${encryptionLockRevision} ${l.locked} ${l.keyringCount} ${l.encryptedNotesOpen}`,
  );
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());

  useEffect(() => {
    setOpen(new Set());
    if (!client || !asked) return;
    let isCurrent = true;
    const ask = async (pageId: string) => {
      try {
        const { isUnlocked } = await client.call('encryption.status', { pageId });
        if (!isCurrent) return;
        setOpen((now) => {
          const next = new Set(now);
          if (isUnlocked) next.add(pageId);
          else next.delete(pageId);
          return next;
        });
        if (isUnlocked) showCaptureDrafts({ vaultPath, pageId });
      } catch (err) {
        logUnknownToday('is open', err);
      }
    };
    const askAll = () => asked.split('\u0000').forEach((pageId) => void ask(pageId));
    askAll();
    // (The window of its own is hidden, not closed, and another one unlocks the page.)
    window.addEventListener('focus', askAll);
    return () => {
      isCurrent = false;
      window.removeEventListener('focus', askAll);
    };
  }, [client, vaultPath, asked, keys]);

  return open;
}

interface CapturePresence {
  isInUse: boolean;
  use: () => void;
  leave: () => void;
}

/**
 * Whether the user is in this window with the capture. Its own window is hidden, never closed, by
 * its button (`leave`) or by the system, which takes the focus: from then on it only follows what
 * happens until it is shown again, or the user does something in it (`use`).
 */
function useCaptureIsInUse(): CapturePresence {
  const [isInUse, setIsInUse] = useState(true);
  const use = useCallback(() => setIsInUse(true), []);
  const leave = useCallback(() => setIsInUse(false), []);
  useEffect(() => {
    window.addEventListener('focus', use);
    window.addEventListener('blur', leave);
    return () => {
      window.removeEventListener('focus', use);
      window.removeEventListener('blur', leave);
    };
  }, [use, leave]);
  return { isInUse, use, leave };
}

/** Whose draft the capture shows, and what is known of today there. */
function useNotebookOfCapture() {
  const vaultPath = useAppStore((s) => s.vaultPath);
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const previousVaultPath = useAppStore((s) => s.previousVaultPath);
  const ready = useAppStore((s) => s.ready);
  const todayPage = useAppStore((s) => s.journalDays.find((day) => day.isToday)?.pageId ?? null);
  const isEncrypted = useAppStore((s) => s.journalDays.some((d) => d.isToday && d.encrypted));
  // The documentation takes no capture: what is typed there is for the notebook the user comes back
  // to (without one, for the next that is opened), whose days are not known here.
  // (A window that follows another notebook does not know yet whether that is the documentation.)
  if (!ready) return { vaultPath: '', todayPage: null, encryptedPage: null };
  if (isDocsVault) return { vaultPath: previousVaultPath ?? '', todayPage: null, encryptedPage: null };
  return { vaultPath, todayPage, encryptedPage: isEncrypted ? todayPage : null };
}

/** The text of the capture: the draft of the notebook that is open, kept by `captureDraft.ts`. */
function useCaptureDraft(target: CaptureTarget, isInUse: boolean) {
  const { vaultPath, todayPage, encryptedPage } = useNotebookOfCapture();
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const readOn = useAppStore((s) => s.journalReadOn);
  const read = <T,>(ask: (vaultPath: string) => T) => () => ask(vaultPath);
  const text = useSyncExternalStore(watchCaptureDrafts, read(captureText));
  const secretPage = useSyncExternalStore(watchCaptureDrafts, read(secretCaptureDraftPage));
  const hiddenPages = useSyncExternalStore(watchCaptureDrafts, read(hiddenCaptureDraftPages));

  const pages = [...new Set([encryptedPage, ...hiddenPages.split('\u0000')])].filter(Boolean);
  const openPages = useOpenPages(vaultPath, isDocsVault ? '' : pages.join('\u0000'));
  const isOpen = encryptedPage !== null && openPages.has(encryptedPage);
  const isKnown = todayPage !== null;
  const isForNewPage = target === 'page';
  const dayRef = useRef<CaptureDay>({ isKnown, encryptedPage, isOpen, isForNewPage });
  dayRef.current = { isKnown, encryptedPage, isOpen, isForNewPage };
  // What is typed after midnight is for a day of which nothing is known until the days are read.
  const dayNow = useCallback((): CaptureDay => {
    if (!isDayOver()) return dayRef.current;
    readDaysAgain();
    return { ...dayRef.current, isKnown: false, encryptedPage: null, isOpen: false };
  }, []);

  useEffect(
    () => settleCaptureDraft(vaultPath, dayNow(), isInUse),
    [vaultPath, isKnown, encryptedPage, isOpen, isForNewPage, isInUse, readOn, dayNow],
  );

  // Typing it is a use of the page: its time is not over under the hands.
  useEncryptedTextOnScreen(secretPage ? [secretPage] : []);

  const setText = useCallback(
    (next: string) => setCaptureText(vaultPath, next, dayNow()),
    [vaultPath, dayNow],
  );
  return { vaultPath, text, setText, dayNow };
}

/** The beginning of `text` with `count` lines that are not empty. */
function linesOf(text: string, count: number): string {
  const lines = text.split('\n');
  let end = 0;
  for (let left = count; left > 0 && end < lines.length; end += 1) if (lines[end]!.trim()) left -= 1;
  return lines.slice(0, end).join('\n');
}

export interface QuickCaptureBodyProps {
  host: 'window' | 'modal';
  initialText?: string;
  compact?: boolean;
  onClose?: () => void;
  /** Of a window that is there before the notebook, and so before this. */
  presence?: CapturePresence;
}

export function QuickCaptureBody({
  host,
  presence,
  initialText = '',
  compact = false,
  onClose,
}: QuickCaptureBodyProps) {
  const { t, language } = useI18n();
  const client = useAppStore((s) => s.client);
  const quickCapture = useAppStore((s) => s.quickCapture);
  const createNewPage = useAppStore((s) => s.createNewPage);
  const savePageContent = useAppStore((s) => s.savePageContent);
  const addTask = useAppStore((s) => s.addTask);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const pushToast = useAppStore((s) => s.pushToast);
  const isLocked = useAppStore((s) => s.lockStatus.locked);

  const vaultPath = useAppStore((s) => s.vaultPath);
  const ownPresence = useCaptureIsInUse();
  const { isInUse, use, leave } = presence ?? ownPresence;
  const [target, setTarget] = useState<CaptureTarget>(readStoredTarget);
  const { vaultPath: draftVault, text, setText: setDraft, dayNow } = useCaptureDraft(target, isInUse);
  const readTitle = useCallback(() => captureTitle(draftVault), [draftVault]);
  const title = useSyncExternalStore(watchCaptureDrafts, readTitle);
  const setTitle = useCallback(
    (next: string) => {
      use();
      setCaptureTitle(draftVault, next);
    },
    [draftVault, use],
  );
  const setText = useCallback(
    (next: string) => {
      use();
      setDraft(next);
    },
    [setDraft, use],
  );
  const chooseTarget = useCallback(
    (next: CaptureTarget) => {
      use();
      setTarget(next);
    },
    [use],
  );
  const [draftRestored, setDraftRestored] = useState(false);
  const [voiceNote, setVoiceNote] = useState<RecordedVoiceNote | null>(null);
  const [isRecording, setIsRecording] = useState(false);
  const [discardConfirm, setDiscardConfirm] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);

  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const voiceRef = useRef<VoiceNoteStripHandle | null>(null);

  useLayoutEffect(() => {
    setDraftRestored(openCaptureDraft(draftVault));
  }, [draftVault]);
  const ready = useAppStore((s) => s.ready);
  useLayoutEffect(() => setSaveError(null), [vaultPath]);
  useLayoutEffect(() => {
    const notOpen = t('captureNotebookNotOpen');
    if (ready) setSaveError((now) => (now === notOpen ? null : now));
  }, [ready, t]);

  // A text that was handed over goes after the draft that is there.
  const givenRef = useRef('');
  useLayoutEffect(() => {
    if (initialText === givenRef.current) return;
    givenRef.current = initialText;
    if (initialText.trim()) {
      addCaptureText(draftVault, initialText, dayNow());
    }
  }, [initialText, dayNow, draftVault]);

  // Nothing tells this window that a day is over: it asks when the user comes to it.
  useEffect(() => {
    const onFocus = () => {
      if (isDayOver()) readDaysAgain();
    };
    onFocus();
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem(CAPTURE_TARGET_KEY, target);
    } catch {
      // ignore
    }
  }, [target]);

  useEffect(() => {
    // (The lock holds the focus; it is given back here once the app is open.)
    if (isLocked) return;
    const focusArea = () => {
      textareaRef.current?.focus();
    };
    // The first focus puts the caret after the text: what was typed while the window loaded
    // goes on where it ended.
    const raf = requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    });
    if (host === 'window') {
      window.addEventListener('focus', focusArea);
    }
    return () => {
      cancelAnimationFrame(raf);
      if (host === 'window') {
        window.removeEventListener('focus', focusArea);
      }
    };
  }, [host, isLocked]);

  const finishClose = useCallback(() => {
    setDiscardConfirm(false);
    if (host === 'window') {
      leave();
      void closeOrHideWindow();
    } else {
      onClose?.();
    }
  }, [host, leave, onClose]);

  const handleRequestCancel = useCallback(() => {
    if (voiceRef.current?.isRecording()) {
      void voiceRef.current.stopIfRecording();
      return;
    }
    if (voiceNote && !discardConfirm) {
      setDiscardConfirm(true);
      return;
    }
    finishClose();
  }, [discardConfirm, finishClose, voiceNote]);

  const insertHintToken = (token: string) => {
    const el = textareaRef.current;
    const prefix = text.length > 0 && !/\s$/.test(text) ? ' ' : '';
    const insertion = `${prefix}${token} `;
    if (el && typeof el.selectionStart === 'number') {
      const start = el.selectionStart;
      const end = el.selectionEnd ?? start;
      const next = `${text.slice(0, start)}${insertion}${text.slice(end)}`;
      setText(next);
      requestAnimationFrame(() => {
        el.focus();
        const pos = start + insertion.length;
        el.setSelectionRange(pos, pos);
      });
    } else {
      setText(`${text}${insertion}`);
    }
  };

  // Saved already, by a try whose text was refused after it.
  const savedVoiceRef = useRef<{
    note: RecordedVoiceNote;
    embed: string;
    vaultPath: string;
  } | null>(null);
  /** The link of the recording: for a day it is named to no page, and goes in with the text. */
  const saveVoiceNote = async (note: RecordedVoiceNote, pageId?: string): Promise<string> => {
    const { encryptedPage } = dayNow();
    if (target !== 'page' && encryptedPage && client) {
      const page = encryptedPage.replace(/^.*\//, '').replace(/\.[^.]+$/, '');
      await refuseLockedPage(client, encryptedPage, page, {
        lockedMessage: (locked) => t('androidSharePageLocked', { page: locked }),
      });
    }
    const saved = savedVoiceRef.current;
    if (saved?.note !== note || saved.vaultPath !== vaultPath) {
      const { embedMarkdown } = await (client as BrulionClient).call('page.saveAttachment', {
        filename: note.filename,
        base64Data: note.base64Data,
        ...(pageId ? { pageId } : {}),
      });
      savedVoiceRef.current = { note, embed: embedMarkdown, vaultPath };
      return embedMarkdown;
    }
    return saved.embed;
  };

  const todayFormatted = new Intl.DateTimeFormat(
    language === 'pl' ? 'pl-PL' : language === 'de' ? 'de-DE' : 'en-GB',
    { weekday: 'short', day: 'numeric', month: 'short' },
  ).format(new Date());

  const resolvedPageTitle =
    title.trim() || text.trim().split('\n')[0]?.replace(/^#+\s*/, '').trim() || t('untitledPage');

  const destinationLabel = (() => {
    let base: string;
    if (target === 'journal') {
      base = t('captureDestJournal', { date: todayFormatted });
    } else if (target === 'page') {
      base = t('captureDestPage', { title: resolvedPageTitle });
    } else {
      base = t('captureDestTask');
    }
    if (voiceNote) {
      return `${base} ${t('captureDestVoice', { duration: formatVoiceDuration(voiceNote.durationSec) })}`;
    }
    return base;
  })();

  const handleSave = useCallback(async () => {
    if (saving) return;
    const { ready: isRead, error, vaultPath: opening, bootstrap } = useAppStore.getState();
    if (!isRead) {
      // (Before the notebook is read it is not known where the text would go.)
      setSaveError(t('captureNotebookNotOpen'));
      if (error && opening) void bootstrap();
      return;
    }
    let recorded = voiceNote;
    if (voiceRef.current?.isRecording()) {
      recorded = await voiceRef.current.stopIfRecording();
      // (A refused save leaves it.)
      setVoiceNote(recorded);
    }
    const trimmed = text.trim();
    if (!trimmed && !recorded) return;

    if (useAppStore.getState().isDocsVault) {
      setSaveError(t('captureNotInDocs'));
      return;
    }

    setSaving(true);
    setSaveError(null);
    const save = startCaptureSave();
    let addedLines = 0;
    // All of it goes into one notebook: another may be opened between two calls.
    const checkNotebook = () => {
      if (useAppStore.getState().vaultPath !== vaultPath) {
        throw new RpcCallError(t('captureNotebookChanged'), 'other_vault');
      }
    };
    try {
      checkNotebook();
      let createdPageId: string | null = null;
      let createdPageTitle: string | null = null;
      // What a line of the journal became when a date was written into it (docs/SYNTAX.md §8).
      let understood: string | null = null;
      if (target === 'journal') {
        let body = trimmed;
        if (recorded) {
          const embed = await saveVoiceNote(recorded);
          body = body ? `${body}\n${embed}` : embed;
          checkNotebook();
        }
        const captured = await quickCapture(body);
        if (captured && (captured.kind === 'reminder' || captured.kind === 'due')) {
          understood = t(
            captured.kind === 'reminder' ? 'captureSavedReminderToast' : 'captureSavedDueToast',
            { when: formatCapturedWhen(captured.date, captured.time, language) },
          );
        }
      } else if (target === 'page') {
        const page = await createNewPage(resolvedPageTitle);
        if (page) {
          createdPageId = page.id;
          createdPageTitle = page.title;
          let body = trimmed;
          checkNotebook();
          if (recorded) {
            const embed = await saveVoiceNote(recorded, page.id);
            body = body ? `${body}\n\n${embed}` : embed;
            checkNotebook();
          }
          if (body) {
            await savePageContent(page.id, body, page.title);
          }
        }
      } else {
        const lines = trimmed
          .split('\n')
          .map((l) => l.trim())
          .filter(Boolean);
        const taskLines = lines.length > 0 ? lines : [recorded?.filename ?? 'Voice note'];
        let voiceEmbed = '';
        if (recorded) {
          voiceEmbed = await saveVoiceNote(recorded);
        }
        for (let i = 0; i < taskLines.length; i++) {
          const line = taskLines[i]!;
          const withVoice = i === 0 && voiceEmbed ? `${line}\n  ${voiceEmbed}` : line;
          checkNotebook();
          await addTask(withVoice);
          addedLines = i + 1;
        }
      }

      endCaptureDraft(draftVault, text, save);
      setCaptureTitle(draftVault, '');
      setVoiceNote(null);
      setDraftRestored(false);

      const savedDestination =
        target === 'page' && createdPageTitle
          ? t('captureDestPage', { title: createdPageTitle }) +
            (recorded
              ? ` ${t('captureDestVoice', { duration: formatVoiceDuration(recorded.durationSec) })}`
              : '')
          : destinationLabel;

      pushToast({
        id: `capture-saved-${Date.now()}`,
        message:
          understood ??
          t('captureSavedToast', { destination: savedDestination.replace(/^→\s*/, '') }),
        tone: 'success',
        actionLabel: t('captureSavedOpen'),
        onAction: () => {
          if (createdPageId) {
            void openPage(createdPageId);
          } else if (target === 'task') {
            void navigate({ destination: 'tasks' });
          } else {
            void navigate({ destination: 'journal' });
          }
        },
      });
      finishClose();
    } catch (err) {
      const { code } = normalizeRpcError(err);
      if (addedLines > 0) {
        // (Another try is for the tasks that are not added yet.)
        endCaptureDraft(draftVault, linesOf(text, addedLines), save);
        setVoiceNote(null);
      }
      // Today's page is another than this window knows (made ahead for the new day, encrypted on
      // another device): once it knows, the text is off the disk.
      if (code === 'note_locked' || code === 'note_encrypted') readDaysAgain();
      setSaveError(
        code === 'other_vault'
          ? t('captureNotebookChanged')
          : err instanceof Error
            ? err.message
            : t('captureSaveError'),
      );
    } finally {
      setSaving(false);
    }
  }, [
    addTask,
    quickCapture,
    createNewPage,
    destinationLabel,
    draftVault,
    finishClose,
    language,
    navigate,
    openPage,
    pushToast,
    resolvedPageTitle,
    savePageContent,
    saving,
    t,
    target,
    text,
    vaultPath,
    voiceNote,
  ]);

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.nativeEvent.isComposing) return;
    const mod = event.ctrlKey || event.metaKey;
    if (mod && event.key === 'Enter') {
      event.preventDefault();
      void handleSave();
      return;
    }
    if (mod && event.shiftKey && event.key.toLowerCase() === 'r') {
      event.preventDefault();
      voiceRef.current?.toggleRecording();
      return;
    }
    if (event.altKey && event.key === '1') {
      event.preventDefault();
      chooseTarget('journal');
      return;
    }
    if (event.altKey && event.key === '2') {
      event.preventDefault();
      chooseTarget('page');
      return;
    }
    if (event.altKey && event.key === '3') {
      event.preventDefault();
      chooseTarget('task');
      return;
    }
    if (event.key === 'Escape' && host === 'window') {
      event.preventDefault();
      handleRequestCancel();
    }
  };

  const placeholder =
    target === 'journal'
      ? t('capturePlaceholderJournal')
      : target === 'page'
        ? t('capturePlaceholderPage')
        : t('capturePlaceholderTask');

  const canSave = (text.trim().length > 0 || voiceNote !== null || isRecording) && !saving;
  const modKeyLabel = isMacOs() ? '⌘' : 'Ctrl';
  const targetControl = (
    <SegmentedControl<CaptureTarget>
      role="radiogroup"
      ariaLabel={t('captureTargetAria')}
      testIdPrefix="capture-target"
      block={compact}
      value={target}
      onChange={chooseTarget}
      options={[
        { value: 'journal', label: t('captureTargetJournal') },
        { value: 'page', label: t('captureTargetPage') },
        { value: 'task', label: t('captureTargetTask') },
      ]}
    />
  );

  return (
    // oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
    <div
      className="capture"
      role={host === 'window' ? 'region' : undefined}
      aria-label={host === 'window' ? t('captureTitle') : undefined}
      data-testid="quick-capture"
      data-host={host}
      onKeyDown={handleKeyDown}
    >
      <header
        className="capture__head"
        data-tauri-drag-region={host === 'window' ? '' : undefined}
        style={
          compact
            ? {
                flexWrap: 'wrap',
                rowGap: 'var(--brulion-space-2)',
                paddingBlock: 'var(--brulion-space-2)',
              }
            : undefined
        }
      >
        <span className="capture__title">{t('captureTitle')}</span>
        {targetControl}
        <Button
          type="button"
          variant="icon"
          size="sm"
          aria-label={t('close')}
          title={t('close')}
          icon={<X size={16} />}
          onClick={handleRequestCancel}
        />
      </header>

      <div className="capture__body">
        {draftRestored ? (
          <div className="capture__draft-bar" data-testid="capture-draft-restored">
            <span>{t('captureDraftRestored')}</span>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => {
                endCaptureDraft(draftVault, text);
                setCaptureTitle(draftVault, '');
                setDraftRestored(false);
              }}
            >
              {t('captureDraftClear')}
            </Button>
          </div>
        ) : null}

        {target === 'page' ? (
          <input
            type="text"
            className="b-field"
            placeholder={t('captureTitlePlaceholder')}
            aria-label={t('captureTitlePlaceholder')}
            data-testid="capture-title-input"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                e.preventDefault();
                textareaRef.current?.focus();
              }
            }}
          />
        ) : null}

        <textarea
          ref={textareaRef}
          className="capture__text"
          placeholder={placeholder}
          aria-label={placeholder}
          aria-describedby="capture-hint"
          data-testid="capture-textarea"
          value={text}
          onChange={(e) => setText(e.target.value)}
        />

        <div id="capture-hint" className="capture__hint" data-testid="capture-hint">
          <span>{t('captureHintLabel')}</span>
          <button
            type="button"
            className="capture__hint-sample"
            aria-label={t('captureHintInsertAria', { sample: t('captureHintTag') })}
            data-testid="capture-hint-tag"
            onClick={() => insertHintToken(t('captureHintTag'))}
          >
            {t('captureHintTag')}
          </button>
          {/* A date in the words of the text makes the line a task: only today's journal reads
              them (a new page keeps its text, a task of the list gets today). */}
          {target === 'journal' ? (
            <>
              <button
                type="button"
                className="capture__hint-sample"
                aria-label={t('captureHintInsertAria', { sample: t('captureHintDate') })}
                data-testid="capture-hint-date"
                onClick={() => insertHintToken(t('captureHintDate'))}
              >
                {t('captureHintDate')}
              </button>
              <button
                type="button"
                className="capture__hint-sample"
                aria-label={t('captureHintInsertAria', { sample: t('captureHintTime') })}
                data-testid="capture-hint-time"
                onClick={() => insertHintToken(t('captureHintTime'))}
              >
                {t('captureHintTime')}
              </button>
            </>
          ) : null}
        </div>

        <VoiceNoteStrip
          ref={voiceRef}
          recording={voiceNote}
          onChange={setVoiceNote}
          onRecordingStateChange={setIsRecording}
        />

        {saveError ? (
          <div className="capture__error" role="alert" data-testid="capture-error">
            <AlertCircle size={14} aria-hidden="true" />
            <span>{saveError}</span>
            <Button type="button" variant="ghost" size="sm" onClick={() => void handleSave()}>
              {t('retry')}
            </Button>
          </div>
        ) : null}
      </div>

      <footer className="capture__foot">
        {discardConfirm ? (
          <div
            className="capture__destination"
            style={{ display: 'flex', alignItems: 'center', gap: 'var(--brulion-space-2)' }}
            data-testid="capture-discard-confirm"
          >
            <span>{t('captureDiscardRecording')}</span>
            <Button
              type="button"
              variant="danger"
              size="sm"
              onClick={() => {
                voiceRef.current?.clearRecording();
                setDiscardConfirm(false);
                finishClose();
              }}
            >
              {t('captureDiscard')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setDiscardConfirm(false)}
            >
              {t('captureKeep')}
            </Button>
          </div>
        ) : (
          <>
            <span className="capture__destination" role="status" data-testid="capture-destination">
              {destinationLabel}
            </span>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="capture-cancel-btn"
              onClick={handleRequestCancel}
            >
              <span>{t('cancel')}</span>
              {!compact ? <Kbd>Esc</Kbd> : null}
            </Button>
            <Button
              type="button"
              variant="primary"
              size="sm"
              disabled={!canSave}
              loading={saving}
              data-testid="capture-save-btn"
              onClick={() => void handleSave()}
            >
              <span>{t('captureSave')}</span>
              {!compact ? (
                <>
                  <Kbd>{modKeyLabel}</Kbd>
                  <Kbd>↵</Kbd>
                </>
              ) : null}
            </Button>
          </>
        )}
      </footer>
    </div>
  );
}

export function QuickCaptureModal({ compact = false }: { compact?: boolean }) {
  const { t } = useI18n();
  const open = useAppStore((s) => s.quickCaptureOpen);
  const initialText = useAppStore((s) => s.quickCaptureInitialText);
  const closeQuickCapture = useAppStore((s) => s.closeQuickCapture);

  return (
    <Modal
      open={open}
      onClose={closeQuickCapture}
      ariaLabel={t('captureTitle')}
      className="b-modal--capture"
    >
      <QuickCaptureBody
        host="modal"
        initialText={initialText}
        compact={compact}
        onClose={closeQuickCapture}
      />
    </Modal>
  );
}

export function QuickCaptureWindow({
  initialText = '',
  startsLocked = false,
}: {
  initialText?: string;
  /** The shell made the window behind the lock (`open_quick_capture_window`). */
  startsLocked?: boolean;
}) {
  const ready = useAppStore((s) => s.ready);
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  // A text handed to the window while it was open (a capture link, the tray).
  const handedText = useAppStore((s) => s.quickCaptureInitialText);
  const { t } = useI18n();
  // What is typed while the notebook loads — the window opens with the keyboard's shortcut, and
  // a quick hand types at once — is kept and becomes the capture's text. An app that turns out to
  // be locked can take it only later, maybe in another run.
  const [earlyText, setEarlyText] = useState('');
  // Behind the lock a quick hand types the PIN, which belongs in no text: no field takes it
  // before the lock screen's own is there.
  const awaitsLockRef = useRef(startsLocked);
  if (isLocked) awaitsLockRef.current = false;
  // The window starts again with another notebook, and what is typed into it stays.
  const hasStartedRef = useRef(false);
  if (ready) hasStartedRef.current = true;
  const presence = useCaptureIsInUse();
  useAppLockActivity(true);
  useEncryptedNotesLock();

  const given = handedText.trim() ? handedText : initialText;
  const isEarly = !ready && !hasStartedRef.current;
  // (The text that was handed over goes before what was typed after it, once.)
  const givenWithEarlyRef = useRef('');
  useLayoutEffect(() => {
    if (!isEarly) return;
    const isTyped = earlyText.trim() !== '';
    givenWithEarlyRef.current = isTyped ? given : '';
    setEarlyCaptureText(isTyped ? [given, earlyText].filter((part) => part.trim()).join(' ') : '');
  }, [isEarly, given, earlyText]);

  // The text typed before the window knows what today's page is stays in memory; it is stored for
  // another run once the shell says, also a locked one, that the page is no encrypted one.
  const client = useAppStore((s) => s.client);
  const waitsForUnlock = isEarly && isLocked;
  useEffect(() => {
    if (!client || !waitsForUnlock) return;
    let isCurrent = true;
    void client.call('app.bootstrap', {}).then(
      (boot) => {
        // (The documentation takes no capture, and its today is not the user's.)
        if (isCurrent && boot.vaultPath && !boot.isDocsVault && !boot.todayEncrypted) {
          storeEarlyCaptureText(boot.vaultPath);
        }
      },
      (err: unknown) => logUnknownToday('is encrypted', err),
    );
    return () => {
      isCurrent = false;
    };
  }, [client, waitsForUnlock]);

  return (
    <div
      className="window-root window-root--quick-capture"
      data-testid="window-root"
      data-window="quick-capture"
    >
      {ready || hasStartedRef.current ? (
        <QuickCaptureBody
          host="window"
          presence={presence}
          initialText={given === givenWithEarlyRef.current ? '' : given}
        />
      ) : isLocked || awaitsLockRef.current ? (
        <div className="shell-lazy-fallback">
          <Spinner size={20} label={t('loading')} />
        </div>
      ) : (
        <div className="capture capture--loading">
          <textarea
            className="capture__text"
            data-testid="capture-early-textarea"
            aria-label={t('captureTitle')}
            placeholder={t('loading')}
            // oxlint-disable-next-line jsx-a11y/no-autofocus -- the first control of a dialog the user has just opened: focus moves into it (WAI-ARIA APG dialog)
            autoFocus
            value={earlyText}
            onChange={(e) => setEarlyText(e.target.value)}
          />
        </div>
      )}
      {/* (Its draft can be in no file: a quit asks about it.) */}
      <UnsavedSourceQuestion />
      {isLocked ? <LockScreenOverlay /> : null}
    </div>
  );
}
