import { Check, GitBranch, Hourglass, X } from 'lucide-react';
import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Popover } from '@/components';
import type { AnchorRect } from '@/components/overlay/useAnchoredPosition';
import { useI18n } from '@/i18n/useI18n';

export type TaskStateValue =
  | 'todo'
  | 'doing'
  | 'now'
  | 'done'
  | 'waiting'
  | 'later'
  | 'cancelled';

export type TaskPriorityValue = 'a' | 'b' | 'c' | 'none';

/**
 * Where the task status menu opens: at a point (a right-click), or beside a row's rectangle
 * (`rect`, from the keyboard or the state badge), which it then never covers.
 */
export interface TaskMenuAnchor {
  x: number;
  y: number;
  rect?: AnchorRect;
}

export interface TaskStatusMenuProps {
  open: boolean;
  anchor: TaskMenuAnchor | null;
  currentStatus: TaskStateValue;
  currentPriority: TaskPriorityValue;
  dependencyCount: number;
  onSelectStatus: (status: TaskStateValue) => void;
  onSelectPriority: (priority: TaskPriorityValue) => void;
  onOpenDependencies: () => void;
  onClose: () => void;
}

const STATE_ITEMS: Array<{ value: TaskStateValue; keyword: string }> = [
  { value: 'todo', keyword: 'TODO' },
  { value: 'doing', keyword: 'DOING' },
  { value: 'now', keyword: 'NOW' },
  { value: 'done', keyword: 'DONE' },
  { value: 'waiting', keyword: 'WAITING' },
  { value: 'later', keyword: 'LATER' },
  { value: 'cancelled', keyword: 'CANCELLED' },
];

const PRIORITY_ITEMS: Array<{ value: TaskPriorityValue; label: string }> = [
  { value: 'a', label: 'A' },
  { value: 'b', label: 'B' },
  { value: 'c', label: 'C' },
  { value: 'none', label: '–' },
];

export function renderTaskStateGlyph(state: TaskStateValue) {
  switch (state) {
    case 'doing':
      return <span className="task-status-menu__glyph task-state--doing" aria-hidden="true" />;
    case 'now':
      return (
        <span className="task-status-menu__glyph task-state--now" aria-hidden="true">
          <span className="task-state--now-dot" />
        </span>
      );
    case 'done':
      return (
        <span className="task-status-menu__glyph task-box--done" aria-hidden="true">
          <Check size={10} />
        </span>
      );
    case 'waiting':
      return (
        <span className="task-status-menu__glyph task-state--waiting" aria-hidden="true">
          <Hourglass size={10} />
        </span>
      );
    case 'later':
      return <span className="task-status-menu__glyph task-state--later" aria-hidden="true" />;
    case 'cancelled':
      return (
        <span className="task-status-menu__glyph task-state--cancelled" aria-hidden="true">
          <X size={10} />
        </span>
      );
    default:
      return <span className="task-status-menu__glyph" aria-hidden="true" />;
  }
}

