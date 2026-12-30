import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type RefObject,
} from 'react';
import { useI18n } from '@/i18n/useI18n';
import { InlineConfirm } from '@/views/SettingsM7Primitives';
import { deleteFormDraft, putFormDraft } from './sessionDrafts';

const WORK_FOCUS_SELECTOR =
  'input, textarea, select, [contenteditable="true"], .ink-stage, [data-discard-focus-work="true"]';

function isWorkFocusTarget(el: Element | null, container: HTMLElement | null): el is HTMLElement {
  if (!(el instanceof HTMLElement)) return false;
  if (el.closest('.sp-confirm')) return false;
  if (container) {
    if (!container.contains(el)) return false;
  } else if (!el.closest('.b-modal, .as-sheet')) {
    return false;
  }
  return el.matches(WORK_FOCUS_SELECTOR);
}

export interface UseDiscardConfirmOptions {
  dirty: boolean;
  /** Whether the owning dialog/editor is currently open (defaults to `true`). */
  open?: boolean;
  /** While a save/submit request runs, close triggers wait and "Discard" stays disabled. */
  busy?: boolean;
  /** Whether an open dirty dialog participates in quit confirmation (`unsavedDrafts`). Defaults to `true`. */
  askOnQuit?: boolean;
  /** Safe dialog label for the quit question (never private field values). */
  formLabel?: string;
  /** Optional explicit dialog root; otherwise resolved from `fallbackFocusRef`'s `.b-modal, .as-sheet`. */
  scopeRef?: RefObject<HTMLElement | null>;
  /** Work surface (canvas stage or primary field) to focus after "Keep editing" when no field was last used. */
  fallbackFocusRef?: RefObject<HTMLElement | null>;
  onDiscard: () => void;
}

export interface DiscardConfirmController {
  confirming: boolean;
  busy: boolean;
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
  /** Records a work element explicitly (e.g. canvas pointer down where focus did not move). */
  noteWorkFocus: (el: HTMLElement | null) => void;
}

/**
 * Coordinates the "Discard your changes?" question (rendered via `InlineConfirm`) for dialogs
 * holding typed or drawn work:
 * - Clean dialogs close at once with no question.
 * - Dirty dialogs ask on Esc, scrim, Close/Cancel buttons and Android's Back.
 * - While `busy` is true, close triggers do not open the question or close the dialog, and
 *   "Discard" cannot run mid-flight.
 * - `InlineConfirm` focuses the safe "Keep editing" answer on mount; returning via "Keep editing"
 *   or Esc restores focus to the last used work field inside THIS dialog or `fallbackFocusRef`
 *   (never leaving focus on `<body>` after the clicked Close/Cancel button was unmounted).
 * - Repeated close attempts never stack a second question or bypass the open one.
 */
