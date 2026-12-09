import { Check, GitBranch, Hourglass, X } from 'lucide-react';
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react';
import { useI18n } from '@/i18n/useI18n';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { useViewport } from './useViewport';

export type TaskStateValue =
  | 'todo'
  | 'doing'
  | 'now'
  | 'done'
  | 'waiting'
  | 'later'
  | 'cancelled';

export type TaskPriorityValue = 'a' | 'b' | 'c' | 'none';

export interface TaskStatusMenuProps {
  open: boolean;
  anchor: { x: number; y: number } | null;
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
  const viewport = useViewport();
  const isMobile = viewport.mode === 'phone';
  const menuRef = useRef<HTMLDivElement | null>(null);
  const rowRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const prioRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const [focusStop, setFocusStop] = useState(0);
  const [prioIndex, setPrioIndex] = useState(0);

  // Stops: 0..6 = states, 7 = priority row, 8 = dependencies
  const totalStops = STATE_ITEMS.length + 2;

  useAndroidBackHandler(open && isMobile, BACK_PRIORITY.MODAL, onClose);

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
    window.requestAnimationFrame(() => {
      rowRefs.current[activeStateIdx]?.focus();
    });
  }, [open, currentStatus, currentPriority]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (menuRef.current && !menuRef.current.contains(event.target as Node)) {
        onClose();
      }
    };
    const onScroll = (event: Event) => {
      if (menuRef.current && menuRef.current.contains(event.target as Node)) return;
      onClose();
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [open, onClose]);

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
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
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

  const style: CSSProperties | undefined =
    !isMobile && anchor
      ? {
          left: Math.max(8, Math.min(anchor.x, (typeof window !== 'undefined' ? window.innerWidth : 1200) - 270)),
          top: Math.max(8, Math.min(anchor.y, (typeof window !== 'undefined' ? window.innerHeight : 800) - 380)),
        }
      : undefined;

  const content = (
    <div
      ref={menuRef}
      className={isMobile ? 'eo-sheet task-status-menu' : 'eo-popover task-status-menu'}
      role="menu"
      aria-label={t('taskStatusMenuAria')}
      data-testid="task-status-menu"
      style={style}
      onKeyDown={handleKeyDown}
    >
      {isMobile ? <div className="eo-sheet__grabber" aria-hidden="true" /> : null}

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

      <div className="eo-menu__sep" role="separator" />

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

      <div className="eo-menu__sep" role="separator" />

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
    </div>
  );

  if (isMobile) {
    return (
      <div
        className="eo-sheet-backdrop"
        onClick={(e) => {
          if (e.target === e.currentTarget) onClose();
        }}
      >
        {content}
      </div>
    );
  }

  return content;
}
