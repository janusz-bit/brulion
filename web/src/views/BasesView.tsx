import {
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  ArrowUpDown,
  Calendar as CalendarIcon,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ClipboardPaste,
  Code2,
  Columns3,
  Copy,
  Eraser,
  FileText,
  Kanban,
  Layers,
  LayoutGrid,
  List,
  MapPin,
  Plus,
  Save,
  Search,
  SlidersHorizontal,
  Table2,
  X,
} from 'lucide-react';
import {
  Fragment,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from 'react';
import { createPortal } from 'react-dom';
import { Button, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  diagLogEvent,
  normalizeRpcError,
  type BaseFileSummaryDto,
  type BaseRowDto,
  type RichBaseBlock,
} from '@/rpc';
import { createNewPage } from '@/rpc/createNewPage';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from '@/shell/draftFlush';
import { copyNotSaved, useTypedField, type Typed } from '@/shell/typedField';
import { useAppStore } from '@/store/appStore';
import { findDropTargetAtPoint, usePointerDrag } from '@/utils/pointerDnd';
import { PointerDragGhost } from '@/utils/PointerDragGhost';
import { BasesMapView } from './BasesMapView';
import { formatMonthHeading } from './calendarHelpers';
import '@/styles/views/BasesView.css';
import {
  checkboxValueFromText,
  clampGridPos,
  encodeTsv,
  gridRange,
  gridRangeCellCount,
  gridRangeContains,
  isPrintableGridKey,
  moveGridPos,
  parseTsv,
  planGridPaste,
  tabGridPos,
  type GridMoveKey,
  type GridPos,
  type GridRange,
} from './basesGrid';

/** One cell's new value, as `onCellSave` takes it. */
export interface BaseCellChange {
  rowPageId: string;
  property: string;
  value: string;
  valueType?: string;
  /** The cell's text when editing began (or prior value for undo/redo). */
  expectedValue?: string;
}

/** Per-cell outcome returned from `onCellsSave`. */
export interface BaseCellSaveOutcome {
  ok: boolean;
  code?: string;
  error?: string;
}

export interface BaseBlockRendererProps {
  block: RichBaseBlock;
  querySource?: string;
  onSelectView?: (viewIndex: number) => void;
  onCellSave?: (
    rowPageId: string,
    property: string,
    value: string,
    valueType?: string,
    expectedValue?: string,
  ) => Promise<void>;
  /**
   * Several cells written as one step (a paste, a cleared range, an undo), so that the host
   * re-evaluates the view once. It answers with one flag or outcome per change — `false` /
   * `{ ok: false, code }` for a cell that was refused — or nothing when every change was written.
   * Without it the table writes the cells one after another through `onCellSave`.
   */
  onCellsSave?: (changes: BaseCellChange[]) => Promise<Array<boolean | BaseCellSaveOutcome> | void>;
  onCreateCard?: (title: string, groupProperty: string, groupValue: string) => Promise<void>;
  onCreateRow?: (title: string, inheritedTags: string[]) => Promise<void>;
  onRunQuery?: (source: string) => Promise<void>;
  onOpenPage?: (pageId: string) => void;
  /** Incremented by a parent when `block` updates from an external `vault.changed` refresh so an
   * edited cell's row stays held if the refresh filters it out mid-typing. */
  externalRefreshSeq?: number;
}

const VIEW_KINDS = ['table', 'board', 'gallery', 'calendar', 'list', 'map'] as const;
type BaseViewKind = (typeof VIEW_KINDS)[number];

/** A cell of the table's grid: where it is drawn, and the row and column it belongs to — the
 * cursor follows those when the rows are sorted or a column is hidden. */
interface GridCellRef extends GridPos {
  path: string;
  colId: string;
}

/** The cell whose editor is open; what is typed into it is `useTypedField`'s. */
interface EditingCell {
  rowPath: string;
  colIdx: number;
  original: string;
  property: string;
  valueType: string;
}

/** One cell's change inside an undoable step. */
interface CellEdit {
  rowPath: string;
  property: string;
  valueType: string;
  before: string;
  after: string;
}

const NO_CELL_KEYS: ReadonlySet<string> = new Set();
const GRID_UNDO_LIMIT = 100;

/** Who drew the table's selection with a pointer (see `gridPointerSource`). */
type GridPointerSource = 'touch' | 'pointer';

/** A drag that draws the selection: from a cell, or a corner handle of a touch selection. */
interface GridRangeDragItem {
  /** The corner that stays. */
  anchor: GridPos;
  /** The corner under the pointer when the drag began. */
  cursor: GridPos;
  pointerType: string;
  /** The cell under the pointer when it went down (`row:col`). A handle sits on a corner and
   * may be over the neighbouring cell: until the pointer leaves that cell, the range stays. */
  startKey?: string | null;
  moved?: boolean;
}

/** How long after a pointer range the mouse events and the click a browser sends for it are
 * taken as part of it, not as a new press (a new `pointerdown` on a cell ends it sooner). */
const GRID_RANGE_CLICK_GUARD_MS = 400;

function parseGridCellKey(key: string): GridPos | null {
  const [row, col] = key.split(':').map(Number);
  return Number.isInteger(row) && Number.isInteger(col) ? { row: row!, col: col! } : null;
}

function cellStateKey(rowPath: string, property: string): string {
  return `${rowPath}:${property}`;
}

/** A field that takes typed text — keys and the clipboard inside it are its own. */
function isTextEntryTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) return true;
  if (target instanceof HTMLInputElement) return target.type !== 'checkbox';
  return target.isContentEditable;
}

function buildMonthGrid(year: number, monthIndex: number): Array<{ iso: string; day: number; outside: boolean }> {
  const first = new Date(year, monthIndex, 1);
  const startDow = (first.getDay() + 6) % 7; // Monday = 0
  const gridStart = new Date(year, monthIndex, 1 - startDow);
  const cells: Array<{ iso: string; day: number; outside: boolean }> = [];
  for (let i = 0; i < 42; i += 1) {
    const d = new Date(gridStart.getFullYear(), gridStart.getMonth(), gridStart.getDate() + i);
    const iso = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    cells.push({
      iso,
      day: d.getDate(),
      outside: d.getMonth() !== monthIndex,
    });
  }
  return cells;
}

function shiftIsoDate(iso: string, deltaDays: number): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  if (!m) return iso;
  const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]) + deltaDays);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

export interface BaseCalendarDateField {
  property: string;
  colIdx: number;
  editable: boolean;
}

const ISO_DATE_PREFIX_RE = /^\d{4}-\d{2}-\d{2}/;
const ISO_DATE_WITH_TIME_RE =
  /^(\d{4}-\d{2}-\d{2})([ T]\d{2}:\d{2}(?::\d{2})?(?:Z|[+-]\d{2}:?\d{2})?)$/;

/** Resolves the property and column index that backs a Bases calendar view. */
export function resolveBaseCalendarDateField(block: RichBaseBlock): BaseCalendarDateField | null {
  const bare = (raw: string) => raw.replace(/^note\./i, '').trim().toLowerCase();
  if (block.groupProperty) {
    const target = bare(block.groupProperty);
    const colIdx = block.columns.findIndex(
      (c) => bare(c.property || c.id) === target || bare(c.id) === target,
    );
    const col = colIdx >= 0 ? block.columns[colIdx] : undefined;
    return {
      property: col?.property || block.groupProperty.replace(/^note\./i, ''),
      colIdx,
      editable: col ? col.editable : true,
    };
  }
  const editableDateColIdx = block.columns.findIndex(
    (c) => c.editable && (c.typeName === 'date' || c.typeName === 'datetime'),
  );
  if (editableDateColIdx >= 0) {
    const col = block.columns[editableDateColIdx]!;
    return {
      property: (col.property || col.id).replace(/^note\./i, ''),
      colIdx: editableDateColIdx,
      editable: true,
    };
  }
  const anyDateColIdx = block.columns.findIndex(
    (c) => c.typeName === 'date' || c.typeName === 'datetime',
  );
  if (anyDateColIdx >= 0) {
    const col = block.columns[anyDateColIdx]!;
    return {
      property: (col.property || col.id).replace(/^note\./i, ''),
      colIdx: anyDateColIdx,
      editable: col.editable,
    };
  }
  const namedDateColIdx = block.columns.findIndex((c) => {
    const name = bare(c.property || c.id);
    return name === 'date' || name === 'due' || name === 'deadline' || name === 'scheduled';
  });
  if (namedDateColIdx >= 0) {
    const col = block.columns[namedDateColIdx]!;
    return {
      property: (col.property || col.id).replace(/^note\./i, ''),
      colIdx: namedDateColIdx,
      editable: col.editable,
    };
  }
  if (block.rows.some((r) => Boolean(r.date && ISO_DATE_PREFIX_RE.test(r.date)))) {
    return { property: 'date', colIdx: -1, editable: true };
  }
  return null;
}

/** Returns the row's raw ISO date (preserving any time component from its date cell). */
export function getBaseRowRawDate(row: BaseRowDto, colIdx: number): string | null {
  if (colIdx >= 0) {
    const cellText = row.cells[colIdx]?.text?.trim() ?? '';
    if (ISO_DATE_PREFIX_RE.test(cellText)) return cellText;
  }
  const fallback = row.date?.trim() ?? '';
  if (ISO_DATE_PREFIX_RE.test(fallback)) return fallback;
  return null;
}

/** Replaces the YYYY-MM-DD portion while keeping any existing time suffix (`HH:MM`, `THH:MM`, etc.). */
export function replaceIsoDatePreservingTime(
  rawDate: string | null | undefined,
  targetIso: string,
): { value: string; valueType: 'date' | 'datetime' } {
  const trimmed = (rawDate ?? '').trim();
  const match = ISO_DATE_WITH_TIME_RE.exec(trimmed);
  if (match && match[2]) {
    return { value: `${targetIso}${match[2]}`, valueType: 'datetime' };
  }
  return { value: targetIso, valueType: 'date' };
}

interface BoardDragItem {
  rowPath: string;
  cardTitle: string;
  fromKey: string;
  fromValue: string;
  fromLabel: string;
}

interface BoardMoveStep {
  rowPath: string;
  cardTitle: string;
  property: string;
  fromValue: string;
  fromLabel: string;
  toValue: string;
  toLabel: string;
  undone?: boolean;
}

interface BaseCalDragItem {
  rowPath: string;
  title: string;
  rawDate: string;
  fromIso: string;
}

interface BaseCalMoveStep {
  rowPath: string;
  title: string;
  property: string;
  beforeValue: string;
  beforeType: 'date' | 'datetime';
  beforeIso: string;
  afterValue: string;
  afterType: 'date' | 'datetime';
  afterIso: string;
  undone?: boolean;
}

function parseQueryClauses(source: string): string[] {
  return source
    .split('\n')
    .map((l) => l.trim())
    .filter(
      (l) =>
        /^(?:FROM|WHERE|SORT|GROUP BY|LIMIT|filter|order|groupBy)\b/i.test(l) ||
        /^-\s+\S+/.test(l),
    );
}

export function appendBaseYamlFilter(prev: string, expression = 'status != "done"'): string {
  const normalized = prev.replaceAll('\r\n', '\n').trimEnd();
  if (!normalized.trim()) {
    return `filters:\n  and:\n    - ${expression}`;
  }
  const lines = normalized.split('\n');
  const filtersIdx = lines.findIndex((l) => /^filters\s*:/i.test(l.trim()) && !/^\s+/.test(l));
  if (filtersIdx >= 0) {
    // Find the end of the top-level filters: block
    let blockEnd = lines.length;
    for (let i = filtersIdx + 1; i < lines.length; i += 1) {
      const l = lines[i]!;
      if (l.trim() !== '' && !/^\s/.test(l)) {
        blockEnd = i;
        break;
      }
    }
    const andIdx = lines.findIndex(
      (l, idx) => idx > filtersIdx && idx < blockEnd && /^\s+and\s*:\s*$/i.test(l),
    );
    if (andIdx >= 0) {
      const andIndent = lines[andIdx]!.match(/^(\s*)/)?.[1] ?? '  ';
      let insertAt = andIdx + 1;
      while (insertAt < blockEnd) {
        const cur = lines[insertAt]!;
        if (cur.trim() === '' || cur.startsWith(`${andIndent}  `) || cur.startsWith(`${andIndent}-`)) {
          insertAt += 1;
        } else {
          break;
        }
      }
      lines.splice(insertAt, 0, `${andIndent}  - ${expression}`);
      return lines.join('\n');
    }
    lines.splice(blockEnd, 0, `  and:`, `    - ${expression}`);
    return lines.join('\n');
  }
  return `${normalized}\nfilters:\n  and:\n    - ${expression}`;
}

export function normalizeBaseFilterText(input: string): string {
  return input
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[łŁ]/g, 'l')
    .toLowerCase();
}

export function extractBaseFilterTags(source: string): string[] {
  if (!source.trim()) return [];
  const tags: string[] = [];
  const seen = new Set<string>();
  const lines = source.replaceAll('\r\n', '\n').split('\n');
  let notBlockIndent: number | null = null;

  for (const rawLine of lines) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    const indent = rawLine.match(/^(\s*)/)?.[1]?.length ?? 0;

    if (notBlockIndent !== null && indent <= notBlockIndent) {
      notBlockIndent = null;
    }
    if (/^(?:-\s+)?not\s*:\s*$/i.test(trimmed)) {
      notBlockIndent = indent;
      continue;
    }
    if (notBlockIndent !== null) continue;

    const callRe = /(!)?\bfile\.hasTag\s*\(([^)]*)\)/g;
    for (const match of rawLine.matchAll(callRe)) {
      if (match[1] === '!') continue;
      const argsRaw = match[2] ?? '';
      const argRe = /["']([^"']+)["']/g;
      for (const argMatch of argsRaw.matchAll(argRe)) {
        const cleaned = (argMatch[1] ?? '').trim().replace(/^#+/, '');
        if (cleaned && !seen.has(cleaned.toLowerCase())) {
          seen.add(cleaned.toLowerCase());
          tags.push(cleaned);
        }
      }
    }
  }
  return tags;
}

