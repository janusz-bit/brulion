import { AlertCircle, AlertTriangle, CheckCircle2, X } from 'lucide-react';
import { useEffect, useLayoutEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import { mayTakeFocus } from '@/shell/focusGuard';
import { Button } from './Button';

function isBlankFocus(el: Element | null): boolean {
  return el === null || el === document.body || el === document.documentElement;
}

export interface ToastItem {
  id: string;
  message: string;
  tone?: 'neutral' | 'success' | 'warning' | 'danger';
  actionLabel?: string;
  onAction?: () => void;
  /** Auto-dismiss timeout in milliseconds (`0` persists until dismissed). */
  durationMs?: number;
  /**
   * The action hands over a text of an encrypted note: the message keeps it while the note is open.
   * A lock takes the action away, and with the text itself gone the message says `goneMessage`.
   */
  secret?: {
    pageId: string;
    actionLabel: string;
    onAction: () => void;
    goneMessage: string;
  };
}

export interface ToastStackProps {
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
  closeLabel: string;
  /** The element to stand in, in place of the corner of the window (`useToastSlot`). */
  slot?: HTMLElement | undefined;
}

export function ToastStack({ toasts, onDismiss, closeLabel, slot }: ToastStackProps) {
  const stackRef = useRef<HTMLDivElement | null>(null);
  const lastOutsideRef = useRef<WeakRef<HTMLElement> | null>(null);
  const returnTargetRef = useRef<WeakRef<HTMLElement> | null>(null);
  const focusedToastIdRef = useRef<string | null>(null);
  const hasToasts = toasts.length > 0;

  const restoreFocusIfLost = () => {
    const target = returnTargetRef.current?.deref() ?? null;
    focusedToastIdRef.current = null;
    returnTargetRef.current = null;
    if (!target || !target.isConnected) return;
    const active = document.activeElement;
    if (!isBlankFocus(active) && active?.isConnected) return;
    if (!mayTakeFocus(target)) return;
    target.focus({ preventScroll: true });
  };
  const restoreRef = useRef(restoreFocusIfLost);
  restoreRef.current = restoreFocusIfLost;

  // Track the element focused before entering a toast so dismissing (or auto-dismissing) that
  // toast while one of its buttons has focus returns focus instead of dropping it to body.
  useEffect(() => {
    if (!hasToasts || typeof document === 'undefined') return;
    const onFocusIn = (event: FocusEvent) => {
      const target = event.target;
      const stack = stackRef.current;
      if (target instanceof HTMLElement && stack?.contains(target)) {
        const toastEl = target.closest<HTMLElement>('[data-toast-id]');
        if (focusedToastIdRef.current === null) {
          const related = event.relatedTarget;
          const prev =
            related instanceof HTMLElement && !stack.contains(related) && !isBlankFocus(related)
              ? related
              : (lastOutsideRef.current?.deref() ?? null);
          returnTargetRef.current =
            prev && prev.isConnected && !stack.contains(prev) && !isBlankFocus(prev)
              ? new WeakRef(prev)
              : null;
        }
        focusedToastIdRef.current = toastEl?.dataset.toastId ?? null;
        return;
      }
      if (target instanceof HTMLElement && !isBlankFocus(target)) {
        lastOutsideRef.current = new WeakRef(target);
      }
      focusedToastIdRef.current = null;
      returnTargetRef.current = null;
    };
    const onPointerDown = (event: PointerEvent) => {
      const stack = stackRef.current;
      if (event.target instanceof Node && !stack?.contains(event.target)) {
        focusedToastIdRef.current = null;
        returnTargetRef.current = null;
      }
    };
    document.addEventListener('focusin', onFocusIn, true);
    document.addEventListener('pointerdown', onPointerDown, true);
    return () => {
      document.removeEventListener('focusin', onFocusIn, true);
      document.removeEventListener('pointerdown', onPointerDown, true);
    };
  }, [hasToasts]);

  useLayoutEffect(() => {
    if (
      focusedToastIdRef.current !== null &&
      !toasts.some((toast) => toast.id === focusedToastIdRef.current)
    ) {
      restoreRef.current();
    }
  }, [toasts]);

  useEffect(
    () => () => {
      if (focusedToastIdRef.current !== null) {
        restoreRef.current();
      }
    },
    [],
  );

  if (toasts.length === 0) {
    return null;
  }

  const stack = (
    <div ref={stackRef} className="b-toast-stack" aria-live="polite" aria-atomic="false">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          data-toast-id={toast.id}
          role="status"
          className={`b-toast ${toast.tone ? `b-toast--${toast.tone}` : ''}`.trim()}
        >
          {/* The tone is a drawn mark in its colour and the message's own words — never a
              coloured edge on the capsule (DESIGN.md: no side stripes; colour is not the only
              cue). */}
          {toast.tone === 'success' ? (
            <CheckCircle2 size={16} className="b-toast__mark" aria-hidden="true" />
          ) : toast.tone === 'warning' ? (
            <AlertTriangle size={16} className="b-toast__mark" aria-hidden="true" />
          ) : toast.tone === 'danger' ? (
            <AlertCircle size={16} className="b-toast__mark" aria-hidden="true" />
          ) : null}
          <span>{toast.message}</span>
          {toast.actionLabel && toast.onAction ? (
            <Button variant="ghost" size="sm" onClick={toast.onAction}>
              {toast.actionLabel}
            </Button>
          ) : null}
          <Button
            variant="icon"
            size="sm"
            aria-label={closeLabel}
            onClick={() => onDismiss(toast.id)}
            icon={<X size={14} />}
          />
        </div>
      ))}
    </div>
  );
  return slot ? createPortal(stack, slot) : stack;
}
