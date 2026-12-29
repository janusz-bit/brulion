import {
  ArrowDown,
  ArrowUp,
  Copy,
  Heading,
  Image,
  IndentDecrease,
  IndentIncrease,
  Link,
  Link2,
  MessageSquare,
  PenTool,
  QrCode,
  Sparkles,
  SquareDashed,
  Trash2,
} from 'lucide-react';
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
} from 'react';
import { Kbd } from '@/components';
import { useFocusReturn } from '@/components/overlay/useFocusReturn';
import { useI18n } from '@/i18n/useI18n';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { useOverlay } from './overlayStack';
import { recordQaMenu } from './qaCoverage';
import { ShellContributionItems } from './ShellContributionItems';
import { useViewport } from './useViewport';

const BLOCK_MENU_EDGE_MARGIN = 10;
const BLOCK_MENU_BOTTOM_CLEARANCE = 36;

export type BlockMenuAction =
  | 'copy-ref'
  | 'copy-link'
  | 'copy-heading-link'
  | 'copy-embed'
  | 'copy-text'
  | 'comment'
  | 'qr'
  | 'ai-writing'
  | 'insert-image'
  | 'insert-drawing'
  | 'move-up'
  | 'move-down'
  | 'indent'
  | 'outdent'
  | 'delete';

export interface BlockMenuProps {
  open: boolean;
  anchor: { x: number; y: number } | null;
  returnFocusTo?: HTMLElement | null;
  blockPreview: string;
  hasExplicitId: boolean;
  isHeading: boolean;
  selectedCount: number;
  canMoveUp: boolean;
  canMoveDown: boolean;
  canIndent: boolean;
  canOutdent: boolean;
  onAction: (action: BlockMenuAction) => void;
  onClose: () => void;
  /** The block's page: an extension's item of the menu runs on the block (`ctx.block`). */
  pagePath?: string;
  /** The block's 0-based line in `pagePath`. */
  line?: number;
}

interface MenuEntry {
  id: BlockMenuAction;
  group: 'copy' | 'tools' | 'structure';
  label: string;
  icon: ReactNode;
  hint?: ReactNode;
  hintFaint?: boolean;
  title?: string;
  danger?: boolean;
  disabled?: boolean;
  agent?: boolean;
}

