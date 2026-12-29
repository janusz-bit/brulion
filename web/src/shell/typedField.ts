import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { translate } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import { diagLogEvent, normalizeRpcError, RpcCallError } from '@/rpc';
import { noteIsSecret, secretIsOpen, useAppStore } from '@/store/appStore';
import {
  FLUSH_ACTIVE_EDIT_EVENT,
  NOT_SAVED_TOAST,
  UNSAVED_TEXT_EVENT,
  textOnItsWay,
  type FlushActiveEditDetail,
  type UnsavedTextDetail,
} from './draftFlush';

/** What is typed into an open field, and what the field showed when the typing began. */
export interface Typed<B> {
  text: string;
  base: B;
  /** The field it was typed into, as `TypedFieldOptions.shown` names it. */
  field: string;
  /** Typed into an encrypted note: the text stays out of messages, which outlive its lock. */
  secret: boolean;
}

/** `H`: what the view that is leaving the field tells `handOver` of how (`TypedField.leave`). */
export interface TypedFieldOptions<B, H = never> {
  /** The note the field is of. */
  pageId: string | undefined;
  /**
   * The field on the screen now, `null` for none. One hook serves the cells of a whole table, or
   * the title of whichever page is open: another name is another field.
   */
  shown: string | null;
  /** Saves what was typed. Called once for each text, also when nobody left the field. */
  handOver: (typed: Typed<B>, how?: H) => Promise<unknown> | void;
  /**
   * Saves what is typed while the field stays open with it (`saveOpenFields`), without a message:
   * `saving` rejects when the text was not written, and it is a draft again. `base` is what the text
   * is made from once it is written; `saving` may answer it anew (a renamed page has another id).
   * What is typed on meanwhile is saved after the answer: only that says what it is made from.
   * `null` when the note holds the text already, or it cannot be saved as it is.
   */
  keep: (typed: Typed<B>) => { base: B; saving: Promise<B | void> } | null;
  /** Whether the note holds the text already, or it says nothing (a page's title left empty). */
  isInNote: (typed: Typed<B>) => boolean;
}

export interface TypedField<B, H = never> {
  /** `null` while nothing is typed: the field shows the live value, and leaving it writes nothing. */
  typed: Typed<B> | null;
  /**
   * A change of the text of `field` (default: the one shown). `base` counts for the first one, until
   * the text is taken. What waits from another field is handed over first.
   */
  type: (text: string, base: B, field?: string | null) => void;
  /** The field is left: what was typed is saved (`handOver`). Answers when it is done. */
  leave: (how?: H) => Promise<unknown> | void;
  /**
   * Ends the typing without a save (it is given up, or the caller saves it): what was typed, once.
   * `null` when nothing was, or while the note's notebook is away.
   */
  take: () => Typed<B> | null;
}

/** A text on its way to the note while it stays in its field. */
interface KeptText<B> {
  typed: Typed<B>;
  /** What the field may show optimistically as its base until `base` answers (`keep().base`). */
  nextBase: B;
  /** What the field's text is made from after the answer: as before when it was not written. */
  base: Promise<B>;
  done: Promise<unknown>;
}

/** Whether two `Typed.base` values name the same state of the field (shallowly for objects). */
function sameBase(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object') return false;
  if (Array.isArray(a) || Array.isArray(b)) {
    return (
      Array.isArray(a) &&
      Array.isArray(b) &&
      a.length === b.length &&
      a.every((item, i) => Object.is(item, b[i]))
    );
  }
  const keysA = Object.keys(a as Record<string, unknown>);
  const keysB = Object.keys(b as Record<string, unknown>);
  if (keysA.length !== keysB.length) return false;
  return keysA.every(
    (key) =>
      Object.prototype.hasOwnProperty.call(b, key) &&
      Object.is((a as Record<string, unknown>)[key], (b as Record<string, unknown>)[key]),
  );
}

/**
 * The text typed into a field that shows a value of the note (a table cell, a property, the page's
 * title).
 *
 * Another program may change the note while the field is open. The text and the value it was made
 * from are kept as one, so there is no moment in which an old text passes for something typed over
 * the new value; and as long as nothing is typed there is no draft at all.
 *
 * Typed text belongs to its field. It is handed over as soon as that field is not shown any more
 * without a blur having said so (its row was removed, its view is closed, another page is open), and
 * when the app quits or locks (`flushActiveEdits`). When the app goes to the background it is saved
 * and stays in the field (`saveOpenFields`): what is typed then is made from the text saved.
 *
 * It belongs to its notebook too. While another one is open, a note's window keeps it in the field;
 * in the main window the field is gone, and the text is said, never written into the note of the same
 * name there.
 */
