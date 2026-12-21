import {
  useCallback,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
  type SyntheticEvent,
} from 'react';
import { useLongPress, type LongPressHandlers } from '@/components';

/** Where a context menu of one item of a list is open, and for which item. */
export interface ItemMenuState<T> {
  x: number;
  y: number;
  /** The row the menu was opened from: the focus goes back to it when the menu closes. */
  returnFocusTo: HTMLElement | null;
  payload: T;
}

/** Handlers to spread on one item: right-click, ContextMenu / Shift+F10, touch long press. */
export interface ItemMenuTriggerProps extends LongPressHandlers {
  onContextMenu: (event: ReactMouseEvent<HTMLElement>) => void;
  onKeyDown: (event: ReactKeyboardEvent<HTMLElement>) => void;
}

/** `useItemContextMenu(...).bind`: the trigger handlers for one item (none when it has no menu). */
export type BindItemMenu<T> = (item: T) => Partial<ItemMenuTriggerProps>;

/** Text fields keep the system's own menu (cut, copy, paste, spelling). */
function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return !target.readOnly && !target.disabled;
  }
  if (target instanceof HTMLElement && target.isContentEditable) return true;
  return Boolean(target.closest('input, textarea, [contenteditable="true"], [contenteditable=""]'));
}

/** A selected piece of text keeps the system's menu too (copy it). */
export function hasTextSelection(): boolean {
  try {
    const selection = window.getSelection?.();
    return Boolean(selection && !selection.isCollapsed && selection.toString().trim().length > 0);
  } catch {
    return false;
  }
}

/**
 * Where the focus goes back to when the menu of `row` closes: the control inside it that has the
 * focus, else the row itself when it can take it, else the row's first control (a tab is a plain
 * element around its buttons).
 */
function focusTargetOf(row: HTMLElement): HTMLElement {
  const active = document.activeElement;
  if (active instanceof HTMLElement && active !== row && row.contains(active)) return active;
  const focusable = 'button, a[href], [tabindex]:not([tabindex="-1"])';
  if (row.matches(focusable)) return row;
  return row.querySelector<HTMLElement>(focusable) ?? row;
}

/** True while a pointer drag (`utils/pointerDnd.ts`) is underway. */
export function isPointerDragActive(): boolean {
  return typeof document !== 'undefined' && document.documentElement.dataset.dndActive === 'true';
}

const claimedLongPressEvents = new WeakSet<Event>();

/**
 * Mark a touch `pointerdown` native event as handled by an inner long-press surface without
 * calling `stopPropagation()`, so bubble-phase window listeners (such as AppLock inactivity
 * tracking in `AppShell.tsx`) still observe every touch while outer long-press wrappers skip it.
 */
export function claimLongPressEvent(nativeEvent: Event): void {
  claimedLongPressEvents.add(nativeEvent);
}

/** True when an inner surface already started a long press for this `pointerdown` native event. */
export function isLongPressEventClaimed(nativeEvent: Event): boolean {
  return claimedLongPressEvents.has(nativeEvent);
}

/** Over an editable field or a selected piece of text the system's own menu stays. */
export function keepsSystemContextMenu(target: EventTarget | null): boolean {
  return isEditableTarget(target) || hasTextSelection();
}

/** The ContextMenu key and Shift+F10 (with no extra modifiers) open a context menu from the keyboard. */
export function isContextMenuKey(event: {
  key: string;
  shiftKey: boolean;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
}): boolean {
  if (event.ctrlKey || event.metaKey || event.altKey) return false;
  return event.key === 'ContextMenu' || (event.key === 'F10' && event.shiftKey);
}

const ALWAYS_HAS_MENU = () => true;