export function BlockMenu({
  open,
  anchor,
  returnFocusTo,
  blockPreview,
  hasExplicitId,
  isHeading,
  selectedCount,
  canMoveUp,
  canMoveDown,
  canIndent,
  canOutdent,
  onAction,
  onClose,
  pagePath,
  line,
}: BlockMenuProps) {
  const { t } = useI18n();
  const viewport = useViewport();
  const isMobile = viewport.mode === 'phone';
  const multiSelect = selectedCount > 1;
  const menuRef = useRef<HTMLDivElement | null>(null);
  const itemRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const [activeIndex, setActiveIndex] = useState(0);
  const [measuredSize, setMeasuredSize] = useState<{ width: number; height: number } | null>(null);

  useFocusReturn(open, menuRef, returnFocusTo);
  useOverlay(open, {
    blocking: false,
    onEscape: () => {
      onCloseRef.current();
      return true;
    },
  });

  useEffect(() => {
    if (open) recordQaMenu('block-context-menu');
  }, [open]);

  useLayoutEffect(() => {
    if (!open || isMobile) return;
    const el = menuRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const width = rect.width || el.offsetWidth;
    const height = Math.max(rect.height || el.offsetHeight, el.scrollHeight || 0);
    if (width <= 0 || height <= 0) return;
    setMeasuredSize((prev) =>
      prev && Math.abs(prev.width - width) < 1 && Math.abs(prev.height - height) < 1
        ? prev
        : { width, height },
    );
  });

  const { style, placement } = useMemo<{
    style: CSSProperties | undefined;
    placement: 'above' | 'below';
  }>(() => {
    if (!open || isMobile || !anchor) return { style: undefined, placement: 'below' };
    const vw = typeof window !== 'undefined' ? window.innerWidth || 1200 : 1200;
    const vh = typeof window !== 'undefined' ? window.innerHeight || 800 : 800;
    const width = measuredSize?.width ?? 300;
    const height = measuredSize?.height ?? 560;
    const left = Math.max(
      BLOCK_MENU_EDGE_MARGIN,
      Math.min(anchor.x, vw - width - BLOCK_MENU_EDGE_MARGIN),
    );
    const maxRoom = Math.max(160, vh - BLOCK_MENU_EDGE_MARGIN - BLOCK_MENU_BOTTOM_CLEARANCE);
    const spaceBelow = vh - anchor.y - BLOCK_MENU_BOTTOM_CLEARANCE;
    const spaceAbove = anchor.y - BLOCK_MENU_EDGE_MARGIN;
    let top: number;
    let nextPlacement: 'above' | 'below' = 'below';
    if (height <= spaceBelow) {
      top = anchor.y;
    } else if (height <= spaceAbove) {
      top = anchor.y - height - 6;
      nextPlacement = 'above';
    } else if (spaceAbove > spaceBelow) {
      top = Math.max(BLOCK_MENU_EDGE_MARGIN, anchor.y - Math.min(height, spaceAbove) - 6);
      nextPlacement = 'above';
    } else {
      top = Math.max(BLOCK_MENU_EDGE_MARGIN, vh - Math.min(height, maxRoom) - BLOCK_MENU_BOTTOM_CLEARANCE);
    }
    const clampedTop = Math.max(BLOCK_MENU_EDGE_MARGIN, top);
    const maxHeight = Math.max(
      160,
      Math.min(maxRoom, vh - clampedTop - BLOCK_MENU_BOTTOM_CLEARANCE),
    );
    return {
      placement: nextPlacement,
      style: {
        left,
        top: clampedTop,
        maxHeight,
        overflowY: 'auto',
      },
    };
  }, [open, isMobile, anchor, measuredSize]);

  useAndroidBackHandler(open && isMobile, BACK_PRIORITY.MODAL, onClose);

  const entries = useMemo<MenuEntry[]>(() => {
    const items: MenuEntry[] = [];
    if (!multiSelect) {
      items.push(
        {
          id: 'copy-ref',
          group: 'copy',
          label: t('blockMenuCopyRef'),
          icon: <Link2 size={16} />,
          hint: '((…))',
          hintFaint: !hasExplicitId,
          title: hasExplicitId ? undefined : t('blockMenuCreatesId'),
        },
        {
          id: 'copy-link',
          group: 'copy',
          label: t('blockMenuCopyLink'),
          icon: <Link size={16} />,
          hint: '[[…#^…]]',
          hintFaint: !hasExplicitId,
          title: hasExplicitId ? undefined : t('blockMenuCreatesId'),
        },
      );
      if (isHeading) {
        items.push({
          id: 'copy-heading-link',
          group: 'copy',
          label: t('blockMenuCopyHeadingLink'),
          icon: <Heading size={16} />,
        });
      }
      items.push(
        {
          id: 'copy-embed',
          group: 'copy',
          label: t('blockMenuCopyEmbed'),
          icon: <SquareDashed size={16} />,
          hint: '{{embed}}',
        },
        {
          id: 'copy-text',
          group: 'copy',
          label: t('blockMenuCopyText'),
          icon: <Copy size={16} />,
        },
        {
          id: 'comment',
          group: 'tools',
          label: t('blockMenuComment'),
          icon: <MessageSquare size={16} />,
        },
        {
          id: 'qr',
          group: 'tools',
          label: t('blockMenuQr'),
          icon: <QrCode size={16} />,
        },
        {
          id: 'ai-writing',
          group: 'tools',
          label: t('blockMenuAiWriting'),
          icon: <Sparkles size={16} />,
          agent: true,
        },
        {
          id: 'insert-image',
          group: 'tools',
          label: t('blockMenuInsertImage'),
          icon: <Image size={16} />,
        },
        {
          id: 'insert-drawing',
          group: 'tools',
          label: t('blockMenuInsertDrawing'),
          icon: <PenTool size={16} />,
        },
      );
    }

    items.push(
      {
        id: 'move-up',
        group: 'structure',
        label: t('blockMenuMoveUp'),
        icon: <ArrowUp size={16} />,
        hint: <Kbd>Alt+Shift+↑</Kbd>,
        disabled: !canMoveUp,
      },
      {
        id: 'move-down',
        group: 'structure',
        label: t('blockMenuMoveDown'),
        icon: <ArrowDown size={16} />,
        hint: <Kbd>Alt+Shift+↓</Kbd>,
        disabled: !canMoveDown,
      },
      {
        id: 'indent',
        group: 'structure',
        label: t('blockMenuIndent'),
        icon: <IndentIncrease size={16} />,
        hint: <Kbd>Tab</Kbd>,
        disabled: !canIndent,
      },
      {
        id: 'outdent',
        group: 'structure',
        label: t('blockMenuOutdent'),
        icon: <IndentDecrease size={16} />,
        hint: <Kbd>Shift+Tab</Kbd>,
        disabled: !canOutdent,
      },
      {
        id: 'delete',
        group: 'structure',
        label: t('blockMenuDelete'),
        icon: <Trash2 size={16} />,
        danger: true,
      },
    );
    return items;
  }, [
    canIndent,
    canMoveDown,
    canMoveUp,
    canOutdent,
    hasExplicitId,
    isHeading,
    multiSelect,
    t,
  ]);

  useEffect(() => {
    if (!open) return;
    const firstEnabled = entries.findIndex((entry) => !entry.disabled);
    const idx = firstEnabled >= 0 ? firstEnabled : 0;
    setActiveIndex(idx);
    const initialItem = itemRefs.current[idx];
    if (initialItem) {
      initialItem.focus();
    } else {
      window.requestAnimationFrame(() => {
        itemRefs.current[idx]?.focus();
      });
    }
  }, [open, entries]);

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

  const moveFocus = (delta: 1 | -1) => {
    const len = entries.length;
    if (len === 0) return;
    for (let step = 1; step <= len; step += 1) {
      const next = (activeIndex + delta * step + len) % len;
      if (!entries[next]?.disabled) {
        setActiveIndex(next);
        itemRefs.current[next]?.focus();
        return;
      }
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
      moveFocus(1);
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      moveFocus(-1);
      return;
    }
    if (event.key === 'Home') {
      event.preventDefault();
      const first = entries.findIndex((e) => !e.disabled);
      if (first >= 0) {
        setActiveIndex(first);
        itemRefs.current[first]?.focus();
      }
      return;
    }
    if (event.key === 'End') {
      event.preventDefault();
      for (let i = entries.length - 1; i >= 0; i -= 1) {
        if (!entries[i]?.disabled) {
          setActiveIndex(i);
          itemRefs.current[i]?.focus();
          break;
        }
      }
      return;
    }
    if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      const ch = event.key.toLowerCase();
      const match = entries.findIndex(
        (entry, idx) => idx !== activeIndex && !entry.disabled && entry.label.toLowerCase().startsWith(ch),
      );
      if (match >= 0) {
        event.preventDefault();
        setActiveIndex(match);
        itemRefs.current[match]?.focus();
      }
    }
  };

  const groups: Array<{ id: 'copy' | 'tools' | 'structure'; label: string }> = multiSelect
    ? [{ id: 'structure', label: t('blockMenuGroupStructure') }]
    : [
        { id: 'copy', label: t('blockMenuGroupCopy') },
        { id: 'tools', label: t('blockMenuGroupTools') },
        { id: 'structure', label: t('blockMenuGroupStructure') },
      ];

  const content = (
    <div
      tabIndex={-1}
      ref={menuRef}
      className={isMobile ? 'eo-sheet block-menu' : 'eo-popover block-menu'}
      role="menu"
      aria-label={t('blockMenuAria')}
      data-testid="block-menu"
      data-placement={isMobile ? 'sheet' : placement}
      style={style}
      onKeyDown={handleKeyDown}
    >
      {isMobile ? (
        <>
          <div className="eo-sheet__grabber" aria-hidden="true" />
          <div className="block-menu__title">
            {multiSelect ? t('bulkSelectedCount', { count: selectedCount }) : blockPreview}
          </div>
        </>
      ) : multiSelect ? (
        <div className="block-menu__selection-head">
          {t('bulkSelectedCount', { count: selectedCount })}
        </div>
      ) : null}

      {groups.map((grp, gIdx) => {
        const groupEntries = entries
          .map((entry, idx) => ({ entry, idx }))
          .filter(({ entry }) => entry.group === grp.id);
        if (groupEntries.length === 0) return null;

        return (
          <div key={grp.id}>
            {gIdx > 0 ? <div className="eo-menu__sep" aria-hidden="true" /> : null}
            <div className="eo-menu__group" role="group" aria-label={grp.label}>
              <div className="eo-menu__label" aria-hidden="true">
                {grp.label}
              </div>
              {groupEntries.map(({ entry, idx }) => (
                <button
                  key={entry.id}
                  ref={(el) => {
                    itemRefs.current[idx] = el;
                  }}
                  type="button"
                  role="menuitem"
                  tabIndex={idx === activeIndex ? 0 : -1}
                  aria-disabled={entry.disabled || undefined}
                  title={entry.title}
                  data-testid={`block-menu-${entry.id}`}
                  className={[
                    'eo-menu__item',
                    idx === activeIndex ? 'eo-menu__item--active' : '',
                    entry.danger ? 'eo-menu__item--danger' : '',
                  ]
                    .filter(Boolean)
                    .join(' ')}
                  onMouseEnter={() => {
                    if (!entry.disabled) setActiveIndex(idx);
                  }}
                  onClick={() => {
                    if (entry.disabled) return;
                    onAction(entry.id);
                    onClose();
                  }}
                >
                  <span
                    className={`eo-menu__icon${entry.agent ? ' eo-menu__icon--agent' : ''}`}
                    aria-hidden="true"
                  >
                    {entry.icon}
                  </span>
                  <span className="eo-menu__text">{entry.label}</span>
                  {entry.hint ? (
                    <span
                      className={entry.hintFaint ? 'eo-menu__hint eo-menu__hint--faint' : 'eo-menu__hint'}
                    >
                      {entry.hint}
                    </span>
                  ) : null}
                </button>
              ))}
            </div>
          </div>
        );
      })}
      <ShellContributionItems
        slot="blockMenu"
        pagePath={pagePath}
        line={line}
        onAfterRun={onClose}
      />
    </div>
  );

  if (isMobile) {
    return (
      <div
        role="presentation"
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
