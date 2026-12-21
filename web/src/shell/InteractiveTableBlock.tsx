import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Columns3,
  Download,
  Filter,
  MoreVertical,
  Plus,
  Rows3,
  SortAsc,
  SortDesc,
  Table2,
  Trash2,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from 'react';
import { createPortal } from 'react-dom';
import { Chip, useLongPress } from '@/components';
import { OVERLAY_ORDER_ATTR, useDismissable } from '@/components/overlay/useDismissable';
import { useFocusReturn } from '@/components/overlay/useFocusReturn';
import { useI18n } from '@/i18n/useI18n';
import type { RichTableBlock, TableOp } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { InlineMarkdown } from './InlineMarkdown';
import {
  hasTextSelection,
  isContextMenuKey,
  isLongPressEventClaimed,
  isPointerDragActive,
  keepsSystemContextMenu,
} from './itemContextMenu';
import { recordQaMenu } from './qaCoverage';
import { useViewport } from './useViewport';

export interface InteractiveTableBlockProps {
  table: RichTableBlock;
  pageId?: string;
  readOnly?: boolean;
  /** When embedded inside InlineRichBlock, skip the outer `.rich-card` header since `.irb__head` supplies it. */
  embedded?: boolean;
  onEscapeTable?: () => void;
  /** Opens a `[[wikilink]]` in a cell; defaults to opening the linked page from the tree. */
  onOpenLink?: (title: string) => void;
}

function colIndexToLetter(index: number): string {
  let n = index;
  let out = '';
  do {
    out = String.fromCharCode(65 + (n % 26)) + out;
    n = Math.floor(n / 26) - 1;
  } while (n >= 0);
  return out;
}

