import { Check } from 'lucide-react';
import {
  Fragment,
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from 'react';
import { Popover, type PopoverLook, type PopoverProps } from './Popover';

interface MenuEntryBase {
  id: string;
  disabled?: boolean;
}

export interface MenuItemEntry extends MenuEntryBase {
  kind?: 'item';
  label: string;
  icon?: ReactNode;
  /** A key or a short hint shown at the row's end (`Ctrl+K`, `TODO`). */
  shortcut?: string;
  danger?: boolean;
  /** Keeps the menu open after the click (the first press of a two-step action). */
  keepOpen?: boolean;
  run: () => void;
}

export interface MenuCheckEntry extends MenuEntryBase {
  kind: 'checkbox' | 'radio';
  label: string;
  checked: boolean;
  icon?: ReactNode;
  shortcut?: string;
  keepOpen?: boolean;
  run: () => void;
}

export interface MenuSeparatorEntry {
  kind: 'separator';
  id: string;
}

export interface MenuGroupEntry {
  kind: 'group';
  id: string;
  label: string;
  entries: MenuEntry[];
}

export type MenuEntry = MenuItemEntry | MenuCheckEntry | MenuSeparatorEntry | MenuGroupEntry;

type ActionEntry = MenuItemEntry | MenuCheckEntry;

export interface MenuProps extends Omit<PopoverProps, 'role' | 'children' | 'onKeyDown' | 'surfaceRef'> {
  entries: MenuEntry[];
  /** Each item's `data-testid` is `${itemTestIdPrefix}${entry.id}`. */
  itemTestIdPrefix?: string;
}

interface Classes {
  item: string;
  danger: string;
  icon: string;
  text: string;
  hint: string;
  check: string;
  sep: string;
  label: string;
  group: string;
}

const CLASSES: Record<PopoverLook, Classes> = {
  editor: {
    item: 'eo-menu__item',
    danger: 'eo-menu__item--danger',
    icon: 'eo-menu__icon',
    text: 'eo-menu__text',
    hint: 'eo-menu__hint',
    check: 'eo-menu__check',
    sep: 'eo-menu__sep',
    label: 'eo-menu__label',
    group: 'eo-menu__group',
  },
  m10a: {
    item: 'm10a-menu__item',
    danger: 'm10a-menu__item--danger',
    icon: 'b-menu__icon',
    text: 'b-menu__text',
    hint: 'm10a-menu__trail',
    check: 'm10a-menu__trail',
    sep: 'm10a-menu__divider',
    label: 'm10a-label b-menu__label',
    group: 'b-menu__group',
  },
};

function flattenActions(entries: MenuEntry[]): ActionEntry[] {
  const out: ActionEntry[] = [];
  for (const entry of entries) {
    if (entry.kind === 'separator') continue;
    if (entry.kind === 'group') out.push(...flattenActions(entry.entries));
    else out.push(entry);
  }
  return out;
}

/** Where the roving focus starts: the checked choice of a menu of radio items, else the first enabled item. */
function firstEnabledIndex(actions: ActionEntry[]): number {
  if (actions.length > 0 && actions.every((a) => a.kind === 'radio')) {
    const checked = actions.findIndex((a) => !a.disabled && (a as MenuCheckEntry).checked);
    if (checked >= 0) return checked;
  }
  return Math.max(0, actions.findIndex((a) => !a.disabled));
}

/**
 * A menu of actions on a `Popover` (`role="menu"`): items, checkbox and radio items, separators
 * and labelled groups. One Tab stop with a roving focus: the arrows (wrapping, skipping disabled
 * items), Home and End move it, a letter jumps to the next item starting with it, Enter and Space
 * run the item and close the menu (unless `keepOpen`), Escape and Android's Back close it, Tab
 * closes it and lets the focus move on. Disabled items stay in the list for screen readers.
 */
export function Menu({
  entries,
  itemTestIdPrefix,
  look = 'editor',
  open,
  onClose,
  className = '',
  ...popoverProps
}: MenuProps) {
  const surfaceRef = useRef<HTMLDivElement | null>(null);
  const itemRefs = useRef(new Map<string, HTMLButtonElement>());
  const actions = flattenActions(entries);
  const [activeId, setActiveId] = useState<string | null>(null);
  const classes = CLASSES[look];
  const inline = popoverProps.strategy === 'inline';

  // The roving stop starts on the checked item (a radio menu), else the first enabled one; it is
  // forgotten when the menu closes.
  useEffect(() => {
    if (!open) setActiveId(null);
  }, [open]);
  const currentId =
    activeId && actions.some((a) => a.id === activeId && !a.disabled)
      ? activeId
      : (actions[firstEnabledIndex(actions)]?.id ?? null);

  const focusAction = useCallback((entry: ActionEntry | undefined) => {
    if (!entry) return;
    setActiveId(entry.id);
    itemRefs.current.get(entry.id)?.focus();
  }, []);

  const step = (from: number, delta: 1 | -1): ActionEntry | undefined => {
    const n = actions.length;
    for (let i = 1; i <= n; i += 1) {
      const candidate = actions[(from + delta * i + n * n) % n];
      if (candidate && !candidate.disabled) return candidate;
    }
    return undefined;
  };

  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (actions.length === 0) return;
    const index = Math.max(
      0,
      actions.findIndex((a) => a.id === currentId),
    );
    switch (event.key) {
      case 'ArrowDown':
        event.preventDefault();
        focusAction(step(index, 1));
        return;
      case 'ArrowUp':
        event.preventDefault();
        focusAction(step(index, -1));
        return;
      case 'Home':
        event.preventDefault();
        focusAction(actions.find((a) => !a.disabled));
        return;
      case 'End':
        event.preventDefault();
        focusAction([...actions].reverse().find((a) => !a.disabled));
        return;
      case 'Tab':
        // Close and let the browser move the focus on from the control that opened the menu.
        onClose();
        return;
      default:
        break;
    }
    if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      const letter = event.key.toLocaleLowerCase();
      if (letter.trim() === '') return;
      const n = actions.length;
      for (let i = 1; i <= n; i += 1) {
        const candidate = actions[(index + i) % n];
        if (
          candidate &&
          !candidate.disabled &&
          candidate.label.trim().toLocaleLowerCase().startsWith(letter)
        ) {
          event.preventDefault();
          focusAction(candidate);
          return;
        }
      }
    }
  };

  const activate = (entry: ActionEntry) => {
    if (entry.disabled) return;
    entry.run();
    if (!entry.keepOpen) onClose();
  };

  const renderAction = (entry: ActionEntry) => {
    const isCheck = entry.kind === 'checkbox' || entry.kind === 'radio';
    const role =
      entry.kind === 'checkbox'
        ? 'menuitemcheckbox'
        : entry.kind === 'radio'
          ? 'menuitemradio'
          : 'menuitem';
    const danger = !isCheck && (entry as MenuItemEntry).danger;
    const cls = [
      classes.item,
      danger ? classes.danger : '',
      look === 'editor' && entry.id === currentId ? 'eo-menu__item--active' : '',
    ]
      .filter(Boolean)
      .join(' ');
    return (
      <button
        key={entry.id}
        ref={(el) => {
          if (el) itemRefs.current.set(entry.id, el);
          else itemRefs.current.delete(entry.id);
        }}
        type="button"
        role={role}
        aria-checked={isCheck ? (entry as MenuCheckEntry).checked : undefined}
        aria-disabled={entry.disabled ? true : undefined}
        tabIndex={entry.id === currentId ? 0 : -1}
        data-testid={itemTestIdPrefix ? `${itemTestIdPrefix}${entry.id}` : undefined}
        data-active={look === 'm10a' && entry.id === currentId ? 'true' : undefined}
        className={cls}
        onFocus={() => {
          if (!entry.disabled) setActiveId(entry.id);
        }}
        onMouseEnter={() => {
          if (entry.disabled) return;
          setActiveId(entry.id);
          if (!inline) {
            itemRefs.current.get(entry.id)?.focus({ preventScroll: true });
          }
        }}
        onClick={() => activate(entry)}
      >
        {entry.icon ? (
          <span className={classes.icon} aria-hidden="true">
            {entry.icon}
          </span>
        ) : null}
        <span className={classes.text}>{entry.label}</span>
        {entry.shortcut ? <span className={classes.hint}>{entry.shortcut}</span> : null}
        {isCheck && (entry as MenuCheckEntry).checked ? (
          <span className={classes.check} aria-hidden="true">
            <Check size={14} />
          </span>
        ) : null}
      </button>
    );
  };

  const renderEntries = (list: MenuEntry[]): ReactNode =>
    list.map((entry) => {
      if (entry.kind === 'separator') {
        return <div key={entry.id} className={classes.sep} aria-hidden="true" />;
      }
      if (entry.kind === 'group') {
        return (
          <Fragment key={entry.id}>
            <div className={classes.group} role="group" aria-label={entry.label}>
              <div className={classes.label} aria-hidden="true">
                {entry.label}
              </div>
              {renderEntries(entry.entries)}
            </div>
          </Fragment>
        );
      }
      return renderAction(entry);
    });

  return (
    <Popover
      {...popoverProps}
      open={open}
      onClose={onClose}
      look={look}
      role="menu"
      className={`b-menu ${className}`.trim()}
      popoverClassName={look === 'm10a' ? 'm10a-menu m10a-popover--flush' : ''}
      surfaceRef={surfaceRef}
      onKeyDown={onKeyDown}
    >
      {renderEntries(entries)}
    </Popover>
  );
}

