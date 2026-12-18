import { useEffect, type ReactNode } from 'react';
import { Modal } from '@/components/Modal';
import { useI18n } from '@/i18n/useI18n';
import { ErrorBoundary, ErrorPanel, type ErrorFallbackProps } from './ErrorBoundary';
import { recordQaOverlay } from './qaCoverage';

function OverlayFailure({
  failure,
  onClose,
}: {
  failure: ErrorFallbackProps;
  onClose?: (() => void) | undefined;
}) {
  const { t } = useI18n();
  const close = () => {
    onClose?.();
    failure.retry();
  };
  return (
    <Modal
      open
      role="alertdialog"
      ariaLabel={t('renderErrorDialogTitle')}
      className="b-modal--render-error"
      onClose={onClose ? close : failure.retry}
    >
      <ErrorPanel {...failure} layout="dialog" onClose={onClose ? close : undefined} />
    </Modal>
  );
}

export interface OverlayErrorBoundaryProps {
  /** Which dialog, sheet or popover (`shortcuts`, `palette`); the log says `overlay:<name>`. */
  name: string;
  /** Whether it is open — a change renders it again after a failure. */
  open: boolean;
  /** Closes it (its flag in the store). Without one the failure offers "Try again" alone. */
  onClose?: (() => void) | undefined;
  children?: ReactNode;
}

/**
 * The boundary of a dialog, sheet or popover mounted by the shell. One that fails to render is
 * replaced by a small dialog saying so, with "Try again" and "Close" — closing clears the
 * overlay's own open flag, so the next time it is asked for it is rendered afresh. (A failure
 * inside a `Modal`'s content is caught earlier, by the `Modal` itself, and shown in its frame.)
 */
export function OverlayErrorBoundary({ name, open, onClose, children }: OverlayErrorBoundaryProps) {
  useEffect(() => {
    if (open) recordQaOverlay(name);
  }, [name, open]);

  return (
    <ErrorBoundary
      scope="overlay"
      name={name}
      resetKey={open}
      fallback={(failure) => <OverlayFailure failure={failure} onClose={onClose} />}
    >
      {children}
    </ErrorBoundary>
  );
}
