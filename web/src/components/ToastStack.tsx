import { X } from 'lucide-react';
import { Button } from './Button';

export interface ToastItem {
  id: string;
  message: string;
  tone?: 'neutral' | 'success' | 'warning' | 'danger';
  actionLabel?: string;
  onAction?: () => void;
  /** Auto-dismiss timeout in milliseconds (`0` persists until dismissed). */
  durationMs?: number;
}

export interface ToastStackProps {
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
  closeLabel: string;
}

export function ToastStack({ toasts, onDismiss, closeLabel }: ToastStackProps) {
  if (toasts.length === 0) {
    return null;
  }

  return (
    <div className="b-toast-stack" aria-live="polite" aria-atomic="false">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          role="status"
          className={`b-toast ${toast.tone ? `b-toast--${toast.tone}` : ''}`.trim()}
        >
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
}