export function BaseBlockRenderer({
  block: given,
  querySource = '',
  onSelectView,
  onCellSave,
  onCellsSave,
  onCreateCard,
  onCreateRow,
  onRunQuery,
  onOpenPage,
  externalRefreshSeq,
}: BaseBlockRendererProps) {
  const { t, tp, language } = useI18n();
  const client = useAppStore((s) => s.client);
  const navigate = useAppStore((s) => s.navigate);
  const setPageProperty = useAppStore((s) => s.setPageProperty);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const dismissToast = useAppStore((s) => s.dismissToast);

  const [localKindOverride, setLocalKindOverride] = useState<BaseViewKind | null>(null);
  const [editingCell, setEditingCellState] = useState<EditingCell | null>(null);
  // The base as it is shown while a cell saved with its editor open (`saveOpenFields`) is typed
  // into: by its new value the row may be filtered out or stand elsewhere, and the field with it.
  const [held, setHeld] = useState<RichBaseBlock | null>(null);
  const isHeld = held?.path === given.path && held?.activeView === given.activeView;
  // Hold a row filtered out by an external `vault.changed` refresh only while the user is actively
  // typing in it on the same base/view. Direct `block` prop changes (view switch or dropped row
  // without an external refresh or Home hold) close the editor and flush typed text.
  const [externalHold, setExternalHold] = useState<{
    block: RichBaseBlock;
    rowPath: string;
  } | null>(null);
  const hasTypedCellRef = useRef(false);
  const lastBlockRef = useRef<RichBaseBlock>(given);
  const lastExternalSeqRef = useRef<number | undefined>(externalRefreshSeq);
  const externalSeqChanged =
    externalRefreshSeq !== undefined && externalRefreshSeq !== lastExternalSeqRef.current;
  const isExternalHeld =
    externalHold !== null &&
    editingCell !== null &&
    editingCell.rowPath === externalHold.rowPath &&
    externalHold.block.path === given.path &&
    externalHold.block.activeView === given.activeView &&
    !given.rows.some((row) => row.path === externalHold.rowPath);
  const shouldStartExternalHold =
    externalSeqChanged &&
    editingCell !== null &&
    hasTypedCellRef.current &&
    lastBlockRef.current.path === given.path &&
    lastBlockRef.current.activeView === given.activeView &&
    !given.rows.some((row) => row.path === editingCell.rowPath);
  const isRowHeldForEdit = isExternalHeld || shouldStartExternalHold;
  const block = held && isHeld ? held : isExternalHeld ? externalHold.block : shouldStartExternalHold ? lastBlockRef.current : given;
  useEffect(() => {
    lastExternalSeqRef.current = externalRefreshSeq;
    if (shouldStartExternalHold && editingCell) {
      setExternalHold({ block: lastBlockRef.current, rowPath: editingCell.rowPath });
    } else if (externalHold && !isExternalHeld) {
      setExternalHold(null);
    }
    if (!isRowHeldForEdit) {
      lastBlockRef.current = given;
    }
  }, [externalRefreshSeq, shouldStartExternalHold, editingCell, externalHold, isExternalHeld, isRowHeldForEdit, given]);
  const [savingKeys, setSavingKeys] = useState<ReadonlySet<string>>(NO_CELL_KEYS);
  const [cellErrorKeys, setCellErrorKeys] = useState<ReadonlySet<string>>(NO_CELL_KEYS);

  // The table as a keyboard grid: the cell cursor, the selection's other corner, and the steps
  // Ctrl+Z takes back.
  const [gridCursor, setGridCursor] = useState<GridCellRef | null>(null);
  const [gridAnchor, setGridAnchor] = useState<GridCellRef | null>(null);
  const [gridLiveMsg, setGridLiveMsg] = useState('');
  // Who made the selection when a pointer made it: a finger (`touch`: corner handles and the
  // action bar) or a mouse or pen (`pointer`: the action bar once it is a range). Keys clear it.
  const [gridPointerSource, setGridPointerSource] = useState<GridPointerSource | null>(null);
  // What the action bar copied last, for a paste where the system clipboard cannot be read.
  const gridCopiedTextRef = useRef<string | null>(null);
  // When a pointer range ended: the mouse events a browser sends after it are not a new press.
  const gridRangeEndedAtRef = useRef(0);
  const gridBarRef = useRef<HTMLDivElement | null>(null);
  const [, setGridFocusTick] = useState(0);
  const tableRef = useRef<HTMLTableElement | null>(null);
  const focusCursorRef = useRef(false);
  const editingRef = useRef<EditingCell | null>(null);
  const undoStackRef = useRef<CellEdit[][]>([]);
  const redoStackRef = useRef<CellEdit[][]>([]);
  const gridQueueRef = useRef<Promise<void>>(Promise.resolve());
  const gridStepsLeftRef = useRef(0);
  const cellSaversRef = useRef({ onCellSave, onCellsSave });
  useEffect(() => {
    cellSaversRef.current = { onCellSave, onCellsSave };
  }, [onCellSave, onCellsSave]);

  const setEditingCell = (next: EditingCell | null) => {
    editingRef.current = next;
    setEditingCellState(next);
  };
  const [sortCol, setSortCol] = useState<number | null>(null);
  const [sortDesc, setSortDesc] = useState(false);
  const [quickSearch, setQuickSearch] = useState('');
  const [groupColId, setGroupColId] = useState('');
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(() => new Set());
  const [addingRow, setAddingRow] = useState(false);
  const [newRowTitle, setNewRowTitle] = useState('');
  const [creatingRow, setCreatingRow] = useState(false);

  // Column visibility picker
  const [columnsOpen, setColumnsOpen] = useState(false);
  const [columnsFilter, setColumnsFilter] = useState('');
  const [hiddenColumns, setHiddenColumns] = useState<Set<string>>(() => new Set());
  const columnsToolsRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!columnsOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (columnsToolsRef.current && !columnsToolsRef.current.contains(event.target as Node)) {
        setColumnsOpen(false);
      }
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setColumnsOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [columnsOpen]);

  const localizeColumnLabel = useCallback(
    (col: RichBaseBlock['columns'][number]): string => {
      const id = col.id.toLowerCase();
      const label = col.label.trim();
      const lowerLabel = label.toLowerCase();
      // Honor explicit custom displayName from the .base file before applying localized defaults.
      if (id === 'file.name') {
        if (!label || lowerLabel === 'name' || lowerLabel === 'file.name') {
          return t('basesColName');
        }
        return label;
      }
      if (id === 'file.folder') {
        if (!label || lowerLabel === 'folder' || lowerLabel === 'file.folder') {
          return t('basesColFolder');
        }
        return label;
      }
      if (id === 'file.tags') {
        if (!label || lowerLabel === 'tags' || lowerLabel === 'file.tags') {
          return t('basesColTags');
        }
        return label;
      }
      if (
        id === 'file.path' ||
        id === 'file.mtime' ||
        id === 'file.ctime' ||
        id === 'file.size' ||
        id === 'file.ext' ||
        id === 'file.basename'
      ) {
        return label || col.id;
      }
      if (!label) return col.id;
      if (label === 'Name') return t('basesColName');
      if (label === 'Folder') return t('basesColFolder');
      if (label === 'Tags') return t('basesColTags');
      return label;
    },
    [t],
  );

  const displayBlockTitle =
    block.title.trim() === 'All Notes' ? t('basesAllNotesTitle') : block.title;

  // Query editor strip
  const [queryOpen, setQueryOpen] = useState(false);
  const [queryDraft, setQueryDraft] = useState(querySource);
  const [queryStatus, setQueryStatus] = useState<{ error: boolean; text: string } | null>(null);

  // Board Pointer-Events DnD, keyboard grab, Undo, and Add Card
  const boardRef = useRef<HTMLDivElement | null>(null);
  const boardUndoStackRef = useRef<BoardMoveStep[]>([]);
  const [grabbedCard, setGrabbedCard] = useState<{ path: string; title: string; colIdx: number } | null>(null);
  const [boardLiveMsg, setBoardLiveMsg] = useState('');
  const [addingColKey, setAddingColKey] = useState<string | null>(null);
  const [newCardTitle, setNewCardTitle] = useState('');

  // Calendar Pointer-Events DnD, keyboard reschedule, Undo, and month navigation
  const calRef = useRef<HTMLDivElement | null>(null);
  const calUndoStackRef = useRef<BaseCalMoveStep[]>([]);
  const [grabbedCalItem, setGrabbedCalItem] = useState<{
    path: string;
    title: string;
    rawDate: string;
    fromIso: string;
    targetIso: string;
  } | null>(null);
  const [calLiveMsg, setCalLiveMsg] = useState('');
  const calDateField = useMemo(() => resolveBaseCalendarDateField(block), [block]);

  const todayIso = useMemo(() => {
    const now = new Date();
    return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
  }, []);
  const [calMonth, setCalMonth] = useState(() => {
    const dateField = resolveBaseCalendarDateField(block);
    const colIdx = dateField?.colIdx ?? -1;
    let firstDated: string | undefined;
    for (const r of block.rows) {
      const raw = getBaseRowRawDate(r, colIdx);
      if (raw) {
        firstDated = raw;
        break;
      }
    }
    if (firstDated) {
      const [y, m] = firstDated.slice(0, 10).split('-').map(Number);
      if (y && m) return { year: y, month: m - 1 };
    }
    const now = new Date();
    return { year: now.getFullYear(), month: now.getMonth() };
  });
  const [expandedCalDay, setExpandedCalDay] = useState<string | null>(null);

  useEffect(() => {
    setLocalKindOverride(null);
  }, [block.kind, block.activeView]);

  useEffect(() => {
    setQueryDraft(querySource);
  }, [querySource]);

  useEffect(() => {
    if (sortCol !== null && sortCol >= block.columns.length) {
      setSortCol(null);
    }
    if (groupColId && !block.columns.some((c) => c.id === groupColId)) {
      setGroupColId('');
      setCollapsedGroups(new Set());
    }
  }, [block.columns, sortCol, groupColId]);

  const effectiveKind: BaseViewKind = (localKindOverride ??
    (VIEW_KINDS.includes(block.kind as BaseViewKind) ? block.kind : 'table')) as BaseViewKind;

  const visibleColumns = useMemo(
    () =>
      block.columns
        .map((col, origIdx) => ({ col, origIdx }))
        .filter(({ col }, idx) => idx === 0 || !hiddenColumns.has(col.id)),
    [block.columns, hiddenColumns],
  );

  const groupableColumns = useMemo(
    () =>
      block.columns
        .map((col, origIdx) => ({ col, origIdx }))
        .filter(({ col, origIdx }) => origIdx > 0 && col.id.toLowerCase() !== 'file.name'),
    [block.columns],
  );

  const normalizedQuickSearch = useMemo(
    () => normalizeBaseFilterText(quickSearch.trim()),
    [quickSearch],
  );
  const isQuickFilterActive = normalizedQuickSearch.length > 0;

  const matchingRowIndexSet = useMemo(() => {
    if (!isQuickFilterActive) return null;
    const set = new Set<number>();
    block.rows.forEach((row, idx) => {
      if (normalizeBaseFilterText(row.title).includes(normalizedQuickSearch)) {
        set.add(idx);
        return;
      }
      for (const cell of row.cells) {
        if (cell.text && normalizeBaseFilterText(cell.text).includes(normalizedQuickSearch)) {
          set.add(idx);
          return;
        }
      }
    });
    return set;
  }, [block.rows, isQuickFilterActive, normalizedQuickSearch]);

  const filteredRows = useMemo(() => {
    if (!matchingRowIndexSet) return block.rows;
    return block.rows.filter((_, idx) => matchingRowIndexSet.has(idx));
  }, [block.rows, matchingRowIndexSet]);

  const sortedRows = useMemo(() => {
    if (sortCol === null) return filteredRows;
    return [...filteredRows].sort((a, b) => {
      const av = a.cells[sortCol]?.text ?? '';
      const bv = b.cells[sortCol]?.text ?? '';
      const cmp = av.localeCompare(bv, undefined, { numeric: true, sensitivity: 'base' });
      return sortDesc ? -cmp : cmp;
    });
  }, [filteredRows, sortCol, sortDesc]);

  const tableGroups = useMemo(() => {
    if (!groupColId) return null;
    const colIdx = block.columns.findIndex((c) => c.id === groupColId);
    if (colIdx < 0) return null;
    const grouped = new Map<string, typeof sortedRows>();
    for (const row of sortedRows) {
      const val = row.cells[colIdx]?.text?.trim() || '';
      const bucket = grouped.get(val) ?? [];
      bucket.push(row);
      grouped.set(val, bucket);
    }
    return Array.from(grouped.entries()).map(([val, rows]) => ({
      key: val || '__empty__',
      label: val || t('baseViewBoardNoValue'),
      rows,
    }));
  }, [block.columns, groupColId, sortedRows, t]);

  const inheritedFilterTags = useMemo(
    () => extractBaseFilterTags(queryDraft || querySource),
    [queryDraft, querySource],
  );

  const effectiveGroups = useMemo(() => {
    const baseGroups =
      block.groups.length > 0
        ? block.groups
        : (() => {
            const grouped = new Map<string, number[]>();
            block.rows.forEach((row, idx) => {
              const val = row.cells[1]?.text?.trim() || '';
              const list = grouped.get(val) ?? [];
              list.push(idx);
              grouped.set(val, list);
            });
            if (grouped.size === 0) {
              return [
                {
                  key: 'default',
                  label: t('baseViewBoardNoValue'),
                  value: '',
                  droppable: true,
                  rows: [],
                },
              ];
            }
            return Array.from(grouped.entries()).map(([val, rows]) => ({
              key: val || 'none',
              label: val || t('baseViewBoardNoValue'),
              value: val,
              droppable: true,
              rows,
            }));
          })();
    if (!matchingRowIndexSet) return baseGroups;
    return baseGroups.map((grp) => ({
      ...grp,
      rows: grp.rows.filter((rIdx) => matchingRowIndexSet.has(rIdx)),
    }));
  }, [block.groups, block.rows, matchingRowIndexSet, t]);

  const effectiveGroupProp =
    block.groupProperty || block.columns[1]?.property || block.columns[1]?.id || 'status';

  // ── The table as a keyboard grid ────────────────────────────────────────────────────────────
  // The grid is the rows as drawn (sorted, filtered, collapsed groups left out) by the shown
  // columns; group headings and the summary row are not part of it.
  const gridRows = useMemo(
    () =>
      tableGroups
        ? tableGroups.flatMap((group) => (collapsedGroups.has(group.key) ? [] : group.rows))
        : sortedRows,
    [tableGroups, collapsedGroups, sortedRows],
  );
  const gridRowIndex = useMemo(() => new Map(gridRows.map((row, idx) => [row, idx])), [gridRows]);
  const gridSize = { rows: gridRows.length, cols: visibleColumns.length };
  const hasGrid = effectiveKind === 'table' && gridSize.rows > 0 && gridSize.cols > 0;

  const resolveGridRef = (ref: GridCellRef | null): GridPos | null => {
    if (!ref) return null;
    let row =
      gridRows[ref.row]?.path === ref.path
        ? ref.row
        : gridRows.findIndex((r) => r.path === ref.path);
    if (row < 0) row = ref.row;
    let col =
      visibleColumns[ref.col]?.col.id === ref.colId
        ? ref.col
        : visibleColumns.findIndex((c) => c.col.id === ref.colId);
    if (col < 0) col = ref.col;
    return clampGridPos({ row, col }, gridSize);
  };
  const cursorPos = resolveGridRef(gridCursor);
  const anchorPos = resolveGridRef(gridAnchor) ?? cursorPos;
  const gridSelection: GridRange | null =
    cursorPos && anchorPos ? gridRange(anchorPos, cursorPos) : null;
  const gridSelectionIsRange = gridSelection !== null && gridRangeCellCount(gridSelection) > 1;
  // Roving tabindex: the cursor's cell is the grid's one tab stop, the first cell before any.
  const gridTabStop: GridPos = cursorPos ?? { row: 0, col: 0 };

  const makeGridRef = (pos: GridPos): GridCellRef | null => {
    const row = gridRows[pos.row];
    const shown = visibleColumns[pos.col];
    return row && shown ? { row: pos.row, col: pos.col, path: row.path, colId: shown.col.id } : null;
  };

  const placeGridCursor = (pos: GridPos, opts: { extend?: boolean; focus?: boolean } = {}) => {
    const ref = makeGridRef(pos);
    if (!ref) return;
    setGridCursor(ref);
    if (!opts.extend) {
      setGridAnchor(ref);
      setGridPointerSource(null);
    } else if (!gridAnchor) setGridAnchor(cursorPos ? makeGridRef(cursorPos) : ref);
    if (opts.focus !== false) focusCursorRef.current = true;
  };

  /** Moves the selection's free corner to the cell under the pointer (`row:col`). */
  function followGridPointer(item: GridRangeDragItem, key: string) {
    if (!item.moved && key === item.startKey) return;
    item.moved = true;
    const pos = parseGridCellKey(key);
    if (pos) setGridRangeCorners(item.anchor, pos);
  }

  /** Sets both corners of the selection, as a pointer drew them. */
  const setGridRangeCorners = (anchor: GridPos, cursor: GridPos) => {
    const anchorRef = makeGridRef(anchor);
    const cursorRef = makeGridRef(cursor);
    if (!anchorRef || !cursorRef) return;
    setGridAnchor(anchorRef);
    setGridCursor(cursorRef);
  };

  // The focus follows the cursor: after a key moved it, an edit closed, or a save redrew the rows.
  useEffect(() => {
    if (!focusCursorRef.current || editingCell) return;
    focusCursorRef.current = false;
    if (!cursorPos) return;
    tableRef.current
      ?.querySelector<HTMLElement>(
        `[data-grid-row="${cursorPos.row}"][data-grid-col="${cursorPos.col}"]`,
      )
      ?.focus();
  });

  // A row that went away while its cell was open (a re-evaluation dropped it) takes the editor
  // with it, flushing any typed text. During an external `vault.changed` refresh that keeps the
  // same base/view open, `block` is held above so typed text is not dropped mid-edit.
  useEffect(() => {
    if (editingCell && !gridRows.some((row) => row.path === editingCell.rowPath)) {
      editingRef.current = null;
      setEditingCellState(null);
    }
  }, [editingCell, gridRows]);

  // Another base has other rows: its steps are not this table's to undo.
  const gridIdentity = `${block.path ?? ''}\u0000${block.title}`;
  useEffect(() => {
    undoStackRef.current = [];
    redoStackRef.current = [];
    setGridPointerSource(null);
    boardUndoStackRef.current = [];
    calUndoStackRef.current = [];
    setGrabbedCard(null);
    setGrabbedCalItem(null);
  }, [gridIdentity]);

  /** What the grid knows of a cell: its value, and whether a key or a paste may write it. */
  const gridCellAt = (pos: GridPos) => {
    const row = gridRows[pos.row];
    const shown = visibleColumns[pos.col];
    if (!row || !shown) return null;
    const { col, origIdx } = shown;
    const cell = row.cells[origIdx];
    const canSave = Boolean(onCellSave || onCellsSave) && col.editable;
    const isCheckbox = canSave && col.typeName === 'checkbox';
    // The first column's link opens its note; it is never a field.
    const isLink = !isCheckbox && origIdx === 0 && Boolean(cell?.pageId);
    return {
      row,
      col,
      origIdx,
      cell,
      text: cell?.text ?? '',
      propKey: col.property || col.id,
      isCheckbox,
      isLink,
      writable: canSave && !isLink,
    };
  };

  const saveCellEdits = async (
    edits: CellEdit[],
    backwards: boolean,
  ): Promise<{ done: CellEdit[]; outcomes: BaseCellSaveOutcome[] }> => {
    const savers = cellSaversRef.current;
    if (edits.length === 0 || (!savers.onCellSave && !savers.onCellsSave)) {
      return { done: [], outcomes: [] };
    }
    const changes: BaseCellChange[] = edits.map((edit) => ({
      rowPageId: edit.rowPath,
      property: edit.property,
      value: backwards ? edit.before : edit.after,
      valueType: edit.valueType,
      expectedValue: backwards ? edit.after : edit.before,
    }));
    const keys = edits.map((edit) => cellStateKey(edit.rowPath, edit.property));
    setSavingKeys(new Set(keys));
    setCellErrorKeys(NO_CELL_KEYS);
    let outcomes: BaseCellSaveOutcome[] = [];
    try {
      if (savers.onCellsSave) {
        const flags = await savers.onCellsSave(changes);
        outcomes = changes.map((_, idx) => {
          const entry = flags?.[idx];
          if (entry === undefined) return { ok: true };
          return typeof entry === 'boolean' ? { ok: entry } : entry;
        });
      } else if (savers.onCellSave) {
        for (const change of changes) {
          try {
            await savers.onCellSave(
              change.rowPageId,
              change.property,
              change.value,
              change.valueType,
              change.expectedValue,
            );
            outcomes.push({ ok: true });
          } catch (err) {
            const rpcErr = normalizeRpcError(err);
            outcomes.push({ ok: false, code: rpcErr.code, error: rpcErr.message });
          }
        }
      }
    } catch (err) {
      const rpcErr = normalizeRpcError(err);
      outcomes = changes.map(() => ({ ok: false, code: rpcErr.code, error: rpcErr.message }));
    } finally {
      setSavingKeys(NO_CELL_KEYS);
    }
    const failed = keys.filter((_, idx) => !outcomes[idx]?.ok);
    if (failed.length > 0) setCellErrorKeys(new Set(failed));
    // The same array when nothing was refused: the step keeps its identity on the undo stack.
    const done = failed.length === 0 ? edits : edits.filter((_, idx) => outcomes[idx]?.ok);
    return { done, outcomes };
  };

  /** Saves run one after another, so that an undo pressed during a save waits for it. */
  const enqueueGridStep = (step: () => Promise<void>): Promise<void> => {
    gridStepsLeftRef.current += 1;
    gridQueueRef.current = gridQueueRef.current
      .then(step)
      .catch(() => {})
      .finally(() => {
        gridStepsLeftRef.current -= 1;
      });
    return gridQueueRef.current;
  };
  // Whoever has the open cell saved waits for the steps before it too: another notebook that is
  // opened then takes none of them.
  useEffect(() => {
    const onFlush = (event: Event) => {
      if (gridStepsLeftRef.current === 0) return;
      (event as CustomEvent<FlushActiveEditDetail>).detail.promises.push(gridQueueRef.current);
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    return () => window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
  }, []);

  /** Gives the focus back to the cursor's cell when a redraw of the rows dropped it. */
  const restoreGridFocus = () => {
    const active = document.activeElement;
    if (active && active !== document.body) return;
    focusCursorRef.current = true;
    setGridFocusTick((n) => n + 1);
  };

  const reportRefusedCells = (
    edits: CellEdit[],
    outcomes: BaseCellSaveOutcome[],
    backwards: boolean,
  ) => {
    const conflicted: CellEdit[] = [];
    let otherFailed = 0;
    edits.forEach((edit, idx) => {
      const outcome = outcomes[idx];
      if (!outcome || outcome.ok) return;
      if (outcome.code === 'conflict') {
        conflicted.push(edit);
      } else {
        otherFailed += 1;
      }
    });
    if (conflicted.length === 1) {
      const item = conflicted[0]!;
      const attempted = backwards ? item.before : item.after;
      const toastId = `base-grid-conflict-${Date.now()}`;
      pushToast({
        id: toastId,
        tone: 'warning',
        durationMs: 0,
        message: t('draftNotSavedChangedToast', { field: item.property, text: attempted }),
        actionLabel: t('blockMenuGroupCopy'),
        onAction: () => void copyNotSaved(attempted, toastId),
      });
    } else if (conflicted.length > 1) {
      const copied = conflicted.map((item) => (backwards ? item.before : item.after)).join('\n');
      const toastId = `base-grid-conflict-${Date.now()}`;
      pushToast({
        id: toastId,
        tone: 'warning',
        durationMs: 0,
        message: tp('baseGridCellsConflict', conflicted.length),
        actionLabel: t('blockMenuGroupCopy'),
        onAction: () => void copyNotSaved(copied, toastId),
      });
    }
    if (otherFailed > 0) {
      pushToast({
        id: `base-grid-refused-${Date.now()}`,
        message: edits.length === 1 ? t('baseViewCellSaveError') : t('baseGridSaveFailed', { count: otherFailed }),
        tone: 'danger',
      });
    }
  };

  /** Takes back the last step — every cell of it. With `only`, just when that step is the last. */
  const undoGridStep = (only?: CellEdit[]) => {
    void enqueueGridStep(async () => {
      const stack = undoStackRef.current;
      const step = stack[stack.length - 1];
      if (!step || (only && step !== only)) return;
      stack.pop();
      const { done, outcomes } = await saveCellEdits(step, true);
      if (done.length > 0) redoStackRef.current.push(done);
      reportRefusedCells(step, outcomes, true);
      setGridLiveMsg(t('baseGridUndone', { count: done.length }));
      restoreGridFocus();
    });
  };

  const redoGridStep = () => {
    void enqueueGridStep(async () => {
      const step = redoStackRef.current.pop();
      if (!step) return;
      const { done, outcomes } = await saveCellEdits(step, false);
      if (done.length > 0) undoStackRef.current.push(done);
      reportRefusedCells(step, outcomes, false);
      setGridLiveMsg(t('baseGridRedone', { count: done.length }));
      restoreGridFocus();
    });
  };

  /**
   * Writes the cells as one step: one entry on the undo stack however many cells it holds. Answers
   * whether every cell was written; one that was not is said in a toast, unless `isQuiet`.
   */
  const commitCellEdits = async (
    edits: CellEdit[],
    opts: {
      announce?: 'baseGridPasted' | 'baseGridCleared';
      refocus?: boolean;
      isQuiet?: boolean;
    } = {},
  ): Promise<boolean> => {
    let refused = edits.length;
    if (refused === 0) return true;
    await enqueueGridStep(async () => {
      const { done, outcomes } = await saveCellEdits(edits, false);
      refused = edits.length - done.length;
      if (done.length > 0) {
        undoStackRef.current.push(done);
        if (undoStackRef.current.length > GRID_UNDO_LIMIT) undoStackRef.current.shift();
        redoStackRef.current = [];
      }
      if (!opts.isQuiet) reportRefusedCells(edits, outcomes, false);
      if (opts.announce && done.length > 0) {
        const message = t(opts.announce, { count: done.length });
        setGridLiveMsg(message);
        if (done.length > 1) {
          pushToast({
            id: `base-grid-step-${Date.now()}`,
            message,
            actionLabel: t('baseGridUndo'),
            onAction: () => undoGridStep(done),
          });
        }
      }
      if (opts.refocus !== false) restoreGridFocus();
    });
    return refused === 0;
  };

  // What is typed into the open cell, and the value it is typed over (docs/TAURI.md "What is typed
  // is never dropped").
  const cellFieldOf = ({ rowPath, property }: { rowPath: string; property: string }) =>
    [gridIdentity, rowPath, property].join('\u0000');
  type CellBase = Omit<CellEdit, 'after'>;
  // Whether something was typed since the last `handOver`.
  const isTypedSinceRef = useRef(false);
  // The text saved last from a cell that stayed open (a lock, a part of the window replaced), and
  // what the cell holds after that: what is typed next is made from it, unless it was refused.
  const sentCellRef = useRef<{
    field: string;
    text: string;
    holds: Promise<string>;
    isSaved: boolean;
  } | null>(null);
  const sentAsBaseOf = ({ field, base }: Typed<CellBase>) => {
    const sent = sentCellRef.current;
    return sent?.field === field && sent.text === base.before ? sent : null;
  };
  /** Saves the cell; answers whether it was written, and what the cell holds then. */
  const saveTypedCell = async (
    typed: Typed<CellBase>,
    opts: { refocus?: boolean; isQuiet?: boolean } = {},
  ) => {
    const { text, base } = typed;
    const before = (await sentAsBaseOf(typed)?.holds) ?? base.before;
    const isSaved =
      text === before ||
      (await commitCellEdits([{ ...base, before, after: text }], { refocus: false, ...opts }));
    return { isSaved, holds: isSaved ? text : before };
  };
  const isCellInNote = (typed: Typed<CellBase>) =>
    typed.text === typed.base.before && sentAsBaseOf(typed)?.isSaved !== false;
  const {
    typed: typedCell,
    type: typeCell,
    leave: leaveTypedCell,
    take: takeTypedCell,
  } = useTypedField<CellBase, { refocus: boolean }>({
    pageId: editingCell?.rowPath,
    shown: editingCell && cellFieldOf(editingCell),
    handOver: async (typed, closed) => {
      if (closed) {
        await saveTypedCell(typed, closed);
        return;
      }
      const { text, field } = typed;
      isTypedSinceRef.current = false;
      const openHere = () => {
        const open = editingRef.current;
        return open && cellFieldOf(open) === field ? open : null;
      };
      // Asked for while the cell stays open (a lock, a part of the window replaced): it shows the
      // text handed over, and what is typed next is made from that.
      const open = openHere();
      if (open) setEditingCell({ ...open, original: text });
      const saving = saveTypedCell(typed);
      const sent = { field, text, holds: saving.then(({ holds }) => holds), isSaved: false };
      sentCellRef.current = sent;
      const { isSaved, holds } = await saving;
      sent.isSaved = isSaved;
      if (isSaved) return;
      const still = openHere();
      if (still?.original !== text || isTypedSinceRef.current) return;
      // Refused: the text is one typed over the old value again.
      const before = { ...still, original: holds };
      setEditingCell(before);
      typeInCell(text, before);
    },
    keep: (typed) => {
      if (isCellInNote(typed)) return null;
      setHeld(block);
      return {
        base: { ...typed.base, before: typed.text },
        saving: saveTypedCell(typed, { isQuiet: true }).then(({ isSaved }) => {
          if (!isSaved) throw new Error('the cell of a base was refused');
        }),
      };
    },
    isInNote: isCellInNote,
  });
  hasTypedCellRef.current = typedCell !== null;
  if (held && !typedCell) setHeld(null);
  const typeInCell = (text: string, { rowPath, property, valueType, original }: EditingCell) => {
    isTypedSinceRef.current = true;
    typeCell(
      text,
      { rowPath, property, valueType, before: original },
      cellFieldOf({ rowPath, property }),
    );
  };

  /** The changes that writing `targets` makes: cells that are not editable, values a checkbox
   * cannot take and cells that already hold the value are left out. */
  const collectGridEdits = (targets: ReadonlyArray<GridPos & { value: string }>): CellEdit[] => {
    const edits: CellEdit[] = [];
    const seen = new Set<string>();
    for (const target of targets) {
      const info = gridCellAt(target);
      if (!info?.writable) continue;
      let after = target.value;
      if (info.isCheckbox) {
        const ticked = checkboxValueFromText(after);
        if (ticked === null || ticked === checkboxValueFromText(info.text)) continue;
        after = ticked;
      } else if (after === info.text) {
        continue;
      }
      const key = cellStateKey(info.row.path, info.propKey);
      if (seen.has(key)) continue;
      seen.add(key);
      edits.push({
        rowPath: info.row.path,
        property: info.propKey,
        valueType: info.col.typeName,
        before: info.text,
        after,
      });
    }
    return edits;
  };

  const startCellEdit = (pos: GridPos, typed?: string): boolean => {
    const info = gridCellAt(pos);
    if (!info || !info.writable || info.isCheckbox) return false;
    placeGridCursor(pos, { focus: false });
    const editing = {
      rowPath: info.row.path,
      colIdx: info.origIdx,
      original: info.text,
      property: info.propKey,
      valueType: info.col.typeName,
    };
    setEditingCell(editing);
    // A date field takes whole dates only: a typed character opens it on the date it has.
    if (typed !== undefined && info.col.typeName !== 'date') typeInCell(typed, editing);
    return true;
  };

  /** Closes the cell editor. The cursor keeps its cell (or goes to `moveTo`) and takes the focus
   * back, unless the editor lost it to something outside the grid (`refocus: false`). */
  const finishCellEdit = (commit: boolean, opts: { refocus?: boolean; moveTo?: GridPos } = {}) => {
    if (!editingRef.current) return;
    const refocus = opts.refocus !== false;
    if (commit) void leaveTypedCell({ refocus });
    else takeTypedCell();
    setEditingCell(null);
    if (opts.moveTo) placeGridCursor(opts.moveTo);
    else if (refocus) focusCursorRef.current = true;
  };

  const toggleGridCheckbox = (pos: GridPos) => {
    const info = gridCellAt(pos);
    if (!info?.isCheckbox) return;
    const ticked = info.text.toLowerCase() === 'true';
    void commitCellEdits(
      collectGridEdits([{ ...pos, value: ticked ? 'false' : 'true' }]),
    );
  };

  const gridSelectionCells = (): GridPos[] => {
    if (!gridSelection) return [];
    const cells: GridPos[] = [];
    for (let row = gridSelection.top; row <= gridSelection.bottom; row += 1) {
      for (let col = gridSelection.left; col <= gridSelection.right; col += 1) {
        cells.push({ row, col });
      }
    }
    return cells;
  };

  /** Delete: empties the selection's editable cells (a checkbox is unticked) as one step. */
  const clearGridSelection = () => {
    void commitCellEdits(
      collectGridEdits(gridSelectionCells().map((pos) => ({ ...pos, value: '' }))),
      { announce: 'baseGridCleared' },
    );
  };

  const gridSelectionText = (): string | null => {
    if (!gridSelection) return null;
    const rows: string[][] = [];
    for (let row = gridSelection.top; row <= gridSelection.bottom; row += 1) {
      const cells: string[] = [];
      for (let col = gridSelection.left; col <= gridSelection.right; col += 1) {
        const info = gridCellAt({ row, col });
        cells.push(info ? info.text || (info.isLink ? info.row.title : '') : '');
      }
      rows.push(cells);
    }
    return encodeTsv(rows);
  };

  /** Paste: the block goes in from the selection's top-left cell, as one step. */
  const pasteIntoGrid = (text: string) => {
    if (!gridSelection) return;
    const targets = planGridPaste(parseTsv(text), gridSelection, gridSize);
    if (targets.length === 0) return;
    // The pasted rectangle becomes the selection, the cursor at its first cell.
    const first = makeGridRef({ row: gridSelection.top, col: gridSelection.left });
    const last = makeGridRef({
      row: targets.reduce((max, c) => Math.max(max, c.row), gridSelection.top),
      col: targets.reduce((max, c) => Math.max(max, c.col), gridSelection.left),
    });
    if (first && last) {
      setGridCursor(first);
      setGridAnchor(last);
      focusCursorRef.current = true;
    }
    const edits = collectGridEdits(targets);
    if (edits.length === 0) {
      setGridLiveMsg(t('baseGridNothingToPaste'));
      return;
    }
    void commitCellEdits(edits, { announce: 'baseGridPasted' });
  };

  // Copy, cut and paste. The browser sends these events to the element that holds the text
  // selection — the body when a cell has the focus — so the grid listens on the document and
  // answers while one of its cells is the focused element. The `before…` events are WebKit's
  // question whether the command applies outside a text field.
  const gridClipboardRef = useRef<(event: globalThis.ClipboardEvent) => void>(() => {});
  useEffect(() => {
    gridClipboardRef.current = (event) => {
      const active = document.activeElement;
      if (
        !gridSelection ||
        !(active instanceof HTMLElement) ||
        isTextEntryTarget(active) ||
        !tableRef.current?.contains(active) ||
        !active.closest('[data-grid-row]')
      ) {
        return;
      }
      if (event.type.startsWith('before')) {
        event.preventDefault();
        return;
      }
      if (event.type === 'paste') {
        const text = event.clipboardData?.getData('text/plain') ?? '';
        event.preventDefault();
        if (text) pasteIntoGrid(text);
        return;
      }
      const text = gridSelectionText();
      if (text === null || !event.clipboardData) return;
      event.clipboardData.setData('text/plain', text);
      event.preventDefault();
      setGridLiveMsg(t('baseGridCopied', { count: gridRangeCellCount(gridSelection) }));
      if (event.type === 'cut') clearGridSelection();
    };
  });
  useEffect(() => {
    if (!hasGrid) return;
    const onClipboard = (event: Event) =>
      gridClipboardRef.current(event as globalThis.ClipboardEvent);
    const types = ['copy', 'cut', 'paste', 'beforecopy', 'beforecut', 'beforepaste'];
    for (const type of types) document.addEventListener(type, onClipboard);
    return () => {
      for (const type of types) document.removeEventListener(type, onClipboard);
    };
  }, [hasGrid]);

  const handleGridKeyDown = (e: KeyboardEvent<HTMLTableElement>) => {
    if (isTextEntryTarget(e.target)) return;
    const td = (e.target as HTMLElement).closest<HTMLElement>('[data-grid-row]');
    if (!td) return;
    const pos = cursorPos ?? {
      row: Number(td.dataset.gridRow),
      col: Number(td.dataset.gridCol),
    };
    const mod = e.ctrlKey || e.metaKey;
    const take = () => {
      e.preventDefault();
      e.stopPropagation();
    };
    const key = e.key;

    if (key === 'Tab') {
      if (mod || e.altKey) return;
      // Past the last (before the first) cell the key stays the browser's: the focus leaves.
      const next = tabGridPos(pos, e.shiftKey, gridSize);
      if (!next) return;
      take();
      placeGridCursor(next);
      return;
    }

    let move: GridMoveKey | null = null;
    if (key === 'ArrowUp' || key === 'ArrowDown' || key === 'ArrowLeft' || key === 'ArrowRight') {
      move = key;
    } else if (key === 'Home') {
      move = mod ? 'GridStart' : 'Home';
    } else if (key === 'End') {
      move = mod ? 'GridEnd' : 'End';
    }
    if (move) {
      if (e.altKey) return;
      take();
      placeGridCursor(moveGridPos(pos, move, gridSize), { extend: e.shiftKey });
      return;
    }

    if (mod && !e.altKey) {
      const lower = key.toLowerCase();
      if (lower === 'a') {
        take();
        const first = makeGridRef({ row: 0, col: 0 });
        const last = makeGridRef({ row: gridSize.rows - 1, col: gridSize.cols - 1 });
        if (first && last) {
          setGridAnchor(first);
          setGridCursor(last);
          focusCursorRef.current = true;
        }
      } else if (lower === 'z') {
        take();
        if (e.shiftKey) redoGridStep();
        else undoGridStep();
      } else if (lower === 'y') {
        take();
        redoGridStep();
      }
      return;
    }
    if (e.altKey && !isPrintableGridKey(e)) return;

    const info = gridCellAt(pos);
    if (key === 'Enter') {
      if (!info) return;
      if (info.isCheckbox) {
        take();
        toggleGridCheckbox(pos);
      } else if (info.isLink && info.cell?.pageId) {
        take();
        onOpenPage?.(info.cell.pageId);
      } else if (startCellEdit(pos)) {
        take();
      }
    } else if (key === 'F2') {
      if (startCellEdit(pos)) take();
    } else if (key === ' ') {
      // On the checkbox itself the browser ticks it; on its cell the grid does.
      if (info?.isCheckbox && !(e.target instanceof HTMLInputElement)) {
        take();
        toggleGridCheckbox(pos);
      }
    } else if (key === 'Escape') {
      if (gridSelectionIsRange) {
        take();
        placeGridCursor(pos);
      }
    } else if (key === 'Delete' || key === 'Backspace') {
      take();
      clearGridSelection();
    } else if (isPrintableGridKey(e)) {
      if (startCellEdit(pos, key)) take();
    }
  };

  const gridRangeJustEnded = () =>
    Date.now() - gridRangeEndedAtRef.current < GRID_RANGE_CLICK_GUARD_MS;

  const handleGridCellMouseDown = (e: ReactMouseEvent<HTMLTableCellElement>, pos: GridPos) => {
    if (e.button !== 0 || isTextEntryTarget(e.target)) return;
    // The mouse events a browser sends for the finger that has just drawn a range are not a
    // press of their own: they must not drop the range.
    if (gridRangeDrag.isDragging || gridRangeJustEnded()) {
      e.preventDefault();
      return;
    }
    if (e.shiftKey && cursorPos) {
      // Shift+click stretches the selection; the click must not start an edit or a text
      // selection.
      e.preventDefault();
      placeGridCursor(pos, { extend: true });
      setGridPointerSource((prev) => prev ?? 'pointer');
      return;
    }
    placeGridCursor(pos, { focus: false });
  };

  // ── Pointer ranges: a long press (touch) or a drag (mouse, pen) across cells, and the corner
  // handles of a touch selection. The finger's selection keeps the page scrolling: only a finger
  // held still selects, and a handle takes the finger at once (`touch-action: none`).
  const gridCellAtPoint = (x: number, y: number): string | null =>
    findDropTargetAtPoint(
      x,
      y,
      'td[data-grid-row]',
      (el) => `${el.dataset.gridRow}:${el.dataset.gridCol}`,
      tableRef.current,
    );

  const gridRangeDragOptions = {
    disabled: !hasGrid || editingCell !== null,
    resolveDropTarget: (x: number, y: number) => gridCellAtPoint(x, y),
    onDragStart: (item: GridRangeDragItem) => {
      window.getSelection?.()?.removeAllRanges();
      setGridRangeCorners(item.anchor, item.cursor);
      setGridPointerSource(item.pointerType === 'touch' ? 'touch' : 'pointer');
    },
    onDrop: (item: GridRangeDragItem, target: string) => {
      gridRangeEndedAtRef.current = Date.now();
      followGridPointer(item, target);
      focusCursorRef.current = true;
      setGridFocusTick((n) => n + 1);
    },
    onCancel: () => {
      gridRangeEndedAtRef.current = Date.now();
    },
  };
  const gridCellDrag = usePointerDrag<GridRangeDragItem, string>({
    ...gridRangeDragOptions,
    shouldIgnoreStart: (event) =>
      event.shiftKey ||
      (event.target instanceof Element && Boolean(event.target.closest('.bv-grid-handle'))),
  });
  const gridHandleDrag = usePointerDrag<GridRangeDragItem, string>({
    ...gridRangeDragOptions,
    touchDelayMs: 0,
    dragThresholdPx: 0,
  });
  const gridRangeDrag = gridCellDrag.isDragging ? gridCellDrag : gridHandleDrag;
  const gridRangeDragItem = gridRangeDrag.activeDrag?.item ?? null;
  const gridRangeOver = gridRangeDrag.overTarget;
  // The corner under the pointer follows it while the drag lasts.
  const followGridPointerRef = useRef(followGridPointer);
  followGridPointerRef.current = followGridPointer;
  useEffect(() => {
    if (gridRangeDragItem && gridRangeOver) followGridPointerRef.current(gridRangeDragItem, gridRangeOver);
  }, [gridRangeDragItem, gridRangeOver]);

  const handleGridCellPointerDown = (e: ReactPointerEvent<HTMLTableCellElement>, pos: GridPos) => {
    // A new press is never a part of the range drawn before it.
    gridRangeEndedAtRef.current = 0;
    gridCellDrag.startPointerDrag(
      e,
      { anchor: pos, cursor: pos, pointerType: e.pointerType || 'mouse', startKey: null },
      { label: '' },
    );
  };

  const handleGridHandlePointerDown = (
    e: ReactPointerEvent<HTMLSpanElement>,
    corner: 'start' | 'end',
  ) => {
    e.stopPropagation();
    if (!gridSelection) return;
    const topLeft = { row: gridSelection.top, col: gridSelection.left };
    const bottomRight = { row: gridSelection.bottom, col: gridSelection.right };
    gridHandleDrag.startPointerDrag(
      e,
      {
        anchor: corner === 'start' ? bottomRight : topLeft,
        cursor: corner === 'start' ? topLeft : bottomRight,
        pointerType: e.pointerType || 'mouse',
        startKey: gridCellAtPoint(e.clientX, e.clientY),
      },
      { label: '' },
    );
  };

  const showGridHandles = gridPointerSource === 'touch' && gridSelection !== null && !editingCell;
  const showGridBar =
    hasGrid &&
    gridSelection !== null &&
    !editingCell &&
    (gridPointerSource === 'touch' || (gridPointerSource === 'pointer' && gridSelectionIsRange));
  const gridSelectionHasWritable =
    showGridBar && gridSelectionCells().some((pos) => gridCellAt(pos)?.writable);

  // A press anywhere but the table and its bar ends the pointer selection's bar.
  useEffect(() => {
    if (!gridPointerSource) return;
    const onPointerDown = (event: Event) => {
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (tableRef.current?.contains(target) || gridBarRef.current?.contains(target)) return;
      setGridPointerSource(null);
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    return () => document.removeEventListener('pointerdown', onPointerDown, true);
  }, [gridPointerSource]);

  const announceGridCopy = (count: number) => {
    const message = t('baseGridCopied', { count });
    setGridLiveMsg(message);
    pushToast({ id: `base-grid-copied-${Date.now()}`, message });
  };

  const copyGridSelectionFromBar = async () => {
    const text = gridSelectionText();
    if (text === null || !gridSelection) return;
    const count = gridRangeCellCount(gridSelection);
    gridCopiedTextRef.current = text;
    try {
      await navigator.clipboard?.writeText(text);
    } catch {
      // The table keeps the copy for its own paste.
    }
    announceGridCopy(count);
  };

  // The paste reads the clipboard first: the selection it lands on is the one of that moment.
  const pasteIntoGridRef = useRef(pasteIntoGrid);
  pasteIntoGridRef.current = pasteIntoGrid;
  const pasteIntoGridFromBar = async () => {
    let text = '';
    try {
      text = (await navigator.clipboard?.readText?.()) ?? '';
    } catch {
      text = '';
    }
    if (!text) text = gridCopiedTextRef.current ?? '';
    if (!text) {
      pushToast({
        id: `base-grid-clipboard-${Date.now()}`,
        message: t('baseGridClipboardUnavailable'),
        tone: 'danger',
      });
      return;
    }
    pasteIntoGridRef.current(text);
  };

  const endGridPointerSelection = () => {
    setGridPointerSource(null);
    if (cursorPos) placeGridCursor(cursorPos);
  };

  useAndroidBackHandler(columnsOpen, BACK_PRIORITY.POPOVER, () => {
    setColumnsOpen(false);
  });
  useAndroidBackHandler(editingCell !== null, BACK_PRIORITY.POPOVER, () => {
    finishCellEdit(false);
  });
  useAndroidBackHandler(showGridBar, BACK_PRIORITY.POPOVER, endGridPointerSelection);
  useAndroidBackHandler(addingColKey !== null, BACK_PRIORITY.POPOVER, () => {
    setAddingColKey(null);
    setNewCardTitle('');
  });
  useAndroidBackHandler(grabbedCard !== null, BACK_PRIORITY.POPOVER, () => {
    setGrabbedCard(null);
    setBoardLiveMsg(t('baseViewBoardCancelled'));
  });
  useAndroidBackHandler(grabbedCalItem !== null, BACK_PRIORITY.POPOVER, () => {
    setGrabbedCalItem(null);
    setCalLiveMsg(t('baseViewCalCancelled'));
  });
  useAndroidBackHandler(expandedCalDay !== null, BACK_PRIORITY.POPOVER, () => {
    setExpandedCalDay(null);
  });
  useAndroidBackHandler(addingRow, BACK_PRIORITY.MODAL, () => {
    setAddingRow(false);
    setNewRowTitle('');
  });
  useAndroidBackHandler(queryOpen, BACK_PRIORITY.MODAL, () => {
    setQueryOpen(false);
  });

  const reportCreateError = (err: unknown) => {
    pushToast({
      id: `base-create-err-${Date.now()}`,
      message: normalizeRpcError(err).message,
      tone: 'danger',
    });
  };

  const handleAddCardSubmit = async (groupValue: string) => {
    const title = newCardTitle.trim();
    if (!title) return;
    setNewCardTitle('');
    if (onCreateCard) {
      await onCreateCard(title, effectiveGroupProp, groupValue);
      return;
    }
    if (!client) return;
    try {
      const created = await createNewPage(client, title);
      if (groupValue) {
        await setPageProperty(created.id, effectiveGroupProp, groupValue);
      } else {
        await refreshCoreData();
      }
      await navigate({ destination: 'page', pageId: created.id });
    } catch (err) {
      reportCreateError(err);
    }
  };

  const handleCreateNewRow = async () => {
    const title = newRowTitle.trim();
    if (!title || creatingRow) return;
    setCreatingRow(true);
    try {
      if (onCreateRow) {
        await onCreateRow(title, inheritedFilterTags);
      } else if (client) {
        const created = await createNewPage(client, title);
        if (inheritedFilterTags.length > 0) {
          await setPageProperty(created.id, 'tags', inheritedFilterTags.join(', '), 'tags');
        } else {
          await refreshCoreData();
        }
      }
      setNewRowTitle('');
      setAddingRow(false);
    } catch (err) {
      reportCreateError(err);
    } finally {
      setCreatingRow(false);
    }
  };

  const toggleTableGroup = (groupKey: string) => {
    setCollapsedGroups((prev) => {
      const next = new Set(prev);
      if (next.has(groupKey)) next.delete(groupKey);
      else next.add(groupKey);
      return next;
    });
  };

  const canSaveBaseProp = Boolean(onCellSave || onCellsSave);
  const canSaveCalDate = Boolean(canSaveBaseProp && calDateField?.editable);

  const saveSingleBaseProperty = useCallback(
    async (
      rowPageId: string,
      property: string,
      value: string,
      valueType?: string,
    ): Promise<boolean> => {
      const savers = cellSaversRef.current;
      if (!savers.onCellSave && !savers.onCellsSave) return false;
      try {
        if (savers.onCellSave) {
          await savers.onCellSave(rowPageId, property, value, valueType);
          return true;
        }
        if (savers.onCellsSave) {
          const flags = await savers.onCellsSave([{ rowPageId, property, value, valueType }]);
          return flags ? flags[0] !== false : true;
        }
      } catch {
        pushToast({
          id: `base-dnd-save-err-${Date.now()}`,
          message: t('baseViewCellSaveError'),
          tone: 'danger',
        });
        return false;
      }
      return false;
    },
    [pushToast, t],
  );

  const undoBoardMove = useCallback(
    async (onlyStep?: BoardMoveStep) => {
      const stack = boardUndoStackRef.current;
      let step: BoardMoveStep | undefined;
      if (onlyStep) {
        if (onlyStep.undone) return;
        step = onlyStep;
        const idx = stack.indexOf(onlyStep);
        if (idx >= 0) stack.splice(idx, 1);
      } else {
        while (stack.length > 0) {
          const candidate = stack.pop();
          if (candidate && !candidate.undone) {
            step = candidate;
            break;
          }
        }
      }
      if (!step) return;
      step.undone = true;
      const ok = await saveSingleBaseProperty(step.rowPath, step.property, step.fromValue);
      if (ok) {
        setBoardLiveMsg(
          t('baseViewBoardUndone', { card: step.cardTitle, column: step.fromLabel }),
        );
      } else {
        step.undone = false;
      }
    },
    [saveSingleBaseProperty, t],
  );

  const moveBoardCard = useCallback(
    async (
      rowPath: string,
      cardTitle: string,
      fromValue: string,
      fromLabel: string,
      toGroup: { value: string; label: string; droppable: boolean },
    ) => {
      if (!toGroup.droppable || toGroup.value === fromValue) return;
      const ok = await saveSingleBaseProperty(rowPath, effectiveGroupProp, toGroup.value);
      if (!ok) return;
      const step: BoardMoveStep = {
        rowPath,
        cardTitle,
        property: effectiveGroupProp,
        fromValue,
        fromLabel,
        toValue: toGroup.value,
        toLabel: toGroup.label,
      };
      boardUndoStackRef.current.push(step);
      if (boardUndoStackRef.current.length > GRID_UNDO_LIMIT) {
        boardUndoStackRef.current.shift();
      }
      const message = t('baseViewBoardDropped', { card: cardTitle, column: toGroup.label });
      setBoardLiveMsg(message);
      const toastId = `base-board-move-${Date.now()}`;
      pushToast({
        id: toastId,
        message,
        actionLabel: t('baseGridUndo'),
        onAction: () => {
          dismissToast(toastId);
          void undoBoardMove(step);
        },
      });
    },
    [dismissToast, effectiveGroupProp, pushToast, saveSingleBaseProperty, t, undoBoardMove],
  );

  const boardDnd = usePointerDrag<BoardDragItem, string>({
    disabled: !canSaveBaseProp || effectiveKind !== 'board',
    autoScrollContainer: () => boardRef.current,
    shouldIgnoreStart: (event) => {
      const target = event.target instanceof HTMLElement ? event.target : null;
      return Boolean(
        target?.closest('.base-board__move-btn, .bv-board__add, .bv-board__add-form'),
      );
    },
    resolveDropTarget: (x, y) => {
      const direct = findDropTargetAtPoint(
        x,
        y,
        '[data-dnd-board-col]',
        (el) => el.dataset.dndBoardCol ?? null,
        boardRef.current,
      );
      if (direct !== null) return direct;
      // On narrow phones, a thumb dragged into the outer 24px screen gutter next to the board
      // should still resolve the visible edge column instead of unexpectedly cancelling.
      const boardRect = boardRef.current?.getBoundingClientRect();
      if (
        boardRect &&
        boardRect.width > 0 &&
        y >= boardRect.top &&
        y <= boardRect.bottom &&
        x >= boardRect.left - 24 &&
        x <= boardRect.right + 24
      ) {
        const clampedX = Math.max(boardRect.left + 8, Math.min(x, boardRect.right - 8));
        return findDropTargetAtPoint(
          clampedX,
          y,
          '[data-dnd-board-col]',
          (el) => el.dataset.dndBoardCol ?? null,
          boardRef.current,
        );
      }
      return null;
    },
    onDrop: (item, targetColKey) => {
      const target = effectiveGroups.find((g) => g.key === targetColKey && g.droppable);
      if (!target || target.value === item.fromValue) return;
      void moveBoardCard(item.rowPath, item.cardTitle, item.fromValue, item.fromLabel, target);
    },
    onCancel: () => {
      setBoardLiveMsg(t('baseViewBoardCancelled'));
    },
  });

  const boardDropLabel = useMemo(() => {
    if (!boardDnd.overTarget) return null;
    return effectiveGroups.find((g) => g.key === boardDnd.overTarget)?.label ?? null;
  }, [boardDnd.overTarget, effectiveGroups]);

  const undoBaseCalMove = useCallback(
    async (onlyStep?: BaseCalMoveStep) => {
      const stack = calUndoStackRef.current;
      let step: BaseCalMoveStep | undefined;
      if (onlyStep) {
        if (onlyStep.undone) return;
        step = onlyStep;
        const idx = stack.indexOf(onlyStep);
        if (idx >= 0) stack.splice(idx, 1);
      } else {
        while (stack.length > 0) {
          const candidate = stack.pop();
          if (candidate && !candidate.undone) {
            step = candidate;
            break;
          }
        }
      }
      if (!step) return;
      step.undone = true;
      const ok = await saveSingleBaseProperty(
        step.rowPath,
        step.property,
        step.beforeValue,
        step.beforeType,
      );
      if (ok) {
        setCalLiveMsg(t('baseViewCalUndone', { item: step.title, date: step.beforeIso }));
      } else {
        step.undone = false;
      }
    },
    [saveSingleBaseProperty, t],
  );

  const rescheduleBaseCalItem = useCallback(
    async (rowPath: string, title: string, rawDate: string, targetIso: string) => {
      if (!calDateField || !calDateField.editable) return;
      const fromIso = rawDate.slice(0, 10);
      if (!targetIso || targetIso === fromIso) return;
      const next = replaceIsoDatePreservingTime(rawDate, targetIso);
      const before = replaceIsoDatePreservingTime(rawDate, fromIso);
      const ok = await saveSingleBaseProperty(
        rowPath,
        calDateField.property,
        next.value,
        next.valueType,
      );
      if (!ok) return;
      const step: BaseCalMoveStep = {
        rowPath,
        title,
        property: calDateField.property,
        beforeValue: before.value,
        beforeType: before.valueType,
        beforeIso: fromIso,
        afterValue: next.value,
        afterType: next.valueType,
        afterIso: targetIso,
      };
      calUndoStackRef.current.push(step);
      if (calUndoStackRef.current.length > GRID_UNDO_LIMIT) {
        calUndoStackRef.current.shift();
      }
      const message = t('baseViewCalMoved', { item: title, date: targetIso });
      setCalLiveMsg(message);
      const toastId = `base-cal-move-${Date.now()}`;
      pushToast({
        id: toastId,
        message,
        actionLabel: t('baseGridUndo'),
        onAction: () => {
          dismissToast(toastId);
          void undoBaseCalMove(step);
        },
      });
    },
    [calDateField, dismissToast, pushToast, saveSingleBaseProperty, t, undoBaseCalMove],
  );

  const calDnd = usePointerDrag<BaseCalDragItem, string>({
    disabled: !canSaveCalDate || effectiveKind !== 'calendar',
    resolveDropTarget: (x, y) =>
      findDropTargetAtPoint(
        x,
        y,
        '[data-dnd-base-cal-day]',
        (el) => el.dataset.dndBaseCalDay ?? null,
        calRef.current,
      ),
    onDrop: (item, targetIso) => {
      if (targetIso === item.fromIso) return;
      void rescheduleBaseCalItem(item.rowPath, item.title, item.rawDate, targetIso);
    },
    onCancel: () => {
      setCalLiveMsg(t('baseViewCalCancelled'));
    },
  });

  const handleBaseCalItemKeyDown = (
    e: KeyboardEvent<HTMLButtonElement>,
    rowPath: string,
    title: string,
    rawDate: string,
    fromIso: string,
  ) => {
    if (!canSaveCalDate) return;
    if (e.key === ' ' && !grabbedCalItem) {
      e.preventDefault();
      e.stopPropagation();
      setGrabbedCalItem({ path: rowPath, title, rawDate, fromIso, targetIso: fromIso });
      setCalLiveMsg(t('baseViewCalGrabbed', { item: title }));
      return;
    }
    if (!grabbedCalItem || grabbedCalItem.path !== rowPath) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      setGrabbedCalItem(null);
      setCalLiveMsg(t('baseViewCalCancelled'));
      return;
    }
    let deltaDays = 0;
    if (e.key === 'ArrowRight') deltaDays = 1;
    else if (e.key === 'ArrowLeft') deltaDays = -1;
    else if (e.key === 'ArrowDown') deltaDays = 7;
    else if (e.key === 'ArrowUp') deltaDays = -7;

    if (deltaDays !== 0) {
      e.preventDefault();
      e.stopPropagation();
      const nextIso = shiftIsoDate(grabbedCalItem.targetIso, deltaDays);
      setGrabbedCalItem({ ...grabbedCalItem, targetIso: nextIso });
      const [y, m] = nextIso.split('-').map(Number);
      if (y && m && (y !== calMonth.year || m - 1 !== calMonth.month)) {
        setCalMonth({ year: y, month: m - 1 });
      }
      setCalLiveMsg(t('baseViewCalTargetDay', { date: nextIso }));
      return;
    }
    if (e.key === ' ' || e.key === 'Enter') {
      e.preventDefault();
      e.stopPropagation();
      const chosenIso = grabbedCalItem.targetIso;
      setGrabbedCalItem(null);
      if (chosenIso !== grabbedCalItem.fromIso) {
        void rescheduleBaseCalItem(rowPath, title, rawDate, chosenIso);
      } else {
        setCalLiveMsg(t('baseViewCalCancelled'));
      }
    }
  };

  const handleBoardCardKeyDown = (
    e: KeyboardEvent<HTMLDivElement>,
    cardPath: string,
    cardTitle: string,
    colIdx: number,
  ) => {
    if (e.key === ' ' && !grabbedCard) {
      e.preventDefault();
      setGrabbedCard({ path: cardPath, title: cardTitle, colIdx });
      setBoardLiveMsg(t('baseViewBoardGrabbed', { card: cardTitle }));
      return;
    }
    if (!grabbedCard || grabbedCard.path !== cardPath) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      setGrabbedCard(null);
      setBoardLiveMsg(t('baseViewBoardCancelled'));
    } else if (e.key === 'ArrowRight' && colIdx + 1 < effectiveGroups.length) {
      e.preventDefault();
      const current = effectiveGroups[colIdx]!;
      const target = effectiveGroups[colIdx + 1]!;
      setGrabbedCard({ ...grabbedCard, colIdx: colIdx + 1 });
      void moveBoardCard(cardPath, cardTitle, current.value, current.label, target);
    } else if (e.key === 'ArrowLeft' && colIdx > 0) {
      e.preventDefault();
      const current = effectiveGroups[colIdx]!;
      const target = effectiveGroups[colIdx - 1]!;
      setGrabbedCard({ ...grabbedCard, colIdx: colIdx - 1 });
      void moveBoardCard(cardPath, cardTitle, current.value, current.label, target);
    } else if (e.key === ' ' || e.key === 'Enter') {
      e.preventDefault();
      const target = effectiveGroups[grabbedCard.colIdx];
      setGrabbedCard(null);
      if (target) {
        setBoardLiveMsg(t('baseViewBoardDropped', { card: cardTitle, column: target.label }));
      }
    }
  };

  const renderKindIcon = (kind: string) => {
    switch (kind) {
      case 'board':
        return <Kanban size={13} aria-hidden="true" />;
      case 'gallery':
        return <LayoutGrid size={13} aria-hidden="true" />;
      case 'list':
        return <List size={13} aria-hidden="true" />;
      case 'calendar':
        return <CalendarIcon size={13} aria-hidden="true" />;
      case 'map':
        return <MapPin size={13} aria-hidden="true" />;
      default:
        return <Table2 size={13} aria-hidden="true" />;
    }
  };

  const kindTabLabel = (kind: BaseViewKind): string => {
    switch (kind) {
      case 'board':
        return t('baseViewTabBoard');
      case 'gallery':
        return t('baseViewTabGallery');
      case 'calendar':
        return t('baseViewTabCalendar');
      case 'list':
        return t('baseViewTabList');
      case 'map':
        return t('baseViewTabMap');
      default:
        return t('baseViewTabTable');
    }
  };

  const handleRunQueryNow = async () => {
    const start = Date.now();
    try {
      if (onRunQuery) {
        await onRunQuery(queryDraft);
      }
      setQueryStatus({
        error: false,
        text: tp('baseViewQueryOk', block.total, { ms: Math.max(1, Date.now() - start) }),
      });
    } catch (err) {
      setQueryStatus({
        error: true,
        text: t('baseViewQueryError', {
          message: err instanceof Error ? err.message : String(err),
        }),
      });
    }
  };

  const hasSummaries = visibleColumns.some(({ col }) => Boolean(col.summaryText));
  const queryClauses = useMemo(() => parseQueryClauses(queryDraft), [queryDraft]);
  const monthCells = useMemo(
    () => buildMonthGrid(calMonth.year, calMonth.month),
    [calMonth.year, calMonth.month],
  );
  const rowsByIsoDate = useMemo(() => {
    const colIdx = calDateField?.colIdx ?? -1;
    const map = new Map<string, Array<{ row: (typeof sortedRows)[number]; rawDate: string }>>();
    for (const row of sortedRows) {
      const rawDate = getBaseRowRawDate(row, colIdx);
      const iso = rawDate?.slice(0, 10);
      if (!iso || !rawDate) continue;
      const arr = map.get(iso) ?? [];
      arr.push({ row, rawDate });
      map.set(iso, arr);
    }
    return map;
  }, [sortedRows, calDateField]);

  const filteredPickerColumns = block.columns.filter((col) =>
    columnsFilter.trim()
      ? localizeColumnLabel(col).toLowerCase().includes(columnsFilter.trim().toLowerCase())
      : true,
  );

  return (
    <div className="base-card" data-testid={`base-block-${block.index}`}>
      <div className="base-card__header">
        <div className="base-card__title-wrap">
          {renderKindIcon(effectiveKind)}
          <span className="base-card__title">{displayBlockTitle}</span>
        </div>

        <div
          className="base-card__tabs b-segmented"
          role="tablist"
          aria-label={t('baseViewTabsAria')}
        >
          {block.views.length > 1
            ? block.views.map((v) => {
                const isSelected = localKindOverride
                  ? v.kind === localKindOverride
                  : v.index === block.activeView;
                return (
                  <button
                    key={v.index}
                    type="button"
                    role="tab"
                    aria-selected={isSelected}
                    data-testid={`base-view-tab-${v.kind}`}
                    className={`base-card__tab b-segmented__item${isSelected ? ' base-card__tab--active b-segmented__item--active' : ''}`}
                    onClick={() => {
                      setLocalKindOverride(null);
                      onSelectView?.(v.index);
                    }}
                  >
                    {renderKindIcon(v.kind)}
                    <span>{v.name === 'All Notes' ? t('basesAllNotesTitle') : v.name}</span>
                  </button>
                );
              })
            : VIEW_KINDS.map((kind) => {
                const isSelected = effectiveKind === kind;
                return (
                  <button
                    key={kind}
                    type="button"
                    role="tab"
                    aria-selected={isSelected}
                    data-testid={`base-view-tab-${kind}`}
                    className={`base-card__tab b-segmented__item${isSelected ? ' base-card__tab--active b-segmented__item--active' : ''}`}
                    onClick={() => setLocalKindOverride(kind)}
                  >
                    {renderKindIcon(kind)}
                    <span>{kindTabLabel(kind)}</span>
                  </button>
                );
              })}
        </div>

        <div ref={columnsToolsRef} className="bv-tools">
          <button
            type="button"
            className="rbv-icon-btn"
            data-testid="base-columns-btn"
            aria-haspopup="dialog"
            aria-expanded={columnsOpen}
            aria-label={t('baseViewColumns')}
            title={t('baseViewColumns')}
            onClick={() => setColumnsOpen((v) => !v)}
          >
            <Columns3 size={14} aria-hidden="true" />
          </button>

          <button
            type="button"
            className="rbv-icon-btn"
            data-testid="base-query-toggle"
            aria-expanded={queryOpen}
            aria-controls={`base-query-strip-${block.index}`}
            aria-label={t('baseViewQueryToggle')}
            title={t('baseViewQueryToggle')}
            onClick={() => setQueryOpen((v) => !v)}
          >
            <SlidersHorizontal size={14} aria-hidden="true" />
          </button>

          <span className="rbv-quiet-pill" data-testid="base-row-count">
            {isQuickFilterActive
              ? `${sortedRows.length} / ${block.total}`
              : tp('baseViewRowCount', block.total)}
          </span>

          {columnsOpen ? (
            <div
              className="rbv-popover eo-popover bv-columns"
              role="dialog"
              aria-label={t('baseViewColumns')}
              data-testid="base-columns-popover"
            >
              <input
                type="search"
                className="b-field"
                placeholder={t('baseViewColumnsSearch')}
                aria-label={t('baseViewColumnsSearch')}
                value={columnsFilter}
                onChange={(e) => setColumnsFilter(e.target.value)}
              />
              <div className="bv-columns__list">
                {filteredPickerColumns.map((col, idx) => {
                  const visible = !hiddenColumns.has(col.id);
                  const colLabel = localizeColumnLabel(col);
                  return (
                    <label key={col.id} className="bv-columns__row">
                      <input
                        type="checkbox"
                        checked={visible}
                        disabled={idx === 0 && !columnsFilter.trim()}
                        data-testid={`base-column-toggle-${col.id}`}
                        onChange={(e) => {
                          const next = new Set(hiddenColumns);
                          if (e.target.checked) next.delete(col.id);
                          else next.add(col.id);
                          setHiddenColumns(next);
                        }}
                      />
                      <span>{colLabel}</span>
                    </label>
                  );
                })}
              </div>
              <div className="bv-columns__foot">
                <button
                  type="button"
                  className="b-btn b-btn--ghost b-btn--sm"
                  data-testid="base-columns-show-all"
                  onClick={() => setHiddenColumns(new Set())}
                >
                  {t('baseViewColumnsShowAll')}
                </button>
                <button
                  type="button"
                  className="b-btn b-btn--ghost b-btn--sm"
                  data-testid="base-columns-hide-all"
                  onClick={() =>
                    setHiddenColumns(new Set(block.columns.slice(1).map((c) => c.id)))
                  }
                >
                  {t('baseViewColumnsHideAll')}
                </button>
              </div>
            </div>
          ) : null}
        </div>
      </div>

      <div
        id={`base-query-strip-${block.index}`}
        className="bv-query-wrap"
        data-open={queryOpen ? 'true' : 'false'}
      >
        <div className="bv-query">
          <div className="bv-query__inner" data-testid="base-query-strip">
            <div className="bv-query__chips">
              {queryClauses.map((clause, idx) => (
                <span
                  key={`${clause}-${idx}`}
                  className="b-chip b-chip--interactive"
                  data-testid={`base-query-chip-${idx}`}
                >
                  <span>{clause}</span>
                  <button
                    type="button"
                    className="sq-chip__x"
                    aria-label={t('delete')}
                    onClick={() => {
                      const next = queryDraft
                        .split('\n')
                        .filter((l) => l.trim() !== clause)
                        .join('\n');
                      setQueryDraft(next);
                    }}
                  >
                    <X size={11} aria-hidden="true" />
                  </button>
                </span>
              ))}
              <button
                type="button"
                className="rbv-quiet-pill"
                data-testid="base-query-add-filter"
                onClick={() => setQueryDraft((prev) => appendBaseYamlFilter(prev))}
              >
                + {t('baseViewQueryAddFilter')}
              </button>
            </div>
            <div className="bv-query__source-row">
              <textarea
                className="bv-query__source"
                data-testid="base-query-source"
                aria-label={t('baseViewQueryAria')}
                rows={2}
                value={queryDraft}
                onChange={(e) => setQueryDraft(e.target.value)}
                onKeyDown={(e) => {
                  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                    e.preventDefault();
                    void handleRunQueryNow();
                  } else if (e.key === 'Escape') {
                    setQueryOpen(false);
                  }
                }}
              />
              <button
                type="button"
                className="b-btn b-btn--secondary b-btn--sm"
                data-testid="base-query-run"
                onClick={() => void handleRunQueryNow()}
              >
                {t('baseViewQueryRun')}
              </button>
            </div>
            {queryStatus ? (
              <div
                className="bv-query__status"
                data-error={queryStatus.error ? 'true' : 'false'}
                role={queryStatus.error ? 'alert' : 'status'}
                data-testid="base-query-status"
              >
                {queryStatus.text}
              </div>
            ) : null}
          </div>
        </div>
      </div>

      {block.notice ? <div className="base-card__notice">{block.notice}</div> : null}
      {block.problems && block.problems.length > 0 ? (
        <div className="base-card__problems" role="alert">
          {block.problems.map((p, i) => (
            <div key={i}>{p}</div>
          ))}
        </div>
      ) : null}

      <div className="bv-power-bar" data-testid="base-power-bar">
        <div className="bv-power-bar__search">
          <Search size={13} className="bv-power-bar__search-icon" aria-hidden="true" />
          <input
            type="search"
            className="b-field b-field--page bv-power-bar__search-input"
            data-testid="base-quick-search"
            aria-label={t('baseQuickSearchPlaceholder')}
            placeholder={t('baseQuickSearchPlaceholder')}
            value={quickSearch}
            onChange={(e) => setQuickSearch(e.target.value)}
          />
          {quickSearch ? (
            <button
              type="button"
              className="bv-power-bar__clear"
              aria-label={t('close')}
              onClick={() => setQuickSearch('')}
            >
              <X size={12} aria-hidden="true" />
            </button>
          ) : null}
        </div>

        <div className="bv-power-bar__controls">
          <div className="bv-power-bar__control">
            <ArrowUpDown size={12} aria-hidden="true" className="bv-power-bar__ctrl-icon" />
            <select
              className="bv-power-bar__select"
              data-testid="base-sort-select"
              aria-label={t('baseSortLabel')}
              value={sortCol === null ? '' : String(sortCol)}
              onChange={(e) => {
                const raw = e.target.value;
                if (raw === '') {
                  setSortCol(null);
                } else {
                  setSortCol(Number(raw));
                }
              }}
            >
              <option value="">{t('baseSortLabel')}</option>
              {block.columns.map((col, idx) => (
                <option key={col.id} value={String(idx)}>
                  {localizeColumnLabel(col)}
                </option>
              ))}
            </select>
            <button
              type="button"
              className="rbv-icon-btn bv-power-bar__sort-dir"
              data-testid="base-sort-dir"
              data-sort-dir={sortDesc ? 'desc' : 'asc'}
              aria-label={`${t('baseSortLabel')} ${sortDesc ? 'DESC' : 'ASC'}`}
              title={`${t('baseSortLabel')} (${sortDesc ? 'DESC' : 'ASC'})`}
              onClick={() => {
                if (sortCol === null && block.columns.length > 0) {
                  setSortCol(0);
                  setSortDesc(true);
                } else {
                  setSortDesc((d) => !d);
                }
              }}
            >
              {sortDesc ? (
                <ArrowDown size={13} aria-hidden="true" />
              ) : (
                <ArrowUp size={13} aria-hidden="true" />
              )}
            </button>
          </div>

          {groupableColumns.length > 0 ? (
            <div className="bv-power-bar__control">
              <Layers size={12} aria-hidden="true" className="bv-power-bar__ctrl-icon" />
              <select
                className="bv-power-bar__select"
                data-testid="base-group-select"
                aria-label={t('baseGroupLabel')}
                value={groupColId}
                onChange={(e) => {
                  setGroupColId(e.target.value);
                  setCollapsedGroups(new Set());
                }}
              >
                <option value="">{t('baseGroupNone')}</option>
                {groupableColumns.map(({ col }) => (
                  <option key={col.id} value={col.id}>
                    {localizeColumnLabel(col)}
                  </option>
                ))}
              </select>
            </div>
          ) : null}
        </div>

        <button
          type="button"
          className="b-btn b-btn--primary b-btn--sm bv-power-bar__new-btn"
          data-testid="base-new-row-btn"
          aria-expanded={addingRow}
          onClick={() => {
            setAddingRow((prev) => !prev);
            setNewRowTitle('');
          }}
        >
          <Plus size={13} aria-hidden="true" />
          <span>{t('baseNewRowBtn')}</span>
        </button>
      </div>

      {addingRow ? (
        <form
          className="bv-new-row-bar"
          data-testid="base-new-row-form"
          onSubmit={(e) => {
            e.preventDefault();
            void handleCreateNewRow();
          }}
        >
          <input
            type="text"
            className="b-field bv-new-row-bar__input"
            // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
            autoFocus
            data-testid="base-new-row-input"
            aria-label={t('baseNewRowPlaceholder')}
            placeholder={t('baseNewRowPlaceholder')}
            value={newRowTitle}
            disabled={creatingRow}
            onChange={(e) => setNewRowTitle(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                setAddingRow(false);
                setNewRowTitle('');
              }
            }}
          />
          {inheritedFilterTags.length > 0 ? (
            <div className="bv-new-row-bar__tags" data-testid="base-new-row-tags">
              {inheritedFilterTags.map((tag) => (
                <Chip key={tag} kind="tag">
                  #{tag}
                </Chip>
              ))}
            </div>
          ) : null}
          <button
            type="submit"
            className="b-btn b-btn--primary b-btn--sm"
            data-testid="base-new-row-submit"
            disabled={!newRowTitle.trim() || creatingRow}
          >
            {t('create')}
          </button>
          <button
            type="button"
            className="b-btn b-btn--ghost b-btn--sm"
            onClick={() => {
              setAddingRow(false);
              setNewRowTitle('');
            }}
          >
            {t('cancel')}
          </button>
        </form>
      ) : null}

      {effectiveKind === 'board' ? (
        <div
          role="presentation"
          ref={boardRef}
          className="base-board"
          data-testid="base-board-view"
          onKeyDown={(e) => {
            if (isTextEntryTarget(e.target)) return;
            if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'z') {
              if (boardUndoStackRef.current.length > 0) {
                e.preventDefault();
                void undoBoardMove();
              }
            }
          }}
        >
          <div className="rbv-sr-only" aria-live="assertive" data-testid="base-board-live">
            {boardLiveMsg}
          </div>
          {effectiveGroups.map((grp, gIdx) => {
            const colTestId = grp.value || grp.key || String(gIdx);
            const isDropTarget =
              boardDnd.isDragging &&
              grp.droppable &&
              boardDnd.overTarget === grp.key &&
              boardDnd.activeDrag?.item.fromKey !== grp.key;
            return (
              <div
                key={grp.key || gIdx}
                className="base-board__col"
                role="list"
                aria-label={tp('baseViewBoardColumnAria', grp.rows.length, { column: grp.label })}
                data-dnd-board-col={grp.droppable ? grp.key : undefined}
                data-drop-target={isDropTarget ? 'true' : 'false'}
                data-testid={`base-board-col-${colTestId}`}
              >
                <div className="base-board__col-header">
                  <span className="base-board__col-title">{grp.label}</span>
                  <span className="voice-meta">{grp.rows.length}</span>
                </div>
                <div className="base-board__cards">
                  {isDropTarget ? (
                    <div className="bv-board__drop-slot" aria-hidden="true" />
                  ) : null}
                  {grp.rows.map((rIdx) => {
                    const row = block.rows[rIdx];
                    if (!row) return null;
                    const prevGroup = gIdx > 0 ? effectiveGroups[gIdx - 1] : null;
                    const nextGroup = gIdx + 1 < effectiveGroups.length ? effectiveGroups[gIdx + 1] : null;
                    const isGrabbed = grabbedCard?.path === row.path;
                    const isDraggingCard = boardDnd.activeDrag?.item.rowPath === row.path;
                    return (
                      // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a composite widget: a card with one tab stop and its own keys for moving it (WAI-ARIA APG)
                      <div
                        key={`${row.path}-${rIdx}`}
                        role="listitem"
                        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
                        tabIndex={0}
                        aria-grabbed={isGrabbed || undefined}
                        data-dnd-draggable={canSaveBaseProp ? 'true' : 'false'}
                        data-dragging={isDraggingCard ? 'true' : 'false'}
                        data-testid={`base-board-card-${row.path}`}
                        className="base-board__card"
                        onPointerDown={(e) => {
                          if (!canSaveBaseProp) return;
                          boardDnd.startPointerDrag(
                            e,
                            {
                              rowPath: row.path,
                              cardTitle: row.title,
                              fromKey: grp.key,
                              fromValue: grp.value,
                              fromLabel: grp.label,
                            },
                            { label: row.title },
                          );
                        }}
                        onKeyDown={(e) => handleBoardCardKeyDown(e, row.path, row.title, gIdx)}
                      >
                        <button
                          type="button"
                          className="base-board__card-title"
                          onClick={() => onOpenPage?.(row.path)}
                        >
                          <FileText size={12} aria-hidden="true" />
                          <span>{row.title}</span>
                        </button>
                        <div className="base-board__card-meta">
                          {visibleColumns.slice(1, 4).map(({ col, origIdx }) => {
                            const cell = row.cells[origIdx];
                            if (!cell || cell.empty) return null;
                            return (
                              <span key={col.id} className="base-board__pill">
                                {localizeColumnLabel(col)}: {cell.text}
                              </span>
                            );
                          })}
                        </div>
                        {canSaveBaseProp ? (
                          <div className="base-board__move-row">
                            {prevGroup?.droppable ? (
                              <button
                                type="button"
                                className="base-board__move-btn"
                                data-dnd-no-drag="true"
                                title={prevGroup.label}
                                onClick={() =>
                                  void moveBoardCard(
                                    row.path,
                                    row.title,
                                    grp.value,
                                    grp.label,
                                    prevGroup,
                                  )
                                }
                              >
                                <ArrowLeft size={12} /> {prevGroup.label}
                              </button>
                            ) : null}
                            {nextGroup?.droppable ? (
                              <button
                                type="button"
                                className="base-board__move-btn"
                                data-dnd-no-drag="true"
                                title={nextGroup.label}
                                onClick={() =>
                                  void moveBoardCard(
                                    row.path,
                                    row.title,
                                    grp.value,
                                    grp.label,
                                    nextGroup,
                                  )
                                }
                              >
                                {nextGroup.label} <ArrowRight size={12} />
                              </button>
                            ) : null}
                          </div>
                        ) : null}
                      </div>
                    );
                  })}

                  {addingColKey === grp.key ? (
                    <form
                      className="bv-board__add-form"
                      onSubmit={(e) => {
                        e.preventDefault();
                        void handleAddCardSubmit(grp.value);
                      }}
                    >
                      <input
                        type="text"
                        className="b-field"
                        // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                        autoFocus
                        data-testid="base-board-add-input"
                        placeholder={t('baseViewBoardCardPlaceholder')}
                        aria-label={t('baseViewBoardCardPlaceholder')}
                        value={newCardTitle}
                        onChange={(e) => setNewCardTitle(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Escape') {
                            setAddingColKey(null);
                            setNewCardTitle('');
                          }
                        }}
                      />
                      <div className="bv-board__add-actions">
                        <button
                          type="submit"
                          className="b-btn b-btn--secondary b-btn--sm"
                          data-testid="base-board-add-confirm"
                        >
                          {t('baseViewBoardAdd')}
                        </button>
                        <button
                          type="button"
                          className="b-btn b-btn--ghost b-btn--sm"
                          onClick={() => {
                            setAddingColKey(null);
                            setNewCardTitle('');
                          }}
                        >
                          {t('baseViewBoardCancel')}
                        </button>
                      </div>
                    </form>
                  ) : (
                    <button
                      type="button"
                      className="bv-board__add"
                      data-testid={`base-board-add-${colTestId}`}
                      onClick={() => {
                        setAddingColKey(grp.key);
                        setNewCardTitle('');
                      }}
                    >
                      <Plus size={13} aria-hidden="true" />
                      <span>{t('baseViewBoardAddCard')}</span>
                    </button>
                  )}
                </div>
              </div>
            );
          })}
          <PointerDragGhost drag={boardDnd.activeDrag} targetHint={boardDropLabel} />
        </div>
      ) : effectiveKind === 'gallery' ? (
        <div className="base-gallery" data-testid="base-gallery-view">
          {sortedRows.map((row, rIdx) => (
            <div
              key={`${row.path}-${rIdx}`}
              className="base-gallery__card"
              data-testid={`base-gallery-card-${row.path}`}
            >
              <div className="bv-gallery__cover" aria-hidden="true">
                <FileText size={24} />
              </div>
              <button
                type="button"
                className="base-gallery__title"
                onClick={() => onOpenPage?.(row.path)}
              >
                <FileText size={14} aria-hidden="true" />
                <span>{row.title}</span>
              </button>
              <div className="base-gallery__props">
                {visibleColumns.slice(1).map(({ col, origIdx }) => {
                  const cell = row.cells[origIdx];
                  if (!cell || cell.empty) return null;
                  return (
                    <div key={col.id} className="base-gallery__prop">
                      <span className="voice-meta">{localizeColumnLabel(col)}</span>
                      <span>{cell.text}</span>
                    </div>
                  );
                })}
              </div>
            </div>
          ))}
        </div>
      ) : effectiveKind === 'list' ? (
        <ul className="base-list" data-testid="base-list-view">
          {sortedRows.map((row, rIdx) => (
            <li key={`${row.path}-${rIdx}`} className="base-list__item">
              <button
                type="button"
                className="base-list__link"
                onClick={() => onOpenPage?.(row.path)}
              >
                {row.title}
              </button>
              <span style={{ display: 'inline-flex', gap: 4 }}>
                {visibleColumns
                  .slice(1, 4)
                  .map(({ col, origIdx }) => ({ col, cell: row.cells[origIdx] }))
                  .filter(({ cell }) => cell && !cell.empty)
                  .map(({ col, cell }) => (
                    <span key={col.id} className="rbv-quiet-pill">
                      {cell!.text}
                    </span>
                  ))}
              </span>
            </li>
          ))}
        </ul>
      ) : effectiveKind === 'calendar' ? (
        <div
          role="presentation"
          ref={calRef}
          className="base-calendar bv-cal-wrap"
          data-testid="base-calendar-view"
          onKeyDown={(e) => {
            if (isTextEntryTarget(e.target)) return;
            if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'z') {
              if (calUndoStackRef.current.length > 0) {
                e.preventDefault();
                void undoBaseCalMove();
              }
            }
          }}
        >
          <div className="rbv-sr-only" aria-live="assertive" data-testid="base-cal-live">
            {calLiveMsg}
          </div>
          <div className="bv-cal__nav">
            <button
              type="button"
              className="rbv-icon-btn"
              data-testid="base-cal-prev"
              aria-label={t('baseViewCalPrev')}
              onClick={() =>
                setCalMonth((prev) =>
                  prev.month === 0
                    ? { year: prev.year - 1, month: 11 }
                    : { year: prev.year, month: prev.month - 1 },
                )
              }
            >
              <ChevronLeft size={14} aria-hidden="true" />
            </button>
            <span className="bv-cal__month" data-testid="base-cal-month">
              {formatMonthHeading(calMonth.year, calMonth.month, language)}
            </span>
            <div style={{ display: 'inline-flex', gap: 4 }}>
              <button
                type="button"
                className="rbv-quiet-pill"
                data-testid="base-cal-today"
                onClick={() => {
                  const now = new Date();
                  setCalMonth({ year: now.getFullYear(), month: now.getMonth() });
                }}
              >
                {t('baseViewCalToday')}
              </button>
              <button
                type="button"
                className="rbv-icon-btn"
                data-testid="base-cal-next"
                aria-label={t('baseViewCalNext')}
                onClick={() =>
                  setCalMonth((prev) =>
                    prev.month === 11
                      ? { year: prev.year + 1, month: 0 }
                      : { year: prev.year, month: prev.month + 1 },
                  )
                }
              >
                <ChevronRight size={14} aria-hidden="true" />
              </button>
            </div>
          </div>

          <div className="bv-cal">
            {[
              t('calendarWeekdayMon'),
              t('calendarWeekdayTue'),
              t('calendarWeekdayWed'),
              t('calendarWeekdayThu'),
              t('calendarWeekdayFri'),
              t('calendarWeekdaySat'),
              t('calendarWeekdaySun'),
            ].map((d, idx) => (
              <div key={idx} className="bv-cal__head">
                {d}
              </div>
            ))}
            {monthCells.map((cell) => {
              const items = rowsByIsoDate.get(cell.iso) ?? [];
              const showExpanded = expandedCalDay === cell.iso;
              const visibleItems = showExpanded ? items : items.slice(0, 2);
              const extraCount = items.length - visibleItems.length;
              const isDropTarget =
                (calDnd.isDragging &&
                  calDnd.overTarget === cell.iso &&
                  calDnd.activeDrag?.item.fromIso !== cell.iso) ||
                (grabbedCalItem !== null &&
                  grabbedCalItem.targetIso === cell.iso &&
                  grabbedCalItem.fromIso !== cell.iso);
              return (
                <div
                  key={cell.iso}
                  // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
                  tabIndex={0}
                  data-dnd-base-cal-day={canSaveCalDate ? cell.iso : undefined}
                  data-drop-target={isDropTarget ? 'true' : 'false'}
                  data-testid={`base-cal-day-${cell.iso}`}
                  className={[
                    'bv-cal__day',
                    cell.outside ? 'bv-cal__day--outside' : '',
                    cell.iso === todayIso ? 'bv-cal__day--today' : '',
                  ]
                    .filter(Boolean)
                    .join(' ')}
                >
                  <span className="bv-cal__num">{cell.day}</span>
                  {visibleItems.map(({ row, rawDate }, idx) => {
                    const isDraggingItem = calDnd.activeDrag?.item.rowPath === row.path;
                    const isGrabbedItem = grabbedCalItem?.path === row.path;
                    return (
                      <button
                        key={`${row.path}-${idx}`}
                        type="button"
                        className="bv-cal__item"
                        data-testid={`base-cal-item-${row.path}`}
                        data-dnd-draggable={canSaveCalDate ? 'true' : 'false'}
                        data-dragging={isDraggingItem ? 'true' : 'false'}
                        aria-grabbed={isGrabbedItem || undefined}
                        onPointerDown={(e) => {
                          if (!canSaveCalDate) return;
                          calDnd.startPointerDrag(
                            e,
                            {
                              rowPath: row.path,
                              title: row.title,
                              rawDate,
                              fromIso: cell.iso,
                            },
                            { label: row.title },
                          );
                        }}
                        onKeyDown={(e) =>
                          handleBaseCalItemKeyDown(e, row.path, row.title, rawDate, cell.iso)
                        }
                        onClick={() => onOpenPage?.(row.path)}
                      >
                        {row.title}
                      </button>
                    );
                  })}
                  {extraCount > 0 ? (
                    <button
                      type="button"
                      className="rbv-quiet-pill"
                      data-testid={`base-cal-more-${cell.iso}`}
                      onClick={() => setExpandedCalDay(cell.iso)}
                    >
                      {t('baseViewCalMore', { count: extraCount })}
                    </button>
                  ) : null}
                </div>
              );
            })}
          </div>

          {sortedRows.map((row, rIdx) => {
            const rawDate = getBaseRowRawDate(row, calDateField?.colIdx ?? -1);
            return (
              <div key={`${row.path}-${rIdx}`} className="base-calendar__row">
                <Chip kind="scheduled">{rawDate ?? row.date ?? '—'}</Chip>
                <button
                  type="button"
                  className="base-list__link"
                  onClick={() => onOpenPage?.(row.path)}
                >
                  {row.title}
                </button>
              </div>
            );
          })}
          <PointerDragGhost drag={calDnd.activeDrag} targetHint={calDnd.overTarget} />
        </div>
      ) : effectiveKind === 'map' ? (
        <BasesMapView
          rows={sortedRows}
          columns={block.columns}
          mapConfig={block.mapConfig}
          localizeColumnLabel={localizeColumnLabel}
          onOpenPage={onOpenPage}
        />
      ) : (
        <div className="base-table-wrap" data-testid="base-table-view">
          <div className="rbv-sr-only" id={`base-grid-hint-${block.index}`}>
            {t('baseGridHint')} {t('baseGridTouchHint')}
          </div>
          {showGridBar && gridSelection
            ? createPortal(
                <div
                  tabIndex={-1}
                  ref={gridBarRef}
                  className="bv-grid-bar"
                  role="toolbar"
                  aria-label={t('baseGridBarAria')}
                  data-testid="base-grid-bar"
                  onMouseDown={(e) => e.preventDefault()}
                >
                  <span className="bv-grid-bar__count" data-testid="base-grid-bar-count">
                    {t('baseGridBarCount', { count: gridRangeCellCount(gridSelection) })}
                  </span>
                  <button
                    type="button"
                    className="bv-grid-bar__btn"
                    data-testid="base-grid-bar-copy"
                    onClick={() => void copyGridSelectionFromBar()}
                  >
                    <Copy size={16} aria-hidden="true" />
                    <span>{t('baseGridBarCopy')}</span>
                  </button>
                  <button
                    type="button"
                    className="bv-grid-bar__btn"
                    data-testid="base-grid-bar-paste"
                    onClick={() => void pasteIntoGridFromBar()}
                  >
                    <ClipboardPaste size={16} aria-hidden="true" />
                    <span>{t('baseGridBarPaste')}</span>
                  </button>
                  <button
                    type="button"
                    className="bv-grid-bar__btn"
                    data-testid="base-grid-bar-clear"
                    disabled={!gridSelectionHasWritable}
                    onClick={clearGridSelection}
                  >
                    <Eraser size={16} aria-hidden="true" />
                    <span>{t('baseGridBarClear')}</span>
                  </button>
                  <button
                    type="button"
                    className="bv-grid-bar__btn bv-grid-bar__btn--icon"
                    data-testid="base-grid-bar-done"
                    aria-label={t('baseGridBarDone')}
                    title={t('baseGridBarDone')}
                    onClick={endGridPointerSelection}
                  >
                    <X size={16} aria-hidden="true" />
                  </button>
                </div>,
                document.body,
              )
            : null}
          <div className="rbv-sr-only" aria-live="polite" data-testid="base-grid-live">
            {gridLiveMsg}
          </div>
          {sortedRows.length === 0 ? (
            <div className="rbv-empty">{t('baseViewEmpty')}</div>
          ) : (
            <table
              ref={tableRef}
              className={`base-table${gridRangeDrag.isDragging ? ' base-table--ranging' : ''}`}
              // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-to-interactive-role -- A native table is an allowed host of the grid role (ARIA in HTML); oxlint has no such exception. The keys follow the APG data grid
              role="grid"
              aria-label={displayBlockTitle}
              aria-describedby={`base-grid-hint-${block.index}`}
              aria-multiselectable="true"
              onKeyDown={handleGridKeyDown}
            >
              <thead>
                {/* oxlint-disable-next-line jsx-a11y/no-interactive-element-to-noninteractive-role, jsx-a11y/no-redundant-roles -- a row of the grid: ARIA in HTML allows role=row on tr, oxlint does not know the grid context; the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role */}
                <tr role="row">
                  {visibleColumns.map(({ col, origIdx }) => {
                    const isNum = col.typeName === 'number';
                    return (
                      <th
                        key={col.id}
                        // oxlint-disable-next-line jsx-a11y/no-redundant-roles -- the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role
                        role="columnheader"
                        scope="col"
                        aria-sort={
                          sortCol === origIdx ? (sortDesc ? 'descending' : 'ascending') : 'none'
                        }
                        className={isNum ? 'base-table__col--num' : undefined}
                      >
                        <button
                          type="button"
                          className="base-table__sort"
                          onClick={() => {
                            if (sortCol === origIdx) {
                              setSortDesc((d) => !d);
                            } else {
                              setSortCol(origIdx);
                              setSortDesc(false);
                            }
                          }}
                        >
                          <span>{localizeColumnLabel(col)}</span>
                          {sortCol === origIdx ? <span>{sortDesc ? ' ↓' : ' ↑'}</span> : null}
                        </button>
                      </th>
                    );
                  })}
                </tr>
              </thead>
              <tbody>
                {(() => {
                  const renderDataRow = (row: (typeof sortedRows)[number], rIdx: number) => {
                    const gridRow = gridRowIndex.get(row) ?? -1;
                    return (
                    <tr
                      key={`${row.path}-${rIdx}`}
                      // oxlint-disable-next-line jsx-a11y/no-interactive-element-to-noninteractive-role, jsx-a11y/no-redundant-roles -- a row of the grid: ARIA in HTML allows role=row on tr, oxlint does not know the grid context; the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role
                      role="row"
                      data-testid={`base-table-row-${row.path}`}
                    >
                      {visibleColumns.map(({ col, origIdx }, gridCol) => {
                        const cell = row.cells[origIdx];
                        const propKey = col.property || col.id;
                        const stateKey = cellStateKey(row.path, propKey);
                        const isEditing =
                          editingCell?.rowPath === row.path && editingCell?.colIdx === origIdx;
                        const canSave = Boolean(onCellSave || onCellsSave) && col.editable;
                        const isCheckbox = canSave && col.typeName === 'checkbox';
                        const isLink = !isCheckbox && origIdx === 0 && Boolean(cell?.pageId);
                        const isDate = col.typeName === 'date';
                        const isNum = col.typeName === 'number';
                        const colLabel = localizeColumnLabel(col);
                        const pos: GridPos = { row: gridRow, col: gridCol };
                        const isCursor =
                          cursorPos !== null && cursorPos.row === gridRow && cursorPos.col === gridCol;
                        const isSelected =
                          gridSelection !== null && gridRangeContains(gridSelection, pos);
                        const tdClass = [
                          'bv-grid-cell',
                          isSelected && (gridSelectionIsRange || showGridHandles)
                            ? 'bv-grid-cell--selected'
                            : '',
                          isNum ? 'base-table__col--num' : '',
                          savingKeys.has(stateKey) ? 'bv-cell--saving' : '',
                          cellErrorKeys.has(stateKey) ? 'bv-cell--error' : '',
                        ]
                          .filter(Boolean)
                          .join(' ');
                        return (
                          <td
                            key={col.id}
                            // oxlint-disable-next-line jsx-a11y/no-redundant-roles -- the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role
                            role="gridcell"
                            tabIndex={
                              gridTabStop.row === gridRow && gridTabStop.col === gridCol ? 0 : -1
                            }
                            aria-selected={isSelected}
                            // oxlint-disable-next-line jsx-a11y/role-supports-aria-props -- aria-readonly is allowed on gridcell by WAI-ARIA 1.2; oxlint's role data lacks it
                            aria-readonly={canSave && !isLink ? undefined : true}
                            className={tdClass}
                            data-grid-row={gridRow}
                            data-grid-col={gridCol}
                            data-cursor={isCursor ? 'true' : undefined}
                            data-testid={`base-cell-${row.path}-${col.id}`}
                            onMouseDown={(e) => handleGridCellMouseDown(e, pos)}
                            onPointerDown={(e) => handleGridCellPointerDown(e, pos)}
                            onFocus={(e) => {
                              if (e.target === e.currentTarget && !isCursor) {
                                placeGridCursor(pos, { focus: false });
                              }
                            }}
                          >
                            {isCheckbox ? (
                              <input
                                type="checkbox"
                                tabIndex={-1}
                                aria-label={t('baseViewCellEditAria', { property: colLabel })}
                                checked={(cell?.text ?? '').toLowerCase() === 'true'}
                                onChange={(e) =>
                                  void commitCellEdits(
                                    collectGridEdits([
                                      { ...pos, value: e.target.checked ? 'true' : 'false' },
                                    ]),
                                  )
                                }
                              />
                            ) : isEditing ? (
                              <input
                                type={isDate ? 'date' : 'text'}
                                className="base-table__input"
                                data-testid="base-cell-input"
                                aria-label={t('baseViewCellEditAria', { property: colLabel })}
                                // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                                autoFocus
                                value={typedCell?.text ?? editingCell.original}
                                onChange={(e) => {
                                  if (editingRef.current) {
                                    typeInCell(e.target.value, editingRef.current);
                                  }
                                }}
                                onBlur={() => finishCellEdit(true, { refocus: false })}
                                onKeyDown={(e) => {
                                  if (e.key === 'Enter') {
                                    e.preventDefault();
                                    e.stopPropagation();
                                    finishCellEdit(true);
                                  } else if (e.key === 'Escape') {
                                    e.preventDefault();
                                    e.stopPropagation();
                                    finishCellEdit(false);
                                  } else if (e.key === 'Tab' && !e.ctrlKey && !e.metaKey && !e.altKey) {
                                    // Tab saves and goes on to the next cell; past the grid's
                                    // end it is the browser's, and the blur saves.
                                    const next = tabGridPos(pos, e.shiftKey, gridSize);
                                    if (!next) return;
                                    e.preventDefault();
                                    e.stopPropagation();
                                    finishCellEdit(true, { moveTo: next });
                                  }
                                }}
                              />
                            ) : isLink ? (
                              <button
                                type="button"
                                tabIndex={-1}
                                className="base-list__link"
                                onClick={(e) => {
                                  if (e.shiftKey || gridRangeJustEnded()) return;
                                  onOpenPage?.(cell!.pageId!);
                                }}
                              >
                                {cell?.text || row.title}
                              </button>
                            ) : canSave ? (
                              <button
                                type="button"
                                tabIndex={-1}
                                className="base-table__cell-btn"
                                title={t('basesEditCellHint')}
                                onClick={(e) => {
                                  if (e.shiftKey || gridRangeJustEnded()) return;
                                  startCellEdit(pos);
                                }}
                              >
                                {cell?.text || <span className="voice-meta">—</span>}
                              </button>
                            ) : (
                              <span>{cell?.text ?? ''}</span>
                            )}
                            {showGridHandles &&
                            gridSelection.top === gridRow &&
                            gridSelection.left === gridCol ? (
                              <span
                                className="bv-grid-handle bv-grid-handle--start"
                                data-testid="base-grid-handle-start"
                                aria-hidden="true"
                                onPointerDown={(e) => handleGridHandlePointerDown(e, 'start')}
                                onMouseDown={(e) => {
                                  e.preventDefault();
                                  e.stopPropagation();
                                }}
                              />
                            ) : null}
                            {showGridHandles &&
                            gridSelection.bottom === gridRow &&
                            gridSelection.right === gridCol ? (
                              <span
                                className="bv-grid-handle bv-grid-handle--end"
                                data-testid="base-grid-handle-end"
                                aria-hidden="true"
                                onPointerDown={(e) => handleGridHandlePointerDown(e, 'end')}
                                onMouseDown={(e) => {
                                  e.preventDefault();
                                  e.stopPropagation();
                                }}
                              />
                            ) : null}
                          </td>
                        );
                      })}
                    </tr>
                    );
                  };

                  if (!tableGroups) {
                    return sortedRows.map((row, rIdx) => renderDataRow(row, rIdx));
                  }

                  return tableGroups.map((group) => {
                    const isCollapsed = collapsedGroups.has(group.key);
                    return (
                      <Fragment key={group.key}>
                        <tr
                          // oxlint-disable-next-line jsx-a11y/no-interactive-element-to-noninteractive-role, jsx-a11y/no-redundant-roles -- a row of the grid: ARIA in HTML allows role=row on tr, oxlint does not know the grid context; the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role
                          role="row"
                          className="base-table__group-row"
                          data-testid={`base-group-row-${group.key}`}
                          data-collapsed={isCollapsed ? 'true' : 'false'}
                        >
                          {/* oxlint-disable-next-line jsx-a11y/no-redundant-roles -- the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role */}
                          <td role="gridcell" colSpan={Math.max(1, visibleColumns.length)}>
                            <button
                              type="button"
                              className="base-table__group-toggle"
                              aria-expanded={!isCollapsed}
                              data-testid={`base-group-toggle-${group.key}`}
                              onClick={() => toggleTableGroup(group.key)}
                            >
                              {isCollapsed ? (
                                <ChevronRight size={13} aria-hidden="true" />
                              ) : (
                                <ChevronDown size={13} aria-hidden="true" />
                              )}
                              <span className="base-table__group-label">{group.label}</span>
                              <span className="rbv-quiet-pill base-table__group-count">
                                {group.rows.length}
                              </span>
                            </button>
                          </td>
                        </tr>
                        {!isCollapsed
                          ? group.rows.map((row, rIdx) => renderDataRow(row, rIdx))
                          : null}
                      </Fragment>
                    );
                  });
                })()}
              </tbody>
              {hasSummaries ? (
                <tfoot>
                  {/* oxlint-disable-next-line jsx-a11y/no-interactive-element-to-noninteractive-role, jsx-a11y/no-redundant-roles -- a row of the grid: ARIA in HTML allows role=row on tr, oxlint does not know the grid context; the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role */}
                  <tr role="row">
                    {visibleColumns.map(({ col }) => {
                      const isNum = col.typeName === 'number';
                      return (
                        <td
                          key={col.id}
                          // oxlint-disable-next-line jsx-a11y/no-redundant-roles -- the explicit grid roles are the DOM contract of the grid: tests and assistive technology select cells and headers by role
                          role="gridcell"
                          // oxlint-disable-next-line jsx-a11y/role-supports-aria-props -- aria-readonly is allowed on gridcell by WAI-ARIA 1.2; oxlint's role data lacks it
                          aria-readonly="true"
                          data-testid={`base-summary-${col.id}`}
                          className={`base-table__summary${isNum ? ' base-table__col--num' : ''}`}
                        >
                          {col.summaryText ? (
                            <span className="base-table__summary-pill">
                              {col.summaryLabel ? (
                                <span className="base-table__summary-label">
                                  {col.summaryLabel}:
                                </span>
                              ) : null}
                              <span className="base-table__summary-value">{col.summaryText}</span>
                            </span>
                          ) : null}
                        </td>
                      );
                    })}
                  </tr>
                </tfoot>
              ) : null}
            </table>
          )}
        </div>
      )}
    </div>
  );
}

