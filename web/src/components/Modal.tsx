import { useEffect, useRef, type ReactNode } from 'react';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';

export interface ModalProps {
  open: boolean;
  onClose: () => void;
  ariaLabel: string;
  children: ReactNode;
  className?: string;
}

export function Modal({ open, onClose, ariaLabel, children, className = '' }: ModalProps) {
  const previouslyFocusedRef = useRef<HTMLElement | null>(null);
  useAndroidBackHandler(open, BACK_PRIORITY.MODAL, onClose);

  useEffect(() => {
    if (!open) return;
    const active = document.activeElement;
    previouslyFocusedRef.current = active instanceof HTMLElement ? active : null;

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        onClose();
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
  }, [open, onClose]);

  if (!open) {
    return null;
  }

  return (
    <div
      className="b-modal-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
    >
      <div
        role="dialog"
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