export function useDiscardConfirm({
  dirty,
  open = true,
  busy = false,
  askOnQuit = true,
  formLabel,
  scopeRef,
  fallbackFocusRef,
  onDiscard,
}: UseDiscardConfirmOptions): DiscardConfirmController {
  const formDraftId = useId();
  const [rawConfirming, setRawConfirming] = useState(false);
  if (rawConfirming && (!dirty || !open)) {
    setRawConfirming(false);
  }
  const confirming = rawConfirming && dirty && open;

  const onDiscardRef = useRef(onDiscard);
  onDiscardRef.current = onDiscard;
  const dirtyRef = useRef(dirty);
  dirtyRef.current = dirty;
  const busyRef = useRef(busy);
  busyRef.current = busy;
  const confirmingRef = useRef(confirming);
  confirmingRef.current = confirming;
  const scopeRefHolder = useRef(scopeRef);
  scopeRefHolder.current = scopeRef;
  const fallbackRef = useRef(fallbackFocusRef);
  fallbackRef.current = fallbackFocusRef;

  const lastWorkFocusRef = useRef<HTMLElement | null>(null);
  const pendingActionRef = useRef<(() => void) | null>(null);
  const wasConfirmingRef = useRef(false);

  const resolveDialogContainer = useCallback((): HTMLElement | null => {
    const explicit = scopeRefHolder.current?.current ?? null;
    if (explicit) return explicit;
    const fb = fallbackRef.current?.current ?? null;
    return fb?.closest<HTMLElement>('.b-modal, .as-sheet') ?? null;
  }, []);

  useEffect(() => {
    if (!open) {
      lastWorkFocusRef.current = null;
      return;
    }
    const container = resolveDialogContainer();
    if (!container) return;
    const onFocusIn = (event: FocusEvent) => {
      if (confirmingRef.current) return;
      const target = event.target as Element | null;
      if (isWorkFocusTarget(target, container)) {
        lastWorkFocusRef.current = target;
      }
    };
    container.addEventListener('focusin', onFocusIn, true);
    return () => {
      container.removeEventListener('focusin', onFocusIn, true);
    };
  }, [open, dirty, resolveDialogContainer]);

  const shouldTrackQuit = open && dirty && askOnQuit;

  useEffect(() => {
    if (!shouldTrackQuit) {
      deleteFormDraft(formDraftId);
      return;
    }
    const register = () => {
      putFormDraft(formDraftId, {
        vaultPath: '',
        ...(formLabel ? { name: formLabel } : {}),
      });
    };
    register();
    const container = resolveDialogContainer();
    if (!container) {
      return () => {
        deleteFormDraft(formDraftId);
      };
    }
    // Re-register on edits so a change made after a remembered discard asks again.
    container.addEventListener('input', register, true);
    container.addEventListener('change', register, true);
    return () => {
      container.removeEventListener('input', register, true);
      container.removeEventListener('change', register, true);
      deleteFormDraft(formDraftId);
    };
  }, [shouldTrackQuit, formDraftId, formLabel, resolveDialogContainer]);

  useEffect(() => {
    const wasConfirming = wasConfirmingRef.current;
    wasConfirmingRef.current = confirming;
    if (!confirming && wasConfirming) {
      const container = resolveDialogContainer();
      const last = lastWorkFocusRef.current;
      const fallback = fallbackRef.current?.current ?? null;
      const target =
        last &&
        last.isConnected &&
        (!container || container.contains(last)) &&
        !(last as HTMLInputElement).disabled
          ? last
          : fallback && fallback.isConnected
            ? fallback
            : null;
      if (target) {
        target.focus();
      }
    }
  }, [confirming, resolveDialogContainer]);

  const noteWorkFocus = useCallback((el: HTMLElement | null) => {
    if (el) {
      lastWorkFocusRef.current = el;
    }
  }, []);

  const openQuestion = useCallback(
    (action: (() => void) | null) => {
      if (busyRef.current) return;
      if (confirmingRef.current) {
        return;
      }
      if (typeof document !== 'undefined') {
        const container = resolveDialogContainer();
        if (container && isWorkFocusTarget(document.activeElement, container)) {
          lastWorkFocusRef.current = document.activeElement;
        }
      }
      pendingActionRef.current = action;
      setRawConfirming(true);
    },
    [resolveDialogContainer],
  );

  const keepEditing = useCallback(() => {
    pendingActionRef.current = null;
    setRawConfirming(false);
  }, []);

  const confirmDiscard = useCallback(() => {
    if (busyRef.current) return;
    const action = pendingActionRef.current;
    pendingActionRef.current = null;
    lastWorkFocusRef.current = null;
    wasConfirmingRef.current = false;
    setRawConfirming(false);
    if (action) {
      action();
    } else {
      deleteFormDraft(formDraftId);
      onDiscardRef.current();
    }
  }, [formDraftId]);

  const requestClose = useCallback(() => {
    if (busyRef.current) return;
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
      if (busyRef.current) return;
      if (!dirtyRef.current) {
        action();
        return;
      }
      openQuestion(action);
    },
    [openQuestion],
  );

  const handleEscape = useCallback((): boolean => {
    if (busyRef.current) {
      return true;
    }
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
    lastWorkFocusRef.current = null;
    wasConfirmingRef.current = false;
    setRawConfirming(false);
  }, []);

  return {
    confirming,
    busy,
    requestClose,
    handleEscape,
    guardAction,
    keepEditing,
    confirmDiscard,
    reset,
    noteWorkFocus,
  };
}

export interface DiscardConfirmProps {
  discard: DiscardConfirmController;
  busy?: boolean;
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
  busy,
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

  return (
    <InlineConfirm
      prompt={prompt ?? t('commonDiscardPrompt')}
      confirmLabel={confirmLabel ?? t('commonDiscard')}
      cancelLabel={keepLabel ?? t('commonKeepEditing')}
      busy={busy ?? discard.busy}
      testId={testId}
      confirmTestId={confirmTestId}
      cancelTestId={keepTestId}
      className={className}
      onConfirm={discard.confirmDiscard}
      onCancel={discard.keepEditing}
    />
  );
}
