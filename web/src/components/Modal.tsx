import { useCallback, useEffect, useRef, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { ViewErrorBoundary } from '@/shell/ErrorBoundary';
import { useOverlay } from '@/shell/overlayStack';

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ');

let openModalCount = 0;

export interface ModalProps {
  open: boolean;
  onClose: () => void;
  /** Optional Escape interceptor; return `true` to prevent closing the modal. */
  onEscape?: () => boolean | void;
  ariaLabel: string;
  role?: 'dialog' | 'alertdialog';
  children: ReactNode;
  className?: string;
}

export function Modal({
  open,
  onClose,
  onEscape,
  ariaLabel,
  role = 'dialog',
  children,
  className = '',
}: ModalProps) {
  const previouslyFocusedRef = useRef<HTMLElement | null>(null);
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const onCloseRef = useRef(onClose);
  const onEscapeRef = useRef(onEscape);
  onCloseRef.current = onClose;
  onEscapeRef.current = onEscape;

  const handleEscapeOrBack = useCallback(() => {
    if (onEscapeRef.current && onEscapeRef.current() === true) {
      return;
    }
    onCloseRef.current();
  }, []);

  const handleTabTrap = useCallback((event: KeyboardEvent) => {
    const currentDialog = dialogRef.current;
    if (!currentDialog) return;
    const focusables = Array.from(
      currentDialog.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR),
    ).filter((el) => el.offsetParent !== null || el === document.activeElement);
    if (focusables.length === 0) {
      event.preventDefault();
      currentDialog.focus();
      return;
    }
    const first = focusables[0]!;
    const last = focusables[focusables.length - 1]!;
    const current = document.activeElement as HTMLElement | null;
    if (event.shiftKey) {
      if (!current || current === first || !currentDialog.contains(current)) {
        event.preventDefault();
        last.focus();
      }
    } else if (!current || current === last || !currentDialog.contains(current)) {
      event.preventDefault();
      first.focus();
    }
  }, []);

  useAndroidBackHandler(open, BACK_PRIORITY.MODAL, handleEscapeOrBack);
  useOverlay(open, {
    blocking: true,
    onEscape: handleEscapeOrBack,
    onTab: handleTabTrap,
  });

  useEffect(() => {
    if (!open || typeof document === 'undefined') return;
    openModalCount += 1;
    document.documentElement.dataset.modalOpen = 'true';
    return () => {
      openModalCount = Math.max(0, openModalCount - 1);
      if (openModalCount === 0) {
        delete document.documentElement.dataset.modalOpen;
      }
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const dialog = dialogRef.current;
    const active = document.activeElement;
    previouslyFocusedRef.current =
      active instanceof HTMLElement && (!dialog || !dialog.contains(active)) ? active : null;

    if (dialog && (!active || !dialog.contains(active))) {
      const autoFocusTarget = dialog.querySelector<HTMLElement>('[autofocus]');
      if (autoFocusTarget && typeof autoFocusTarget.focus === 'function') {
        autoFocusTarget.focus();
      } else {
        dialog.focus();
      }
    }

    return () => {
      const prev = previouslyFocusedRef.current;
      previouslyFocusedRef.current = null;
      const currentActive = document.activeElement;
      if (
        prev &&
        prev.isConnected &&
        (currentActive === null ||
          currentActive === document.body ||
          (dialog && dialog.contains(currentActive)))
      ) {
        prev.focus();
      }
    };
  }, [open]);

  if (!open) {
    return null;
  }

  const modalNode = (
    <div
      className="b-modal-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          handleEscapeOrBack();
        }
      }}
    >
      <div
        ref={dialogRef}
        role={role}
        aria-modal="true"
        aria-label={ariaLabel}
        tabIndex={-1}
        className={`b-modal ${className}`.trim()}
      >
        {/* A dialog whose content fails to render says so in its own frame and can be closed. */}
        <ViewErrorBoundary
          scope="dialog"
          name={ariaLabel}
          layout="dialog"
          onClose={handleEscapeOrBack}
        >
          {children}
        </ViewErrorBoundary>
      </div>
    </div>
  );

  if (typeof document !== 'undefined' && document.body) {
    return createPortal(modalNode, document.body);
  }

  return modalNode;
}
