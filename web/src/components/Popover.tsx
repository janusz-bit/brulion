import {
  useLayoutEffect,
  useRef,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  type RefObject,
} from 'react';
import { createPortal } from 'react-dom';
import { ViewErrorBoundary } from '@/shell/ErrorBoundary';
import { recordQaMenu } from '@/shell/qaCoverage';
import { useViewport } from '@/shell/useViewport';
import { portalTarget } from './overlay/portalTarget';
import {
  useAnchoredPosition,
  type PopoverAnchor,
  type PopoverPlacement,
} from './overlay/useAnchoredPosition';
import { OVERLAY_ORDER_ATTR, useDismissable } from './overlay/useDismissable';
import { useFocusReturn } from './overlay/useFocusReturn';

export type { PopoverAnchor, PopoverPlacement } from './overlay/useAnchoredPosition';

const FOCUSABLE_SELECTOR = [
  '[role="menuitem"]:not([aria-disabled="true"])',
  '[role="menuitemcheckbox"]:not([aria-disabled="true"])',
  '[role="menuitemradio"]:not([aria-disabled="true"])',
  '[role="option"]:not([aria-disabled="true"])',
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ');

const ROVING_STOP_SELECTOR = [
  '[role="menuitem"][tabindex="0"]',
  '[role="menuitemcheckbox"][tabindex="0"]',
  '[role="menuitemradio"][tabindex="0"]',
  '[role="option"][tabindex="0"]',
].join(', ');

/** Keys a popover's own content uses (lists, fields): they do not reach the components under it. */
const CONTAINED_KEYS = new Set([
  'ArrowUp',
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'Home',
  'End',
  'PageUp',
  'PageDown',
  'Enter',
  'Backspace',
  'Delete',
]);

/** The two looks a popover has today: the editor's menus and the m10a views' popovers. */
export type PopoverLook = 'editor' | 'm10a';

const SURFACE_CLASS: Record<PopoverLook, string> = {
  editor: 'eo-popover',
  m10a: 'm10a-popover',
};

export interface PopoverProps {
  open: boolean;
  onClose: () => void;
  /** A control the popover opens under, or a point (a right-click). */
  anchor: PopoverAnchor | null;
  placement?: PopoverPlacement;
  /** `dialog` is non-modal here (no `aria-modal`): the page under it stays usable. */
  role?: 'dialog' | 'menu' | 'listbox';
  'aria-label': string;
  /**
   * In the phone's shell (`viewport.usesPill`) a popover is a full-width bottom sheet over a scrim
   * (`sheet`, the default) or stays a popover (`popover`).
   */
  phone?: 'sheet' | 'popover';
  /**
   * `fixed` (default) portals out of every clipping ancestor and is placed by the window;
   * `inline` draws it in place, unpositioned and without dismissal (the component gallery).
   */
  strategy?: 'fixed' | 'inline';
  /** Where the focus goes on open: the first item (default), the surface, nowhere, or an element. */
  initialFocus?: 'first' | 'surface' | 'none' | HTMLElement | null;
  /** Where the focus goes back on close; by default the element focused when it opened. */
  returnFocusTo?: HTMLElement | null;
  /** The control that toggles it: pressing it is left to its own handler. */
  triggerRef?: RefObject<HTMLElement | null>;
  /** Close on a window resize or blur too (a menu at a right-click's point). */
  closeOnWindowChange?: boolean;
  /**
   * Close when something outside it scrolls (default). `false` for a list that belongs to a text
   * field: it moves with its anchor, and an answer being written above does not take it away.
   */
  closeOnScroll?: boolean;
  look?: PopoverLook;
  /** Classes on the surface in both forms (popover and phone sheet). */
  className?: string;
  /** Classes on the surface only while it is a popover (a look's own surface classes). */
  popoverClassName?: string;
  testId?: string;
  /** The surface's id, for a field that names it (`aria-controls`). */
  id?: string;
  /** Recorded in `app state`'s QA coverage when it opens. */
  qaName?: string;
  /** Size used to place it before it is first measured. */
  estimatedSize?: { width: number; height: number };
  surfaceRef?: RefObject<HTMLDivElement | null>;
  onKeyDown?: (event: ReactKeyboardEvent<HTMLDivElement>) => void;
  children: ReactNode;
}

/**
 * A non-modal surface anchored to a control or a point: a menu, a list of choices, a small form.
 * Escape and Android's Back close it (top of the overlay stack only), a press or the focus outside
 * closes it, the focus goes in on open and back to the trigger on close, it stays inside the window
 * and off the status bar and the phone's pill, and in the phone's shell it is a bottom sheet.
 */
export function Popover({
  open,
  onClose,
  anchor,
  placement = 'bottom-start',
  role = 'dialog',
  'aria-label': ariaLabel,
  phone = 'sheet',
  strategy = 'fixed',
  initialFocus = 'first',
  returnFocusTo,
  triggerRef,
  closeOnWindowChange = false,
  closeOnScroll = true,
  look = 'editor',
  className = '',
  popoverClassName = '',
  testId,
  id,
  qaName,
  estimatedSize = { width: 240, height: 320 },
  surfaceRef: externalSurfaceRef,
  onKeyDown,
  children,
}: PopoverProps) {
  const viewport = useViewport();
  const ownSurfaceRef = useRef<HTMLDivElement | null>(null);
  const surfaceRef = externalSurfaceRef ?? ownSurfaceRef;
  const inline = strategy === 'inline';
  const live = open && !inline;
  const asSheet = !inline && phone === 'sheet' && viewport.usesPill;

  const effectiveAnchor: PopoverAnchor | null =
    anchor && 'element' in anchor && !anchor.element && triggerRef ? { ref: triggerRef } : anchor;

  const order = useDismissable(live, surfaceRef, onClose, {
    triggerRef,
    closeOnWindowChange,
    closeOnScroll: closeOnScroll && !asSheet,
  });
  useFocusReturn(live, surfaceRef, returnFocusTo);
  const position = useAnchoredPosition(
    surfaceRef,
    effectiveAnchor,
    live && !asSheet,
    estimatedSize,
    placement,
  );

  const initialFocusRef = useRef(initialFocus);
  initialFocusRef.current = initialFocus;
  useLayoutEffect(() => {
    if (!live) return;
    if (qaName) recordQaMenu(qaName);
    const surface = surfaceRef.current;
    if (!surface) return;
    const wanted = initialFocusRef.current;
    if (wanted === 'none') return;
    if (wanted instanceof HTMLElement) {
      wanted.focus();
      return;
    }
    const active = document.activeElement;
    if (active && surface.contains(active)) return;
    if (wanted === 'first' || wanted === null) {
      // A roving list (a menu, a listbox) names its stop with tabindex 0.
      const first =
        surface.querySelector<HTMLElement>(ROVING_STOP_SELECTOR) ??
        surface.querySelector<HTMLElement>(FOCUSABLE_SELECTOR);
      if (first) {
        first.focus();
        return;
      }
    }
    surface.focus();
  }, [live, qaName, surfaceRef]);

  // A trigger that went away while open (a row scrolled out of a virtual list, a view switched):
  // close, and never refocus the detached node (useFocusReturn checks `isConnected`).
  const hadAnchorRef = useRef(false);
  const anchorEl =
    effectiveAnchor !== null && 'ref' in effectiveAnchor
      ? effectiveAnchor.ref.current
      : effectiveAnchor !== null && 'element' in effectiveAnchor
        ? effectiveAnchor.element
        : undefined;
  useLayoutEffect(() => {
    if (!live || anchorEl === undefined) {
      hadAnchorRef.current = false;
      return;
    }
    if (anchorEl && anchorEl.isConnected) {
      hadAnchorRef.current = true;
    } else if (hadAnchorRef.current) {
      hadAnchorRef.current = false;
      onClose();
    }
  });

  // A popover is portalled, but React still bubbles its events to the components that render it
  // (an outliner, a tree with keys of its own): the keys it uses stay inside it. Escape typed in it
  // closes it here, so a dialog or an editor under it never sees that Escape; keys with a modifier
  // (Ctrl+K) and Tab go on, so the app's shortcuts and the focus order still work.
  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    onKeyDown?.(event);
    if (inline) return;
    if (event.key === 'Escape') {
      if (!event.defaultPrevented) {
        event.preventDefault();
        onClose();
      }
      event.stopPropagation();
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (CONTAINED_KEYS.has(event.key) || event.key.length === 1) event.stopPropagation();
  };

  if (!open) return null;

  const anchorElement =
    effectiveAnchor && 'ref' in effectiveAnchor
      ? effectiveAnchor.ref.current
      : effectiveAnchor && 'element' in effectiveAnchor
        ? effectiveAnchor.element
        : (triggerRef?.current ?? null);
  const lookClass = SURFACE_CLASS[look];
  const surfaceClass = asSheet
    ? `eo-sheet b-popover-sheet ${className}`
    : `${lookClass} b-popover ${inline ? 'b-popover--inline' : ''} ${popoverClassName} ${className}`;
  const style: CSSProperties | undefined = inline || asSheet
    ? undefined
    : { position: 'fixed', ...(position ?? { left: -9999, top: -9999, visibility: 'hidden' }) };

  const surface = (
    // oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- a dialog/menu/listbox popover contains its own keys so React portal events do not leak to the owner; oxlint does not narrow dynamic role props
    <div
      ref={surfaceRef}
      id={id}
      className={surfaceClass.replace(/\s+/g, ' ').trim()}
      role={role}
      aria-label={ariaLabel}
      tabIndex={-1}
      data-testid={testId}
      data-placement={asSheet ? 'sheet' : inline ? 'inline' : placement}
      {...{ [OVERLAY_ORDER_ATTR]: live ? order : undefined }}
      style={style}
      onKeyDown={handleKeyDown}
      onContextMenu={(event) => {
        if (!inline) event.preventDefault();
      }}
    >
      {asSheet ? <div className="eo-sheet__grabber" aria-hidden="true" /> : null}
      <ViewErrorBoundary scope="dialog" name={ariaLabel} layout="dialog" onClose={onClose}>
        {children}
      </ViewErrorBoundary>
    </div>
  );

  if (inline) return surface;

  const node = asSheet ? (
    <div
      className="eo-sheet-backdrop b-popover-backdrop"
      role="presentation"
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      {surface}
    </div>
  ) : (
    surface
  );

  const target = portalTarget(anchorElement);
  return target ? createPortal(node, target) : node;
}
