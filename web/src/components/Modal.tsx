import {
  useCallback,
  useEffect,
  useRef,
  type KeyboardEventHandler,
  type MouseEventHandler,
  type PointerEventHandler,
  type ReactNode,
  type RefObject,
  type TouchEventHandler,
} from 'react';
import { createPortal } from 'react-dom';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { ViewErrorBoundary } from '@/shell/ErrorBoundary';
import { useOverlay } from '@/shell/overlayStack';
import { useFocusReturn } from './overlay/useFocusReturn';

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
  /** Optional Android Back interceptor; return `true` if handled, `false` to let it propagate. */
  onBack?: () => boolean | void;
  /** Accessible name (optional when `ariaLabelledBy` is provided). */
  ariaLabel?: string;
  /** Id of the heading or element that labels the dialog. */
  ariaLabelledBy?: string;
  role?: 'dialog' | 'alertdialog';
  children: ReactNode;
  className?: string;
  /** Additional classes applied to the backdrop wrapper. */
  backdropClassName?: string;
  /** Optional `data-testid` on the backdrop wrapper. */
  backdropTestId?: string;
  /** Omit default `.b-modal` / `.b-modal-backdrop` styling for custom-framed overlays. */
  bare?: boolean;
  /** Optional `data-testid` on the dialog element. */
  testId?: string;
  /** Optional extra `data-*` attributes on the dialog element. */
  dialogData?: Record<`data-${string}`, string | undefined>;
  /** Optional external ref to the dialog element. */
  dialogRef?: RefObject<HTMLDivElement | null>;
  /** Optional ref populated with the registered overlay-stack id. */
  overlayIdRef?: RefObject<string | null>;
  /** Where focus returns on close; defaults to the element focused when opened. */
  returnFocusTo?: HTMLElement | null;
  /** Optional event handlers forwarded to the dialog element. */
  onKeyDown?: KeyboardEventHandler<HTMLDivElement>;
  onTouchStart?: TouchEventHandler<HTMLDivElement>;
  onTouchEnd?: TouchEventHandler<HTMLDivElement>;
  onMouseMove?: MouseEventHandler<HTMLDivElement>;
  onClick?: MouseEventHandler<HTMLDivElement>;
  onDoubleClick?: MouseEventHandler<HTMLDivElement>;
  onPointerDown?: PointerEventHandler<HTMLDivElement>;
  onMouseDown?: MouseEventHandler<HTMLDivElement>;
  /** Whether pressing the backdrop triggers escape/close (default `true`). */
  dismissOnBackdrop?: boolean;
  /** Override Android Back handler priority (default `BACK_PRIORITY.MODAL`). */
  backPriority?: number;
  /** When `false`, pauses overlay & Back registration while keeping focus return tied to `open`. */
  active?: boolean;
  /** Whether `Modal` moves initial focus inside on open (default `'auto'`). */
  initialFocus?: 'auto' | 'none';
  /** Whether `Modal` returns focus on close via `useFocusReturn` (default `true`). */
  restoreFocus?: boolean;
  /** Override overlay-stack Tab trap, or pass `false` when the dialog traps Tab in `onKeyDown`. */
  onTab?: ((event: KeyboardEvent) => void) | false;
}

/** Keeps Tab and Shift+Tab inside `currentDialog` (`useOverlay`'s `onTab`). */
export function trapTab(event: KeyboardEvent, currentDialog: HTMLElement | null): void {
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
}

