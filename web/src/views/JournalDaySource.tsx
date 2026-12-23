import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, RpcCallError, rpcConflictOf } from '@/rpc';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from '@/shell/draftFlush';
import { useSayNotSaved } from '@/shell/typedField';
import { useAppStore } from '@/store/appStore';
import { mergeSourceDraft } from './PageView';

/** How long typing pauses before the day's text is written. */
const DAY_SOURCE_AUTOSAVE_DEBOUNCE_MS = 450;
/** How often one save merges and writes again while the day keeps changing under it. */
const DAY_SOURCE_MERGE_ATTEMPTS = 3;

interface JournalDaySourceProps {
  pageId: string;
  /** The day's heading, so each editor of the stream has a name of its own. */
  heading: string;
  /**
   * Changes whenever the day's blocks change in the shell (typing elsewhere, sync, an agent), so
   * the text shown is read again.
   */
  revision: string;
}

/**
 * One journal day as the Markdown that is written in its file (Settings → Editor → Source
 * mode): the same text the page's Source editor shows, saved the same way (compare-and-swap on
 * the text it was read from, a three-way merge with what changed outside meanwhile).
 */
export function JournalDaySource({ pageId, heading, revision }: JournalDaySourceProps) {
  const { t } = useI18n();
  const savePageContent = useAppStore((s) => s.savePageContent);
  const pushToast = useAppStore((s) => s.pushToast);
  const [draft, setDraft] = useState('');
  const [loaded, setLoaded] = useState(false);
  const [reloadTick, setReloadTick] = useState(0);
  const loadedRef = useRef(false);
  const reloadPendingRef = useRef(false);
  const draftRef = useRef('');
  // The day's text as it was last read or written here: what `draft` is made from.
  const savedRef = useRef('');
  // Saves asked for and not done yet, and the text the one at work writes (`null` before it starts).
  const inFlightRef = useRef(0);
  const writingRef = useRef<string | null>(null);
  const queueRef = useRef<Promise<void>>(Promise.resolve());
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);
  const fieldRef = useRef<HTMLTextAreaElement>(null);
  const pageIdRef = useRef(pageId);
  pageIdRef.current = pageId;
  const tRef = useRef(t);
  tRef.current = t;
  // The day's notebook: another one may have the same day.
  const [vaultPath] = useState(() => useAppStore.getState().vaultPath);
  const isEncryptedRef = useRef(false);
  const sayNotSaved = useSayNotSaved();
  const sayLeftOver = (err: unknown) =>
    sayNotSaved(err, {
      field: t('modeSource'),
      text: draftRef.current,
      pageId,
      secret: isEncryptedRef.current,
      note: heading,
    });
  const sayLeftOverRef = useRef(sayLeftOver);
  sayLeftOverRef.current = sayLeftOver;

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const showDraft = useCallback((text: string) => {
    draftRef.current = text;
    if (mountedRef.current) setDraft(text);
  }, []);

  const save = useCallback((): Promise<void> => {
    clearTimer();
    const targetPageId = pageIdRef.current;
    if (inFlightRef.current === 0) {
      if (draftRef.current === savedRef.current) {
        if (reloadPendingRef.current && mountedRef.current) {
          reloadPendingRef.current = false;
          setReloadTick((n) => n + 1);
        }
        return queueRef.current;
      }
    } else if (
      inFlightRef.current > 1 ||
      writingRef.current === null ||
      writingRef.current === draftRef.current
    ) {
      // The save at work writes this very text, or one that waits will read it as it starts.
      return queueRef.current;
    }
    inFlightRef.current += 1;
    const run = async () => {
      try {
        let toWrite = draftRef.current;
        for (let attempt = 0; ; attempt += 1) {
          if (toWrite === savedRef.current) return;
          writingRef.current = toWrite;
          if (useAppStore.getState().vaultPath !== vaultPath) {
            throw new RpcCallError(tRef.current('notebookNotOpen'), 'other_vault');
          }
          try {
            await savePageContent(targetPageId, toWrite, undefined, {
              baseContent: savedRef.current,
            });
            savedRef.current = toWrite;
            return;
          } catch (err) {
            const conflict = rpcConflictOf(err);
            if (!conflict || attempt >= DAY_SOURCE_MERGE_ATTEMPTS) throw err;
            const before = draftRef.current;
            const merged = mergeSourceDraft(savedRef.current, before, conflict.currentContent);
            savedRef.current = conflict.currentContent;
            toWrite = merged.text;
            draftRef.current = merged.text;
            if (mountedRef.current && merged.text !== before) {
              const el = fieldRef.current;
              const caret =
                el && document.activeElement === el && el.value === before
                  ? {
                      start: merged.mapOffset(el.selectionStart ?? before.length),
                      end: merged.mapOffset(el.selectionEnd ?? before.length),
                    }
                  : null;
              flushSync(() => setDraft(merged.text));
              const shown = fieldRef.current;
              if (caret && shown && shown.value === merged.text) {
                shown.setSelectionRange(caret.start, caret.end);
              }
            }
            if (merged.keptBoth) {
              pushToast({
                id: 'source-draft-kept-beside',
                message: tRef.current('sourceDraftKeptBesideToast'),
                tone: 'warning',
                durationMs: 0,
              });
            } else if (merged.text !== before) {
              pushToast({
                id: 'source-draft-merged',
                message: tRef.current('sourceDraftMergedToast'),
              });
            }
          }
        }
      } catch (err) {
        if (normalizeRpcError(err).code === 'other_vault') {
          sayLeftOverRef.current(err);
          return;
        }
        pushToast({
          id: `journal-day-source-save-failed-${Date.now()}`,
          message: tRef.current('pageSourceSaveFailed', { error: normalizeRpcError(err).message }),
          tone: 'danger',
        });
      } finally {
        writingRef.current = null;
        inFlightRef.current = Math.max(0, inFlightRef.current - 1);
        if (
          inFlightRef.current === 0 &&
          reloadPendingRef.current &&
          mountedRef.current &&
          draftRef.current === savedRef.current
        ) {
          reloadPendingRef.current = false;
          setReloadTick((n) => n + 1);
        }
      }
    };
    // `run` answers every failure itself (a toast), so the queue never holds a rejection.
    const next = queueRef.current.then(run);
    queueRef.current = next;
    return next;
  }, [clearTimer, pushToast, savePageContent, vaultPath]);

  // Reads the day's text: first, and again when the day's blocks changed under a clean editor.
  // While the user has unsaved edits or a save is in flight, remember the skipped revision and
  // replay it once the save settles cleanly, leaving `savedRef` untouched so CAS handles conflicts.
  useEffect(() => {
    const { client } = useAppStore.getState();
    if (!client) return;
    if (loadedRef.current && (inFlightRef.current > 0 || draftRef.current !== savedRef.current)) {
      reloadPendingRef.current = true;
      return;
    }
    reloadPendingRef.current = false;
    let cancelled = false;
    void client
      .call('page.read', { pageId })
      .then((page) => {
        if (cancelled || !mountedRef.current) return;
        const outside = page.content ?? '';
        if (loadedRef.current && (inFlightRef.current > 0 || draftRef.current !== savedRef.current)) {
          if (inFlightRef.current === 0 && outside === draftRef.current) {
            savedRef.current = outside;
          } else {
            reloadPendingRef.current = true;
          }
          return;
        }
        if (outside === savedRef.current && loadedRef.current) return;
        savedRef.current = outside;
        isEncryptedRef.current = Boolean(page.encrypted);
        showDraft(outside);
        loadedRef.current = true;
        setLoaded(true);
      })
      .catch((err) => {
        if (cancelled) return;
        pushToast({
          id: `journal-day-source-read-failed-${pageId}`,
          message: normalizeRpcError(err).message,
          tone: 'danger',
        });
      });
    return () => {
      cancelled = true;
    };
  }, [pageId, revision, reloadTick, pushToast, showDraft]);

  // Leaving the stream (another view, Source mode turned off) writes what was typed last.
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      void save();
    };
  }, [save]);

  // Somebody needs what is typed in its file now (`flushActiveEdits`). A day with nothing typed
  // and nothing on its way has nothing to give.
  useEffect(() => {
    const flush = (event: Event) => {
      if (inFlightRef.current === 0 && draftRef.current === savedRef.current) return;
      (event as CustomEvent<FlushActiveEditDetail>).detail?.promises?.push(save());
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, flush);
    return () => window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, flush);
  }, [save]);

  // As tall as the text wraps to at this width (the stream scrolls, not each day's editor).
  const fitHeight = useCallback(() => {
    const el = fieldRef.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight}px`;
  }, []);
  useLayoutEffect(fitHeight, [draft, loaded, fitHeight]);
  useEffect(() => {
    const el = fieldRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    let width = el.clientWidth;
    const observer = new ResizeObserver(() => {
      if (el.clientWidth === width) return;
      width = el.clientWidth;
      fitHeight();
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [fitHeight]);

  return (
    <textarea
      className="page-source-editor journal-day__source"
      data-testid={`journal-day-source-${pageId}`}
      aria-label={`${t('pageSourceAria')}: ${heading}`}
      ref={fieldRef}
      rows={2}
      value={draft}
      disabled={!loaded}
      spellCheck={false}
      onChange={(e) => {
        // The first key after the field was read again may come before it shows the new text: what
        // is typed is made from the text shown.
        if (inFlightRef.current === 0 && draftRef.current === savedRef.current) {
          savedRef.current = draft;
        }
        draftRef.current = e.target.value;
        setDraft(e.target.value);
        clearTimer();
        timerRef.current = setTimeout(() => void save(), DAY_SOURCE_AUTOSAVE_DEBOUNCE_MS);
      }}
      onBlur={() => void save()}
    />
  );
}
