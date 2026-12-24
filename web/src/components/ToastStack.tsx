import { AlertCircle, AlertTriangle, CheckCircle2, X } from 'lucide-react';
import { createPortal } from 'react-dom';
import { Button } from './Button';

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
  if (toasts.length === 0) {
    return null;
  }

  const stack = (
    <div className="b-toast-stack" aria-live="polite" aria-atomic="false">
      {toasts.map((toast) => (
        <div
          key={toast.id}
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