/**
 * One context menu for a list of items, each with its own payload. The surface renders a single
 * `Menu` from `menuState` (anchored at `menuState`, `returnFocusTo={menuState.returnFocusTo}`) and
 * spreads `bind(item)` on every row. `bind` returns nothing for an item that has no menu
 * (`hasMenu(item)` is false), so its right-click is left alone: the block menu behind it still
 * opens, or the system's own menu shows.
 *
 * It opens on a right-click, on the ContextMenu key and Shift+F10 (at the row's lower left corner)
 * and on a touch held for half a second (a sheet on the phone). Over an editable field and with a
 * selected piece of text the system's menu stays.
 */
export function useItemContextMenu<T>(hasMenu: (item: T) => boolean = ALWAYS_HAS_MENU) {
  const [menuState, setMenuState] = useState<ItemMenuState<T> | null>(null);

  const openAt = useCallback((payload: T, x: number, y: number, returnFocusTo: HTMLElement | null) => {
    setMenuState({ payload, x, y, returnFocusTo });
  }, []);
  const close = useCallback(() => setMenuState(null), []);

  const longPress = useLongPress<T>((payload, at, target) => {
    if (isPointerDragActive() || hasTextSelection()) return;
    openAt(payload, at.x, at.y, focusTargetOf(target));
  });

  const bind = useCallback(
    (item: T): Partial<ItemMenuTriggerProps> => {
      if (!hasMenu(item)) return {};
      const press = longPress.bind(item);
      return {
        ...press,
        // A finger held in a text field is the system's (selection handles, its own menu).
        onPointerDown: (event) => {
          if (
            isPointerDragActive() ||
            isEditableTarget(event.target) ||
            isLongPressEventClaimed(event.nativeEvent)
          ) {
            return;
          }
          // Mark touch pointerdown as claimed without stopping propagation: bubble-phase window
          // listeners (AppLock inactivity timer) keep seeing touches while outer long-press
          // ancestors (such as a table header wrapping a link) skip starting a second timer.
          if (event.pointerType === 'touch') {
            claimLongPressEvent(event.nativeEvent);
          }
          press.onPointerDown(event);
        },
        onContextMenu: (event) => {
          if (isPointerDragActive()) {
            event.preventDefault();
            event.stopPropagation();
            return;
          }
          if (keepsSystemContextMenu(event.target)) return;
          event.preventDefault();
          event.stopPropagation();
          // Android sends a `contextmenu` for the press the long press already answered.
          if (longPress.justFired()) return;
          openAt(item, event.clientX, event.clientY, focusTargetOf(event.currentTarget));
        },
        onKeyDown: (event) => {
          if (!isContextMenuKey(event) || isEditableTarget(event.target)) return;
          event.preventDefault();
          event.stopPropagation();
          if (isPointerDragActive()) return;
          const rect = event.currentTarget.getBoundingClientRect();
          openAt(item, rect.left, rect.bottom, focusTargetOf(event.currentTarget));
        },
      };
    },
    [hasMenu, longPress, openAt],
  );

  return { menuState, open: openAt, close, bind };
}

const stopReactBubbling = (event: SyntheticEvent) => event.stopPropagation();
const stopContextMenuKeyBubbling = (event: ReactKeyboardEvent<HTMLElement>) => {
  if (isContextMenuKey(event)) {
    event.preventDefault();
    event.stopPropagation();
  }
};

/**
 * Wraps a `Menu` rendered inside a clickable row (a link in a block): a portal's events still
 * bubble through the React tree, so a click on a menu item would otherwise also reach the row's
 * own handlers (a block's click opens its editor). The wrapper adds no box of its own.
 */
export function MenuEventShield({ children }: { children: ReactNode }) {
  return (
    <span
      role="presentation"
      style={{ display: 'contents' }}
      onClick={stopReactBubbling}
      onDoubleClick={stopReactBubbling}
      onMouseDown={stopReactBubbling}
      onPointerDown={stopReactBubbling}
      onContextMenu={stopReactBubbling}
      onKeyDown={stopContextMenuKeyBubbling}
    >
      {children}
    </span>
  );
}
