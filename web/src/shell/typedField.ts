import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError } from '@/rpc';
import { noteIsSecret, secretIsOpen, useAppStore } from '@/store/appStore';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from './draftFlush';

/** What is typed into an open field, and what the field showed when the typing began. */
export interface Typed<B> {
  text: string;
  base: B;
  /** The field it was typed into, as `TypedFieldOptions.shown` names it. */
  field: string;
  /** Typed into an encrypted note: the text stays out of messages, which outlive its lock. */
  secret: boolean;
}

export interface TypedFieldOptions<B> {
  /** The note the field is of. */
  pageId: string | undefined;
  /**
   * The field on the screen now, `null` for none. One hook serves the cells of a whole table, or
   * the title of whichever page is open: another name is another field.
   */
  shown: string | null;
  /** Saves what was typed. Called once for each text, also when nobody left the field. */
  handOver: (typed: Typed<B>) => Promise<unknown> | void;
}

export interface TypedField<B> {
  /** `null` while nothing is typed: the field shows the live value, and leaving it writes nothing. */
  typed: Typed<B> | null;
  /**
   * A change of the text of `field` (default: the one shown). `base` counts for the first one, until
   * the text is taken. What waits from another field is handed over first.
   */
  type: (text: string, base: B, field?: string | null) => void;
  /** Ends the typing: what was typed, to be saved or dropped, once. */
  take: () => Typed<B> | null;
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
 * when the app quits or locks (`flushActiveEdits`).
 */
export function useTypedField<B>({ pageId, shown, handOver }: TypedFieldOptions<B>): TypedField<B> {
  const [typed, setTyped] = useState<Typed<B> | null>(null);
  // Read by events and by the clean-up; written only by events, never by a render.
  const typedRef = useRef<Typed<B> | null>(null);
  const handOverRef = useRef(handOver);
  useLayoutEffect(() => {
    handOverRef.current = handOver;
  });

  const take = useCallback(() => {
    const taken = typedRef.current;
    typedRef.current = null;
    setTyped(null);
    return taken;
  }, []);
  const leave = useCallback(() => {
    const taken = take();
    return taken ? handOverRef.current(taken) : undefined;
  }, [take]);
  const type = useCallback(
    (text: string, base: B, field: string | null = shown) => {
      if (field === null) return;
      if (typedRef.current && typedRef.current.field !== field) void leave();
      const { secret, base: begun } = typedRef.current ?? {
        secret: pageId !== undefined && noteIsSecret(useAppStore.getState(), pageId),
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
      const saving = leave();
      if (saving) (event as CustomEvent<FlushActiveEditDetail>).detail.promises.push(saving);
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    return () => {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
      void leave();
    };
  }, [leave]);

  return { typed, type, take };
}

let notSavedCount = 0;

export interface NotSaved {
  /** The field's name, as the user knows it. */
  field: string;
  text: string;
  pageId: string | undefined;
  /** `Typed.secret`; for a change that was not typed, whether the note is encrypted. */
  secret?: boolean;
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
  return (err, { field, text, pageId, secret = false }) => {
    const error = normalizeRpcError(err);
    const state = useAppStore.getState();
    notSavedCount += 1;
    const toast = {
      id: `draft-not-saved-${notSavedCount}`,
      tone: error.code === 'conflict' ? ('warning' as const) : ('danger' as const),
      durationMs: 0,
    };
    const copy = async () => {
      try {
        await navigator.clipboard.writeText(text);
        pushToast({ id: `${toast.id}-copied`, message: t('blockMenuCopiedToast'), tone: 'success' });
      } catch (reason) {
        pushToast({
          id: `${toast.id}-copy-failed`,
          message: t('draftCopyFailedToast', { error: normalizeRpcError(reason).message }),
          tone: 'danger',
        });
      }
    };
    const action = { actionLabel: t('blockMenuGroupCopy'), onAction: () => void copy() };
    if (secret || (pageId !== undefined && noteIsSecret(state, pageId))) {
      const id = pageId ?? '';
      const page = id.split('/').at(-1)?.replace(/\.[^.]*$/, '') ?? '';
      const goneMessage = t('draftNotSavedSecretToast', { field, page });
      if (state.lockStatus.locked || state.vaultPath !== vaultPath) {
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
      message:
        error.code === 'conflict'
          ? t('draftNotSavedChangedToast', { field, text })
          : t('draftNotSavedToast', { field, text, error: error.message }),
    });
  };
}
