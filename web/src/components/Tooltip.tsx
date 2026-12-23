import {
  cloneElement,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type FocusEvent as ReactFocusEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactElement,
} from 'react';
import { createPortal } from 'react-dom';
import { useOverlay } from '@/shell/overlayStack';
import { portalTarget } from './overlay/portalTarget';
import { useAnchoredPosition, type PopoverPlacement } from './overlay/useAnchoredPosition';

export type TooltipSide = 'top' | 'bottom' | 'right';

const SIDE_PLACEMENT: Record<TooltipSide, PopoverPlacement> = {
  top: 'top',
  bottom: 'bottom',
  right: 'right',
};

/**
 * Whether the focus on `target` came from the keyboard rather than a press: the app's
 * `data-input-modality` (set by `installNativeAppFeel`, which also covers WebKitGTK's mouse
 * focus), else `:focus-visible`.
 */
export function isKeyboardFocus(target: HTMLElement): boolean {
  const modality = document.documentElement.dataset.inputModality;
  if (modality === 'pointer') return false;
  if (modality === 'keyboard') return true;
  try {
    if (document.activeElement === target) return target.matches(':focus-visible');
  } catch {
    // `:focus-visible` is not supported here: count the focus as the keyboard's.
    return true;
  }
  return true;
}

export interface TooltipBubbleProps {
  id: string;
  label: string;
  shortcut?: string;
  /** The control it names; the bubble is placed on its `side` and kept inside the window. */
  anchor: HTMLElement | null;
  side?: TooltipSide;
  className?: string;
  /** Drawn in place, unpositioned (the component gallery shows one open beside its control). */
  inline?: boolean;
}

/**
 * The drawn tooltip: a `role="tooltip"` bubble portalled out of clipping ancestors (into the
 * dialog that holds the anchor, else `body`), placed on one side of the anchor and clamped into
 * the window. `Tooltip` shows one on hover and keyboard focus; a control that coordinates several
 * tooltips itself (the rail) draws this one directly.
 */
export function TooltipBubble({
  id,
  label,
  shortcut,
  anchor,
  side = 'top',
  className = '',
  inline = false,
}: TooltipBubbleProps) {
  const ref = useRef<HTMLSpanElement | null>(null);
  const position = useAnchoredPosition(
    ref,
    { element: anchor },
    !inline,
    { width: Math.max(40, label.length * 7 + 20), height: 24 },
    SIDE_PLACEMENT[side],
  );
  const bubble = (
    <span
      ref={ref}
      id={id}
      role="tooltip"
      className={`b-tooltip ${inline ? 'b-tooltip--inline' : ''} ${className}`.replace(/\s+/g, ' ').trim()}
      data-side={side}
      style={inline ? undefined : (position ?? { left: -9999, top: -9999, visibility: 'hidden' })}
    >
      {label}
      {shortcut ? <span className="b-tooltip__shortcut">{shortcut}</span> : null}
    </span>
  );
  if (inline) return bubble;
  const target = portalTarget(anchor);
  return target ? createPortal(bubble, target) : null;
}

type TriggerProps = {
  'aria-describedby'?: string;
  onPointerEnter?: (event: ReactPointerEvent<HTMLElement>) => void;
  onPointerLeave?: (event: ReactPointerEvent<HTMLElement>) => void;
  onPointerDown?: (event: ReactPointerEvent<HTMLElement>) => void;
  onFocus?: (event: ReactFocusEvent<HTMLElement>) => void;
  onBlur?: (event: ReactFocusEvent<HTMLElement>) => void;
  onKeyDown?: (event: ReactKeyboardEvent<HTMLElement>) => void;
};

export interface TooltipProps {
  /** What the control does, in words; never the control's only accessible name. */
  label: string;
  shortcut?: string;
  /** One focusable element (a `Button`, a `<button>`): it gets the handlers and `aria-describedby`. */
  children: ReactElement<TriggerProps>;
  /** Hover delay; keyboard focus shows it at once. */
  delayMs?: number;
  side?: TooltipSide;
  disabled?: boolean;
}

/**
 * Names a control on hover (a mouse or a pen, after `delayMs`) and at once on keyboard focus;
 * never on touch (a phone has no hover) and never after a press. While shown the control is
 * `aria-describedby` the bubble. Escape on the control hides it and is consumed, so a dialog
 * under it stays open; a press anywhere hides it.
 */
export function Tooltip({
  label,
  shortcut,
  children,
  delayMs = 500,
  side = 'top',
  disabled = false,
}: TooltipProps) {
  const id = useId();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const timerRef = useRef<number | null>(null);
  const shown = anchor !== null && !disabled;

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const hide = useCallback(() => {
    clearTimer();
    setAnchor(null);
  }, [clearTimer]);

  useEffect(() => clearTimer, [clearTimer]);

  useEffect(() => {
    if (disabled) hide();
  }, [disabled, hide]);

  useOverlay(shown, {
    blocking: false,
    passive: true,
    onEscape: () => {
      hide();
      return true;
    },
  });

  useEffect(() => {
    if (!shown) return;
    const onPress = () => hide();
    window.addEventListener('pointerdown', onPress, true);
    window.addEventListener('mousedown', onPress, true);
    return () => {
      window.removeEventListener('pointerdown', onPress, true);
      window.removeEventListener('mousedown', onPress, true);
    };
  }, [shown, hide]);

  const own = children.props;
  const describedBy = [own['aria-describedby'], shown ? id : null].filter(Boolean).join(' ');

  const trigger = cloneElement(children, {
    'aria-describedby': describedBy || undefined,
    onPointerEnter: (event: ReactPointerEvent<HTMLElement>) => {
      own.onPointerEnter?.(event);
      if (disabled || event.pointerType === 'touch') return;
      const target = event.currentTarget;
      clearTimer();
      if (delayMs <= 0) {
        setAnchor(target);
        return;
      }
      timerRef.current = window.setTimeout(() => {
        timerRef.current = null;
        setAnchor(target);
      }, delayMs);
    },
    onPointerLeave: (event: ReactPointerEvent<HTMLElement>) => {
      own.onPointerLeave?.(event);
      hide();
    },
    onPointerDown: (event: ReactPointerEvent<HTMLElement>) => {
      own.onPointerDown?.(event);
      hide();
    },
    onFocus: (event: ReactFocusEvent<HTMLElement>) => {
      own.onFocus?.(event);
      if (disabled) return;
      if (isKeyboardFocus(event.currentTarget)) {
        clearTimer();
        setAnchor(event.currentTarget);
      }
    },
    onBlur: (event: ReactFocusEvent<HTMLElement>) => {
      own.onBlur?.(event);
      hide();
    },
    onKeyDown: (event: ReactKeyboardEvent<HTMLElement>) => {
      if (event.key === 'Escape' && shown) {
        // Consumed: the overlay stack leaves a dialog under the control open.
        event.preventDefault();
        hide();
        return;
      }
      own.onKeyDown?.(event);
    },
  });

  return (
    <>
      {trigger}
      {shown && anchor ? (
        <TooltipBubble id={id} label={label} shortcut={shortcut} anchor={anchor} side={side} />
      ) : null}
    </>
  );
}
