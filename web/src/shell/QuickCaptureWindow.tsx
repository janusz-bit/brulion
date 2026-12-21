import { AlertCircle, X } from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Button, Kbd, Modal, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime, type BrulionClient } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  formatVoiceDuration,
  VoiceNoteStrip,
  type RecordedVoiceNote,
  type VoiceNoteStripHandle,
} from './VoiceNoteStrip';

/** Today's local calendar day as `YYYY-MM-DD` (the journal's day, never the UTC one). */
function localTodayIso(now: Date = new Date()): string {
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
}

export type CaptureTarget = 'journal' | 'page' | 'task';

const CAPTURE_TARGET_KEY = 'brulion.quickCapture.target.v1';
const CAPTURE_DRAFT_KEY = 'brulion.quickCapture.draft.v1';

function readStoredTarget(): CaptureTarget {
  try {
    const raw = localStorage.getItem(CAPTURE_TARGET_KEY);
    if (raw === 'journal' || raw === 'page' || raw === 'task') return raw;
  } catch {
    // ignore
  }
  return 'journal';
}

function readStoredDraft(): string {
  try {
    return localStorage.getItem(CAPTURE_DRAFT_KEY) ?? '';
  } catch {
    return '';
  }
}

function saveStoredDraft(text: string): void {
  try {
    if (text.trim()) {
      localStorage.setItem(CAPTURE_DRAFT_KEY, text);
    } else {
      localStorage.removeItem(CAPTURE_DRAFT_KEY);
    }
  } catch {
    // ignore
  }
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

export interface QuickCaptureBodyProps {
  host: 'window' | 'modal';
  initialText?: string;
  compact?: boolean;
  onClose?: () => void;
}

export function QuickCaptureBody({
  host,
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

  const [target, setTarget] = useState<CaptureTarget>(readStoredTarget);
  const [title, setTitle] = useState('');
  const [text, setText] = useState(() => {
    if (initialText.trim()) return initialText;
    return readStoredDraft();
  });
  const [draftRestored, setDraftRestored] = useState(
    () => !initialText.trim() && readStoredDraft().trim().length > 0,
  );
  const [voiceNote, setVoiceNote] = useState<RecordedVoiceNote | null>(null);
  const [isRecording, setIsRecording] = useState(false);
  const [discardConfirm, setDiscardConfirm] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);

  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const voiceRef = useRef<VoiceNoteStripHandle | null>(null);

  useEffect(() => {
    if (initialText.trim()) {
      setText(initialText);
      setDraftRestored(false);
    }
  }, [initialText]);

  useEffect(() => {
    try {
      localStorage.setItem(CAPTURE_TARGET_KEY, target);
    } catch {
      // ignore
    }
  }, [target]);

  useEffect(() => {
    saveStoredDraft(text);
  }, [text]);

  useEffect(() => {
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
  }, [host]);

  const finishClose = useCallback(() => {
    setDiscardConfirm(false);
    if (host === 'window') {
      void closeOrHideWindow();
    } else {
      onClose?.();
    }
  }, [host, onClose]);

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
      setText((prev) => `${prev}${insertion}`);
    }
  };

  const uploadVoiceAttachment = async (
    note: RecordedVoiceNote,
    pageId: string,
  ): Promise<string | null> => {
    if (!client) return null;
    try {
      const res = await (client as BrulionClient).call('page.saveAttachment', {
        filename: note.filename,
        base64Data: note.base64Data,
        pageId,
      });
      return res.embedMarkdown;
    } catch {
      return `![[${note.filename}]]`;
    }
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
    let recorded = voiceNote;
    if (voiceRef.current?.isRecording()) {
      recorded = await voiceRef.current.stopIfRecording();
    }
    const trimmed = text.trim();
    if (!trimmed && !recorded) return;

    setSaving(true);
    setSaveError(null);
    try {
      let createdPageId: string | null = null;
      let createdPageTitle: string | null = null;
      // What a line of the journal became when a date was written into it (docs/SYNTAX.md §8).
      let understood: string | null = null;
      if (target === 'journal') {
        let body = trimmed;
        if (recorded) {
          const embed = await uploadVoiceAttachment(
            recorded,
            `journal/${localTodayIso()}`,
          );
          if (embed) body = body ? `${body}\n${embed}` : embed;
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
          if (recorded) {
            const embed = await uploadVoiceAttachment(recorded, page.id);
            if (embed) body = body ? `${body}\n\n${embed}` : embed;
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
          voiceEmbed =
            (await uploadVoiceAttachment(
              recorded,
              `journal/${localTodayIso()}`,
            )) ?? '';
        }
        for (let i = 0; i < taskLines.length; i++) {
          const line = taskLines[i]!;
          const withVoice = i === 0 && voiceEmbed ? `${line}\n  ${voiceEmbed}` : line;
          await addTask(withVoice);
        }
      }

      saveStoredDraft('');
      setText('');
      setTitle('');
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
      setSaveError(err instanceof Error ? err.message : t('captureSaveError'));
    } finally {
      setSaving(false);
    }
  }, [
    addTask,
    quickCapture,
    createNewPage,
    destinationLabel,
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
      setTarget('journal');
      return;
    }
    if (event.altKey && event.key === '2') {
      event.preventDefault();
      setTarget('page');
      return;
    }
    if (event.altKey && event.key === '3') {
      event.preventDefault();
      setTarget('task');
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
      onChange={setTarget}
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
      role={host === 'window' ? 'dialog' : undefined}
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
                setText('');
                saveStoredDraft('');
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

export function QuickCaptureWindow({ initialText = '' }: { initialText?: string }) {
  const ready = useAppStore((s) => s.ready);
  // A text handed to the window while it was open (a capture link, the tray).
  const handedText = useAppStore((s) => s.quickCaptureInitialText);
  const { t } = useI18n();
  // What is typed while the notebook loads — the window opens with the keyboard's shortcut, and
  // a quick hand types at once — is kept and becomes the capture's text.
  const [earlyText, setEarlyText] = useState('');

  if (!ready) {
    return (
      <div className="window-root window-root--quick-capture" data-testid="window-root" data-window="quick-capture">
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
      </div>
    );
  }

  const given = handedText.trim() ? handedText : initialText;
  const startText = earlyText.trim()
    ? given.trim()
      ? `${given} ${earlyText}`
      : earlyText
    : given;

  return (
    <div
      className="window-root window-root--quick-capture"
      data-testid="window-root"
      data-window="quick-capture"
    >
      <QuickCaptureBody host="window" initialText={startText} />
    </div>
  );
}