export function TaskStatusMenu({
  open,
  anchor,
  currentStatus,
  currentPriority,
  dependencyCount,
  onSelectStatus,
  onSelectPriority,
  onOpenDependencies,
  onClose,
}: TaskStatusMenuProps) {
  const { t } = useI18n();
  const rowRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const prioRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const [focusStop, setFocusStop] = useState(0);
  const [prioIndex, setPrioIndex] = useState(0);

  // Stops: 0..6 = states, 7 = priority row, 8 = dependencies
  const totalStops = STATE_ITEMS.length + 2;

  useEffect(() => {
    if (!open) return;
    const activeStateIdx = Math.max(
      0,
      STATE_ITEMS.findIndex((s) => s.value === currentStatus),
    );
    const activePrioIdx = Math.max(
      0,
      PRIORITY_ITEMS.findIndex((p) => p.value === currentPriority),
    );
    setFocusStop(activeStateIdx);
    setPrioIndex(activePrioIdx);
    rowRefs.current[activeStateIdx]?.focus();
  }, [open, currentStatus, currentPriority]);

  if (!open) return null;

  const stateLabel = (state: TaskStateValue): string => {
    switch (state) {
      case 'todo':
        return t('taskStateTodo');
      case 'doing':
        return t('taskStateDoing');
      case 'now':
        return t('taskStateNow');
      case 'done':
        return t('taskStateDone');
      case 'waiting':
        return t('taskStateWaiting');
      case 'later':
        return t('taskStateLater');
      case 'cancelled':
        return t('taskStateCancelled');
    }
  };

  const focusElementAtStop = (stop: number, nextPrioIdx = prioIndex) => {
    if (stop < STATE_ITEMS.length) {
      rowRefs.current[stop]?.focus();
    } else if (stop === STATE_ITEMS.length) {
      prioRefs.current[nextPrioIdx]?.focus();
    } else {
      rowRefs.current[STATE_ITEMS.length]?.focus();
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // Escape and Android's Back close it through the overlay stack (`Popover`); Tab closes it and
    // the focus moves on from the control that opened it.
    if (event.key === 'Tab') {
      onClose();
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const next = (focusStop + 1) % totalStops;
      setFocusStop(next);
      focusElementAtStop(next);
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      const prev = (focusStop - 1 + totalStops) % totalStops;
      setFocusStop(prev);
      focusElementAtStop(prev);
      return;
    }
    if (focusStop === STATE_ITEMS.length && (event.key === 'ArrowRight' || event.key === 'ArrowLeft')) {
      event.preventDefault();
      const delta = event.key === 'ArrowRight' ? 1 : -1;
      const nextPrio = (prioIndex + delta + PRIORITY_ITEMS.length) % PRIORITY_ITEMS.length;
      setPrioIndex(nextPrio);
      prioRefs.current[nextPrio]?.focus();
    }
  };

  return (
    <Popover
      open={open}
      onClose={onClose}
      anchor={anchor ? (anchor.rect ? { rect: anchor.rect } : { x: anchor.x, y: anchor.y }) : null}
      role="menu"
      aria-label={t('taskStatusMenuAria')}
      className="task-status-menu"
      testId="task-status-menu"
      qaName="task-status-menu"
      initialFocus="none"
      estimatedSize={{ width: 262, height: 380 }}
      onKeyDown={handleKeyDown}
    >

      <div className="eo-menu__group" role="group" aria-label={t('taskStatusGroupState')}>
        <div className="eo-menu__label" aria-hidden="true">
          {t('taskStatusGroupState')}
        </div>
        {STATE_ITEMS.map((item, idx) => {
          const checked = currentStatus === item.value;
          return (
            <button
              key={item.value}
              ref={(el) => {
                rowRefs.current[idx] = el;
              }}
              type="button"
              role="menuitemradio"
              aria-checked={checked}
              tabIndex={focusStop === idx ? 0 : -1}
              data-testid={`task-status-${item.value}`}
              className={`eo-menu__item${focusStop === idx ? ' eo-menu__item--active' : ''}`}
              onMouseEnter={() => setFocusStop(idx)}
              onClick={() => {
                onSelectStatus(item.value);
                onClose();
              }}
            >
              {renderTaskStateGlyph(item.value)}
              <span className="eo-menu__text">{stateLabel(item.value)}</span>
              <span className="eo-menu__hint">{item.keyword}</span>
              {checked ? (
                <span className="eo-menu__check" aria-hidden="true">
                  <Check size={14} />
                </span>
              ) : null}
            </button>
          );
        })}
      </div>

      <div className="eo-menu__sep" aria-hidden="true" />

      <div className="eo-menu__label" aria-hidden="true">
        {t('taskStatusGroupPriority')}
      </div>
      <div
        className="task-status-menu__priority"
        role="radiogroup"
        aria-label={t('taskStatusGroupPriority')}
      >
        {PRIORITY_ITEMS.map((prio, idx) => {
          const checked = currentPriority === prio.value;
          const ariaLabel =
            prio.value === 'none'
              ? t('taskPriorityNone')
              : t('taskPriorityOptionAria', { priority: prio.label });
          return (
            <button
              key={prio.value}
              ref={(el) => {
                prioRefs.current[idx] = el;
              }}
              type="button"
              role="radio"
              aria-checked={checked}
              aria-label={ariaLabel}
              tabIndex={focusStop === STATE_ITEMS.length && prioIndex === idx ? 0 : -1}
              data-testid={`task-priority-option-${prio.value}`}
              className="task-status-menu__prio-btn"
              onClick={() => {
                onSelectPriority(prio.value);
                onClose();
              }}
            >
              {prio.label}
            </button>
          );
        })}
      </div>

      <div className="eo-menu__sep" aria-hidden="true" />

      <button
        ref={(el) => {
          rowRefs.current[STATE_ITEMS.length] = el;
        }}
        type="button"
        role="menuitem"
        tabIndex={focusStop === STATE_ITEMS.length + 1 ? 0 : -1}
        data-testid="task-status-dependencies"
        className={`eo-menu__item${focusStop === STATE_ITEMS.length + 1 ? ' eo-menu__item--active' : ''}`}
        onMouseEnter={() => setFocusStop(STATE_ITEMS.length + 1)}
        onClick={() => {
          onClose();
          onOpenDependencies();
        }}
      >
        <span className="eo-menu__icon" aria-hidden="true">
          <GitBranch size={16} />
        </span>
        <span className="eo-menu__text">{t('taskStatusDependencies')}</span>
        {dependencyCount > 0 ? (
          <span className="task-status-menu__count">{dependencyCount}</span>
        ) : null}
      </button>
    </Popover>
  );
}
