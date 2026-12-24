import { useCallback, useRef, type CompositionEvent } from 'react';

/**
 * Whether a composition (an input method, a dead key, the word an Android keyboard is on) is under
 * way in a text field. Setting the field's text or caret then would cut it, so what has to go into
 * the field waits for `onEnd`.
 */
export function useComposition(onEnd: () => void): {
  isComposing: () => boolean;
  onCompositionStart: (event: CompositionEvent<HTMLElement>) => void;
  onCompositionEnd: () => void;
} {
  const field = useRef<HTMLElement | null>(null);
  const onEndRef = useRef(onEnd);
  onEndRef.current = onEnd;

  // (A field taken off the screen says nothing of its end.)
  const isComposing = useCallback(() => field.current?.isConnected === true, []);
  const onCompositionStart = useCallback((event: CompositionEvent<HTMLElement>) => {
    field.current = event.currentTarget;
  }, []);
  const onCompositionEnd = useCallback(() => {
    field.current = null;
    // Some browsers send the composed text after its end; and the next word may have begun.
    setTimeout(() => {
      if (!isComposing()) onEndRef.current();
    }, 0);
  }, [isComposing]);
  return { isComposing, onCompositionStart, onCompositionEnd };
}