export function Modal({
  open,
  onClose,
  onEscape,
  onBack,
  ariaLabel,
  ariaLabelledBy,
  role = 'dialog',
  children,
  className = '',
  backdropClassName = '',
  backdropTestId,
  bare = false,
  testId,
  dialogData,
  dialogRef: externalDialogRef,
  overlayIdRef,
  returnFocusTo,
  onKeyDown,
  onTouchStart,
  onTouchEnd,
  onMouseMove,
  onClick,
  onDoubleClick,
  onPointerDown,
  onMouseDown,
  dismissOnBackdrop = true,
  backPriority = BACK_PRIORITY.MODAL,
  active = true,
  initialFocus = 'auto',
  restoreFocus = true,
  onTab: customOnTab,
}: ModalProps) {
  const internalDialogRef = useRef<HTMLDivElement | null>(null);
  const dialogRef = externalDialogRef ?? internalDialogRef;
  const onCloseRef = useRef(onClose);
  const onEscapeRef = useRef(onEscape);
  const onBackRef = useRef(onBack);
  onCloseRef.current = onClose;
  onEscapeRef.current = onEscape;
  onBackRef.current = onBack;

  const handleEscapeOrBack = useCallback(() => {
    if (onEscapeRef.current && onEscapeRef.current() === true) {
      return;
    }
    onCloseRef.current();
  }, []);

  const handleBack = useCallback(() => {
    if (onBackRef.current) {
      return onBackRef.current();
    }
    handleEscapeOrBack();
  }, [handleEscapeOrBack]);

  const handleTabTrap = useCallback(
    (event: KeyboardEvent) => {
      if (typeof customOnTab === 'function') {
        customOnTab(event);
      } else {
        trapTab(event, dialogRef.current);
      }
    },
    [customOnTab, dialogRef],
  );

  useAndroidBackHandler(open && active, backPriority, handleBack);
  const overlayId = useOverlay(open && active, {
    blocking: true,
    onEscape: handleEscapeOrBack,
    onTab: customOnTab === false ? undefined : handleTabTrap,
  });
  if (overlayIdRef) {
    overlayIdRef.current = overlayId;
  }

  // The focus goes back where it was when the dialog opened (`useFocusReturn`, shared with
  // `Popover`); it is recorded before the dialog moves the focus inside below.
  useFocusReturn(open && restoreFocus, dialogRef, returnFocusTo);

  useEffect(() => {
    if (!open || initialFocus === 'none') return;
    const dialog = dialogRef.current;
    const currentActive = document.activeElement;
    if (dialog && (!currentActive || !dialog.contains(currentActive))) {
      const autoFocusTarget = dialog.querySelector<HTMLElement>('[autofocus]');
      if (autoFocusTarget && typeof autoFocusTarget.focus === 'function') {
        autoFocusTarget.focus();
      } else {
        dialog.focus();
      }
    }
  }, [open, initialFocus, dialogRef]);

  if (!open) {
    return null;
  }

  const boundaryName = ariaLabel ?? '';
  const dialogClass = bare ? className.trim() : `b-modal ${className}`.trim();
  const dialogContent = (
    /* A dialog whose content fails to render says so in its own frame and can be closed. */
    <ViewErrorBoundary
      scope="dialog"
      name={boundaryName}
      layout="dialog"
      onClose={handleEscapeOrBack}
    >
      {children}
    </ViewErrorBoundary>
  );
  const dialogProps = {
    ref: dialogRef,
    'aria-modal': true as const,
    'aria-label': ariaLabelledBy ? undefined : ariaLabel,
    'aria-labelledby': ariaLabelledBy,
    'data-testid': testId,
    ...dialogData,
    tabIndex: -1,
    className: dialogClass,
    onKeyDown,
    onTouchStart,
    onTouchEnd,
    onMouseMove,
    onClick,
    onDoubleClick,
    onPointerDown,
    onMouseDown,
  };
  const dialogNode =
    role === 'alertdialog' ? (
      <div role="alertdialog" {...dialogProps}>
        {dialogContent}
      </div>
    ) : (
      <div role="dialog" {...dialogProps}>
        {dialogContent}
      </div>
    );

  const wrapperClass = bare
    ? backdropClassName.trim()
    : `b-modal-backdrop ${backdropClassName}`.trim();

  const modalNode =
    bare && !wrapperClass ? (
      dialogNode
    ) : (
      <div
        className={wrapperClass}
        role="presentation"
        data-testid={backdropTestId}
        onMouseDown={(event) => {
          if (dismissOnBackdrop && event.target === event.currentTarget) {
            // Prevent the press from moving focus away from an active confirmation button.
            event.preventDefault();
            handleEscapeOrBack();
          }
        }}
      >
        {dialogNode}
      </div>
    );

  if (typeof document !== 'undefined' && document.body) {
    return createPortal(modalNode, document.body);
  }

  return modalNode;
}
