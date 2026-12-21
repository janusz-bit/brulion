import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, rpcConflictOf } from '@/rpc';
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
  const draftRef = useRef('');
  // The day's text as it was last read or written here: what `draft` is made from.
  const savedRef = useRef('');
  const inFlightRef = useRef(0);
  const queueRef = useRef<Promise<void>>(Promise.resolve());
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);
  const pageIdRef = useRef(pageId);
  pageIdRef.current = pageId;
  const tRef = useRef(t);
  tRef.current = t;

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
    if (draftRef.current === savedRef.current) return queueRef.current;
    inFlightRef.current += 1;
    const run = async () => {
      try {
        let toWrite = draftRef.current;
        for (let attempt = 0; ; attempt += 1) {
          if (toWrite === savedRef.current) return;
          try {
            await savePageContent(targetPageId, toWrite, undefined, {
              baseContent: savedRef.current,
            });
            savedRef.current = toWrite;
            return;
          } catch (err) {
            const conflict = rpcConflictOf(err);
            if (!conflict || attempt >= DAY_SOURCE_MERGE_ATTEMPTS) throw err;
            const merged = mergeSourceDraft(savedRef.current, draftRef.current, conflict.currentContent);
            savedRef.current = conflict.currentContent;
            toWrite = merged.text;
            showDraft(merged.text);
            pushToast(
              merged.keptBoth
                ? {
                    id: 'source-draft-kept-beside',
                    message: tRef.current('sourceDraftKeptBesideToast'),
                    tone: 'warning',
                    durationMs: 0,
                  }
                : {
                    id: 'source-draft-merged',
                    message: tRef.current('sourceDraftMergedToast'),
                  },
            );
          }
        }
      } catch (err) {
        pushToast({
          id: `journal-day-source-save-failed-${Date.now()}`,
          message: tRef.current('pageSourceSaveFailed', { error: normalizeRpcError(err).message }),
          tone: 'danger',
        });
      } finally {
        inFlightRef.current = Math.max(0, inFlightRef.current - 1);
      }
    };
    // `run` answers every failure itself (a toast), so the queue never holds a rejection.
    const next = queueRef.current.then(run);
    queueRef.current = next;
    return next;
  }, [clearTimer, pushToast, savePageContent, showDraft]);

  // Reads the day's text: first, and again when the day's blocks changed under the editor. The
  // text being typed is never replaced: an outside change is merged into it.
  useEffect(() => {
    const { client } = useAppStore.getState();
    if (!client) return;
    let cancelled = false;
    void client
      .call('page.read', { pageId })
      .then((page) => {
        if (cancelled || !mountedRef.current) return;
        const outside = page.content ?? '';
        if (outside === savedRef.current && loaded) return;
        if (draftRef.current === savedRef.current || !loaded) {
          savedRef.current = outside;
          showDraft(outside);
        } else {
          const merged = mergeSourceDraft(savedRef.current, draftRef.current, outside);
          savedRef.current = outside;
          showDraft(merged.text);
        }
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
    // `loaded` only tells the first read from a later one.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [pageId, revision, pushToast, showDraft]);

  // Leaving the stream (another view, Source mode turned off) writes what was typed last.
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      void save();
    };
  }, [save]);

  // As tall as the text wraps to at this width (the stream scrolls, not each day's editor).
  const fieldRef = useRef<HTMLTextAreaElement>(null);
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
        draftRef.current = e.target.value;
        setDraft(e.target.value);
        clearTimer();
        timerRef.current = setTimeout(() => void save(), DAY_SOURCE_AUTOSAVE_DEBOUNCE_MS);
      }}
      onBlur={() => void save()}
    />
  );
}