const DEFAULT_NEW_BASE_YAML = `views:
  - type: table
    name: Table
    order:
      - file.name
      - note.status
      - file.tags
  - type: kanban
    name: Board
    groupBy: status
  - type: cards
    name: Cards
`;

export function BasesView() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const openPage = useAppStore((s) => s.openPage);
  const setPageProperty = useAppStore((s) => s.setPageProperty);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const activeBasePath = useAppStore((s) => s.activeBasePath);
  const setActiveBasePath = useAppStore((s) => s.setActiveBasePath);

  const [bases, setBases] = useState<BaseFileSummaryDto[]>([]);
  const [activePath, setActivePath] = useState<string | undefined>(undefined);
  const [yaml, setYaml] = useState<string>(DEFAULT_NEW_BASE_YAML);
  const [evaluated, setEvaluated] = useState<RichBaseBlock | null>(null);
  const [externalRefreshSeq, setExternalRefreshSeq] = useState(0);
  const [viewIndex, setViewIndex] = useState(0);
  const [showYaml, setShowYaml] = useState(false);
  const [newName, setNewName] = useState('');
  const [creating, setCreating] = useState(false);
  const [savedNotice, setSavedNotice] = useState(false);

  const baseHashRef = useRef<string | null>(null);
  const activePathRef = useRef<string | undefined>(undefined);
  const yamlRef = useRef<string>(DEFAULT_NEW_BASE_YAML);
  const viewIndexRef = useRef<number>(0);
  const yamlDirtyRef = useRef<boolean>(false);

  useEffect(() => {
    activePathRef.current = activePath;
  }, [activePath]);
  useEffect(() => {
    yamlRef.current = yaml;
  }, [yaml]);
  useEffect(() => {
    viewIndexRef.current = viewIndex;
  }, [viewIndex]);

  useAndroidBackHandler(creating, BACK_PRIORITY.MODAL, () => {
    setCreating(false);
    setNewName('');
  });
  useAndroidBackHandler(showYaml, BACK_PRIORITY.MODAL, () => {
    setShowYaml(false);
  });

  const reportError = useCallback(
    (err: unknown) => {
      pushToast({
        id: `bases-err-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    },
    [pushToast],
  );

  const loadListAndEval = useCallback(
    async (targetPath?: string, nextViewIndex = 0) => {
      if (!client) return;
      try {
        const listRes = await client.call('bases.list', {});
        setBases(listRes.bases);
        const normalizedTarget = targetPath?.replace(/\\/g, '/').replace(/^\/+/, '');
        const matched = normalizedTarget
          ? listRes.bases.find((b) => {
              const p = b.path.replace(/\\/g, '/').replace(/^\/+/, '');
              return (
                p.toLowerCase() === normalizedTarget.toLowerCase() ||
                p.toLowerCase().endsWith(`/${normalizedTarget.toLowerCase()}`)
              );
            })?.path
          : undefined;
        const chosen = matched ?? normalizedTarget ?? listRes.bases[0]?.path;
        setActivePath(chosen);
        activePathRef.current = chosen;
        const evalRes = await client.call('bases.evaluate', {
          ...(chosen ? { path: chosen } : {}),
          viewIndex: nextViewIndex,
        });
        setYaml(evalRes.yaml);
        yamlRef.current = evalRes.yaml;
        yamlDirtyRef.current = false;
        baseHashRef.current = evalRes.hash ?? null;
        setEvaluated(evalRes.result);
        setViewIndex(evalRes.result.activeView);
        viewIndexRef.current = evalRes.result.activeView;
      } catch (err) {
        reportError(err);
      }
    },
    [client, reportError],
  );

  useEffect(() => {
    void loadListAndEval(activeBasePath ?? undefined);
  }, [loadListAndEval, activeBasePath]);

  useEffect(() => {
    if (!client) return;
    let timer: number | null = null;
    let cancelled = false;
    let seq = 0;

    const refreshFromOutside = async () => {
      if (cancelled) return;
      const mySeq = ++seq;
      const targetPath = activePathRef.current;
      const currentViewIndex = viewIndexRef.current;
      try {
        const listRes = await client.call('bases.list', {});
        if (cancelled || mySeq !== seq) return;
        setBases(listRes.bases);

        const isYamlDirty = yamlDirtyRef.current;
        const evalRes = await client.call('bases.evaluate', {
          ...(targetPath ? { path: targetPath } : {}),
          ...(isYamlDirty ? { yaml: yamlRef.current } : {}),
          viewIndex: currentViewIndex,
        });
        if (cancelled || mySeq !== seq) return;
        if (!isYamlDirty) {
          setYaml(evalRes.yaml);
          yamlRef.current = evalRes.yaml;
          baseHashRef.current = evalRes.hash ?? baseHashRef.current;
        }
        setEvaluated(evalRes.result);
        setExternalRefreshSeq((n) => n + 1);
        setViewIndex(evalRes.result.activeView);
        viewIndexRef.current = evalRes.result.activeView;
      } catch (err) {
        if (cancelled || mySeq !== seq) return;
        const rpcErr = normalizeRpcError(err);
        void diagLogEvent('bases', 'warning', rpcErr.message);
      }
    };

    const unsubscribe = client.on('vault.changed', (event) => {
      if (
        event.reason !== 'pages' &&
        event.reason !== 'created' &&
        event.reason !== 'deleted' &&
        event.reason !== 'opened' &&
        event.reason !== 'tasks' &&
        event.reason !== 'journal'
      ) {
        return;
      }
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        timer = null;
        void refreshFromOutside();
      }, 60);
    });
    return () => {
      cancelled = true;
      if (timer !== null) window.clearTimeout(timer);
      unsubscribe();
    };
  }, [client]);

  const handleSelectView = async (idx: number) => {
    setViewIndex(idx);
    if (!client) return;
    try {
      const res = await client.call('bases.evaluate', {
        ...(activePath ? { path: activePath } : {}),
        yaml,
        viewIndex: idx,
      });
      setEvaluated(res.result);
    } catch (err) {
      reportError(err);
    }
  };

  const handleSaveYaml = async () => {
    if (!client) return;
    try {
      const path = activePath ?? 'Database.base';
      const saved = await client.call('bases.save', {
        path,
        yaml,
        ...(activePath && baseHashRef.current
          ? { expectedHash: baseHashRef.current }
          : !activePath
            ? { onlyNew: true }
            : {}),
      });
      if (saved.hash) {
        baseHashRef.current = saved.hash;
      }
      yamlDirtyRef.current = false;
      setSavedNotice(true);
      window.setTimeout(() => setSavedNotice(false), 1800);
      await loadListAndEval(saved.path ?? path, viewIndex);
    } catch (err) {
      const rpcErr = normalizeRpcError(err);
      if (rpcErr.code === 'conflict') {
        pushToast({
          id: `bases-yaml-conflict-${Date.now()}`,
          message: t('basesYamlConflictToast'),
          tone: 'warning',
          durationMs: 0,
        });
      } else if (rpcErr.code === 'not_found') {
        pushToast({
          id: `bases-yaml-deleted-${Date.now()}`,
          message: t('basesYamlDeletedToast'),
          tone: 'warning',
          durationMs: 0,
        });
      } else if (rpcErr.code === 'exists') {
        pushToast({
          id: `bases-yaml-exists-${Date.now()}`,
          message: t('basesCreateExistsToast', { name: activePath ?? 'Database.base' }),
          tone: 'warning',
        });
      } else {
        reportError(err);
      }
    }
  };

  const handleCreateBase = async () => {
    if (!client || !newName.trim()) return;
    const trimmed = newName.trim();
    try {
      const clean = /\.base$/i.test(trimmed) ? trimmed : `${trimmed}.base`;
      const saved = await client.call('bases.save', {
        path: clean,
        yaml: DEFAULT_NEW_BASE_YAML,
        onlyNew: true,
      });
      setNewName('');
      setCreating(false);
      await loadListAndEval(saved.path ?? clean, 0);
    } catch (err) {
      const rpcErr = normalizeRpcError(err);
      if (rpcErr.code === 'exists') {
        pushToast({
          id: `bases-create-exists-${Date.now()}`,
          message: t('basesCreateExistsToast', { name: trimmed }),
          tone: 'warning',
        });
      } else {
        reportError(err);
      }
    }
  };

  const handleCellSave = async (
    rowPageId: string,
    property: string,
    value: string,
    valueType?: string,
    expectedValue?: string,
  ) => {
    if (!client) return;
    await client.call('bases.save', {
      rowPageId,
      property,
      value,
      ...(valueType ? { valueType } : {}),
      ...(expectedValue !== undefined ? { expectedValue } : {}),
    });
    const res = await client.call('bases.evaluate', {
      ...(activePath ? { path: activePath } : {}),
      yaml,
      viewIndex,
    });
    setEvaluated(res.result);
  };

  /** A step of one or more cells (paste, cut, clear, undo, edit): sent in one `bases.saveCells`
   * batch RPC, then the view is evaluated once if any cell succeeded. The outcomes say which cells
   * were written and why any were refused. */
  const handleCellsSave = async (changes: BaseCellChange[]): Promise<BaseCellSaveOutcome[]> => {
    if (!client || changes.length === 0) return changes.map(() => ({ ok: false }));
    let outcomes: BaseCellSaveOutcome[];
    try {
      const saved = await client.call('bases.saveCells', {
        cells: changes.map((change) => ({
          rowPageId: change.rowPageId,
          property: change.property,
          value: change.value,
          ...(change.valueType ? { valueType: change.valueType } : {}),
          ...(change.expectedValue !== undefined ? { expectedValue: change.expectedValue } : {}),
        })),
      });
      outcomes = changes.map((_, idx) => {
        const res = saved.results[idx];
        return res
          ? { ok: res.ok, code: res.code, error: res.error }
          : { ok: false };
      });
    } catch (err) {
      const rpcErr = normalizeRpcError(err);
      return changes.map(() => ({ ok: false, code: rpcErr.code, error: rpcErr.message }));
    }
    if (outcomes.some((o) => o.ok)) {
      try {
        const res = await client.call('bases.evaluate', {
          ...(activePath ? { path: activePath } : {}),
          yaml,
          viewIndex,
        });
        setEvaluated(res.result);
      } catch (err) {
        reportError(err);
      }
    }
    return outcomes;
  };

  const handleRunQuery = async (source: string) => {
    if (!client) return;
    setYaml(source);
    const res = await client.call('bases.evaluate', {
      ...(activePath ? { path: activePath } : {}),
      yaml: source,
      viewIndex,
    });
    setEvaluated(res.result);
  };

  /** Evaluates the base again as it stands (unsaved YAML and the open view kept). */
  const reevaluate = async () => {
    if (!client) return;
    const res = await client.call('bases.evaluate', {
      ...(activePath ? { path: activePath } : {}),
      yaml,
      viewIndex,
    });
    setEvaluated(res.result);
  };

  // A card added on the board stays on the board: the page is made with `createNewPage` (not the
  // store's `createPage`, which opens the new page and unmounts this view), then gets the tags
  // the base's filter asks for (as a new row does) and the column's value, and the board is
  // evaluated again — so the card shows up in the column it was added to.
  const handleCreateCard = async (title: string, groupProperty: string, groupValue: string) => {
    if (!client) return;
    const trimmed = title.trim();
    if (!trimmed) return;
    try {
      const created = await createNewPage(client, trimmed);
      const filterTags = extractBaseFilterTags(yaml);
      if (filterTags.length > 0) {
        await setPageProperty(created.id, 'tags', filterTags.join(', '), 'tags');
      }
      if (groupProperty && groupValue) {
        await setPageProperty(created.id, groupProperty, groupValue);
      } else if (filterTags.length === 0) {
        await refreshCoreData();
      }
      await reevaluate();
    } catch (err) {
      reportError(err);
    }
  };

  const handleCreateRow = async (title: string, inheritedTags: string[]) => {
    if (!client) return;
    try {
      const created = await createNewPage(client, title);
      const tagsToApply = inheritedTags.length > 0 ? inheritedTags : extractBaseFilterTags(yaml);
      if (tagsToApply.length > 0) {
        await setPageProperty(created.id, 'tags', tagsToApply.join(', '), 'tags');
      } else {
        await refreshCoreData();
      }
      await reevaluate();
    } catch (err) {
      reportError(err);
    }
  };

  return (
    <div className="view-container view-container--wide bases-view" data-testid="bases-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navBases')}</h1>
          <p className="view-subtitle">{t('basesSubtitle')}</p>
        </div>
        <div className="bases-toolbar">
          <select
            className="bases-select"
            aria-label={t('basesSelectAria')}
            value={activePath ?? ''}
            onChange={(e) => {
              const next = e.target.value || undefined;
              setActiveBasePath(next ?? null);
              void loadListAndEval(next, 0);
            }}
          >
            {bases.length === 0 ? <option value="">{t('basesAllNotesDefault')}</option> : null}
            {bases.map((b) => (
              <option key={b.path} value={b.path}>
                {b.name} ({b.viewCount})
              </option>
            ))}
          </select>
          <Button
            variant="secondary"
            size="sm"
            data-testid="bases-new-btn"
            icon={<Plus size={14} />}
            onClick={() => setCreating((c) => !c)}
          >
            {t('basesNewBtn')}
          </Button>
          <Button
            variant={showYaml ? 'primary' : 'secondary'}
            size="sm"
            data-testid="bases-yaml-toggle-btn"
            icon={<Code2 size={14} />}
            onClick={() => setShowYaml((s) => !s)}
          >
            YAML
          </Button>
          {showYaml ? (
            <Button
              variant="primary"
              size="sm"
              data-testid="bases-yaml-save-btn"
              icon={savedNotice ? <Check size={14} /> : <Save size={14} />}
              onClick={() => void handleSaveYaml()}
            >
              {t('save')}
            </Button>
          ) : null}
        </div>
      </header>

      {creating ? (
        <div className="bases-create-bar">
          <input
            type="text"
            className="bases-input"
            data-testid="bases-new-input"
            placeholder={t('basesNewPlaceholder')}
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleCreateBase();
            }}
          />
          <Button variant="primary" size="sm" onClick={() => void handleCreateBase()}>
            {t('create')}
          </Button>
        </div>
      ) : null}

      {showYaml ? (
        <div className="bases-yaml-pane">
          <textarea
            className="bases-yaml-editor"
            data-testid="bases-yaml-editor"
            aria-label={t('basesYamlAria')}
            value={yaml}
            onChange={(e) => {
              yamlDirtyRef.current = true;
              setYaml(e.target.value);
            }}
            rows={10}
          />
        </div>
      ) : null}

      {evaluated ? (
        <BaseBlockRenderer
          block={evaluated}
          querySource={yaml}
          externalRefreshSeq={externalRefreshSeq}
          onSelectView={(idx) => void handleSelectView(idx)}
          onCellSave={handleCellSave}
          onCellsSave={handleCellsSave}
          onCreateCard={handleCreateCard}
          onCreateRow={handleCreateRow}
          onRunQuery={handleRunQuery}
          onOpenPage={(pid) => void openPage(pid)}
        />
      ) : null}
    </div>
  );
}
