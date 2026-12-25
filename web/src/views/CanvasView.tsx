import {
  AlignCenterHorizontal,
  AlignCenterVertical,
  AlignEndHorizontal,
  AlignEndVertical,
  AlignHorizontalDistributeCenter,
  AlignStartHorizontal,
  AlignStartVertical,
  AlignVerticalDistributeCenter,
  Check,
  Copy,
  Download,
  FileCode2,
  FileImage,
  FileText,
  FolderKanban,
  Globe,
  Grid,
  Link2,
  Maximize2,
  Plus,
  Redo2,
  Save,
  SlidersHorizontal,
  Trash2,
  Undo2,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type {
  CanvasDocument,
  CanvasEdge,
  CanvasNode,
  CanvasSummaryDto,
  PageDetail,
} from '@/rpc';
import { boardChanged, saveBoard } from '@/shell/canvasSaves';
import { canvasRefusal } from '@/shell/canvasErrors';
import { boardNameOf } from '@/shell/draftNames';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { canvasDraftKey, getCanvasDraft, watchSessionDrafts } from '@/shell/sessionDrafts';
import { useComposition } from '@/shell/useComposition';
import { useViewport } from '@/shell/useViewport';
import { useEncryptedTextOnScreen } from '@/shell/encryptedTextOnScreen';
import { canvasIsRead, isOpenEncryptedPage, useAppStore } from '@/store/appStore';
import { resolveTokenColorForSvg } from '@/styles/theme';
import {
  beginStep,
  boardHistory,
  endStep,
  growStep,
  pushStep,
  redoStep,
  takeFromFile,
  undoStep,
  type BoardHistory,
} from './canvasHistory';
import { CanvasPortalCard, projectPortalInnerNodeRect } from './CanvasPortalCard';
import { DrawingBoard } from './DrawingBoard';
import '@/styles/views/CanvasView.css';

type BoardMode = 'canvas' | 'sketch';
type CanvasAlign = 'left' | 'center-h' | 'right' | 'top' | 'middle-v' | 'bottom';
type CanvasDistribute = 'horizontal' | 'vertical';

const NODE_COLORS = [
  { code: 'default', label: 'default', visual: 'default' },
  { code: '1', label: 'accent', visual: 'accent' },
  { code: '2', label: 'warning', visual: 'warning' },
  { code: '3', label: 'yellow', visual: 'yellow' },
  { code: '4', label: 'success', visual: 'success' },
  { code: '5', label: 'link', visual: 'link' },
  { code: '6', label: 'agent', visual: 'agent' },
] as const;

export type CanvasSide = 'top' | 'right' | 'bottom' | 'left';

const CUSTOM_HEX_COLOR_RE = new RegExp('^#[0-9a-f]{3,8}$', 'i');
const MIN_ZOOM = 0.35;
const MAX_ZOOM = 2.4;
const GRID_STEP = 16;

function nodeColorClass(color?: string): string {
  switch (color) {
    case '1':
    case 'red':
    case 'danger':
    case 'accent':
      return 'accent';
    case '2':
    case 'orange':
    case 'warning':
      return 'warning';
    case '3':
    case 'yellow':
      return 'yellow';
    case '4':
    case 'green':
    case 'success':
      return 'success';
    case '5':
    case 'cyan':
    case 'link':
      return 'link';
    case '6':
    case 'purple':
    case 'agent':
      return 'agent';
    default:
      return 'default';
  }
}

/**
 * Resolves a JSON Canvas color code (`1`..`6`, semantic token name, or custom `#hex`)
 * to a theme-aware CSS color value.
 */
export function resolveCanvasColor(color?: string): string | null {
  const raw = color?.trim();
  if (!raw || raw === 'default') return null;
  if (CUSTOM_HEX_COLOR_RE.test(raw)) return raw;
  switch (raw.toLowerCase()) {
    case '1':
    case 'red':
    case 'danger':
      return 'var(--brulion-danger)';
    case '2':
    case 'orange':
    case 'accent':
      return 'var(--brulion-accent)';
    case '3':
    case 'yellow':
    case 'warning':
      return 'var(--brulion-warning-text)';
    case '4':
    case 'green':
    case 'success':
      return 'var(--brulion-success)';
    case '5':
    case 'cyan':
    case 'link':
      return 'var(--brulion-syntax-type)';
    case '6':
    case 'purple':
    case 'agent':
      return 'var(--brulion-agent)';
    default:
      return null;
  }
}

export function resolveCanvasEdgeColor(color?: string): string {
  return resolveCanvasColor(color) ?? 'var(--brulion-fg-muted)';
}

function isCanvasSide(side?: string): side is CanvasSide {
  return side === 'top' || side === 'right' || side === 'bottom' || side === 'left';
}

function sideNormal(side: CanvasSide): { x: number; y: number } {
  switch (side) {
    case 'top':
      return { x: 0, y: -1 };
    case 'bottom':
      return { x: 0, y: 1 };
    case 'left':
      return { x: -1, y: 0 };
    case 'right':
      return { x: 1, y: 0 };
  }
}

export function pickAutoSides(
  from: Pick<CanvasNode, 'x' | 'y' | 'width' | 'height'>,
  to: Pick<CanvasNode, 'x' | 'y' | 'width' | 'height'>,
  fromSide?: string,
  toSide?: string,
): { fromSide: CanvasSide; toSide: CanvasSide } {
  const dx = to.x + to.width / 2 - (from.x + from.width / 2);
  const dy = to.y + to.height / 2 - (from.y + from.height / 2);
  const autoFrom: CanvasSide =
    Math.abs(dx) >= Math.abs(dy) ? (dx >= 0 ? 'right' : 'left') : dy >= 0 ? 'bottom' : 'top';
  const autoTo: CanvasSide =
    Math.abs(dx) >= Math.abs(dy) ? (dx >= 0 ? 'left' : 'right') : dy >= 0 ? 'top' : 'bottom';
  return {
    fromSide: isCanvasSide(fromSide) ? fromSide : autoFrom,
    toSide: isCanvasSide(toSide) ? toSide : autoTo,
  };
}

function edgeAnchor(
  node: Pick<CanvasNode, 'x' | 'y' | 'width' | 'height'>,
  side: CanvasSide,
): { x: number; y: number } {
  switch (side) {
    case 'top':
      return { x: node.x + node.width / 2, y: node.y };
    case 'bottom':
      return { x: node.x + node.width / 2, y: node.y + node.height };
    case 'left':
      return { x: node.x, y: node.y + node.height / 2 };
    case 'right':
      return { x: node.x + node.width, y: node.y + node.height / 2 };
  }
}

function buildArrowheadPoints(tipX: number, tipY: number, dirX: number, dirY: number): string {
  const len = Math.hypot(dirX, dirY) || 1;
  const ux = dirX / len;
  const uy = dirY / len;
  const arrowLen = 11;
  const halfWidth = 4.8;
  const notch = 8;
  const p1x = tipX - ux * arrowLen - uy * halfWidth;
  const p1y = tipY - uy * arrowLen + ux * halfWidth;
  const p2x = tipX - ux * notch;
  const p2y = tipY - uy * notch;
  const p3x = tipX - ux * arrowLen + uy * halfWidth;
  const p3y = tipY - uy * arrowLen - ux * halfWidth;
  const f = (n: number) => Number(n.toFixed(2));
  return `${f(tipX)},${f(tipY)} ${f(p1x)},${f(p1y)} ${f(p2x)},${f(p2y)} ${f(p3x)},${f(p3y)}`;
}

export interface ComputedCanvasEdge {
  pathD: string;
  midX: number;
  midY: number;
  toArrowPoints: string | null;
  fromArrowPoints: string | null;
  fromSide: CanvasSide;
  toSide: CanvasSide;
}

export function computeEdgeBezier(
  from: Pick<CanvasNode, 'x' | 'y' | 'width' | 'height'>,
  to: Pick<CanvasNode, 'x' | 'y' | 'width' | 'height'>,
  edge: Pick<CanvasEdge, 'fromSide' | 'toSide' | 'fromEnd' | 'toEnd'>,
  offsetX = 0,
  offsetY = 0,
): ComputedCanvasEdge {
  const sides = pickAutoSides(from, to, edge.fromSide, edge.toSide);
  const rawA = edgeAnchor(from, sides.fromSide);
  const rawB = edgeAnchor(to, sides.toSide);
  const a = { x: rawA.x - offsetX, y: rawA.y - offsetY };
  const b = { x: rawB.x - offsetX, y: rawB.y - offsetY };
  const n1 = sideNormal(sides.fromSide);
  const n2 = sideNormal(sides.toSide);
  const dist = Math.hypot(b.x - a.x, b.y - a.y);
  const handle = Math.min(180, Math.max(44, dist * 0.38));

  const c1 = { x: a.x + n1.x * handle, y: a.y + n1.y * handle };
  const c2 = { x: b.x + n2.x * handle, y: b.y + n2.y * handle };

  const midX = 0.125 * a.x + 0.375 * c1.x + 0.375 * c2.x + 0.125 * b.x;
  const midY = 0.125 * a.y + 0.375 * c1.y + 0.375 * c2.y + 0.125 * b.y;

  const hasToArrow = edge.toEnd !== 'none';
  const hasFromArrow = edge.fromEnd === 'arrow';

  let toTx = b.x - c2.x;
  let toTy = b.y - c2.y;
  if (Math.hypot(toTx, toTy) < 0.01) {
    toTx = b.x - a.x;
    toTy = b.y - a.y;
  }
  const toLen = Math.hypot(toTx, toTy) || 1;
  const toUx = toTx / toLen;
  const toUy = toTy / toLen;

  let fromTx = a.x - c1.x;
  let fromTy = a.y - c1.y;
  if (Math.hypot(fromTx, fromTy) < 0.01) {
    fromTx = a.x - b.x;
    fromTy = a.y - b.y;
  }
  const fromLen = Math.hypot(fromTx, fromTy) || 1;
  const fromUx = fromTx / fromLen;
  const fromUy = fromTy / fromLen;

  const pathStart = hasFromArrow ? { x: a.x - fromUx * 6, y: a.y - fromUy * 6 } : a;
  const pathEnd = hasToArrow ? { x: b.x - toUx * 6, y: b.y - toUy * 6 } : b;

  const f = (n: number) => Number(n.toFixed(2));
  const pathD = `M ${f(pathStart.x)} ${f(pathStart.y)} C ${f(c1.x)} ${f(c1.y)}, ${f(c2.x)} ${f(c2.y)}, ${f(pathEnd.x)} ${f(pathEnd.y)}`;

  return {
    pathD,
    midX: f(midX),
    midY: f(midY),
    toArrowPoints: hasToArrow ? buildArrowheadPoints(b.x, b.y, toUx, toUy) : null,
    fromArrowPoints: hasFromArrow ? buildArrowheadPoints(a.x, a.y, fromUx, fromUy) : null,
    fromSide: sides.fromSide,
    toSide: sides.toSide,
  };
}

const SKIP_PREVIEW_PROPS = new Set([
  'icon',
  'ikona',
  'cover',
  'okladka',
  'okładka',
  'cssclasses',
  'cssclass',
  'aliases',
  'tags',
]);

function extractFilePreviewLines(page: PageDetail): string[] {
  const titleLower = page.title.trim().toLowerCase();
  if (page.blocks.length > 0) {
    const out: string[] = [];
    for (let i = 0; i < page.blocks.length; i += 1) {
      const blk = page.blocks[i]!;
      const raw = blk.text.replace(/\r\n?/g, '\n').trim();
      if (!raw) continue;
      if (i === 0) {
        const h1 = /^#\s+(.+?)\s*#*\s*$/.exec(raw);
        if (h1 && h1[1]!.trim().toLowerCase() === titleLower) continue;
      }
      if (raw.startsWith('```')) continue;
      const prefix = blk.isTask
        ? blk.done
          ? '- [x] '
          : '- [ ] '
        : blk.indent > 0
          ? `${'  '.repeat(Math.min(3, blk.indent))}- `
          : blk.kind === 'listItem'
            ? '- '
            : '';
      out.push(`${prefix}${raw.split('\n')[0] ?? ''}`);
      if (out.length >= 8) break;
    }
    if (out.length > 0) return out;
  }

  let body = page.content.replace(/\r\n?/g, '\n');
  if (body.startsWith('---\n')) {
    const close = body.indexOf('\n---', 4);
    if (close >= 0) {
      body = body.slice(close + 4);
    }
  }
  const lines = body
    .split('\n')
    .map((l) => l.trimEnd())
    .filter((l) => l.trim().length > 0 && !l.trim().startsWith('```'));
  if (lines[0]) {
    const h1 = /^#\s+(.+?)\s*#*\s*$/.exec(lines[0].trim());
    if (h1 && h1[1]!.trim().toLowerCase() === titleLower) {
      lines.shift();
    }
  }
  return lines.slice(0, 8);
}

function renderCanvasCardMarkdown(
  raw: string,
  onOpenWikiLink?: (target: string) => void,
) {
  const lines = raw.split('\n');
  return lines.map((line, idx) => {
    const headingMatch = line.match(/^(#{1,4})\s+(.*)$/);
    if (headingMatch) {
      const level = headingMatch[1]!.length;
      const fontSize = level === 1 ? '1.08em' : level === 2 ? '1em' : '0.94em';
      return (
        <div
          key={`cl-${idx}`}
          className="canvas-md-heading"
          style={{ fontWeight: 700, fontSize, marginBottom: 3, lineHeight: 1.3 }}
        >
          <InlineMarkdown text={headingMatch[2]!} onOpenLink={onOpenWikiLink} />
        </div>
      );
    }
    const taskMatch = line.match(/^(\s*)[-*+]\s+\[([ xX/-])\]\s+(.*)$/);
    if (taskMatch) {
      const indent = Math.min(3, Math.floor((taskMatch[1]?.length ?? 0) / 2));
      const done = taskMatch[2] === 'x' || taskMatch[2] === 'X';
      return (
        <div
          key={`cl-${idx}`}
          className={`canvas-md-task${done ? ' canvas-md-task--done' : ''}`}
          style={{ paddingLeft: 14 + indent * 10, textIndent: -14, lineHeight: 1.45 }}
        >
          <span className="canvas-md-task__box" aria-hidden="true">
            {done ? '☑' : '☐'}
          </span>{' '}
          <InlineMarkdown text={taskMatch[3]!} onOpenLink={onOpenWikiLink} />
        </div>
      );
    }
    const bulletMatch = line.match(/^(\s*)[-*+]\s+(.*)$/);
    if (bulletMatch) {
      const indent = Math.min(3, Math.floor((bulletMatch[1]?.length ?? 0) / 2));
      return (
        <div
          key={`cl-${idx}`}
          style={{ paddingLeft: 12 + indent * 10, textIndent: -10, lineHeight: 1.45 }}
        >
          {'• '}
          <InlineMarkdown text={bulletMatch[2]!} onOpenLink={onOpenWikiLink} />
        </div>
      );
    }
    const quoteMatch = line.match(/^>\s?(.*)$/);
    if (quoteMatch) {
      return (
        <div key={`cl-${idx}`} className="canvas-md-quote">
          <InlineMarkdown text={quoteMatch[1]!} onOpenLink={onOpenWikiLink} />
        </div>
      );
    }
    if (!line.trim()) {
      return <div key={`cl-${idx}`} style={{ height: 5 }} />;
    }
    return (
      <div key={`cl-${idx}`} style={{ lineHeight: 1.45 }}>
        <InlineMarkdown text={line} onOpenLink={onOpenWikiLink} />
      </div>
    );
  });
}

/** The board on the screen. It belongs to its notebook, whichever is open by now. */
interface OpenBoard {
  vaultPath: string;
  key: string;
  history: BoardHistory;
}

/** What was not saved yet when the board was left is there again. */
function openBoard(vaultPath: string, doc: CanvasDocument): OpenBoard {
  const key = canvasDraftKey(vaultPath, doc.id);
  return { vaultPath, key, history: boardHistory(getCanvasDraft(key)?.canvas ?? doc) };
}

/** How long a file may be away before another board is opened in its place. */
const EMPTIED_BOARD_WAIT_MS = 2000;

export function CanvasView() {
  const { t, tp } = useI18n();
  const client = useAppStore((s) => s.client);
  const activeCanvas = useAppStore((s) => s.activeCanvas);
  const tree = useAppStore((s) => s.tree);
  const loadCanvas = useAppStore((s) => s.loadCanvas);
  const saveCanvas = useAppStore((s) => s.saveCanvas);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const openPage = useAppStore((s) => s.openPage);
  const followLink = useAppStore((s) => s.followLink);
  const navigate = useAppStore((s) => s.navigate);
  const pushToast = useAppStore((s) => s.pushToast);
  const { usesPill: compact } = useViewport();

  const blankBoard = (): CanvasDocument => ({
    id: 'canvas-main',
    title: t('navCanvas'),
    nodes: [],
    edges: [],
  });

  const [mode, setMode] = useState<BoardMode>('canvas');
  const [mobileToolsOpen, setMobileToolsOpen] = useState(false);
  const [canvasList, setCanvasList] = useState<CanvasSummaryDto[]>([]);
  const [open, setOpen] = useState(() => openBoard(vaultPath, activeCanvas ?? blankBoard()));
  // Read by events, written only by them: two events may come before one render.
  const openRef = useRef(open);
  const draft = open.history.doc;
  /** Whether the file does not have all of it yet. */
  const dirty = useSyncExternalStore(
    watchSessionDrafts,
    () => getCanvasDraft(open.key) !== null,
  );

  const [selectedNodeIds, setSelectedNodeIds] = useState<string[]>([]);
  const [selectedEdgeId, setSelectedEdgeId] = useState<string | null>(null);
  const [editingNodeId, setEditingNodeId] = useState<string | null>(null);
  const [connectFromId, setConnectFromId] = useState<string | null>(null);
  const [snapToGrid, setSnapToGrid] = useState(false);
  const [creatingFileNode, setCreatingFileNode] = useState(false);
  const [creatingLinkNode, setCreatingLinkNode] = useState(false);
  const [linkUrlDraft, setLinkUrlDraft] = useState('https://');
  const [saving, setSaving] = useState(false);
  const [justSaved, setJustSaved] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [spaceHeld, setSpaceHeld] = useState(false);
  const [marquee, setMarquee] = useState<{
    left: number;
    top: number;
    width: number;
    height: number;
  } | null>(null);
  const [exportMenuOpen, setExportMenuOpen] = useState(false);
  const [exportSelectionOnly, setExportSelectionOnly] = useState(false);
  const [hoveredEdgeId, setHoveredEdgeId] = useState<string | null>(null);
  const [filePreviews, setFilePreviews] = useState<Record<string, PageDetail | 'missing'>>({});
  const fetchedFileIdsRef = useRef<Set<string>>(new Set());

  const boardRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<
    | { kind: 'pan'; startX: number; startY: number; origX: number; origY: number }
    | {
        kind: 'marquee';
        startClientX: number;
        startClientY: number;
        additive: boolean;
        baseSelection: string[];
      }
    | {
        kind: 'nodes';
        startX: number;
        startY: number;
        origins: Map<string, { x: number; y: number }>;
        moved: boolean;
      }
    | {
        kind: 'resize';
        nodeId: string;
        startX: number;
        startY: number;
        origW: number;
        origH: number;
        moved: boolean;
      }
    | null
  >(null);
  const newNodeSeqRef = useRef(0);
  const pointerSelectionHandledRef = useRef(false);

  /** What the user does to the board. It is saved a moment later, a card held once it is let go of. */
  const change = useCallback((step: (history: BoardHistory) => BoardHistory) => {
    const before = openRef.current;
    const history = step(before.history);
    if (history === before.history) return;
    openRef.current = { ...before, history };
    setOpen(openRef.current);
    if (history.doc === before.history.doc) return;
    const held = dragRef.current;
    // (One that is only pressed has nothing to wait for: letting go of it changes nothing.)
    const isHeld = (held?.kind === 'nodes' || held?.kind === 'resize') && held.moved;
    boardChanged(before.vaultPath, history.doc, before.history.doc, { isHeld });
  }, []);

  const pushDraft = useCallback(
    (updater: (prev: CanvasDocument) => CanvasDocument) =>
      change((history) => pushStep(history, updater(history.doc))),
    [change],
  );

  const replaceCurrentDraft = useCallback(
    (updater: (prev: CanvasDocument) => CanvasDocument) =>
      change((history) => growStep(history, updater(history.doc))),
    [change],
  );

  const fitDocumentToView = useCallback((doc: CanvasDocument, forceFit = false) => {
    if (doc.nodes.length === 0) {
      setZoom(1);
      setPan({ x: 0, y: 0 });
      return;
    }
    const minX = Math.min(...doc.nodes.map((n) => n.x));
    const minY = Math.min(...doc.nodes.map((n) => n.y));
    const maxX = Math.max(...doc.nodes.map((n) => n.x + n.width));
    const maxY = Math.max(...doc.nodes.map((n) => n.y + n.height));
    const viewW = boardRef.current?.clientWidth || 900;
    const viewH = boardRef.current?.clientHeight || 560;
    const pad = 48;
    const outOfBounds = minX < 0 || minY < 0 || maxX > viewW || maxY > viewH;
    if (!forceFit && !outOfBounds) {
      setZoom(1);
      setPan({ x: 0, y: 0 });
      return;
    }
    const boxW = Math.max(1, maxX - minX);
    const boxH = Math.max(1, maxY - minY);
    const rawScale = Math.min((viewW - pad * 2) / boxW, (viewH - pad * 2) / boxH);
    const nextZoom = Math.min(1, Math.max(MIN_ZOOM, Number(rawScale.toFixed(2))));
    const nextPanX = Math.round((viewW - boxW * nextZoom) / 2 - minX * nextZoom);
    const nextPanY = Math.round((viewH - boxH * nextZoom) / 2 - minY * nextZoom);
    setZoom(nextZoom);
    setPan({ x: nextPanX, y: nextPanY });
  }, []);

  // The board is saved when it is left, and tried again when it is back.
  const boardKey = open.key;
  useEffect(() => {
    fitDocumentToView(openRef.current.history.doc, false);
    if (getCanvasDraft(boardKey)) void saveBoard(boardKey);
    return () => {
      if (getCanvasDraft(boardKey)) void saveBoard(boardKey);
    };
  }, [boardKey, fitDocumentToView]);

  /** The notebook whose first board was opened, or had not to be. */
  const firstOpenedRef = useRef<string | null>(null);
  /** The boards last listed, of this notebook. One that is open and not among them may be new. */
  const listedRef = useRef<{
    vaultPath: string;
    keys: Set<string>;
    asked: number;
    tree: typeof tree;
  } | null>(null);
  /** "Save board" reads the list again; a board that saves itself does not. */
  const [listAsked, setListAsked] = useState(0);
  /** The board whose file has no cards any more, though the screen had some. */
  const [emptiedKey, setEmptiedKey] = useState<string | null>(null);
  const isEmptied = emptiedKey === boardKey && draft.nodes.length === 0;
  useEffect(() => {
    if (emptiedKey === null) return;
    if (!isEmptied) {
      setEmptiedKey(null);
      return;
    }
    const timer = window.setTimeout(() => {
      setEmptiedKey(null);
      firstOpenedRef.current = null;
      setListAsked((count) => count + 1);
    }, EMPTIED_BOARD_WAIT_MS);
    return () => window.clearTimeout(timer);
  }, [emptiedKey, isEmptied]);

  const [composed, setComposed] = useState(0);
  const { isComposing, onCompositionStart, onCompositionEnd } = useComposition(() =>
    setComposed((count) => count + 1),
  );

  // The board the store has: another one, or this one as its file has it now. What is not saved
  // yet stays on the screen, and its save brings both together (`canvasSaves.ts`).
  useEffect(() => {
    const now = openRef.current;
    const isLeft = now.vaultPath !== vaultPath;
    const board = activeCanvas ?? (isLeft ? blankBoard() : null);
    if (!board) return;
    if (canvasDraftKey(vaultPath, board.id) !== now.key) {
      openRef.current = openBoard(vaultPath, board);
      setOpen(openRef.current);
      setSelectedNodeIds([]);
      setSelectedEdgeId(null);
      setEditingNodeId(null);
      dragRef.current = null;
      return;
    }
    // (What is being composed in a card is not cut: the answer waits for the end of it, or of the
    // editing, where nothing else may be told.)
    if (getCanvasDraft(now.key) || isComposing()) return;
    const history = takeFromFile(now.history, board);
    if (history === now.history) return;
    openRef.current = { ...now, history };
    setOpen(openRef.current);
    const there = new Set(history.doc.nodes.map((n) => n.id));
    setSelectedNodeIds((ids) => ids.filter((id) => there.has(id)));
    setEditingNodeId((id) => (id !== null && there.has(id) ? id : null));
    if (now.history.doc.nodes.length === 0) fitDocumentToView(history.doc, false);
    // (Its file may be gone, renamed or deleted elsewhere: the boards are listed as for a first one,
    // but a moment later, as a sync that replaces the file takes it away first.)
    else if (history.doc.nodes.length === 0) setEmptiedKey(now.key);
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- the blank board's title is no reason
  }, [activeCanvas, vaultPath, dirty, composed, isComposing, editingNodeId, fitDocumentToView]);

  const unsavedKeyRef = useRef<string | null>(null);
  useEffect(() => {
    setJustSaved(!dirty && unsavedKeyRef.current === boardKey);
    unsavedKeyRef.current = dirty ? boardKey : null;
  }, [dirty, boardKey]);

  const switchCanvas = useCallback(
    async (canvasId: string) => {
      if (!canvasId) return;
      try {
        await loadCanvas(canvasId);
      } catch (err) {
        pushToast({
          id: `cvs-switch-err-${Date.now()}`,
          message: t('canvasOpenFailedToast', {
            name: boardNameOf(canvasId),
            reason: canvasRefusal(useAppStore.getState().language, err),
          }),
          tone: 'danger',
        });
      }
    },
    [loadCanvas, pushToast, t],
  );

  // A locked app lists no boards. (It opens a notebook with a PIN locked, behind this view.)
  const isLocked = useAppStore((s) => s.lockStatus.locked);

  useEffect(() => {
    // (A notebook left before its first board was open gets it when it is opened again.)
    if (firstOpenedRef.current !== vaultPath) firstOpenedRef.current = null;
    if (!client || isLocked) return;
    const isFirstWanted = firstOpenedRef.current === null;
    const listed = listedRef.current?.vaultPath === vaultPath ? listedRef.current : null;
    // (An empty one that was not saved has no file.)
    const isFile = justSaved || openRef.current.history.doc.nodes.length > 0;
    // (The tree is read again when files changed: another program may have made a board.)
    const isNewest = listed?.asked === listAsked && listed.tree === tree;
    if (!isFirstWanted && listed && isNewest && (listed.keys.has(boardKey) || !isFile)) return;
    let cancelled = false;
    void client
      .call('canvas.list', {})
      .then(async (res) => {
        if (cancelled) return;
        setCanvasList(res.canvases);
        listedRef.current = {
          vaultPath,
          keys: new Set(res.canvases.map((c) => canvasDraftKey(vaultPath, c.id))),
          asked: listAsked,
          tree,
        };
        // The first one is opened where there is none yet, not in the place of a new one.
        if (!isFirstWanted) return;
        const settle = () => {
          if (useAppStore.getState().vaultPath === vaultPath) firstOpenedRef.current = vaultPath;
        };
        if (res.canvases.length === 0) {
          settle();
          return;
        }
        // A board opened explicitly (link, switcher, tab, file tree) is still being read: its
        // answer decides what is shown, never the first listed board.
        const isAnotherAsked = () => {
          const { canvasRequestedId: asked } = useAppStore.getState();
          return asked !== null && canvasDraftKey(vaultPath, asked) !== boardKey;
        };
        if (isAnotherAsked()) {
          settle();
          return;
        }
        // (The one that was open last is shown as it was until it is read, and its file may be gone.)
        await canvasIsRead();
        if (isAnotherAsked()) settle();
        // (Also when the tree changed meanwhile: the boards are listed again, and the first opened.)
        if (cancelled || isAnotherAsked()) return;
        settle();
        const { activeCanvas: current } = useAppStore.getState();
        const matchesListed = Boolean(
          current &&
            listedRef.current?.keys.has(canvasDraftKey(vaultPath, current.id)),
        );
        const isEmptySynthetic =
          !current ||
          (!matchesListed &&
            current.nodes.length === 0 &&
            current.edges.length === 0 &&
            !getCanvasDraft(canvasDraftKey(vaultPath, current.id)));
        const firstTarget = res.canvases[0]!.path || res.canvases[0]!.id;
        if (isEmptySynthetic && firstTarget) void switchCanvas(firstTarget);
      })
      .catch(() => {
        // Ignore transient list fetch errors
      });
    return () => {
      cancelled = true;
    };
  }, [client, isLocked, vaultPath, tree, justSaved, boardKey, listAsked, switchCanvas]);

  const allPages = useMemo(() => {
    const list: Array<{ id: string; title: string }> = [];
    for (const folder of tree?.folders ?? []) {
      for (const page of folder.pages) {
        list.push({ id: page.id, title: page.title });
      }
    }
    return list;
  }, [tree]);

  const pageTitleMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const page of allPages) {
      map.set(page.id, page.title);
    }
    return map;
  }, [allPages]);

  const resolveFileNodePageId = useCallback(
    (node: CanvasNode): string | null => {
      if (node.pageId) {
        if (pageTitleMap.has(node.pageId)) return node.pageId;
        const norm = node.pageId.trim().toLowerCase();
        const base = norm.replace(/^.*\//, '').replace(/\.md$/i, '');
        const matched = allPages.find(
          (p) =>
            p.id.toLowerCase() === norm ||
            p.id.toLowerCase().endsWith(`/${norm}`) ||
            p.title.trim().toLowerCase() === base,
        );
        return matched?.id ?? node.pageId;
      }
      if (node.kind !== 'file') return null;
      const target = node.text.replace(/\.md$/i, '').trim().toLowerCase();
      if (!target) return null;
      const byTitle = allPages.find(
        (p) =>
          p.id.toLowerCase() === node.text.trim().toLowerCase() ||
          p.title.trim().toLowerCase() === target,
      );
      return byTitle?.id ?? null;
    },
    [allPages, pageTitleMap],
  );

  const fileNodePageIds = useMemo(() => {
    const ids = new Set<string>();
    for (const node of draft.nodes) {
      if (node.portal) continue;
      if (node.kind === 'file' || node.pageId) {
        const pid = resolveFileNodePageId(node);
        if (pid && !/\.canvas$/i.test(pid)) ids.add(pid);
      }
    }
    return Array.from(ids).sort();
  }, [draft.nodes, resolveFileNodePageId]);

  const fileNodePageIdsKey = fileNodePageIds.join('\u0000');

  const openNoteIds = Object.entries(filePreviews).flatMap(([pageId, page]) =>
    page !== 'missing' && isOpenEncryptedPage(page) ? [pageId] : [],
  );
  useEncryptedTextOnScreen(openNoteIds);
  // Encrypted notes were locked: a card's text of one goes at once, and is read again as locked.
  const encryptionLockRevision = useAppStore((s) => s.encryptionLockRevision);
  const openNoteIdsRef = useRef(openNoteIds);
  openNoteIdsRef.current = openNoteIds;
  useEffect(() => {
    const locked = new Set(openNoteIdsRef.current);
    if (locked.size === 0) return;
    for (const pageId of locked) fetchedFileIdsRef.current.delete(pageId);
    setFilePreviews((prev) =>
      Object.fromEntries(Object.entries(prev).filter(([pageId]) => !locked.has(pageId))),
    );
  }, [encryptionLockRevision]);

  useEffect(() => {
    if (!client || fileNodePageIds.length === 0) return;
    let cancelled = false;
    const reading = new Set<string>();
    const fetched = fetchedFileIdsRef.current;
    for (const pageId of fileNodePageIds) {
      if (fetched.has(pageId)) continue;
      fetched.add(pageId);
      reading.add(pageId);
      void client
        .call('page.read', { pageId })
        .finally(() => reading.delete(pageId))
        .then((detail) => {
          if (cancelled) return;
          if (detail && typeof detail.id === 'string') {
            setFilePreviews((prev) => ({ ...prev, [pageId]: detail }));
          } else {
            setFilePreviews((prev) => ({ ...prev, [pageId]: 'missing' }));
          }
        })
        .catch(() => {
          if (!cancelled) {
            setFilePreviews((prev) => ({ ...prev, [pageId]: 'missing' }));
          }
        });
    }
    return () => {
      cancelled = true;
      // What is still being read is dropped, so the next run reads it again.
      for (const pageId of reading) fetched.delete(pageId);
    };
  }, [client, fileNodePageIdsKey, fileNodePageIds, encryptionLockRevision]);

  const selectedNodeId = selectedNodeIds.length === 1 ? selectedNodeIds[0]! : null;
  const selectedNode = useMemo(
    () => (selectedNodeId ? draft.nodes.find((n) => n.id === selectedNodeId) ?? null : null),
    [draft.nodes, selectedNodeId],
  );
  const selectedNodes = useMemo(() => {
    const idSet = new Set(selectedNodeIds);
    return draft.nodes.filter((n) => idSet.has(n.id));
  }, [draft.nodes, selectedNodeIds]);
  const selectedEdge = useMemo(
    () => draft.edges.find((e) => e.id === selectedEdgeId) ?? null,
    [draft.edges, selectedEdgeId],
  );

  const selectionBounds = useMemo(() => {
    if (selectedNodes.length < 2) return null;
    const minX = Math.min(...selectedNodes.map((n) => n.x));
    const minY = Math.min(...selectedNodes.map((n) => n.y));
    const maxX = Math.max(...selectedNodes.map((n) => n.x + n.width));
    const maxY = Math.max(...selectedNodes.map((n) => n.y + n.height));
    return {
      x: minX - 8,
      y: minY - 8,
      width: maxX - minX + 16,
      height: maxY - minY + 16,
    };
  }, [selectedNodes]);

  const snap = (v: number) => (snapToGrid ? Math.round(v / GRID_STEP) * GRID_STEP : Math.round(v));

  const canUndo = open.history.past.length > 0;
  const canRedo = open.history.future.length > 0;

  const handleUndo = useCallback(() => change(undoStep), [change]);
  const handleRedo = useCallback(() => change(redoStep), [change]);

  const appendNode = (node: CanvasNode) => {
    pushDraft((prev) => ({ ...prev, nodes: [...prev.nodes, node] }));
    setSelectedNodeIds([node.id]);
    setSelectedEdgeId(null);
  };

  const handleAddCard = () => {
    newNodeSeqRef.current += 1;
    const idx = draft.nodes.length + newNodeSeqRef.current;
    appendNode({
      id: `cn-new-${Date.now()}-${newNodeSeqRef.current}`,
      kind: 'text',
      x: snap(90 + (idx % 4) * 56),
      y: snap(90 + (idx % 3) * 48),
      width: 220,
      height: 104,
      text: t('canvasNewCardText'),
      color: 'default',
    });
  };

  const handleAddGroup = () => {
    newNodeSeqRef.current += 1;
    appendNode({
      id: `cn-grp-${Date.now()}-${newNodeSeqRef.current}`,
      kind: 'group',
      x: snap(60 + (draft.nodes.length % 3) * 40),
      y: snap(60 + (draft.nodes.length % 3) * 40),
      width: 420,
      height: 280,
      text: t('canvasGroupDefaultLabel'),
      label: t('canvasGroupDefaultLabel'),
      color: '5',
    });
  };

  const handleAddFileNode = (pageId: string) => {
    newNodeSeqRef.current += 1;
    const title = pageTitleMap.get(pageId) ?? pageId;
    appendNode({
      id: `cn-file-${Date.now()}-${newNodeSeqRef.current}`,
      kind: 'file',
      x: snap(120 + (draft.nodes.length % 4) * 48),
      y: snap(110 + (draft.nodes.length % 3) * 48),
      width: 240,
      height: 120,
      text: title,
      pageId,
      color: '5',
    });
    setCreatingFileNode(false);
  };

  const handleAddLinkNode = () => {
    const clean = linkUrlDraft.trim();
    if (!clean) return;
    newNodeSeqRef.current += 1;
    appendNode({
      id: `cn-link-${Date.now()}-${newNodeSeqRef.current}`,
      kind: 'link',
      x: snap(140 + (draft.nodes.length % 4) * 48),
      y: snap(120 + (draft.nodes.length % 3) * 48),
      width: 260,
      height: 110,
      text: clean,
      url: clean,
      color: '4',
    });
    setLinkUrlDraft('https://');
    setCreatingLinkNode(false);
  };

  const handleConnectNode = (targetId: string) => {
    if (!connectFromId || connectFromId === targetId) {
      setConnectFromId(null);
      return;
    }
    const fromNode = draft.nodes.find((n) => n.id === connectFromId);
    const toNode = draft.nodes.find((n) => n.id === targetId);
    const sides =
      fromNode && toNode
        ? pickAutoSides(fromNode, toNode)
        : ({ fromSide: 'right', toSide: 'left' } as const);
    const newEdge: CanvasEdge = {
      id: `ce-${Date.now()}`,
      fromNode: connectFromId,
      toNode: targetId,
      fromSide: sides.fromSide,
      toSide: sides.toSide,
      toEnd: 'arrow',
    };
    pushDraft((prev) => ({ ...prev, edges: [...prev.edges, newEdge] }));
    setSelectedEdgeId(newEdge.id);
    setSelectedNodeIds([]);
    setConnectFromId(null);
  };

  const handleDeleteSelected = () => {
    if (selectedNodeIds.length > 0) {
      const idSet = new Set(selectedNodeIds);
      const count = selectedNodeIds.length;
      pushDraft((prev) => ({
        ...prev,
        nodes: prev.nodes.filter((n) => !idSet.has(n.id)),
        edges: prev.edges.filter((e) => !idSet.has(e.fromNode) && !idSet.has(e.toNode)),
        ...(prev.interdimensionalEdges
          ? {
              interdimensionalEdges: prev.interdimensionalEdges.filter(
                (e) =>
                  !idSet.has(e.fromNode) &&
                  !idSet.has(e.toNode) &&
                  (!e.fromPortalNodeId || !idSet.has(e.fromPortalNodeId)) &&
                  (!e.toPortalNodeId || !idSet.has(e.toPortalNodeId)),
              ),
            }
          : undefined),
      }));
      setSelectedNodeIds([]);
      setEditingNodeId(null);
      if (count >= 2) {
        pushToast({
          id: `cvs-del-${Date.now()}`,
          message: t('canvasSelectionDeletedToast', { count }),
          tone: 'neutral',
        });
      }
    } else if (selectedEdgeId) {
      pushDraft((prev) => ({
        ...prev,
        edges: prev.edges.filter((e) => e.id !== selectedEdgeId),
      }));
      setSelectedEdgeId(null);
    }
  };

  const handleAlignSelected = (align: CanvasAlign) => {
    if (selectedNodes.length < 2) return;
    const idSet = new Set(selectedNodeIds);
    const minX = Math.min(...selectedNodes.map((n) => n.x));
    const maxX = Math.max(...selectedNodes.map((n) => n.x + n.width));
    const centerX = (minX + maxX) / 2;
    const minY = Math.min(...selectedNodes.map((n) => n.y));
    const maxY = Math.max(...selectedNodes.map((n) => n.y + n.height));
    const centerY = (minY + maxY) / 2;

    pushDraft((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => {
        if (!idSet.has(n.id)) return n;
        switch (align) {
          case 'left':
            return { ...n, x: minX };
          case 'center-h':
            return { ...n, x: Math.round(centerX - n.width / 2) };
          case 'right':
            return { ...n, x: Math.round(maxX - n.width) };
          case 'top':
            return { ...n, y: minY };
          case 'middle-v':
            return { ...n, y: Math.round(centerY - n.height / 2) };
          case 'bottom':
            return { ...n, y: Math.round(maxY - n.height) };
        }
      }),
    }));
  };

  const handleDistributeSelected = (axis: CanvasDistribute) => {
    if (selectedNodes.length < 3) return;
    const sorted = [...selectedNodes].sort((a, b) =>
      axis === 'horizontal' ? a.x - b.x : a.y - b.y,
    );
    const first = sorted[0]!;
    const last = sorted[sorted.length - 1]!;
    const totalSpan =
      axis === 'horizontal'
        ? last.x + last.width - first.x
        : last.y + last.height - first.y;
    const occupied = sorted.reduce(
      (sum, n) => sum + (axis === 'horizontal' ? n.width : n.height),
      0,
    );
    const gap = (totalSpan - occupied) / (sorted.length - 1);
    const posMap = new Map<string, number>();
    let cursor = axis === 'horizontal' ? first.x : first.y;
    for (const n of sorted) {
      posMap.set(n.id, Math.round(cursor));
      cursor += (axis === 'horizontal' ? n.width : n.height) + gap;
    }

    pushDraft((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => {
        const nextPos = posMap.get(n.id);
        if (nextPos === undefined) return n;
        return axis === 'horizontal' ? { ...n, x: nextPos } : { ...n, y: nextPos };
      }),
    }));
  };

  const handleBatchColor = (color: string) => {
    if (selectedNodeIds.length === 0) return;
    const idSet = new Set(selectedNodeIds);
    pushDraft((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => (idSet.has(n.id) ? { ...n, color } : n)),
    }));
  };

  const handleDuplicateSelected = () => {
    if (selectedNodes.length === 0) return;
    const idMap = new Map<string, string>();
    const clones: CanvasNode[] = selectedNodes.map((n, i) => {
      newNodeSeqRef.current += 1;
      const newId = `cn-dup-${Date.now()}-${newNodeSeqRef.current}-${i}`;
      idMap.set(n.id, newId);
      return { ...n, id: newId, x: n.x + 24, y: n.y + 24 };
    });
    const clonedEdges: CanvasEdge[] = draft.edges
      .filter((e) => idMap.has(e.fromNode) && idMap.has(e.toNode))
      .map((e, i) => ({
        ...e,
        id: `ce-dup-${Date.now()}-${i}`,
        fromNode: idMap.get(e.fromNode)!,
        toNode: idMap.get(e.toNode)!,
      }));
    pushDraft((prev) => ({
      ...prev,
      nodes: [...prev.nodes, ...clones],
      edges: [...prev.edges, ...clonedEdges],
    }));
    setSelectedNodeIds(clones.map((c) => c.id));
  };

  const handleUpdateNodeText = (nodeId: string, text: string) => {
    replaceCurrentDraft((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => {
        if (n.id !== nodeId) return n;
        if (n.kind === 'group') return { ...n, text, label: text };
        if (n.kind === 'link') return { ...n, text, url: text };
        return { ...n, text };
      }),
    }));
  };

  const startTextEdit = (nodeId: string) => {
    change(beginStep);
    setSelectedNodeIds([nodeId]);
    setEditingNodeId(nodeId);
  };

  const commitTextEditHistory = () => {
    change(endStep);
    setEditingNodeId(null);
  };

  const handleUpdateNodeColor = (nodeId: string, color: string) => {
    pushDraft((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => (n.id === nodeId ? { ...n, color } : n)),
    }));
  };

  const withEdge = (edgeId: string, patch: Partial<CanvasEdge>) => (prev: CanvasDocument) => ({
    ...prev,
    edges: prev.edges.map((e) => (e.id === edgeId ? { ...e, ...patch } : e)),
  });

  const handleNewCanvas = async () => {
    if (!client) return;
    const id = `canvas-${Date.now()}.canvas`;
    const fresh: CanvasDocument = {
      id,
      title: `Canvas ${canvasList.length + 1}`,
      nodes: [],
      edges: [],
    };
    try {
      await saveCanvas(fresh, { vaultPath });
      await loadCanvas(id);
      const listRes = await client.call('canvas.list', {});
      setCanvasList(listRes.canvases);
    } catch (err) {
      pushToast({
        id: `cvs-new-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleSave = async () => {
    const { vaultPath: notebook, key, history } = openRef.current;
    setSaving(true);
    // (Also a board that is not changed: a new one has no file yet.)
    if (!getCanvasDraft(key)) boardChanged(notebook, history.doc, history.doc);
    await saveBoard(key, { isAsked: true });
    setSaving(false);
    if (getCanvasDraft(key)) return;
    setListAsked((count) => count + 1);
    if (openRef.current.key === key) setJustSaved(true);
  };

  const buildCanvasSvgString = (selectionOnly: boolean): { svg: string; width: number; height: number } | null => {
    const idSet = new Set(selectedNodeIds);
    const exportNodes =
      selectionOnly && selectedNodeIds.length > 0
        ? draft.nodes.filter((n) => idSet.has(n.id))
        : draft.nodes;
    if (exportNodes.length === 0) return null;
    const exportIdSet = new Set(exportNodes.map((n) => n.id));
    const exportEdges = draft.edges.filter(
      (e) => exportIdSet.has(e.fromNode) && exportIdSet.has(e.toNode),
    );
    const minX = Math.min(...exportNodes.map((n) => n.x)) - 24;
    const minY = Math.min(...exportNodes.map((n) => n.y)) - 24;
    const maxX = Math.max(...exportNodes.map((n) => n.x + n.width)) + 24;
    const maxY = Math.max(...exportNodes.map((n) => n.y + n.height)) + 24;
    const w = Math.max(320, Math.round(maxX - minX));
    const h = Math.max(240, Math.round(maxY - minY));
    const bgColor = resolveTokenColorForSvg('var(--brulion-bg)');
    const cardBg = resolveTokenColorForSvg('var(--brulion-bg-elevated)');
    const fgColor = resolveTokenColorForSvg('var(--brulion-fg)');
    const strokeColor = resolveTokenColorForSvg('var(--brulion-border-control)');

    const esc = (s: string) =>
      s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
    const edgeSvg = exportEdges
      .map((e) => {
        const f = exportNodes.find((n) => n.id === e.fromNode);
        const to = exportNodes.find((n) => n.id === e.toNode);
        if (!f || !to) return '';
        const geom = computeEdgeBezier(f, to, e, minX, minY);
        const rawColor = resolveCanvasEdgeColor(e.color);
        const edgeStroke = rawColor.startsWith('var(')
          ? resolveTokenColorForSvg(rawColor)
          : rawColor;
        const parts = [
          `<path d="${geom.pathD}" fill="none" stroke="${edgeStroke}" stroke-width="2" stroke-linecap="round" />`,
        ];
        if (geom.toArrowPoints) {
          parts.push(`<polygon points="${geom.toArrowPoints}" fill="${edgeStroke}" />`);
        }
        if (geom.fromArrowPoints) {
          parts.push(`<polygon points="${geom.fromArrowPoints}" fill="${edgeStroke}" />`);
        }
        return parts.join('\n');
      })
      .join('\n');
    const nodeSvg = exportNodes
      .map(
        (n) =>
          `<rect x="${n.x - minX}" y="${n.y - minY}" width="${n.width}" height="${n.height}" rx="8" fill="${cardBg}" stroke="${strokeColor}" stroke-width="1.5" />\n<text x="${n.x - minX + 12}" y="${n.y - minY + 24}" fill="${fgColor}" font-size="14" font-family="sans-serif">${esc(n.text.slice(0, 80))}</text>`,
      )
      .join('\n');
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">\n<rect width="${w}" height="${h}" fill="${bgColor}" />\n${edgeSvg}\n${nodeSvg}\n</svg>`;
    return { svg, width: w, height: h };
  };

  const handleExport = (format: 'svg' | 'png') => {
    const built = buildCanvasSvgString(exportSelectionOnly);
    setExportMenuOpen(false);
    if (!built) return;
    const baseName = draft.title || 'canvas';

    if (format === 'svg') {
      const blob = new Blob([built.svg], { type: 'image/svg+xml;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `${baseName}.svg`;
      a.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      pushToast({
        id: `cvs-exp-${Date.now()}`,
        message: t('canvasExportedToast', { path: `${baseName}.svg` }),
        tone: 'success',
      });
      return;
    }

    // Export PNG via offscreen HTMLCanvasElement
    const canvas = document.createElement('canvas');
    canvas.width = built.width * 2;
    canvas.height = built.height * 2;
    let ctx: CanvasRenderingContext2D | null = null;
    try {
      ctx = canvas.getContext('2d');
    } catch {
      ctx = null;
    }
    const triggerPngDownload = (href: string) => {
      const a = document.createElement('a');
      a.href = href;
      a.download = `${baseName}.png`;
      a.click();
      pushToast({
        id: `cvs-exp-${Date.now()}`,
        message: t('canvasExportedToast', { path: `${baseName}.png` }),
        tone: 'success',
      });
    };

    if (!ctx) {
      pushToast({
        id: `cvs-exp-fail-${Date.now()}`,
        message: t('canvasExportFailed', { error: 'Canvas 2D unavailable' }),
        tone: 'danger',
      });
      return;
    }

    const svgBlob = new Blob([built.svg], { type: 'image/svg+xml;charset=utf-8' });
    const svgUrl = URL.createObjectURL(svgBlob);
    const img = new Image();
    img.onload = () => {
      ctx!.scale(2, 2);
      ctx!.drawImage(img, 0, 0, built.width, built.height);
      window.setTimeout(() => URL.revokeObjectURL(svgUrl), 1000);
      triggerPngDownload(canvas.toDataURL('image/png'));
    };
    img.onerror = () => {
      URL.revokeObjectURL(svgUrl);
      pushToast({
        id: `cvs-exp-fail-${Date.now()}`,
        message: t('canvasExportFailed', { error: 'SVG rasterization failed' }),
        tone: 'danger',
      });
    };
    img.src = svgUrl;
  };

  const handleZoomIn = () => setZoom((z) => Math.min(MAX_ZOOM, Number((z + 0.15).toFixed(2))));
  const handleZoomOut = () => setZoom((z) => Math.max(MIN_ZOOM, Number((z - 0.15).toFixed(2))));
  const handleZoomFit = () => {
    fitDocumentToView(draft, false);
  };

  const handleBoardPointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    setSelectedEdgeId(null);
    commitTextEditHistory();
    setConnectFromId(null);
    const startX = Number.isFinite(event.clientX) ? event.clientX : 0;
    const startY = Number.isFinite(event.clientY) ? event.clientY : 0;

    if (spaceHeld || event.button === 1 || event.pointerType === 'touch') {
      if (!event.shiftKey) setSelectedNodeIds([]);
      dragRef.current = {
        kind: 'pan',
        startX,
        startY,
        origX: pan.x,
        origY: pan.y,
      };
      return;
    }

    // Marquee selection drag on empty canvas
    const baseSelection = event.shiftKey ? selectedNodeIds : [];
    if (!event.shiftKey) setSelectedNodeIds([]);
    dragRef.current = {
      kind: 'marquee',
      startClientX: startX,
      startClientY: startY,
      additive: event.shiftKey,
      baseSelection,
    };
    const boardRect = boardRef.current?.getBoundingClientRect();
    const relX = startX - (boardRect?.left ?? 0);
    const relY = startY - (boardRect?.top ?? 0);
    setMarquee({ left: relX, top: relY, width: 0, height: 0 });
  };

  const handleNodePointerDown = (
    event: React.PointerEvent<HTMLDivElement>,
    node: CanvasNode,
  ) => {
    const target = event.target instanceof HTMLElement ? event.target : null;
    if (target?.closest('textarea, button, .canvas-node__resize')) {
      return;
    }
    event.stopPropagation();
    pointerSelectionHandledRef.current = true;
    if (connectFromId && connectFromId !== node.id) {
      handleConnectNode(node.id);
      return;
    }

    let nextSelected: string[];
    if (event.shiftKey || event.ctrlKey || event.metaKey) {
      nextSelected = selectedNodeIds.includes(node.id)
        ? selectedNodeIds.filter((id) => id !== node.id)
        : [...selectedNodeIds, node.id];
    } else if (selectedNodeIds.includes(node.id) && selectedNodeIds.length > 1) {
      nextSelected = selectedNodeIds;
    } else {
      nextSelected = [node.id];
    }
    setSelectedNodeIds(nextSelected);
    setSelectedEdgeId(null);

    const origins = new Map<string, { x: number; y: number }>();
    for (const n of draft.nodes) {
      if (nextSelected.includes(n.id)) origins.set(n.id, { x: n.x, y: n.y });
    }
    dragRef.current = {
      kind: 'nodes',
      startX: Number.isFinite(event.clientX) ? event.clientX : 0,
      startY: Number.isFinite(event.clientY) ? event.clientY : 0,
      origins,
      moved: false,
    };
  };

  const handleResizePointerDown = (
    event: React.PointerEvent<HTMLDivElement>,
    node: CanvasNode,
  ) => {
    event.stopPropagation();
    setSelectedNodeIds([node.id]);
    dragRef.current = {
      kind: 'resize',
      nodeId: node.id,
      startX: Number.isFinite(event.clientX) ? event.clientX : 0,
      startY: Number.isFinite(event.clientY) ? event.clientY : 0,
      origW: node.width,
      origH: node.height,
      moved: false,
    };
  };

  const handleBoardPointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    const active = dragRef.current;
    if (!active) return;

    if (active.kind === 'marquee') {
      const clientX = Number.isFinite(event.clientX) ? event.clientX : active.startClientX;
      const clientY = Number.isFinite(event.clientY) ? event.clientY : active.startClientY;
      const boardRect = boardRef.current?.getBoundingClientRect();
      const ox = boardRect?.left ?? 0;
      const oy = boardRect?.top ?? 0;
      const left = Math.min(active.startClientX, clientX) - ox;
      const top = Math.min(active.startClientY, clientY) - oy;
      const width = Math.abs(clientX - active.startClientX);
      const height = Math.abs(clientY - active.startClientY);
      setMarquee({ left, top, width, height });

      // Intersect marquee (in stage coords) with cards
      const sx1 = (left - pan.x) / zoom;
      const sy1 = (top - pan.y) / zoom;
      const sx2 = (left + width - pan.x) / zoom;
      const sy2 = (top + height - pan.y) / zoom;
      const hits = draft.nodes
        .filter((n) => n.x < sx2 && n.x + n.width > sx1 && n.y < sy2 && n.y + n.height > sy1)
        .map((n) => n.id);
      setSelectedNodeIds(Array.from(new Set([...active.baseSelection, ...hits])));
      return;
    }

    const clientX = Number.isFinite(event.clientX) ? event.clientX : active.startX;
    const clientY = Number.isFinite(event.clientY) ? event.clientY : active.startY;
    if (active.kind === 'pan') {
      setPan({
        x: Math.round(active.origX + (clientX - active.startX)),
        y: Math.round(active.origY + (clientY - active.startY)),
      });
    } else if (active.kind === 'resize') {
      const dw = Math.round((clientX - active.startX) / zoom);
      const dh = Math.round((clientY - active.startY) / zoom);
      if (!active.moved && dw === 0 && dh === 0) return;
      if (!active.moved) change(beginStep);
      active.moved = true;
      replaceCurrentDraft((prev) => ({
        ...prev,
        nodes: prev.nodes.map((n) =>
          n.id === active.nodeId
            ? {
                ...n,
                width: Math.max(120, snap(active.origW + dw)),
                height: Math.max(64, snap(active.origH + dh)),
              }
            : n,
        ),
      }));
    } else {
      const dx = Math.round((clientX - active.startX) / zoom);
      const dy = Math.round((clientY - active.startY) / zoom);
      if (!active.moved && dx === 0 && dy === 0) return;
      if (!active.moved) change(beginStep);
      active.moved = true;
      replaceCurrentDraft((prev) => ({
        ...prev,
        nodes: prev.nodes.map((n) => {
          const orig = active.origins.get(n.id);
          if (!orig) return n;
          return {
            ...n,
            x: snap(orig.x + dx),
            y: snap(orig.y + dy),
          };
        }),
      }));
    }
  };

  const handleBoardPointerUp = () => {
    const active = dragRef.current;
    dragRef.current = null;
    setMarquee(null);
    if (active && (active.kind === 'nodes' || active.kind === 'resize') && active.moved) {
      change(endStep);
      const { vaultPath: notebook, history } = openRef.current;
      boardChanged(notebook, history.doc, history.doc);
    }
    window.setTimeout(() => {
      pointerSelectionHandledRef.current = false;
    }, 0);
  };

  const handleBoardKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (editingNodeId) return;
    const target = e.target as HTMLElement | null;
    if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA')) return;

    if (e.code === 'Space') {
      setSpaceHeld(true);
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z') {
      e.preventDefault();
      if (e.shiftKey) handleRedo();
      else handleUndo();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'y') {
      e.preventDefault();
      handleRedo();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      setSelectedNodeIds(draft.nodes.map((n) => n.id));
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'd') {
      e.preventDefault();
      handleDuplicateSelected();
      return;
    }
    if (e.key === 'Escape') {
      setSelectedNodeIds([]);
      setSelectedEdgeId(null);
      setExportMenuOpen(false);
      return;
    }
    if (e.key === 'Delete' || e.key === 'Backspace') {
      if (selectedNodeIds.length > 0 || selectedEdgeId) {
        e.preventDefault();
        handleDeleteSelected();
      }
      return;
    }
    if (selectedNodeIds.length > 0 && ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(e.key)) {
      e.preventDefault();
      const step = snapToGrid ? GRID_STEP : e.shiftKey ? 10 : 1;
      const dx = e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0;
      const dy = e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0;
      const idSet = new Set(selectedNodeIds);
      pushDraft((prev) => ({
        ...prev,
        nodes: prev.nodes.map((n) =>
          idSet.has(n.id) ? { ...n, x: n.x + dx, y: n.y + dy } : n,
        ),
      }));
      return;
    }
    if (e.altKey && selectedNodes.length >= 2) {
      const k = e.key.toLowerCase();
      if (e.shiftKey && k === 'h') {
        e.preventDefault();
        handleDistributeSelected('horizontal');
      } else if (e.shiftKey && k === 'v') {
        e.preventDefault();
        handleDistributeSelected('vertical');
      } else if (k === 'a') {
        e.preventDefault();
        handleAlignSelected('left');
      } else if (k === 'd') {
        e.preventDefault();
        handleAlignSelected('right');
      } else if (k === 'w') {
        e.preventDefault();
        handleAlignSelected('top');
      } else if (k === 's') {
        e.preventDefault();
        handleAlignSelected('bottom');
      } else if (k === 'h') {
        e.preventDefault();
        handleAlignSelected('center-h');
      } else if (k === 'v') {
        e.preventDefault();
        handleAlignSelected('middle-v');
      }
    }
  };

  const nodeMap = useMemo(() => {
    const map = new Map<string, CanvasNode>();
    for (const node of draft.nodes) {
      map.set(node.id, node);
    }
    return map;
  }, [draft.nodes]);

  // Split group frames (rendered behind edges) and foreground cards (rendered above edges)
  const groupNodes = useMemo(
    () => draft.nodes.filter((n) => n.kind === 'group'),
    [draft.nodes],
  );
  const cardNodes = useMemo(
    () => draft.nodes.filter((n) => n.kind !== 'group'),
    [draft.nodes],
  );

  const computedEdges = useMemo(
    () =>
      draft.edges
        .map((edge) => {
          const from = nodeMap.get(edge.fromNode);
          const to = nodeMap.get(edge.toNode);
          if (!from || !to) return null;
          return {
            edge,
            geom: computeEdgeBezier(from, to, edge),
            color: resolveCanvasEdgeColor(edge.color),
          };
        })
        .filter((item): item is NonNullable<typeof item> => item !== null),
    [draft.edges, nodeMap],
  );

  const computedInterdimensionalEdges = useMemo(
    () =>
      (draft.interdimensionalEdges ?? [])
        .map((edge) => {
          const fromRect = edge.fromPortalNodeId
            ? (() => {
                const portalNode = nodeMap.get(edge.fromPortalNodeId);
                return portalNode
                  ? projectPortalInnerNodeRect(portalNode, edge.fromInnerNodeId)
                  : null;
              })()
            : nodeMap.get(edge.fromNode) ?? null;
          const toRect = edge.toPortalNodeId
            ? (() => {
                const portalNode = nodeMap.get(edge.toPortalNodeId);
                return portalNode
                  ? projectPortalInnerNodeRect(portalNode, edge.toInnerNodeId)
                  : null;
              })()
            : nodeMap.get(edge.toNode) ?? null;
          if (!fromRect || !toRect) return null;
          return {
            edge,
            geom: computeEdgeBezier(fromRect, toRect, edge),
            color: resolveCanvasColor(edge.color) ?? 'var(--brulion-agent)',
          };
        })
        .filter((item): item is NonNullable<typeof item> => item !== null),
    [draft.interdimensionalEdges, nodeMap],
  );

  const totalEdgeCount = draft.edges.length + computedInterdimensionalEdges.length;

  const resolvedCanvasTitle =
    !draft.title || draft.title.trim() === '' || draft.title === 'canvas-main'
      ? t('navCanvas')
      : draft.title;

  return (
    <div className="view-container view-container--wide canvas-view" data-testid="canvas-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{mode === 'canvas' ? resolvedCanvasTitle : t('canvasModeSketch')}</h1>
          <p className="view-subtitle">{t('canvasSubtitle')}</p>
        </div>

        <div className="canvas-header-controls">
          {canvasList.length > 0 && mode === 'canvas' ? (
            <select
              className="bases-select"
              aria-label={t('canvasSelectAria')}
              value={
                canvasList.find((c) => canvasDraftKey(open.vaultPath, c.id) === open.key)?.id ??
                draft.id
              }
              onChange={(e) => void switchCanvas(e.target.value)}
            >
              {canvasList.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.title}
                </option>
              ))}
            </select>
          ) : null}
          <span className="voice-meta view-count-summary">
            {tp('canvasStatsCards', draft.nodes.length)}
            {' · '}
            {tp('canvasStatsLinks', totalEdgeCount)}
          </span>
          <SegmentedControl<BoardMode>
            ariaLabel={t('navCanvas')}
            value={mode}
            onChange={setMode}
            options={[
              { value: 'canvas', label: t('canvasModeBoard') },
              { value: 'sketch', label: t('canvasModeSketch') },
            ]}
          />
        </div>
      </header>

      {mode === 'sketch' ? (
        <DrawingBoard />
      ) : (
        <>
          <div className="canvas-toolbar">
            <div className="canvas-toolbar__group">
              <Button variant="primary" size="sm" icon={<Plus size={14} />} onClick={handleAddCard}>
                {t('canvasAddCard')}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                icon={<FileText size={14} />}
                onClick={() => {
                  setCreatingFileNode((v) => !v);
                  setCreatingLinkNode(false);
                }}
              >
                {t('canvasAddFile')}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                icon={<Globe size={14} />}
                onClick={() => {
                  setCreatingLinkNode((v) => !v);
                  setCreatingFileNode(false);
                }}
              >
                {t('canvasAddLink')}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                icon={<FolderKanban size={14} />}
                onClick={handleAddGroup}
              >
                {t('canvasAddGroup')}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                loading={saving}
                icon={justSaved && !dirty ? <Check size={14} /> : <Save size={14} />}
                onClick={() => void handleSave()}
              >
                {t('canvasSave')}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => void handleNewCanvas()}
              >
                {t('canvasNewBoard')}
              </Button>
              {compact ? (
                <Button
                  type="button"
                  variant={mobileToolsOpen ? 'primary' : 'secondary'}
                  size="sm"
                  data-testid="canvas-mobile-tools-toggle"
                  aria-expanded={mobileToolsOpen}
                  icon={<SlidersHorizontal size={14} />}
                  onClick={() => setMobileToolsOpen((prev) => !prev)}
                >
                  {t('canvasToolsToggle')}
                </Button>
              ) : null}
              {dirty ? (
                <Chip kind="reminder">{t('canvasUnsaved')}</Chip>
              ) : justSaved ? (
                <Chip kind="done">
                  <span data-testid="canvas-saved-indicator">{t('canvasSaved')}</span>
                </Chip>
              ) : null}
            </div>

            {selectedNode ? (
              <div className="canvas-toolbar__group">
                <Button
                  variant={connectFromId === selectedNode.id ? 'primary' : 'secondary'}
                  size="sm"
                  icon={<Link2 size={14} />}
                  onClick={() =>
                    setConnectFromId((prev) => (prev === selectedNode.id ? null : selectedNode.id))
                  }
                >
                  {connectFromId === selectedNode.id ? t('canvasConnectPickTarget') : t('canvasConnectEdge')}
                </Button>
                <div className="drawing-swatches" role="group" aria-label={t('canvasCardColorAria')}>
                  {NODE_COLORS.map((swatch) => {
                    const active = nodeColorClass(selectedNode.color) === swatch.visual;
                    return (
                      <button
                        key={swatch.code}
                        type="button"
                        className={`canvas-color-dot canvas-color-dot--${swatch.visual} ${
                          active ? 'canvas-color-dot--active' : ''
                        }`.trim()}
                        aria-label={swatch.label}
                        aria-pressed={active}
                        onClick={() => handleUpdateNodeColor(selectedNode.id, swatch.code)}
                      />
                    );
                  })}
                </div>
                <Button
                  variant="danger"
                  size="sm"
                  icon={<Trash2 size={14} />}
                  onClick={handleDeleteSelected}
                >
                  {t('canvasDeleteCard')}
                </Button>
              </div>
            ) : selectedEdge ? (
              <div className="canvas-toolbar__group">
                <input
                  type="text"
                  className="bases-input"
                  placeholder={t('canvasEdgeLabelPlaceholder')}
                  value={selectedEdge.label ?? ''}
                  // (What is typed until the field is left is one step to undo.)
                  onFocus={() => change(beginStep)}
                  onBlur={() => change(endStep)}
                  onChange={(e) =>
                    replaceCurrentDraft(withEdge(selectedEdge.id, { label: e.target.value }))
                  }
                />
                <div className="drawing-swatches" role="group" aria-label={t('canvasCardColorAria')}>
                  {NODE_COLORS.map((swatch) => {
                    const active = nodeColorClass(selectedEdge.color) === swatch.visual;
                    return (
                      <button
                        key={swatch.code}
                        type="button"
                        className={`canvas-color-dot canvas-color-dot--${swatch.visual} ${
                          active ? 'canvas-color-dot--active' : ''
                        }`.trim()}
                        aria-label={swatch.label}
                        aria-pressed={active}
                        onClick={() =>
                          pushDraft(
                            withEdge(selectedEdge.id, {
                              color: swatch.code === 'default' ? undefined : swatch.code,
                            }),
                          )
                        }
                      />
                    );
                  })}
                </div>
                <Button
                  variant="danger"
                  size="sm"
                  icon={<Trash2 size={14} />}
                  onClick={handleDeleteSelected}
                >
                  {t('delete')}
                </Button>
              </div>
            ) : null}

            {!compact || mobileToolsOpen ? (
              <div className="canvas-toolbar__group">
                <Button
                  variant="icon"
                  aria-label={t('editorUndo')}
                  title={`${t('editorUndo')} (Ctrl+Z)`}
                  disabled={!canUndo}
                  icon={<Undo2 size={14} />}
                  data-testid="canvas-undo-btn"
                  onClick={handleUndo}
                />
                <Button
                  variant="icon"
                  aria-label={t('editorRedo')}
                  title={`${t('editorRedo')} (Ctrl+Shift+Z)`}
                  disabled={!canRedo}
                  icon={<Redo2 size={14} />}
                  data-testid="canvas-redo-btn"
                  onClick={handleRedo}
                />
                <Button
                  variant={snapToGrid ? 'primary' : 'icon'}
                  size="sm"
                  aria-label={t('canvasSnapGrid')}
                  title={t('canvasSnapGrid')}
                  icon={<Grid size={14} />}
                  onClick={() => setSnapToGrid((s) => !s)}
                />
                <div className="cide-header__anchor">
                  <Button
                    variant="icon"
                    aria-label={t('canvasExportMenu')}
                    title={t('canvasExportMenu')}
                    aria-expanded={exportMenuOpen}
                    icon={<Download size={14} />}
                    data-testid="canvas-export-btn"
                    onClick={() => setExportMenuOpen((v) => !v)}
                  />
                  {exportMenuOpen ? (
                    <div
                      className="m10a-popover m10a-popover--end m10a-menu"
                      role="menu"
                      data-testid="canvas-export-menu"
                    >
                      <button
                        type="button"
                        role="menuitem"
                        className="m10a-menu__item"
                        data-testid="canvas-export-svg"
                        onClick={() => handleExport('svg')}
                      >
                        <FileCode2 size={14} />
                        <span>{t('canvasExportSvg')}</span>
                      </button>
                      <button
                        type="button"
                        role="menuitem"
                        className="m10a-menu__item"
                        data-testid="canvas-export-png"
                        onClick={() => handleExport('png')}
                      >
                        <FileImage size={14} />
                        <span>{t('canvasExportPng')}</span>
                      </button>
                      <label className="m10a-menu__item ink-toggle-row">
                        <input
                          type="checkbox"
                          checked={exportSelectionOnly}
                          disabled={selectedNodeIds.length === 0}
                          data-testid="canvas-export-selection-toggle"
                          onChange={(e) => setExportSelectionOnly(e.target.checked)}
                        />
                        <span>{t('canvasExportSelectionOnly')}</span>
                      </label>
                    </div>
                  ) : null}
                </div>
                <Button
                  variant="icon"
                  aria-label={t('canvasZoomOut')}
                  title={t('canvasZoomOut')}
                  icon={<ZoomOut size={15} />}
                  onClick={handleZoomOut}
                />
                <span className="voice-meta canvas-zoom-label" data-testid="canvas-zoom-value">
                  {Math.round(zoom * 100)}%
                </span>
                <Button
                  variant="icon"
                  aria-label={t('canvasZoomIn')}
                  title={t('canvasZoomIn')}
                  icon={<ZoomIn size={15} />}
                  onClick={handleZoomIn}
                />
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<Maximize2 size={13} />}
                  onClick={handleZoomFit}
                >
                  {t('canvasZoomFit')}
                </Button>
              </div>
            ) : null}
          </div>

          {creatingFileNode ? (
            <div className="bases-create-bar">
              <select
                className="bases-select"
                defaultValue=""
                onChange={(e) => {
                  if (e.target.value) handleAddFileNode(e.target.value);
                }}
              >
                <option value="">{t('canvasPickPagePlaceholder')}</option>
                {allPages.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.title}
                  </option>
                ))}
              </select>
            </div>
          ) : null}

          {creatingLinkNode ? (
            <div className="bases-create-bar">
              <input
                type="url"
                className="bases-input"
                value={linkUrlDraft}
                onChange={(e) => setLinkUrlDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') handleAddLinkNode();
                }}
              />
              <Button variant="primary" size="sm" onClick={handleAddLinkNode}>
                {t('add')}
              </Button>
            </div>
          ) : null}

          {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- a composite widget: one tab stop with its own key handling inside (WAI-ARIA APG) */}
          <div
            ref={boardRef}
            className={`canvas-board ${snapToGrid ? 'canvas-board--grid' : ''}`.trim()}
            data-testid="canvas-board"
            data-marquee={marquee ? 'true' : undefined}
            // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
            tabIndex={0}
            onKeyDown={handleBoardKeyDown}
            onKeyUp={(e) => {
              if (e.code === 'Space') setSpaceHeld(false);
            }}
            onPointerDown={handleBoardPointerDown}
            onPointerMove={handleBoardPointerMove}
            onPointerUp={handleBoardPointerUp}
            onPointerLeave={handleBoardPointerUp}
            onPointerCancel={handleBoardPointerUp}
          >
            {/* Floating Multi-Selection Alignment / Distribution / Batch Bar */}
            {selectedNodes.length >= 2 ? (
              <div
                className="m10a-pill cvs-selbar"
                role="toolbar"
                aria-label={t('canvasSelectionBarAria')}
                data-testid="canvas-selection-bar"
                onPointerDown={(e) => e.stopPropagation()}
              >
                <span className="m10a-count" data-testid="canvas-selection-count">
                  {selectedNodes.length}
                </span>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('canvasAlignLeft')}
                  title={t('canvasAlignLeft')}
                  data-testid="canvas-align-left"
                  onClick={() => handleAlignSelected('left')}
                >
                  <AlignStartVertical size={14} />
                </button>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('canvasAlignCenterH')}
                  title={t('canvasAlignCenterH')}
                  data-testid="canvas-align-center-h"
                  onClick={() => handleAlignSelected('center-h')}
                >
                  <AlignCenterVertical size={14} />
                </button>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('canvasAlignRight')}
                  title={t('canvasAlignRight')}
                  data-testid="canvas-align-right"
                  onClick={() => handleAlignSelected('right')}
                >
                  <AlignEndVertical size={14} />
                </button>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('canvasAlignTop')}
                  title={t('canvasAlignTop')}
                  data-testid="canvas-align-top"
                  onClick={() => handleAlignSelected('top')}
                >
                  <AlignStartHorizontal size={14} />
                </button>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('canvasAlignMiddleV')}
                  title={t('canvasAlignMiddleV')}
                  data-testid="canvas-align-middle-v"
                  onClick={() => handleAlignSelected('middle-v')}
                >
                  <AlignCenterHorizontal size={14} />
                </button>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('canvasAlignBottom')}
                  title={t('canvasAlignBottom')}
                  data-testid="canvas-align-bottom"
                  onClick={() => handleAlignSelected('bottom')}
                >
                  <AlignEndHorizontal size={14} />
                </button>
                <span className="ink-selbar__sep" aria-hidden="true" />
                <button
                  type="button"
                  className="m10a-iconbtn"
                  disabled={selectedNodes.length < 3}
                  aria-label={t('canvasDistributeH')}
                  title={
                    selectedNodes.length < 3
                      ? t('canvasDistributeNeedsThree')
                      : t('canvasDistributeH')
                  }
                  data-testid="canvas-distribute-horizontal"
                  onClick={() => handleDistributeSelected('horizontal')}
                >
                  <AlignHorizontalDistributeCenter size={14} />
                </button>
                <button
                  type="button"
                  className="m10a-iconbtn"
                  disabled={selectedNodes.length < 3}
                  aria-label={t('canvasDistributeV')}
                  title={
                    selectedNodes.length < 3
                      ? t('canvasDistributeNeedsThree')
                      : t('canvasDistributeV')
                  }
                  data-testid="canvas-distribute-vertical"
                  onClick={() => handleDistributeSelected('vertical')}
                >
                  <AlignVerticalDistributeCenter size={14} />
                </button>
                <span className="ink-selbar__sep" aria-hidden="true" />
                <div className="drawing-swatches" role="group" aria-label={t('canvasCardColorAria')}>
                  {NODE_COLORS.map((swatch) => (
                    <button
                      key={swatch.code}
                      type="button"
                      className={`canvas-color-dot canvas-color-dot--${swatch.visual}`}
                      aria-label={swatch.label}
                      data-testid={`canvas-batch-color-${swatch.visual}`}
                      onClick={() => handleBatchColor(swatch.code)}
                    />
                  ))}
                </div>
                <span className="ink-selbar__sep" aria-hidden="true" />
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('duplicateAction')}
                  title={t('duplicateAction')}
                  data-testid="canvas-duplicate-btn"
                  onClick={handleDuplicateSelected}
                >
                  <Copy size={14} />
                </button>
                <button
                  type="button"
                  className="m10a-iconbtn m10a-iconbtn--danger"
                  aria-label={t('canvasDeleteCard')}
                  title={t('canvasDeleteCard')}
                  data-testid="canvas-delete-selection-btn"
                  onClick={handleDeleteSelected}
                >
                  <Trash2 size={14} />
                </button>
              </div>
            ) : null}

            <div
              className="canvas-stage"
              style={
                {
                  transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
                  '--canvas-zoom': zoom,
                } as React.CSSProperties
              }
            >
              {/* Layer 1: Group frames behind edges and cards */}
              {groupNodes.map((node) => {
                const selected = selectedNodeIds.includes(node.id);
                const multiSelected = selected && selectedNodeIds.length >= 2;
                const editing = node.id === editingNodeId;
                const visualColor = nodeColorClass(node.color);
                const resolvedColor = resolveCanvasColor(node.color);
                const groupTitle = node.label ?? node.text;
                return (
                  <div
                    role="presentation"
                    key={node.id}
                    data-testid={`canvas-node-${node.id}`}
                    data-selected={selected ? 'true' : 'false'}
                    data-multi={multiSelected ? 'true' : undefined}
                    data-has-color={resolvedColor ? 'true' : undefined}
                    className={`canvas-node canvas-node--${visualColor} canvas-node--group ${
                      selected ? 'canvas-node--selected' : ''
                    }`.trim()}
                    style={{
                      left: node.x,
                      top: node.y,
                      width: node.width,
                      height: node.height,
                      ...(resolvedColor
                        ? ({ '--canvas-color': resolvedColor } as React.CSSProperties)
                        : undefined),
                    }}
                    onPointerDown={(e) => handleNodePointerDown(e, node)}
                    onClick={(e) => {
                      e.stopPropagation();
                      if (pointerSelectionHandledRef.current) {
                        pointerSelectionHandledRef.current = false;
                        return;
                      }
                      if (connectFromId && connectFromId !== node.id) {
                        handleConnectNode(node.id);
                      } else if (e.shiftKey || e.ctrlKey || e.metaKey) {
                        setSelectedNodeIds((prev) =>
                          prev.includes(node.id)
                            ? prev.filter((id) => id !== node.id)
                            : [...prev, node.id],
                        );
                        setSelectedEdgeId(null);
                      } else {
                        setSelectedNodeIds([node.id]);
                        setSelectedEdgeId(null);
                      }
                    }}
                    onDoubleClick={(e) => {
                      e.stopPropagation();
                      startTextEdit(node.id);
                    }}
                  >
                    <div
                      className="canvas-group-pill"
                      data-testid={`canvas-group-pill-${node.id}`}
                      title={t('canvasEditHint')}
                    >
                      {editing ? (
                        <input
                          type="text"
                          className="canvas-group-pill__input"
                          aria-label={t('editBlockAria')}
                          // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                          autoFocus
                          value={groupTitle}
                          onPointerDown={(e) => e.stopPropagation()}
                          onClick={(e) => e.stopPropagation()}
                          onChange={(e) => handleUpdateNodeText(node.id, e.target.value)}
                          onBlur={commitTextEditHistory}
                          onCompositionStart={onCompositionStart}
                          onCompositionEnd={onCompositionEnd}
                          onKeyDown={(e) => {
                            // (The Enter that ends a composition is its own.)
                            if (e.nativeEvent.isComposing) return;
                            if (e.key === 'Escape' || e.key === 'Enter') {
                              e.preventDefault();
                              commitTextEditHistory();
                            }
                          }}
                        />
                      ) : (
                        <span>{groupTitle || t('canvasGroupDefaultLabel')}</span>
                      )}
                    </div>
                    <div
                      className="canvas-node__resize"
                      title={t('canvasResizeHint')}
                      onPointerDown={(e) => handleResizePointerDown(e, node)}
                    />
                  </div>
                );
              })}

              {/* Layer 2: Smooth cubic Bezier edges above groups, cleanly docking at card borders */}
              <svg className="canvas-edges-svg" aria-hidden="true">
                {computedEdges.map(({ edge, geom, color }) => {
                  const isSel = edge.id === selectedEdgeId;
                  const isHovered = edge.id === hoveredEdgeId;
                  const activeStroke = isSel ? 'var(--brulion-accent)' : color;
                  return (
                    <g
                      key={edge.id}
                      data-edge-id={edge.id}
                      data-testid={`canvas-edge-${edge.id}`}
                      data-edge-color={edge.color ?? 'default'}
                      className={`canvas-edge-group ${
                        isSel ? 'canvas-edge-group--selected' : ''
                      } ${isHovered ? 'canvas-edge-group--hovered' : ''}`.trim()}
                      onMouseEnter={() => setHoveredEdgeId(edge.id)}
                      onMouseLeave={() => setHoveredEdgeId((prev) => (prev === edge.id ? null : prev))}
                      onClick={(e) => {
                        e.stopPropagation();
                        setSelectedEdgeId(edge.id);
                        setSelectedNodeIds([]);
                      }}
                    >
                      <path
                        d={geom.pathD}
                        fill="none"
                        stroke="transparent"
                        strokeWidth={14}
                        className="canvas-edge-hit"
                      />
                      <path
                        d={geom.pathD}
                        fill="none"
                        stroke={activeStroke}
                        strokeWidth={isSel ? 2.8 : isHovered ? 2.5 : 2}
                        strokeLinecap="round"
                        className="canvas-edge-line"
                      />
                      {geom.toArrowPoints ? (
                        <polygon
                          points={geom.toArrowPoints}
                          fill={activeStroke}
                          className="canvas-edge-arrow"
                          data-testid={`canvas-edge-arrow-${edge.id}`}
                        />
                      ) : null}
                      {geom.fromArrowPoints ? (
                        <polygon
                          points={geom.fromArrowPoints}
                          fill={activeStroke}
                          className="canvas-edge-arrow"
                        />
                      ) : null}
                    </g>
                  );
                })}
                {computedInterdimensionalEdges.map(({ edge, geom, color }) => (
                  <g
                    key={`ie-${edge.id}`}
                    data-edge-id={edge.id}
                    data-interdimensional="true"
                    data-testid={`canvas-interdimensional-edge-${edge.id}`}
                    className="canvas-edge-group canvas-edge-group--interdimensional"
                  >
                    <path
                      d={geom.pathD}
                      fill="none"
                      stroke={color}
                      strokeWidth={2.2}
                      strokeLinecap="round"
                      className="canvas-edge-line canvas-edge-line--interdimensional"
                    />
                    {geom.toArrowPoints ? (
                      <polygon
                        points={geom.toArrowPoints}
                        fill={color}
                        className="canvas-edge-arrow"
                      />
                    ) : null}
                    {geom.fromArrowPoints ? (
                      <polygon
                        points={geom.fromArrowPoints}
                        fill={color}
                        className="canvas-edge-arrow"
                      />
                    ) : null}
                  </g>
                ))}
              </svg>

              {selectionBounds ? (
                <div
                  className="cvs-selbox"
                  data-testid="canvas-selection-box"
                  style={{
                    left: selectionBounds.x,
                    top: selectionBounds.y,
                    width: selectionBounds.width,
                    height: selectionBounds.height,
                  }}
                />
              ) : null}

              {/* Layer 3: Elevated text, file (live Markdown preview), portal, and web link cards */}
              {cardNodes.map((node) => {
                const selected = selectedNodeIds.includes(node.id);
                const multiSelected = selected && selectedNodeIds.length >= 2;
                const editing = node.id === editingNodeId;
                const portal = node.portal ?? null;
                const isPortalNode = Boolean(portal);
                const isLink = !isPortalNode && (node.kind === 'link' || Boolean(node.url));
                const resolvedPageId = isPortalNode ? null : resolveFileNodePageId(node);
                const isFileNode =
                  !isPortalNode &&
                  (node.kind === 'file' || (Boolean(resolvedPageId) && !node.text.trim()));
                const visualColor = nodeColorClass(node.color);
                const resolvedColor = resolveCanvasColor(node.color);
                const previewEntry = resolvedPageId ? filePreviews[resolvedPageId] : undefined;
                const livePreview =
                  previewEntry && previewEntry !== 'missing' ? previewEntry : null;
                const linkedTitle = resolvedPageId
                  ? (livePreview?.title ??
                    pageTitleMap.get(resolvedPageId) ??
                    (node.text.trim() ? node.text.replace(/\.md$/i, '') : t('canvasOpenLinkedPage')))
                  : null;
                const previewProps = livePreview
                  ? livePreview.properties
                      .filter(
                        (p) =>
                          p.value.trim().length > 0 &&
                          !SKIP_PREVIEW_PROPS.has(p.key.trim().toLowerCase()),
                      )
                      .slice(0, 2)
                  : [];
                const previewTags = livePreview ? livePreview.tags.slice(0, 3) : [];
                const previewLines = livePreview ? extractFilePreviewLines(livePreview) : [];
                return (
                  <div
                    role="presentation"
                    key={node.id}
                    data-testid={`canvas-node-${node.id}`}
                    data-selected={selected ? 'true' : 'false'}
                    data-multi={multiSelected ? 'true' : undefined}
                    data-has-color={resolvedColor ? 'true' : undefined}
                    data-portal={isPortalNode ? 'true' : undefined}
                    className={`canvas-node canvas-node--${visualColor} ${
                      isPortalNode ? 'canvas-node--portal' : isFileNode ? 'canvas-node--file' : ''
                    } ${selected ? 'canvas-node--selected' : ''}`.trim()}
                    style={{
                      left: node.x,
                      top: node.y,
                      width: node.width,
                      ...(isPortalNode
                        ? { height: node.height }
                        : {
                            minHeight: node.height,
                            ...(isFileNode ? { maxHeight: Math.max(node.height, 260) } : undefined),
                          }),
                      ...(resolvedColor
                        ? ({ '--canvas-color': resolvedColor } as React.CSSProperties)
                        : undefined),
                    }}
                    onPointerDown={(e) => handleNodePointerDown(e, node)}
                    onClick={(e) => {
                      e.stopPropagation();
                      if (pointerSelectionHandledRef.current) {
                        pointerSelectionHandledRef.current = false;
                        return;
                      }
                      if (connectFromId && connectFromId !== node.id) {
                        handleConnectNode(node.id);
                      } else if (e.shiftKey || e.ctrlKey || e.metaKey) {
                        setSelectedNodeIds((prev) =>
                          prev.includes(node.id)
                            ? prev.filter((id) => id !== node.id)
                            : [...prev, node.id],
                        );
                        setSelectedEdgeId(null);
                      } else {
                        setSelectedNodeIds([node.id]);
                        setSelectedEdgeId(null);
                      }
                    }}
                    onDoubleClick={(e) => {
                      e.stopPropagation();
                      if (portal) {
                        if (portal.status === 'ok' && portal.targetPath) {
                          void switchCanvas(portal.targetPath);
                        }
                        return;
                      }
                      if (isFileNode && resolvedPageId) {
                        if (/\.canvas$/i.test(resolvedPageId)) {
                          void switchCanvas(resolvedPageId);
                          return;
                        }
                        void openPage(resolvedPageId, {
                          title: draft.title,
                          target: { destination: 'canvas', canvasId: draft.id },
                        });
                        return;
                      }
                      startTextEdit(node.id);
                    }}
                  >
                    <div className="canvas-node__bar" aria-hidden="true" />
                    <div className="canvas-node__body">
                      {portal ? (
                        <CanvasPortalCard
                          node={node}
                          portal={portal}
                          onOpenTarget={(targetPath) => void switchCanvas(targetPath)}
                        />
                      ) : editing ? (
                        <textarea
                          className="canvas-node__textarea voice-reading"
                          aria-label={t('editBlockAria')}
                          // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                          autoFocus
                          value={node.text}
                          onChange={(e) => handleUpdateNodeText(node.id, e.target.value)}
                          onBlur={commitTextEditHistory}
                          onCompositionStart={onCompositionStart}
                          onCompositionEnd={onCompositionEnd}
                          onKeyDown={(e) => {
                            // (The Enter that ends a composition is its own.)
                            if (e.nativeEvent.isComposing) return;
                            if (
                              e.key === 'Escape' ||
                              ((e.ctrlKey || e.metaKey) && e.key === 'Enter')
                            ) {
                              e.preventDefault();
                              commitTextEditHistory();
                            }
                          }}
                        />
                      ) : isFileNode && livePreview && resolvedPageId && linkedTitle ? (
                        <div
                          className="canvas-file-preview"
                          data-testid={`canvas-file-preview-${node.id}`}
                        >
                          <button
                            type="button"
                            className="canvas-file-preview__head"
                            aria-label={`${t('canvasOpenLinkedPage')}: ${linkedTitle}`}
                            onClick={(e) => {
                              e.stopPropagation();
                              void openPage(resolvedPageId, {
                                title: draft.title,
                                target: { destination: 'canvas', canvasId: draft.id },
                              });
                            }}
                          >
                            <FileText size={13} aria-hidden="true" className="canvas-file-preview__icon" />
                            <span className="canvas-file-preview__title">
                              {linkedTitle}
                              {node.subpath ? ` ${node.subpath}` : ''}
                            </span>
                            <span className="canvas-file-preview__open" aria-hidden="true">
                              ↗
                            </span>
                          </button>
                          {previewProps.length > 0 || previewTags.length > 0 ? (
                            <div className="canvas-file-preview__meta">
                              {previewProps.map((prop) => (
                                <span key={prop.key} className="canvas-file-preview__prop">
                                  <span className="canvas-file-preview__prop-k">{prop.key}:</span>{' '}
                                  {prop.value}
                                </span>
                              ))}
                              {previewTags.map((tag) => (
                                <span key={tag} className="canvas-file-preview__tag">
                                  #{tag}
                                </span>
                              ))}
                            </div>
                          ) : null}
                          {previewLines.length > 0 ? (
                            <div className="canvas-file-preview__body voice-reading">
                              {renderCanvasCardMarkdown(previewLines.join('\n'), (target) => {
                                void followLink(target);
                              })}
                            </div>
                          ) : null}
                        </div>
                      ) : (
                        <>
                          {node.text && !(isFileNode && resolvedPageId && linkedTitle) ? (
                            <div className="canvas-node__text voice-reading" title={t('canvasEditHint')}>
                              {renderCanvasCardMarkdown(node.text, (target) => {
                                void followLink(target);
                              })}
                            </div>
                          ) : null}

                          {resolvedPageId && linkedTitle ? (
                            <button
                              type="button"
                              className="canvas-node__link"
                              aria-label={`${t('canvasOpenLinkedPage')}: ${linkedTitle}`}
                              onClick={(e) => {
                                e.stopPropagation();
                                void openPage(resolvedPageId, {
                                  title: draft.title,
                                  target: { destination: 'canvas', canvasId: draft.id },
                                });
                              }}
                            >
                              <FileText size={12} aria-hidden="true" />
                              <span>
                                {linkedTitle}
                                {node.subpath ? ` ${node.subpath}` : ''}
                              </span>
                              <span aria-hidden="true">↗</span>
                            </button>
                          ) : null}
                        </>
                      )}

                      {isLink && node.url ? (
                        <button
                          type="button"
                          className="canvas-node__link"
                          onClick={(e) => {
                            e.stopPropagation();
                            void navigate({ destination: 'webViewer', url: node.url });
                          }}
                        >
                          <Globe size={12} aria-hidden="true" />
                          <span>{node.url}</span>
                        </button>
                      ) : null}
                    </div>
                    <div
                      className="canvas-node__resize"
                      title={t('canvasResizeHint')}
                      onPointerDown={(e) => handleResizePointerDown(e, node)}
                    />
                  </div>
                );
              })}

              {/* Layer 4: High-contrast floating pill edge labels above edges and cards */}
              <div className="canvas-edge-labels-layer">
                {computedEdges.map(({ edge, geom, color }) => {
                  if (!edge.label || !edge.label.trim()) return null;
                  const isSel = edge.id === selectedEdgeId;
                  const isHovered = edge.id === hoveredEdgeId;
                  const pillBorderColor = isSel ? 'var(--brulion-accent)' : color;
                  return (
                    <button
                      key={`lbl-${edge.id}`}
                      type="button"
                      data-testid={`canvas-edge-label-${edge.id}`}
                      className={`canvas-edge-label-pill ${
                        isSel ? 'canvas-edge-label-pill--selected' : ''
                      } ${isHovered ? 'canvas-edge-label-pill--hovered' : ''}`.trim()}
                      style={
                        {
                          left: geom.midX,
                          top: geom.midY,
                          '--canvas-edge-color': pillBorderColor,
                        } as React.CSSProperties
                      }
                      onMouseEnter={() => setHoveredEdgeId(edge.id)}
                      onMouseLeave={() =>
                        setHoveredEdgeId((prev) => (prev === edge.id ? null : prev))
                      }
                      onPointerDown={(e) => e.stopPropagation()}
                      onClick={(e) => {
                        e.stopPropagation();
                        setSelectedEdgeId(edge.id);
                        setSelectedNodeIds([]);
                      }}
                    >
                      {edge.label}
                    </button>
                  );
                })}
                {computedInterdimensionalEdges.map(({ edge, geom, color }) => {
                  if (!edge.label || !edge.label.trim()) return null;
                  return (
                    <span
                      key={`ie-lbl-${edge.id}`}
                      data-testid={`canvas-interdimensional-edge-label-${edge.id}`}
                      className="canvas-edge-label-pill canvas-edge-label-pill--interdimensional"
                      aria-label={`${t('canvasInterdimensionalEdgeAria')}: ${edge.label}`}
                      style={
                        {
                          left: geom.midX,
                          top: geom.midY,
                          '--canvas-edge-color': color,
                        } as React.CSSProperties
                      }
                    >
                      {edge.label}
                    </span>
                  );
                })}
              </div>
            </div>

            {marquee ? (
              <div
                className="cvs-marquee"
                data-testid="canvas-marquee"
                style={{
                  left: marquee.left,
                  top: marquee.top,
                  width: marquee.width,
                  height: marquee.height,
                }}
              />
            ) : null}

            {draft.nodes.length === 0 ? (
              <div className="drawing-empty-hint">{t('canvasEmptyHint')}</div>
            ) : null}
          </div>
        </>
      )}
    </div>
  );
}