export interface ContextMenuState {
  x: number;
  y: number;
  returnFocusTo: HTMLElement | null;
}

/** How long a finger rests on a control before its context menu opens. */
export const LONG_PRESS_MS = 500;
const LONG_PRESS_SLOP_PX = 10;
/** How long after a long press its release click and Android's own `contextmenu` are ignored. */
const LONG_PRESS_SETTLE_MS = 800;

/** Pointer handlers that turn a touch held still for `LONG_PRESS_MS` into a long press. */
export interface LongPressHandlers {
  onPointerDown: (event: ReactPointerEvent<HTMLElement>) => void;
  onPointerMove: (event: ReactPointerEvent<HTMLElement>) => void;
  onPointerUp: () => void;
  onPointerCancel: () => void;
  onPointerLeave: () => void;
  onClickCapture: (event: ReactMouseEvent<HTMLElement>) => void;
}

/**
 * A touch long press for any number of controls (`bind(payload)` per control, e.g. per row of a
 * list): a finger held for `longPressMs` without moving more than a few pixels (a scroll or a
 * drag moves) calls `onLongPress(payload, point, control)`. The click its release sends is
 * swallowed, so a long press on a checkbox does not also tick it; `justFired()` tells an
 * `onContextMenu` handler to ignore the `contextmenu` Android sends for the same press.
 * Mouse and pen presses are left alone (they have a right button).
 */
