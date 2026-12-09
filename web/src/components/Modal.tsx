import { useEffect, useRef, type ReactNode } from 'react';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ');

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

  const handleEscapeOrBack = () => {
    if (onEscape && onEscape() === true) {
      return;
    }
    onClose();
  };

  useAndroidBackHandler(open, BACK_PRIORITY.MODAL, handleEscapeOrBack);

  useEffect(() => {
    if (!open) return;
    const active = document.activeElement;
    previouslyFocusedRef.current = active instanceof HTMLElement ? active : null;

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        if (onEscape && onEscape() === true) {
          return;
        }
        onClose();
        return;
      }
      if (event.key === 'Tab') {
        const dialog = dialogRef.current;
        if (!dialog) return;
        const focusables = Array.from(
          dialog.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR),
        ).filter((el) => el.offsetParent !== null || el === document.activeElement);
        if (focusables.length === 0) {
          event.preventDefault();
          dialog.focus();
          return;
        }
        const first = focusables[0]!;
        const last = focusables[focusables.length - 1]!;
        const current = document.activeElement as HTMLElement | null;
        if (event.shiftKey) {
          if (!current || current === first || !dialog.contains(current)) {
            event.preventDefault();
            last.focus();
          }
        } else if (!current || current === last || !dialog.contains(current)) {
          event.preventDefault();
          first.focus();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      const prev = previouslyFocusedRef.current;
      previouslyFocusedRef.current = null;
      if (
        prev &&
        prev.isConnected &&
        (document.activeElement === null || document.activeElement === document.body)
      ) {
        prev.focus();
      }
    };
  }, [open, onClose, onEscape]);

  if (!open) {
    return null;
  }

  return (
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
        {children}
      </div>
    </div>
  );
}
