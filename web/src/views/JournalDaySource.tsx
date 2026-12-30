import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, rpcConflictOf } from '@/rpc';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from '@/shell/draftFlush';
import { openSourceSaves, type SourceSaves } from '@/shell/sourceSaves';
import { tellSourceMerged, tellSourceNotSaved } from '@/shell/sourceToasts';
import { useSayNotSaved } from '@/shell/typedField';
import { useComposition } from '@/shell/useComposition';
import { useAppStore } from '@/store/appStore';
import {
  holdOutsideChange,
  mergeSourceDraft,
  type HeldOutsideChange,
  type SourceDraftMerge,
} from './PageView';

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
  // The notebook that text was read from: a save goes into no other one.
  const vaultPathRef = useRef<string | undefined>(undefined);
  const isEncryptedRef = useRef(false);
  // Saves asked for and not done yet, and the text the one at work writes (`null` before it starts).
  const inFlightRef = useRef(0);
  const writingRef = useRef<string | null>(null);
  const queueRef = useRef<Promise<void>>(Promise.resolve());
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);
  // An outside change that is not in the draft yet, because it came during a composition.
  const heldRef = useRef<HeldOutsideChange | null>(null);
  // What to do when a save is refused; `null` while the editor is not on the screen.
  const savesRef = useRef<SourceSaves | null>(null);
  const fieldRef = useRef<HTMLTextAreaElement>(null);
  const pageIdRef = useRef(pageId);
  pageIdRef.current = pageId;
  const headingRef = useRef(heading);
  headingRef.current = heading;
  const tRef = useRef(t);
  tRef.current = t;
  const sayNotSaved = useSayNotSaved();
  const sayNotSavedRef = useRef(sayNotSaved);
  sayNotSavedRef.current = sayNotSaved;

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

  /**
   * The draft becomes one text with the day as it was changed outside (`mergeSourceDraft`), made
   * from what its file reads now, with the caret where it was.
   */
  const mergeOutside = useCallback(({ outside, written }: HeldOutsideChange): SourceDraftMerge => {
    const before = draftRef.current;
    const merged = mergeSourceDraft(savedRef.current, before, outside);
    heldRef.current = null;
    savedRef.current = written;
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
    return merged;
  }, []);
  const saveRef = useRef<() => Promise<void>>(() => Promise.resolve());
  /** A save nobody asked for. */
  const autosave = useCallback(() => {
    if (!savesRef.current?.isByClock) void saveRef.current();
  }, []);
  const autosaveSoon = useCallback(() => {
    clearTimer();
    timerRef.current = setTimeout(autosave, DAY_SOURCE_AUTOSAVE_DEBOUNCE_MS);
  }, [autosave, clearTimer]);
  /** The composition ended: the outside change that came during it goes into the text. */
  const showHeldChange = useCallback(() => {
    const held = heldRef.current;
    if (!held) return;
    const before = draftRef.current;
    const isTold = held.written !== held.outside || before === savedRef.current;
    const merged = mergeOutside(held);
    if (!isTold) tellSourceMerged(before, merged);
    if (draftRef.current !== savedRef.current) autosaveSoon();
    else {
      savesRef.current?.saved();
      // (With nothing to save it reads the day again, if that changed since.)
      void saveRef.current();
    }
  }, [autosaveSoon, mergeOutside]);
  const { isComposing, onCompositionStart, onCompositionEnd } = useComposition(() => {
    // (A save on its way knows what the day reads now, and shows it once it is answered.)
    if (inFlightRef.current === 0) showHeldChange();
  });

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
    const write = async () => {
      try {
        let toWrite = draftRef.current;
        let base = savedRef.current;
        writingRef.current = toWrite;
        if (heldRef.current) {
          toWrite = mergeSourceDraft(base, toWrite, heldRef.current.outside).text;
          base = heldRef.current.written;
        }
        for (let attempt = 0; toWrite !== base; attempt += 1) {
          try {
            await savePageContent(targetPageId, toWrite, undefined, {
              baseContent: base,
              vaultPath: vaultPathRef.current,
            });
            break;
          } catch (err) {
            const conflict = rpcConflictOf(err);
            if (!conflict || attempt >= DAY_SOURCE_MERGE_ATTEMPTS) throw err;
            const before = draftRef.current;
            const change = holdOutsideChange(heldRef.current, conflict.currentContent);
            let merged: SourceDraftMerge;
            if (mountedRef.current && isComposing()) {
              // Both changes go into the file now, and into the field after the composition.
              heldRef.current = change;
              merged = mergeSourceDraft(savedRef.current, before, change.outside);
              writingRef.current = before;
            } else {
              merged = mergeOutside(change);
              writingRef.current = merged.text;
            }
            toWrite = merged.text;
            base = change.written;
            tellSourceMerged(before, merged);
          }
        }
        if (heldRef.current) heldRef.current.written = toWrite;
        else savedRef.current = toWrite;
      } finally {
        writingRef.current = null;
        inFlightRef.current = Math.max(0, inFlightRef.current - 1);
        if (mountedRef.current && !isComposing()) showHeldChange();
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
    // Every failure is answered here, so the queue never holds a rejection.
    const next = queueRef.current.then(write).then(
      () => savesRef.current?.saved(),
      (err: unknown) => {
        // A text let go of meanwhile, or taken back by the typing: nothing is unsaved.
        if (draftRef.current === savedRef.current) savesRef.current?.saved();
        else if (mountedRef.current) savesRef.current?.refused(err);
        else if (inFlightRef.current === 0) {
          sayNotSavedRef.current(err, {
            field: tRef.current('modeSource'),
            text: draftRef.current,
            pageId: targetPageId,
            secret: isEncryptedRef.current,
            note: headingRef.current,
          });
        }
      },
    );
    queueRef.current = next;
    return next;
  }, [clearTimer, isComposing, mergeOutside, savePageContent, showHeldChange]);
  saveRef.current = save;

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
        const isSameVault = page.vaultPath === vaultPathRef.current;
        if (loadedRef.current && (inFlightRef.current > 0 || draftRef.current !== savedRef.current)) {
          if (isSameVault && inFlightRef.current === 0 && outside === draftRef.current) {
            savedRef.current = outside;
            savesRef.current?.saved();
          } else {
            reloadPendingRef.current = true;
          }
          return;
        }
        if (outside === savedRef.current && isSameVault && loadedRef.current) return;
        if (isComposing()) {
          if (isSameVault) heldRef.current = holdOutsideChange(heldRef.current, outside);
          return;
        }
        savedRef.current = outside;
        vaultPathRef.current = page.vaultPath;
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
  }, [pageId, revision, reloadTick, pushToast, showDraft, isComposing]);

  // Leaving the stream (another view, Source mode turned off) writes what was typed last.
  useEffect(() => {
    mountedRef.current = true;
    const editor = {
      place: 'day',
      note: () => ({ id: pageIdRef.current, title: headingRef.current }),
      text: () => draftRef.current,
      isLocked: () => useAppStore.getState().lockStatus.locked,
      save,
      drop: () => {
        heldRef.current = null;
        showDraft(savedRef.current);
        // The day may read otherwise by now.
        setReloadTick((n) => n + 1);
      },
    } as const;
    const saves = openSourceSaves({ ...editor, tell: tellSourceNotSaved(editor) });
    savesRef.current = saves;
    return () => {
      mountedRef.current = false;
      void save();
      saves.close();
    };
  }, [save, showDraft]);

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
        if (e.target.value === savedRef.current && inFlightRef.current === 0 && !heldRef.current) {
          // Back to what the day reads: nothing is unsaved.
          savesRef.current?.saved();
        }
        autosaveSoon();
      }}
      onCompositionStart={onCompositionStart}
      onCompositionEnd={onCompositionEnd}
      onBlur={autosave}
    />
  );
}