export function useTypedField<B, H = never>({
  pageId,
  shown,
  handOver,
  keep,
  isInNote,
}: TypedFieldOptions<B, H>): TypedField<B, H> {
  const { t } = useI18n();
  const sayNotSaved = useSayNotSaved();
  const [typed, setTyped] = useState<Typed<B> | null>(null);
  // Read by events and by the clean-up; written only by events, never by a render.
  const typedRef = useRef<Typed<B> | null>(null);
  // The note it was typed into. (The hook may have another one, or none, by the time it is taken.)
  const originRef = useRef<{ vaultPath: string; pageId: string | undefined } | null>(null);
  // The save of a text that stayed in its field, until its answer.
  const keptRef = useRef<KeptText<B> | null>(null);
  const sayLeftOver = ({ text, secret }: Typed<B>, origin: string | undefined) => {
    const err = new RpcCallError(t('notebookNotOpen'), 'other_vault');
    sayNotSaved(err, { field: noteName(origin), text, pageId: origin, secret });
  };
  const savers = useRef({ handOver, keep, isInNote, sayLeftOver });
  useLayoutEffect(() => {
    savers.current = { handOver, keep, isInNote, sayLeftOver };
  });

  /** The save on its way of the text that `now` is, or is typed on from. */
  const keptOf = (now: Typed<B> | null) => {
    const kept = keptRef.current;
    if (!kept || !now || kept.typed.field !== now.field) return null;
    return sameBase(kept.typed.base, now.base) || sameBase(kept.nextBase, now.base) ? kept : null;
  };
  const take = useCallback(() => {
    if (useAppStore.getState().notebookIsAway) return null;
    const taken = typedRef.current;
    typedRef.current = null;
    setTyped(null);
    return taken;
  }, []);
  const leave = useCallback(
    (how?: H) => {
      const taken = take();
      if (!taken) return undefined;
      const origin = originRef.current;
      const save = (typed: Typed<B>) => {
        if (origin?.vaultPath === useAppStore.getState().vaultPath) {
          return savers.current.handOver(typed, how);
        }
        if (!savers.current.isInNote(typed)) savers.current.sayLeftOver(typed, origin?.pageId);
        return undefined;
      };
      const kept = keptOf(taken);
      const saving = kept ? kept.base.then((base) => save({ ...taken, base })) : save(taken);
      if (saving) {
        // (Whoever waits for the one on its way — or locks/quits between saves — waits for this one too.)
        if (kept) kept.done = Promise.allSettled([kept.done, saving]);
        textOnItsWay(saving, () =>
          !kept && savers.current.isInNote(taken) ? null : taken.text,
        );
      }
      return saving;
    },
    [take],
  );
  const keepOpen = useCallback(function keepNow(): Promise<unknown> | undefined {
    const before = typedRef.current;
    if (!before) return undefined;
    const last = keptOf(before);
    if (last) {
      if (last.typed.text === before.text) return last.done;
      const next = last.base.then(keepNow);
      last.done = Promise.allSettled([last.done, next]);
      return next;
    }
    const sent = savers.current.keep(before);
    if (!sent) return undefined;
    const base = sent.saving
      .then(
        (answered) => answered ?? sent.base,
        (err: unknown) => {
          const reason = normalizeRpcError(err).message;
          void diagLogEvent('app', 'warning', `an open field could not be saved yet: ${reason}`);
          return before.base;
        },
      )
      .then((madeFrom) => {
        const now = typedRef.current;
        if (now && keptOf(now) === mine) {
          typedRef.current = { ...now, base: madeFrom };
          setTyped(typedRef.current);
        }
        if (keptRef.current === mine) keptRef.current = null;
        return madeFrom;
      });
    const mine: KeptText<B> = { typed: before, nextBase: sent.base, base, done: base };
    keptRef.current = mine;
    return base;
  }, []);
  const type = useCallback(
    (text: string, base: B, field: string | null = shown) => {
      if (field === null) return;
      if (typedRef.current && typedRef.current.field !== field) void leave();
      const state = useAppStore.getState();
      if (!typedRef.current) originRef.current = { vaultPath: state.vaultPath, pageId };
      const { secret, base: begun } = typedRef.current ?? {
        secret: pageId !== undefined && noteIsSecret(state, pageId),
        base,
      };
      typedRef.current = { text, base: begun, field, secret };
      setTyped(typedRef.current);
    },
    [leave, pageId, shown],
  );

  useEffect(() => {
    if (typedRef.current && typedRef.current.field !== shown) void leave();
  }, [leave, shown]);

  useEffect(() => {
    const onFlush = (event: Event) => {
      const { detail } = event as CustomEvent<FlushActiveEditDetail | null>;
      const saving = detail?.keepOpen ? keepOpen() : leave();
      if (saving) detail?.promises.push(saving);
      // (The save of a text that is not in its field any more may be on its way still.)
      if (keptRef.current) detail?.promises.push(keptRef.current.done);
    };
    const onAskUnsaved = (event: Event) => {
      const now = typedRef.current;
      if (!now || (!keptRef.current && savers.current.isInNote(now))) return;
      (event as CustomEvent<UnsavedTextDetail>).detail.texts.push(now.text);
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    window.addEventListener(UNSAVED_TEXT_EVENT, onAskUnsaved);
    return () => {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
      window.removeEventListener(UNSAVED_TEXT_EVENT, onAskUnsaved);
      void leave();
    };
  }, [keepOpen, leave]);

  return { typed, type, leave, take };
}

/** What the user knows a note by, of its id. */
function noteName(pageId = ''): string {
  return pageId.split('/').at(-1)?.replace(/\.[^.]*$/, '') ?? '';
}

/** "Copy" of a text that is not saved. Says whether it is on the clipboard. */
export async function copyNotSaved(text: string, toastId: string): Promise<void> {
  const { language, pushToast } = useAppStore.getState();
  try {
    await navigator.clipboard.writeText(text);
    const message = translate(language, 'blockMenuCopiedToast');
    pushToast({ id: `${toastId}-copied`, message, tone: 'success' });
  } catch (reason) {
    const error = normalizeRpcError(reason).message;
    const message = translate(language, 'draftCopyFailedToast', { error });
    pushToast({ id: `${toastId}-copy-failed`, message, tone: 'danger' });
  }
}

let notSavedCount = 0;

export interface NotSaved {
  /** The field's name, as the user knows it. */
  field: string;
  text: string;
  pageId: string | undefined;
  /** `Typed.secret`; for a change that was not typed, whether the note is encrypted. */
  secret?: boolean;
  /** The text is all of the note called so: the message names the note instead of quoting it. */
  note?: string;
}

/**
 * Says that a text was not written, and why. The text is in the message, with "Copy", and the
 * message stays until it is closed. The text of an encrypted note is not in it, and "Copy" is there
 * only while the note is open (`ToastItem.secret`): the message outlives the note's lock.
 */
export function useSayNotSaved(): (err: unknown, notSaved: NotSaved) => void {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  const vaultPath = useAppStore((s) => s.vaultPath);
  return (err, { field, text, pageId, secret = false, note }) => {
    const error = normalizeRpcError(err);
    const reason = error.code === 'other_vault' ? t('notebookNotOpen') : error.message;
    const state = useAppStore.getState();
    notSavedCount += 1;
    const toast = {
      id: `${NOT_SAVED_TOAST}${notSavedCount}`,
      tone: error.code === 'conflict' ? ('warning' as const) : ('danger' as const),
      durationMs: 0,
    };
    const action = {
      actionLabel: t('blockMenuGroupCopy'),
      onAction: () => void copyNotSaved(text, toast.id),
    };
    if (secret || (pageId !== undefined && noteIsSecret(state, pageId))) {
      const id = pageId ?? '';
      const page = noteName(id);
      const goneMessage = t('draftNotSavedSecretToast', { field, page });
      const isOfAnother = state.vaultPath !== vaultPath || error.code === 'other_vault';
      if (state.lockStatus.locked || isOfAnother) {
        // The app's lock, or the end of its notebook, drops what holds a secret; this came after it.
        pushToast({ ...toast, message: goneMessage });
        return;
      }
      pushToast({
        ...toast,
        ...(secretIsOpen(state, id) ? action : {}),
        message: t('draftNotSavedSecretCopyToast', { field, page }),
        secret: { ...action, pageId: id, goneMessage },
      });
      return;
    }
    pushToast({
      ...toast,
      ...action,
      message: note
        ? t('sourceTextNotSaved', { page: note, error: reason })
        : error.code === 'conflict'
          ? t('draftNotSavedChangedToast', { field, text })
          : t('draftNotSavedToast', { field, text, error: reason }),
    });
  };
}
