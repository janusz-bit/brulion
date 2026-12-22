import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type RefObject,
} from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';

export interface UseDiscardConfirmOptions {
  dirty: boolean;
  onDiscard: () => void;
}

export interface DiscardConfirmController {
  confirming: boolean;
  keepButtonRef: RefObject<HTMLButtonElement | null>;
  /** Pass to `<Modal onClose={...}>` and Close / Cancel buttons. */
  requestClose: () => void;
  /** Pass to `<Modal onEscape={...}>` so Esc, scrim and Android's Back ask or return to work. */
  handleEscape: () => boolean;
  /** Guards another in-dialog destructive switch (such as loading another file over dirty work). */
  guardAction: (action: () => void) => void;
  /** Dismisses the question and returns focus to the work without closing the dialog. */
  keepEditing: () => void;
  /** Accepts discarding changes and runs the pending close or guarded action. */
  confirmDiscard: () => void;
  /** Clears any open question without running `onDiscard` (e.g. after save or reopen). */
  reset: () => void;
}

/**
 * Coordinates the "Discard your changes?" question for dialogs holding typed or drawn work:
 * - Clean dialogs close at once with no question.
 * - Dirty dialogs ask on Esc, scrim, Close/Cancel buttons and Android's Back.
 * - The safe "Keep editing" button takes focus when the question opens.
 * - Esc (or Android's Back) while the question is open dismisses the question and returns to the
 *   work instead of closing the dialog.
 * - Repeated close attempts never stack a second question or bypass the open one.
 */
export function useDiscardConfirm({
  dirty,
  onDiscard,
}: UseDiscardConfirmOptions): DiscardConfirmController {
  const [rawConfirming, setRawConfirming] = useState(false);
  if (rawConfirming && !dirty) {
    setRawConfirming(false);
  }
  const confirming = rawConfirming && dirty;

  const onDiscardRef = useRef(onDiscard);
  onDiscardRef.current = onDiscard;
  const dirtyRef = useRef(dirty);
  dirtyRef.current = dirty;
  const confirmingRef = useRef(confirming);
  confirmingRef.current = confirming;

  const keepButtonRef = useRef<HTMLButtonElement | null>(null);
  const priorFocusRef = useRef<HTMLElement | null>(null);
  const pendingActionRef = useRef<(() => void) | null>(null);
  const wasConfirmingRef = useRef(false);

  useEffect(() => {
    const wasConfirming = wasConfirmingRef.current;
    wasConfirmingRef.current = confirming;
    if (confirming && !wasConfirming) {
      keepButtonRef.current?.focus();
    } else if (!confirming && wasConfirming) {
      const target = priorFocusRef.current;
      priorFocusRef.current = null;
      if (target && target.isConnected) {
        target.focus();
      }
    }
  }, [confirming]);

  const openQuestion = useCallback((action: (() => void) | null) => {
    if (confirmingRef.current) {
      keepButtonRef.current?.focus();
      return;
    }
    if (typeof document !== 'undefined' && document.activeElement instanceof HTMLElement) {
      priorFocusRef.current = document.activeElement;
    } else {
      priorFocusRef.current = null;
    }
    pendingActionRef.current = action;
    setRawConfirming(true);
  }, []);

  const keepEditing = useCallback(() => {
    pendingActionRef.current = null;
    setRawConfirming(false);
  }, []);

  const confirmDiscard = useCallback(() => {
    const action = pendingActionRef.current;
    pendingActionRef.current = null;
    priorFocusRef.current = null;
    wasConfirmingRef.current = false;
    setRawConfirming(false);
    if (action) {
      action();
    } else {
      onDiscardRef.current();
    }
  }, []);

  const requestClose = useCallback(() => {
    if (!dirtyRef.current) {
      pendingActionRef.current = null;
      setRawConfirming(false);
      onDiscardRef.current();
      return;
    }
    openQuestion(null);
  }, [openQuestion]);

  const guardAction = useCallback(
    (action: () => void) => {
      if (!dirtyRef.current) {
        action();
        return;
      }
      openQuestion(action);
    },
    [openQuestion],
  );

  const handleEscape = useCallback((): boolean => {
    if (confirmingRef.current) {
      keepEditing();
      return true;
    }
    if (dirtyRef.current) {
      openQuestion(null);
      return true;
    }
    return false;
  }, [keepEditing, openQuestion]);

  const reset = useCallback(() => {
    pendingActionRef.current = null;
    priorFocusRef.current = null;
    wasConfirmingRef.current = false;
    setRawConfirming(false);
  }, []);

  return {
    confirming,
    keepButtonRef,
    requestClose,
    handleEscape,
    guardAction,
    keepEditing,
    confirmDiscard,
    reset,
  };
}

export interface DiscardConfirmProps {
  discard: DiscardConfirmController;
  prompt?: string;
  confirmLabel?: string;
  keepLabel?: string;
  testId?: string;
  confirmTestId?: string;
  keepTestId?: string;
  className?: string;
}

export function DiscardConfirm({
  discard,
  prompt,
  confirmLabel,
  keepLabel,
  testId = 'discard-confirm',
  confirmTestId = 'discard-confirm-discard',
  keepTestId = 'discard-confirm-keep',
  className = '',
}: DiscardConfirmProps) {
  const { t } = useI18n();
  if (!discard.confirming) return null;

  const resolvedPrompt = prompt ?? t('commonDiscardPrompt');
  const resolvedConfirm = confirmLabel ?? t('commonDiscard');
  const resolvedKeep = keepLabel ?? t('commonKeepEditing');

  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      discard.keepEditing();
    }
  };

  return (
    <div
      role="group"
      aria-label={resolvedPrompt}
      className={`sp-confirm ${className}`.trim()}
      data-testid={testId}
    >
      <span>{resolvedPrompt}</span>
      <Button
        ref={discard.keepButtonRef}
        type="button"
        variant="secondary"
        size="sm"
        data-testid={keepTestId}
        onClick={discard.keepEditing}
        onKeyDown={handleKeyDown}
      >
        {resolvedKeep}
      </Button>
      <Button
        type="button"
        variant="danger"
        size="sm"
        data-testid={confirmTestId}
        onClick={discard.confirmDiscard}
        onKeyDown={handleKeyDown}
      >
        {resolvedConfirm}
      </Button>
    </div>
  );
}
