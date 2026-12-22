import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from './draftFlush';

/** What is typed into an open field, and what the field showed when the typing began. */
export interface Typed<B> {
  text: string;
  base: B;
}

export interface TypedField<B> {
  /** `null` while nothing is typed: the field shows the live value, and leaving it writes nothing. */
  typed: Typed<B> | null;
  /** A change of the field's text. `base` counts for the first one, until the text is taken. */
  type: (text: string, base: B) => void;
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
 * What is typed when the field goes away without a blur (its view is closed, `owner` changes) or
 * when the app quits (`flushActiveEdits`) is given to `handOver`.
 */
export function useTypedField<B>(
  handOver: (typed: Typed<B>) => Promise<unknown> | void,
  owner?: string,
): TypedField<B> {
  const [typed, setTyped] = useState<Typed<B> | null>(null);
  // Read by events and by the clean-up; written only by events, never by a render.
  const typedRef = useRef<Typed<B> | null>(null);
  const handOverRef = useRef(handOver);
  useLayoutEffect(() => {
    handOverRef.current = handOver;
  });

  const type = useCallback((text: string, base: B) => {
    typedRef.current = { text, base: typedRef.current ? typedRef.current.base : base };
    setTyped(typedRef.current);
  }, []);
  const take = useCallback(() => {
    const taken = typedRef.current;
    typedRef.current = null;
    setTyped(null);
    return taken;
  }, []);

  useEffect(() => {
    const leave = () => {
      const taken = take();
      return taken ? handOverRef.current(taken) : undefined;
    };
    const onFlush = (event: Event) => {
      const saving = leave();
      if (saving) (event as CustomEvent<FlushActiveEditDetail>).detail.promises.push(saving);
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    return () => {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
      void leave();
    };
  }, [owner, take]);

  return { typed, type, take };
}

/** Says that `text` was not written, and why. The text is in the message, so it is not lost. */
export function useSayNotSaved(): (err: unknown, text: string) => void {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  return (err, text) => {
    const error = normalizeRpcError(err);
    pushToast({
      id: `draft-not-saved-${Date.now()}`,
      message:
        error.code === 'conflict'
          ? t('draftNotSavedChangedToast', { text })
          : t('draftNotSavedToast', { text, error: error.message }),
      tone: error.code === 'conflict' ? 'warning' : 'danger',
      durationMs: 0,
    });
  };
}