const CONTAINED_POPOVER_KEYS = new Set([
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

export function InteractiveTableBlock({
  table,
  pageId,
  readOnly = false,
  embedded = false,
  onEscapeTable,
  onOpenLink,
}: InteractiveTableBlockProps) {
  const { t } = useI18n();
  const viewport = useViewport();
  const mutateTable = useAppStore((s) => s.mutateTable);
  const exportTableCsv = useAppStore((s) => s.exportTableCsv);
  const followLink = useAppStore((s) => s.followLink);

  const openLinkedTitle = (title: string) => {
    if (onOpenLink) {
      onOpenLink(title);
      return;
    }
    void followLink(title, pageId ? { fromPageId: pageId } : undefined);
  };
  const pushToast = useAppStore((s) => s.pushToast);

  const canEdit = Boolean(pageId) && !readOnly;
  const colCount = Math.max(table.headers.length, 1);
  const rowCount = table.rows.length;

  const [selectedCell, setSelectedCell] = useState<{ row: number; col: number } | null>(null);
  const [editing, setEditing] = useState(false);
  const [cellDraft, setCellDraft] = useState('');
  const [sortState, setSortState] = useState<{ col: number; asc: boolean } | null>(null);
  const [filters, setFilters] = useState<Record<number, string>>({});
  const [openColMenu, setOpenColMenu] = useState<number | null>(null);
  // A right-click, the ContextMenu key or a finger held on a column header opens its sort and
  // filter popover: the one the header's "more" button opens.
  const headerLongPress = useLongPress<number>((hIdx) => {
    if (!isPointerDragActive() && !hasTextSelection()) setOpenColMenu(hIdx);
  });
  const [colMenuPos, setColMenuPos] = useState<{
    top?: number;
    bottom?: number;
    left: number;
    maxHeight: number;
    placement: 'above' | 'below';
  } | null>(null);
  const [dragRowIdx, setDragRowIdx] = useState<number | null>(null);
  const [dropRowIdx, setDropRowIdx] = useState<number | null>(null);

  const cellInputRef = useRef<HTMLInputElement>(null);
  const cellRefs = useRef<Map<string, HTMLTableCellElement>>(new Map());
  const colMenuBtnRefs = useRef<Map<number, HTMLButtonElement>>(new Map());
  const activeColTriggerRef = useRef<HTMLElement | null>(null);
  activeColTriggerRef.current =
    openColMenu !== null ? (colMenuBtnRefs.current.get(openColMenu) ?? null) : null;
  const popoverRef = useRef<HTMLDivElement>(null);
  const containerRef = useRef<HTMLDivElement>(null);
  const closeColMenu = useCallback(() => setOpenColMenu(null), []);
  const asColSheet = viewport.usesPill;
  const colOverlayOrder = useDismissable(openColMenu !== null, popoverRef, closeColMenu, {
    triggerRef: activeColTriggerRef,
    closeOnScroll: !asColSheet,
  });
  useFocusReturn(openColMenu !== null, popoverRef, activeColTriggerRef.current);

  const alignments: Array<'left' | 'center' | 'right'> = useMemo(() => {
    return Array.from({ length: colCount }, (_, ci) => {
      const a = table.alignments?.[ci];
      if (a === 'center' || a === 'right') return a;
      return 'left';
    });
  }, [colCount, table.alignments]);

  // View-only filter & sort projection (preserves original row indices so mutations hit the right Markdown row)
  const displayRows = useMemo(() => {
    const entries = table.rows.map((rawRow, origIdx) => ({
      origIdx,
      rawRow,
      evalRow: table.evaluatedCells[origIdx] ?? [],
    }));
    const activeFilters = Object.entries(filters).filter(([, q]) => q.trim().length > 0);
    const filtered =
      activeFilters.length === 0
        ? entries
        : entries.filter((entry) =>
            activeFilters.every(([colStr, needle]) => {
              const ci = Number(colStr);
              const text = (entry.evalRow[ci]?.value ?? entry.rawRow[ci] ?? '').toLowerCase();
              return text.includes(needle.trim().toLowerCase());
            }),
          );
    if (!sortState) return filtered;
    const { col, asc } = sortState;
    return [...filtered].sort((a, b) => {
      const av = a.evalRow[col]?.value ?? a.rawRow[col] ?? '';
      const bv = b.evalRow[col]?.value ?? b.rawRow[col] ?? '';
      const an = Number(av);
      const bn = Number(bv);
      const cmp =
        av !== '' && bv !== '' && Number.isFinite(an) && Number.isFinite(bn)
          ? an - bn
          : av.localeCompare(bv, undefined, { numeric: true, sensitivity: 'base' });
      return asc ? cmp : -cmp;
    });
  }, [table.rows, table.evaluatedCells, filters, sortState]);

  useEffect(() => {
    if (!editing) return;
    cellInputRef.current?.focus();
  }, [editing, selectedCell?.row, selectedCell?.col]);

  useEffect(() => {
    if (openColMenu !== null) {
      recordQaMenu('table-column-popover');
    }
  }, [openColMenu]);

  useLayoutEffect(() => {
    if (openColMenu === null || viewport.usesPill || typeof window === 'undefined') {
      setColMenuPos(null);
      return;
    }
    const updatePos = () => {
      const trigger = colMenuBtnRefs.current.get(openColMenu);
      const anchor = trigger?.getBoundingClientRect();
      if (!anchor || (anchor.width === 0 && anchor.height === 0)) {
        setColMenuPos({ top: 36, left: 8, maxHeight: 360, placement: 'below' });
        return;
      }
      const vw = window.innerWidth || 1200;
      const vh = window.innerHeight || 800;
      const edge = 8;
      const topLimit = 8;
      let bottomLimit = vh - 8;
      for (const chrome of document.querySelectorAll<HTMLElement>(
        '[data-testid="status-bar"], [data-testid="mobile-pill"], .mobile-pill-wrap',
      )) {
        const cr = chrome.getBoundingClientRect();
        if (cr.width > 0 && cr.height > 0 && cr.top > 0 && cr.top < bottomLimit) {
          bottomLimit = Math.min(bottomLimit, cr.top - edge);
        }
      }
      const pop = popoverRef.current;
      const availWidth = Math.max(160, vw - edge * 2);
      const width = Math.min(availWidth, Math.max(pop?.offsetWidth || 236, 230));
      const naturalHeight = Math.max(pop?.scrollHeight || 0, pop?.offsetHeight || 0) || 340;
      const clampedAnchorRight = Math.max(edge, Math.min(anchor.right, vw - edge));
      const clampedAnchorTop = Math.max(topLimit, Math.min(anchor.top, bottomLimit));
      const clampedAnchorBottom = Math.max(topLimit, Math.min(anchor.bottom, bottomLimit));
      const left = Math.max(edge, Math.min(clampedAnchorRight - width, vw - width - edge));
      const spaceBelow = Math.max(0, bottomLimit - (clampedAnchorBottom + 4));
      const spaceAbove = Math.max(0, clampedAnchorTop - 4 - topLimit);
      const minRoom = Math.min(120, Math.max(48, bottomLimit - topLimit));

      let placement: 'above' | 'below' = 'below';
      let top: number | undefined;
      let bottom: number | undefined;
      let maxHeight: number;
      if (naturalHeight <= spaceBelow || spaceBelow >= spaceAbove) {
        placement = 'below';
        top = Math.max(topLimit, Math.min(clampedAnchorBottom + 4, bottomLimit - minRoom));
        maxHeight = Math.max(minRoom, Math.floor(bottomLimit - top));
      } else {
        placement = 'above';
        const bottomAnchorY = Math.max(topLimit + minRoom, Math.min(clampedAnchorTop - 4, bottomLimit));
        bottom = Math.max(edge, vh - bottomAnchorY);
        maxHeight = Math.max(minRoom, Math.floor(bottomAnchorY - topLimit));
      }
      setColMenuPos((prev) =>
        prev &&
        prev.top === top &&
        prev.bottom === bottom &&
        Math.abs(prev.left - left) < 1 &&
        Math.abs(prev.maxHeight - maxHeight) < 1 &&
        prev.placement === placement
          ? prev
          : { top, bottom, left, maxHeight, placement },
      );
    };
    updatePos();
    const observer =
      typeof ResizeObserver !== 'undefined' && popoverRef.current
        ? new ResizeObserver(() => updatePos())
        : null;
    if (observer && popoverRef.current) observer.observe(popoverRef.current);
    const onScroll = (ev: Event) => {
      if (popoverRef.current?.contains(ev.target as Node)) return;
      updatePos();
    };
    window.addEventListener('resize', updatePos);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      observer?.disconnect();
      window.removeEventListener('resize', updatePos);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [openColMenu, viewport.usesPill]);

  useLayoutEffect(() => {
    if (openColMenu === null) return;
    const pop = popoverRef.current;
    if (!pop || pop.contains(document.activeElement)) return;
    const firstFocusable = pop.querySelector<HTMLElement>(
      '.eo-menu__item:not(:disabled), button:not(:disabled), input:not(:disabled), [tabindex]:not([tabindex="-1"])',
    );
    (firstFocusable ?? pop).focus({ preventScroll: true });
  }, [openColMenu, asColSheet, colMenuPos]);

  useEffect(() => {
    if (!selectedCell) return;
    const isInsideTableOrPopover = (target: Node | null): boolean =>
      Boolean(
        target &&
          (containerRef.current?.contains(target) || popoverRef.current?.contains(target)),
      );
    const onDocClick = (ev: MouseEvent) => {
      const target = ev.target as HTMLElement | null;
      if (target?.closest('.mobile-keyboard-bar')) return;
      if (!isInsideTableOrPopover(target)) {
        setSelectedCell(null);
        setEditing(false);
      }
    };
    document.addEventListener('click', onDocClick);
    return () => {
      document.removeEventListener('click', onDocClick);
    };
  }, [selectedCell]);

  const runOp = async (op: TableOp) => {
    if (!pageId || readOnly) return;
    await mutateTable(pageId, table.index, op);
  };

  const rawValueAt = (origRow: number, col: number): string => {
    if (origRow === -1) return table.headers[col] ?? '';
    return table.rows[origRow]?.[col] ?? '';
  };

  const selectAndFocusCell = (origRow: number, col: number, startEdit = false) => {
    const clampedCol = Math.max(0, Math.min(colCount - 1, col));
    const clampedRow = Math.max(0, Math.min(Math.max(rowCount - 1, 0), origRow));
    setSelectedCell({ row: clampedRow, col: clampedCol });
    setCellDraft(rawValueAt(clampedRow, clampedCol));
    setEditing(startEdit && canEdit);
    if (!startEdit) {
      requestAnimationFrame(() => {
        cellRefs.current.get(`${clampedRow}:${clampedCol}`)?.focus();
      });
    }
  };

  const commitCurrentCell = async (valueOverride?: string) => {
    if (!selectedCell || !canEdit) {
      setEditing(false);
      return;
    }
    const nextVal = valueOverride ?? cellDraft;
    const prevVal = rawValueAt(selectedCell.row, selectedCell.col);
    setEditing(false);
    if (nextVal !== prevVal) {
      await runOp({
        type: 'setCell',
        row: selectedCell.row,
        col: selectedCell.col,
        value: nextVal,
      });
    }
  };

  const moveNextCell = async (reverse = false) => {
    if (!selectedCell) {
      if (rowCount > 0) selectAndFocusCell(0, 0, canEdit);
      return;
    }
    if (editing) {
      await commitCurrentCell();
    }
    const displayIdx = displayRows.findIndex((d) => d.origIdx === selectedCell.row);
    const curDisplay = displayIdx >= 0 ? displayIdx : 0;
    if (!reverse) {
      if (selectedCell.col + 1 < colCount) {
        selectAndFocusCell(selectedCell.row, selectedCell.col + 1, canEdit);
      } else if (curDisplay + 1 < displayRows.length) {
        selectAndFocusCell(displayRows[curDisplay + 1]!.origIdx, 0, canEdit);
      } else if (canEdit) {
        await runOp({ type: 'addRow' });
        selectAndFocusCell(rowCount, 0, true);
      }
    } else if (selectedCell.col > 0) {
      selectAndFocusCell(selectedCell.row, selectedCell.col - 1, canEdit);
    } else if (curDisplay > 0) {
      selectAndFocusCell(displayRows[curDisplay - 1]!.origIdx, colCount - 1, canEdit);
    }
  };

  // Allow MobileKeyboardBar "Next cell" / "Previous cell" to control this table
  useEffect(() => {
    const onNextCellEvent = (ev: Event) => {
      if (!selectedCell) return;
      const reverse = Boolean((ev as CustomEvent<{ reverse?: boolean }>).detail?.reverse);
      void moveNextCell(reverse);
    };
    window.addEventListener('brulion:table-next-cell', onNextCellEvent);
    return () => window.removeEventListener('brulion:table-next-cell', onNextCellEvent);
  });

  const handleCellKeyDown = (
    event: KeyboardEvent<HTMLTableCellElement>,
    displayIdx: number,
    origRow: number,
    col: number,
  ) => {
    if (editing) return;
    if (event.altKey && event.key === 'ArrowUp' && canEdit && origRow > 0) {
      event.preventDefault();
      void runOp({ type: 'moveRow', from: origRow, to: origRow - 1 });
      selectAndFocusCell(origRow - 1, col, false);
      return;
    }
    if (event.altKey && event.key === 'ArrowDown' && canEdit && origRow + 1 < rowCount) {
      event.preventDefault();
      void runOp({ type: 'moveRow', from: origRow, to: origRow + 1 });
      selectAndFocusCell(origRow + 1, col, false);
      return;
    }
    if (event.altKey && event.key === 'ArrowLeft' && canEdit && col > 0) {
      event.preventDefault();
      void runOp({ type: 'moveColumn', from: col, to: col - 1 });
      selectAndFocusCell(origRow, col - 1, false);
      return;
    }
    if (event.altKey && event.key === 'ArrowRight' && canEdit && col + 1 < colCount) {
      event.preventDefault();
      void runOp({ type: 'moveColumn', from: col, to: col + 1 });
      selectAndFocusCell(origRow, col + 1, false);
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key === 'Backspace' && canEdit && rowCount > 1) {
      event.preventDefault();
      void runOp({ type: 'deleteRow', row: origRow });
      pushToast({
        id: `itable-del-row-${Date.now()}`,
        message: t('itableRowDeleted'),
        tone: 'neutral',
      });
      return;
    }
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      if (col + 1 < colCount) selectAndFocusCell(origRow, col + 1, false);
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      if (col > 0) selectAndFocusCell(origRow, col - 1, false);
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (displayIdx + 1 < displayRows.length) {
        selectAndFocusCell(displayRows[displayIdx + 1]!.origIdx, col, false);
      }
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (displayIdx > 0) {
        selectAndFocusCell(displayRows[displayIdx - 1]!.origIdx, col, false);
      }
    } else if (event.key === 'Home') {
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) {
        if (displayRows[0]) selectAndFocusCell(displayRows[0].origIdx, 0, false);
      } else {
        selectAndFocusCell(origRow, 0, false);
      }
    } else if (event.key === 'End') {
      event.preventDefault();
      if (event.ctrlKey || event.metaKey) {
        const last = displayRows[displayRows.length - 1];
        if (last) selectAndFocusCell(last.origIdx, colCount - 1, false);
      } else {
        selectAndFocusCell(origRow, colCount - 1, false);
      }
    } else if (event.key === 'Tab') {
      event.preventDefault();
      void moveNextCell(event.shiftKey);
    } else if ((event.key === 'Enter' || event.key === 'F2') && canEdit) {
      event.preventDefault();
      setCellDraft(rawValueAt(origRow, col));
      setEditing(true);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      setSelectedCell(null);
      onEscapeTable?.();
    } else if (
      canEdit &&
      event.key.length === 1 &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey
    ) {
      event.preventDefault();
      setCellDraft(event.key);
      setEditing(true);
    }
  };

  const handleCellInputKeyDown = (
    event: KeyboardEvent<HTMLInputElement>,
    displayIdx: number,
    origRow: number,
    col: number,
  ) => {
    event.stopPropagation();
    // An IME composition owns its keys: Enter confirms the composed text, Tab/Escape belong to it
    // too (Chromium: `isComposing`; WebKit fires the confirming Enter with `keyCode` 229).
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if (event.key === 'Enter') {
      event.preventDefault();
      void commitCurrentCell().then(async () => {
        if (event.shiftKey) {
          if (displayIdx > 0) selectAndFocusCell(displayRows[displayIdx - 1]!.origIdx, col, false);
        } else if (displayIdx + 1 < displayRows.length) {
          selectAndFocusCell(displayRows[displayIdx + 1]!.origIdx, col, false);
        } else if (canEdit) {
          await runOp({ type: 'addRow' });
          selectAndFocusCell(rowCount, col, true);
        }
      });
    } else if (event.key === 'Tab') {
      event.preventDefault();
      void moveNextCell(event.shiftKey);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      setCellDraft(rawValueAt(origRow, col));
      setEditing(false);
      requestAnimationFrame(() => cellRefs.current.get(`${origRow}:${col}`)?.focus());
    }
  };

  const handleExportCsv = async () => {
    let csvText = '';
    if (pageId) {
      const res = await exportTableCsv(pageId, table.index, ',');
      csvText = res?.csv ?? '';
    }
    if (!csvText) {
      const esc = (v: string) =>
        /[",\r\n]/.test(v) ? `"${v.replaceAll('"', '""')}"` : v;
      const lines = [
        table.headers.map(esc).join(','),
        ...table.evaluatedCells.map((r) => r.map((c) => esc(c.value)).join(',')),
      ];
      csvText = lines.join('\r\n');
    }
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(csvText);
      }
    } catch {
      // Ignore clipboard unavailability in headless tests.
    }
    pushToast({
      id: `itable-csv-${Date.now()}`,
      message: t('itableExportedCsv'),
      tone: 'success',
    });
  };

  const activeCol = selectedCell?.col ?? 0;
  const activeRow = selectedCell?.row ?? 0;
  const activeAlign = alignments[activeCol] ?? 'left';
  const activeEvalCell = selectedCell
    ? table.evaluatedCells[selectedCell.row]?.[selectedCell.col]
    : undefined;
  const activeCellRefLabel = selectedCell
    ? `${colIndexToLetter(selectedCell.col)}${selectedCell.row + 1}`
    : '';

  const isTableActive = Boolean(selectedCell || editing || openColMenu !== null);

  const handleColPopoverKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      if (!event.defaultPrevented) {
        event.preventDefault();
        closeColMenu();
      }
      event.stopPropagation();
      return;
    }
    if (event.getModifierState?.('AltGraph')) {
      event.stopPropagation();
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (CONTAINED_POPOVER_KEYS.has(event.key) || event.key.length === 1) {
      event.stopPropagation();
    }
  };

  const colPopoverSurface =
    openColMenu !== null ? (
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- non-modal dialog popover/sheet contains its own keys so React portal events do not leak to the table grid
      <div
        ref={popoverRef}
        tabIndex={-1}
        className={
          asColSheet
            ? 'eo-sheet b-popover-sheet itb__col-popover'
            : 'eo-popover b-popover itb__col-popover'
        }
        role="dialog"
        aria-label={t('itableColumnMenuAria', {
          column: table.headers[openColMenu] || String(openColMenu + 1),
        })}
        data-testid="itable-sort-filter-popover"
        data-placement={asColSheet ? 'sheet' : (colMenuPos?.placement ?? 'below')}
        {...{ [OVERLAY_ORDER_ATTR]: colOverlayOrder }}
        style={
          asColSheet || !colMenuPos
            ? undefined
            : ({
                top: colMenuPos.top !== undefined ? colMenuPos.top : 'auto',
                bottom: colMenuPos.bottom,
                left: colMenuPos.left,
                maxHeight: colMenuPos.maxHeight,
              } as CSSProperties)
        }
        onKeyDown={handleColPopoverKeyDown}
        onContextMenu={(e) => e.preventDefault()}
      >
        {asColSheet ? <div className="eo-sheet__grabber" aria-hidden="true" /> : null}
        <button
          type="button"
          className="eo-menu__item"
          data-testid="itable-sort-asc"
          onClick={() => {
            setSortState({ col: openColMenu, asc: true });
            setOpenColMenu(null);
          }}
        >
          <SortAsc size={13} aria-hidden="true" />
          <span>{t('itableSortAsc')}</span>
        </button>
        <button
          type="button"
          className="eo-menu__item"
          data-testid="itable-sort-desc"
          onClick={() => {
            setSortState({ col: openColMenu, asc: false });
            setOpenColMenu(null);
          }}
        >
          <SortDesc size={13} aria-hidden="true" />
          <span>{t('itableSortDesc')}</span>
        </button>
        <button
          type="button"
          className="eo-menu__item"
          data-testid="itable-sort-clear"
          onClick={() => {
            setSortState(null);
            setOpenColMenu(null);
          }}
        >
          <span>{t('itableSortClear')}</span>
        </button>
        {canEdit ? (
          <button
            type="button"
            className="eo-menu__item"
            data-testid="itable-sort-apply-source"
            onClick={() => {
              const asc = sortState?.col === openColMenu ? sortState.asc : true;
              void runOp({ type: 'sortByColumn', col: openColMenu, ascending: asc });
              setSortState(null);
              setOpenColMenu(null);
            }}
          >
            <span>{t('itableSortApplySource')}</span>
          </button>
        ) : null}
        <div className="eo-menu__sep" aria-hidden="true" />
        <input
          type="text"
          className="b-field"
          data-testid="itable-filter-input"
          placeholder={t('itableFilterPlaceholder')}
          aria-label={t('itableFilterPlaceholder')}
          value={filters[openColMenu] ?? ''}
          onChange={(e) =>
            setFilters((prev) => ({ ...prev, [openColMenu]: e.target.value }))
          }
        />
        <button
          type="button"
          className="eo-menu__item"
          data-testid="itable-filter-clear"
          onClick={() => {
            setFilters((prev) => {
              const next = { ...prev };
              delete next[openColMenu];
              return next;
            });
          }}
        >
          <span>{t('itableFilterClear')}</span>
        </button>
        {canEdit ? (
          <>
            <div className="eo-menu__sep" aria-hidden="true" />
            <button
              type="button"
              className="eo-menu__item"
              disabled={openColMenu <= 0}
              onClick={() => {
                void runOp({ type: 'moveColumn', from: openColMenu, to: openColMenu - 1 });
                setOpenColMenu(null);
              }}
            >
              <span>{t('itableColumnLeft')}</span>
            </button>
            <button
              type="button"
              className="eo-menu__item"
              disabled={openColMenu + 1 >= colCount}
              onClick={() => {
                void runOp({ type: 'moveColumn', from: openColMenu, to: openColMenu + 1 });
                setOpenColMenu(null);
              }}
            >
              <span>{t('itableColumnRight')}</span>
            </button>
            <button
              type="button"
              className="eo-menu__item"
              onClick={() => {
                void runOp({ type: 'addColumn', at: openColMenu });
                setOpenColMenu(null);
              }}
            >
              <span>{t('itableInsertColumnLeft')}</span>
            </button>
            <button
              type="button"
              className="eo-menu__item"
              onClick={() => {
                void runOp({ type: 'addColumn', at: openColMenu + 1 });
                setOpenColMenu(null);
              }}
            >
              <span>{t('itableInsertColumnRight')}</span>
            </button>
            <button
              type="button"
              className="eo-menu__item eo-menu__item--danger"
              disabled={colCount <= 1}
              onClick={() => {
                void runOp({ type: 'deleteColumn', col: openColMenu });
                setOpenColMenu(null);
              }}
            >
              <span>{t('itableDeleteColumn')}</span>
            </button>
          </>
        ) : null}
      </div>
    ) : null;

  const innerContent = (
    // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-noninteractive-element-interactions -- the handler only keeps the click from reaching the editor line or card under it; it is not an action
    <div
      ref={containerRef}
      className="itb"
      role="group"
      aria-label={t('itableAria')}
      data-active={isTableActive ? 'true' : 'false'}
      data-testid={`itable-${table.index}`}
      onClick={(e) => e.stopPropagation()}
    >
      <div
        className="itb__toolbar rbv-toolbar"
        role="toolbar"
        aria-label={t('itableToolbarAria')}
        data-testid={`itable-toolbar-${table.index}`}
      >
        <button
          type="button"
          className="rbv-icon-btn"
          data-testid="itable-add-row"
          aria-label={t('itableAddRow')}
          title={t('itableAddRow')}
          disabled={!canEdit}
          onClick={() => void runOp({ type: 'addRow' })}
        >
          <Rows3 size={14} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="rbv-icon-btn"
          data-testid="itable-add-col"
          aria-label={t('itableAddColumn')}
          title={t('itableAddColumn')}
          disabled={!canEdit}
          onClick={() => void runOp({ type: 'addColumn' })}
        >
          <Columns3 size={14} aria-hidden="true" />
        </button>

        <span className="rbv-toolbar__sep" aria-hidden="true" />

        <button
          type="button"
          className="rbv-icon-btn"
          data-testid="itable-row-up"
          aria-label={t('itableRowUp')}
          title={t('itableRowUp')}
          disabled={!canEdit || !selectedCell || activeRow <= 0}
          onClick={() => {
            if (!selectedCell) return;
            void runOp({ type: 'moveRow', from: activeRow, to: activeRow - 1 });
            setSelectedCell({ row: activeRow - 1, col: activeCol });
          }}
        >
          <ArrowUp size={14} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="rbv-icon-btn"
          data-testid="itable-row-down"
          aria-label={t('itableRowDown')}
          title={t('itableRowDown')}
          disabled={!canEdit || !selectedCell || activeRow + 1 >= rowCount}
          onClick={() => {
            if (!selectedCell) return;
            void runOp({ type: 'moveRow', from: activeRow, to: activeRow + 1 });
            setSelectedCell({ row: activeRow + 1, col: activeCol });
          }}
        >
          <ArrowDown size={14} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="rbv-icon-btn"
          data-testid="itable-col-left"
          aria-label={t('itableColumnLeft')}
          title={t('itableColumnLeft')}
          disabled={!canEdit || activeCol <= 0}
          onClick={() => {
            void runOp({ type: 'moveColumn', from: activeCol, to: activeCol - 1 });
            setSelectedCell({ row: activeRow, col: activeCol - 1 });
          }}
        >
          <ArrowLeft size={14} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="rbv-icon-btn"
          data-testid="itable-col-right"
          aria-label={t('itableColumnRight')}
          title={t('itableColumnRight')}
          disabled={!canEdit || activeCol + 1 >= colCount}
          onClick={() => {
            void runOp({ type: 'moveColumn', from: activeCol, to: activeCol + 1 });
            setSelectedCell({ row: activeRow, col: activeCol + 1 });
          }}
        >
          <ArrowRight size={14} aria-hidden="true" />
        </button>

        <span className="rbv-toolbar__sep" aria-hidden="true" />

        <div className="b-segmented" role="group" aria-label={t('itableAlignLeft')}>
          <button
            type="button"
            className={`b-segmented__item${activeAlign === 'left' ? ' b-segmented__item--active' : ''}`}
            data-testid="itable-align-left"
            aria-label={t('itableAlignLeft')}
            aria-pressed={activeAlign === 'left'}
            disabled={!canEdit}
            onClick={() => void runOp({ type: 'setAlignment', col: activeCol, align: 'left' })}
          >
            <AlignLeft size={13} aria-hidden="true" />
          </button>
          <button
            type="button"
            className={`b-segmented__item${activeAlign === 'center' ? ' b-segmented__item--active' : ''}`}
            data-testid="itable-align-center"
            aria-label={t('itableAlignCenter')}
            aria-pressed={activeAlign === 'center'}
            disabled={!canEdit}
            onClick={() => void runOp({ type: 'setAlignment', col: activeCol, align: 'center' })}
          >
            <AlignCenter size={13} aria-hidden="true" />
          </button>
          <button
            type="button"
            className={`b-segmented__item${activeAlign === 'right' ? ' b-segmented__item--active' : ''}`}
            data-testid="itable-align-right"
            aria-label={t('itableAlignRight')}
            aria-pressed={activeAlign === 'right'}
            disabled={!canEdit}
            onClick={() => void runOp({ type: 'setAlignment', col: activeCol, align: 'right' })}
          >
            <AlignRight size={13} aria-hidden="true" />
          </button>
        </div>

        <span className="rbv-toolbar__sep" aria-hidden="true" />

        <button
          type="button"
          className="rbv-icon-btn"
          data-testid="itable-delete-row"
          aria-label={t('itableDeleteRow')}
          title={t('itableDeleteRow')}
          disabled={!canEdit || !selectedCell || rowCount <= 1}
          onClick={() => {
            if (!selectedCell) return;
            void runOp({ type: 'deleteRow', row: activeRow });
            setSelectedCell(null);
            pushToast({
              id: `itable-del-row-${Date.now()}`,
              message: t('itableRowDeleted'),
              tone: 'neutral',
            });
          }}
        >
          <Trash2 size={14} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="rbv-icon-btn"
          data-testid="itable-delete-col"
          aria-label={t('itableDeleteColumn')}
          title={t('itableDeleteColumn')}
          disabled={!canEdit || colCount <= 1}
          onClick={() => {
            void runOp({ type: 'deleteColumn', col: activeCol });
            setSelectedCell(null);
          }}
        >
          <Filter size={14} aria-hidden="true" />
        </button>

        <span className="rbv-toolbar__spacer" />

        <button
          type="button"
          className="rbv-quiet-pill"
          data-testid="itable-export-csv"
          aria-label={t('itableExportCsv')}
          onClick={() => void handleExportCsv()}
        >
          <Download size={12} aria-hidden="true" />
          <span>{t('itableExportCsv')}</span>
        </button>
      </div>

      {selectedCell ? (
        <div
          className="itb__formula"
          role="region"
          aria-label={t('itableFormulaBarAria')}
          data-testid="itable-formula-bar"
        >
          <span className="itb__cellref" data-testid="itable-cellref">
            {activeCellRefLabel}
          </span>
          <input
            type="text"
            className="itb__formula-input"
            data-testid="itable-formula-input"
            aria-label={t('itableFormulaBarAria')}
            placeholder={t('itableFormulaPlaceholder')}
            readOnly={!canEdit}
            value={cellDraft}
            onChange={(e) => setCellDraft(e.target.value)}
            onBlur={() => void commitCurrentCell()}
            onKeyDown={(e) => {
              // An IME composition owns its keys (see handleCellInputKeyDown).
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === 'Enter') {
                e.preventDefault();
                void commitCurrentCell();
              } else if (e.key === 'Escape') {
                e.preventDefault();
                setCellDraft(rawValueAt(selectedCell.row, selectedCell.col));
              }
            }}
          />
          {activeEvalCell?.error ? (
            <span
              className="itb__formula-preview"
              data-error="true"
              aria-live="polite"
              data-testid="itable-formula-preview"
            >
              {t('itableFormulaError', { message: activeEvalCell.error })}
            </span>
          ) : activeEvalCell?.isFormula || cellDraft.trim().startsWith('=') ? (
            <span
              className="itb__formula-preview"
              aria-live="polite"
              data-testid="itable-formula-preview"
            >
              {t('itableFormulaResult', { value: activeEvalCell?.value ?? '' })}
            </span>
          ) : null}
        </div>
      ) : null}

      <div className="itb__wrap">
        <div className="itb__scroll">
          <table
            className="itb__table"
            // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-to-interactive-role -- A native table is an allowed host of the grid role (ARIA in HTML); oxlint has no such exception. The keys follow the APG data grid
            role="grid"
            aria-rowcount={displayRows.length + 1}
            aria-colcount={colCount}
          >
          <thead>
            {/* oxlint-disable-next-line jsx-a11y/no-interactive-element-to-noninteractive-role, jsx-a11y/no-redundant-roles -- a row of the grid: ARIA in HTML allows role=row on tr, oxlint does not know the grid context; the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role */}
            <tr role="row">
              {table.headers.map((header, hIdx) => {
                const isSorted = sortState?.col === hIdx;
                const hasFilter = Boolean(filters[hIdx]?.trim());
                const press = headerLongPress.bind(hIdx);
                return (
                  <th
                    key={hIdx}
                    className="itb__th"
                    // oxlint-disable-next-line jsx-a11y/no-redundant-roles -- the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role
                    role="columnheader"
                    data-align={alignments[hIdx]}
                    aria-sort={
                      isSorted ? (sortState.asc ? 'ascending' : 'descending') : 'none'
                    }
                    data-testid={`itable-header-${hIdx}`}
                    {...press}
                    onPointerDown={(e) => {
                      if (isPointerDragActive() || isLongPressEventClaimed(e.nativeEvent)) return;
                      press.onPointerDown(e);
                    }}
                    onContextMenu={(e) => {
                      if (isPointerDragActive()) {
                        e.preventDefault();
                        e.stopPropagation();
                        return;
                      }
                      if (keepsSystemContextMenu(e.target)) return;
                      e.preventDefault();
                      e.stopPropagation();
                      if (headerLongPress.justFired()) return;
                      setOpenColMenu(hIdx);
                    }}
                    onKeyDown={(e) => {
                      if (!isContextMenuKey(e) || keepsSystemContextMenu(e.target)) return;
                      e.preventDefault();
                      e.stopPropagation();
                      if (isPointerDragActive()) return;
                      setOpenColMenu(hIdx);
                    }}
                  >
                    <span className="itb__th-inner">
                      <span className="itb__th-label">
                        <InlineMarkdown text={header} onOpenLink={openLinkedTitle} />
                      </span>
                      <button
                        ref={(el) => {
                          if (el) colMenuBtnRefs.current.set(hIdx, el);
                          else colMenuBtnRefs.current.delete(hIdx);
                        }}
                        type="button"
                        className="rbv-icon-btn itb__th-menu"
                        data-testid={`itable-col-menu-${hIdx}`}
                        data-filtered={hasFilter ? 'true' : 'false'}
                        aria-haspopup="dialog"
                        aria-expanded={openColMenu === hIdx}
                        aria-label={t('itableColumnMenuAria', { column: header || String(hIdx + 1) })}
                        onClick={(e) => {
                          e.stopPropagation();
                          setOpenColMenu((cur) => (cur === hIdx ? null : hIdx));
                        }}
                      >
                        <MoreVertical size={13} aria-hidden="true" />
                        {hasFilter ? <span className="itb__filter-dot" aria-hidden="true" /> : null}
                      </button>
                    </span>
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {displayRows.map((entry, dIdx) => {
              const origRow = entry.origIdx;
              return (
                <tr
                  key={origRow}
                  // oxlint-disable-next-line jsx-a11y/no-interactive-element-to-noninteractive-role, jsx-a11y/no-redundant-roles -- a row of the grid: ARIA in HTML allows role=row on tr, oxlint does not know the grid context; the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role
                  role="row"
                  draggable={canEdit}
                  className={dragRowIdx === origRow ? 'itb__row--dragging' : undefined}
                  onDragStart={() => setDragRowIdx(origRow)}
                  onDragOver={(e) => {
                    if (dragRowIdx === null) return;
                    e.preventDefault();
                    setDropRowIdx(origRow);
                  }}
                  onDrop={() => {
                    if (dragRowIdx !== null && dragRowIdx !== origRow) {
                      void runOp({ type: 'moveRow', from: dragRowIdx, to: origRow });
                    }
                    setDragRowIdx(null);
                    setDropRowIdx(null);
                  }}
                  onDragEnd={() => {
                    setDragRowIdx(null);
                    setDropRowIdx(null);
                  }}
                >
                  {table.headers.map((_, cIdx) => {
                    const cell = entry.evalRow[cIdx];
                    const rawText = entry.rawRow[cIdx] ?? '';
                    const isSelected =
                      selectedCell?.row === origRow && selectedCell?.col === cIdx;
                    const isEditingHere = isSelected && editing;
                    const isFirstFocusTarget =
                      !selectedCell && dIdx === 0 && cIdx === 0;
                    const cellClasses = [
                      'itb__cell',
                      cell?.isFormula ? 'itb__cell--formula' : '',
                      cell?.error ? 'itb__cell--error' : '',
                    ]
                      .filter(Boolean)
                      .join(' ');
                    return (
                      <td
                        key={cIdx}
                        ref={(el) => {
                          const k = `${origRow}:${cIdx}`;
                          if (el) cellRefs.current.set(k, el);
                          else cellRefs.current.delete(k);
                        }}
                        // oxlint-disable-next-line jsx-a11y/no-redundant-roles -- the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role
                        role="gridcell"
                        tabIndex={isSelected || isFirstFocusTarget ? 0 : -1}
                        aria-selected={isSelected}
                        aria-label={t('itableCellAria', { row: origRow + 1, column: cIdx + 1 })}
                        data-align={alignments[cIdx]}
                        data-testid={`itable-cell-${origRow}-${cIdx}`}
                        className={cellClasses}
                        title={cell?.error ?? (cell?.isFormula ? rawText : undefined)}
                        onClick={() => {
                          if (isSelected && canEdit) {
                            setEditing(true);
                          } else {
                            selectAndFocusCell(origRow, cIdx, canEdit);
                          }
                        }}
                        onFocus={() => {
                          if (!isSelected) {
                            setSelectedCell({ row: origRow, col: cIdx });
                            setCellDraft(rawText);
                          }
                        }}
                        onKeyDown={(e) => handleCellKeyDown(e, dIdx, origRow, cIdx)}
                      >
                        {dropRowIdx === origRow && dragRowIdx !== origRow && cIdx === 0 ? (
                          <div className="itb__drop-line" aria-hidden="true" />
                        ) : null}
                        {isEditingHere ? (
                          <input
                            ref={cellInputRef}
                            type="text"
                            className="itb__cell-input"
                            data-testid="itable-cell-input"
                            aria-label={t('itableCellAria', {
                              row: origRow + 1,
                              column: cIdx + 1,
                            })}
                            value={cellDraft}
                            onChange={(e) => setCellDraft(e.target.value)}
                            onBlur={() => void commitCurrentCell()}
                            onKeyDown={(e) => handleCellInputKeyDown(e, dIdx, origRow, cIdx)}
                          />
                        ) : (
                          <>
                            <span>
                              {cell?.isFormula || cell?.error ? (
                                (cell.value ?? rawText)
                              ) : (
                                <InlineMarkdown
                                  text={cell?.value ?? rawText}
                                  onOpenLink={openLinkedTitle}
                                />
                              )}
                            </span>
                            {cell?.isFormula ? (
                              <span className="rich-formula-dot" aria-hidden="true">
                                fx
                              </span>
                            ) : null}
                          </>
                        )}
                      </td>
                    );
                  })}
                </tr>
              );
            })}
          </tbody>
        </table>
        </div>

        {canEdit ? (
          <button
            type="button"
            className="itb__add-col"
            aria-label={t('itableAddColumn')}
            title={t('itableAddColumn')}
            onClick={() => void runOp({ type: 'addColumn' })}
          >
            <Plus size={13} aria-hidden="true" />
          </button>
        ) : null}
      </div>

      {canEdit ? (
        <button
          type="button"
          className="itb__add-row"
          aria-label={t('itableAddRow')}
          onClick={() => void runOp({ type: 'addRow' })}
        >
          <Plus size={12} aria-hidden="true" />
          <span>{t('itableAddRow')}</span>
        </button>
      ) : null}

      {colPopoverSurface !== null
        ? createPortal(
            asColSheet ? (
              <div
                className="eo-sheet-backdrop b-popover-backdrop"
                role="presentation"
                onClick={(event) => {
                  if (event.target === event.currentTarget) closeColMenu();
                }}
              >
                {colPopoverSurface}
              </div>
            ) : (
              colPopoverSurface
            ),
            document.body,
          )
        : null}
    </div>
  );

  if (embedded) {
    return (
      <div data-testid={`rich-table-block-${table.index}`}>{innerContent}</div>
    );
  }

  return (
    <section className="rich-card" data-testid={`rich-table-block-${table.index}`}>
      <header className="rich-card__head">
        <span className="rich-card__title">
          <Table2 size={14} aria-hidden="true" />
          {table.hasFormulas ? t('richTableTitle') : t('richTablePlainTitle')}
        </span>
        {table.hasFormulas ? <Chip kind="accent">fx</Chip> : null}
      </header>
      {innerContent}
    </section>
  );
}