export function useLongPress<T>(
  onLongPress: (payload: T, at: { x: number; y: number }, target: HTMLElement) => void,
  options: { longPressMs?: number; disabled?: boolean } = {},
) {
  const { longPressMs = LONG_PRESS_MS, disabled = false } = options;
  const onLongPressRef = useRef(onLongPress);
  onLongPressRef.current = onLongPress;
  const timerRef = useRef<number | null>(null);
  const startRef = useRef<{ x: number; y: number; id: number } | null>(null);
  const firedAtRef = useRef(Number.NEGATIVE_INFINITY);
  const pendingReleaseRef = useRef(false);

  const cancel = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    startRef.current = null;
  }, []);

  const finishPress = useCallback(() => {
    cancel();
    if (pendingReleaseRef.current) {
      pendingReleaseRef.current = false;
      firedAtRef.current = Date.now();
    }
  }, [cancel]);

  useEffect(() => cancel, [cancel]);

  const justFired = useCallback(
    () => pendingReleaseRef.current || Date.now() - firedAtRef.current < LONG_PRESS_SETTLE_MS,
    [],
  );

  const bind = useCallback(
    (payload: T): LongPressHandlers => ({
      onPointerDown: (event) => {
        pendingReleaseRef.current = false;
        firedAtRef.current = Number.NEGATIVE_INFINITY;
        if (disabled || event.pointerType !== 'touch') return;
        cancel();
        const target = event.currentTarget;
        const start = { x: event.clientX, y: event.clientY, id: event.pointerId };
        startRef.current = start;
        timerRef.current = window.setTimeout(() => {
          timerRef.current = null;
          startRef.current = null;
          firedAtRef.current = Date.now();
          pendingReleaseRef.current = true;
          onLongPressRef.current(payload, { x: start.x, y: start.y }, target);
        }, longPressMs);
      },
      onPointerMove: (event) => {
        const start = startRef.current;
        if (!start || start.id !== event.pointerId) return;
        if (Math.hypot(event.clientX - start.x, event.clientY - start.y) > LONG_PRESS_SLOP_PX) {
          cancel();
        }
      },
      onPointerUp: finishPress,
      onPointerCancel: finishPress,
      onPointerLeave: finishPress,
      onClickCapture: (event) => {
        if (justFired()) {
          event.preventDefault();
          event.stopPropagation();
        }
      },
    }),
    [cancel, disabled, finishPress, justFired, longPressMs],
  );

  return { bind, justFired, cancel };
}

/**
 * Opens a context menu at the pointer: on a right-click (`onContextMenu`) and on a touch held for
 * `LONG_PRESS_MS` (`useLongPress`). Spread `triggerProps` on the control and render a `Menu` with
 * `anchor={menuState}` and `returnFocusTo={menuState.returnFocusTo}`.
 */
export function useContextMenu(options: { longPressMs?: number; disabled?: boolean } = {}) {
  const { disabled = false } = options;
  const [menuState, setMenuState] = useState<ContextMenuState | null>(null);

  const openAt = useCallback((x: number, y: number, returnFocusTo: HTMLElement | null) => {
    setMenuState({ x, y, returnFocusTo });
  }, []);
  const close = useCallback(() => setMenuState(null), []);

  const longPress = useLongPress<null>((_payload, at, target) => openAt(at.x, at.y, target), options);

  const onContextMenu = useCallback(
    (event: ReactMouseEvent<HTMLElement>) => {
      if (disabled) return;
      event.preventDefault();
      event.stopPropagation();
      if (longPress.justFired()) return;
      openAt(event.clientX, event.clientY, event.currentTarget);
    },
    [disabled, longPress, openAt],
  );

  return {
    menuState,
    open: openAt,
    close,
    onContextMenu,
    /** Spread on the control: right-click, touch long press, and the swallowed release click. */
    triggerProps: { onContextMenu, ...longPress.bind(null) },
  };
}
