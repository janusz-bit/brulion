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
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { Button, Chip, SegmentedControl } from '@/components';
import { pluralizePolish } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import type {
  CanvasDocument,
  CanvasEdge,
  CanvasNode,
  CanvasSummaryDto,
  UiLanguage,
} from '@/rpc';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { useViewport } from '@/shell/useViewport';
import { useAppStore } from '@/store/appStore';
import { resolveTokenColorForSvg } from '@/styles/theme';
import { DrawingBoard } from './DrawingBoard';

type BoardMode = 'canvas' | 'sketch';
type CanvasAlign = 'left' | 'center-h' | 'right' | 'top' | 'middle-v' | 'bottom';
type CanvasDistribute = 'horizontal' | 'vertical';

const NODE_COLORS = [
  { code: 'default', label: 'default', visual: 'default' },
  { code: '1', label: 'accent', visual: 'accent' },
  { code: '2', label: 'warning', visual: 'warning' },
  { code: '4', label: 'success', visual: 'success' },
  { code: '5', label: 'link', visual: 'link' },
  { code: '6', label: 'agent', visual: 'agent' },
] as const;

const MIN_ZOOM = 0.35;
const MAX_ZOOM = 2.4;
const GRID_STEP = 16;
const HISTORY_LIMIT = 100;

/** Plural category of `count` for the UI language (Polish has a separate "few" form). */
function pluralSuffix(language: UiLanguage, count: number): 'One' | 'Few' | 'Many' {
  if (language !== 'pl') return Math.abs(Math.trunc(count)) === 1 ? 'One' : 'Many';
  const form = pluralizePolish(count, 'One', 'Few', 'Many');
  return form === 'One' ? 'One' : form === 'Few' ? 'Few' : 'Many';
}

function nodeColorClass(color?: string): string {
  switch (color) {
    case '1':
    case 'accent':
      return 'accent';
    case '2':
    case 'warning':
    case '3':
      return 'warning';
    case '4':
    case 'success':
      return 'success';
    case '5':
    case 'link':
      return 'link';
    case '6':
    case 'agent':
      return 'agent';
    default:
      return 'default';
  }
}

function edgeAnchor(node: CanvasNode, side?: string): { x: number; y: number } {
  switch (side) {
    case 'top':
      return { x: node.x + node.width / 2, y: node.y };
    case 'bottom':
      return { x: node.x + node.width / 2, y: node.y + node.height };
    case 'left':
      return { x: node.x, y: node.y + node.height / 2 };
    case 'right':
      return { x: node.x + node.width, y: node.y + node.height / 2 };
    default:
      return { x: node.x + node.width / 2, y: node.y + node.height / 2 };
  }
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
      const fontSize = level === 1 ? '1.1em' : level === 2 ? '1.02em' : '0.96em';
      return (
        <div
          key={`cl-${idx}`}
          style={{ fontWeight: 700, fontSize, marginBottom: 4, lineHeight: 1.3 }}
        >
          <InlineMarkdown text={headingMatch[2]!} onOpenLink={onOpenWikiLink} />
        </div>
      );
    }
    const bulletMatch = line.match(/^(\s*)[-*]\s+(.*)$/);
    if (bulletMatch) {
      return (
        <div key={`cl-${idx}`} style={{ paddingLeft: 12, textIndent: -10, lineHeight: 1.45 }}>
          {'• '}
          <InlineMarkdown text={bulletMatch[2]!} onOpenLink={onOpenWikiLink} />
        </div>
      );
    }
    if (!line.trim()) {
      return <div key={`cl-${idx}`} style={{ height: 6 }} />;
    }
    return (
      <div key={`cl-${idx}`} style={{ lineHeight: 1.45 }}>
        <InlineMarkdown text={line} onOpenLink={onOpenWikiLink} />
      </div>
    );
  });
}

export function CanvasView() {
  const { t, language } = useI18n();
  const client = useAppStore((s) => s.client);
  const activeCanvas = useAppStore((s) => s.activeCanvas);
  const tree = useAppStore((s) => s.tree);
  const loadCanvas = useAppStore((s) => s.loadCanvas);
  const saveCanvas = useAppStore((s) => s.saveCanvas);
  const openPage = useAppStore((s) => s.openPage);
  const followLink = useAppStore((s) => s.followLink);
  const navigate = useAppStore((s) => s.navigate);
  const pushToast = useAppStore((s) => s.pushToast);
  const { usesPill: compact } = useViewport();

  const initialDoc = (): CanvasDocument =>
    activeCanvas ?? {
      id: 'canvas-main',
      title: t('navCanvas'),
      nodes: [],
      edges: [],
    };

  const [mode, setMode] = useState<BoardMode>('canvas');
  const [mobileToolsOpen, setMobileToolsOpen] = useState(false);
  const [canvasList, setCanvasList] = useState<CanvasSummaryDto[]>([]);
  const [history, setHistory] = useState<CanvasDocument[]>(() => [initialDoc()]);
  const [historyIndex, setHistoryIndex] = useState(0);

  const draft = history[historyIndex] ?? history[0]!;

  const [selectedNodeIds, setSelectedNodeIds] = useState<string[]>([]);
  const [selectedEdgeId, setSelectedEdgeId] = useState<string | null>(null);
  const [editingNodeId, setEditingNodeId] = useState<string | null>(null);
  const [connectFromId, setConnectFromId] = useState<string | null>(null);
  const [snapToGrid, setSnapToGrid] = useState(false);
  const [creatingFileNode, setCreatingFileNode] = useState(false);
  const [creatingLinkNode, setCreatingLinkNode] = useState(false);
  const [linkUrlDraft, setLinkUrlDraft] = useState('https://');
  const [dirty, setDirty] = useState(false);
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
        snapshot: CanvasDocument;
        moved: boolean;
      }
    | {
        kind: 'resize';
        nodeId: string;
        startX: number;
        startY: number;
        origW: number;
        origH: number;
        snapshot: CanvasDocument;
        moved: boolean;
      }
    | null
  >(null);
  const textEditSnapshotRef = useRef<CanvasDocument | null>(null);
  const newNodeSeqRef = useRef(0);
  const pointerSelectionHandledRef = useRef(false);

  const pushDraft = useCallback(
    (updater: CanvasDocument | ((prev: CanvasDocument) => CanvasDocument)) => {
      setHistory((prev) => {
        const current = prev[historyIndex] ?? prev[0]!;
        const next = typeof updater === 'function' ? updater(current) : updater;
        return [...prev.slice(0, historyIndex + 1), next].slice(-HISTORY_LIMIT);
      });
      setHistoryIndex((idx) => Math.min(idx + 1, HISTORY_LIMIT - 1));
      setDirty(true);
      setJustSaved(false);
    },
    [historyIndex],
  );

  const replaceCurrentDraft = useCallback(
    (updater: (prev: CanvasDocument) => CanvasDocument) => {
      setHistory((prev) => {
        const copy = [...prev];
        const cur = copy[historyIndex] ?? copy[0]!;
        copy[historyIndex] = updater(cur);
        return copy;
      });
      setDirty(true);
      setJustSaved(false);
    },
    [historyIndex],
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

  const resetHistory = useCallback(
    (doc: CanvasDocument) => {
      setHistory([doc]);
      setHistoryIndex(0);
      setSelectedNodeIds([]);
      setSelectedEdgeId(null);
      setEditingNodeId(null);
      setDirty(false);
      setJustSaved(false);
      fitDocumentToView(doc, false);
    },
    [fitDocumentToView],
  );

  useEffect(() => {
    if (activeCanvas) {
      resetHistory(activeCanvas);
    }
  }, [activeCanvas, resetHistory]);

  const autoLoadedFirstCanvasRef = useRef<string | null>(null);

  useEffect(() => {
    if (!client) return;
    let cancelled = false;
    void client
      .call('canvas.list', {})
      .then((res) => {
        if (cancelled) return;
        setCanvasList(res.canvases);
        if (res.canvases.length === 0) return;
        const current = useAppStore.getState().activeCanvas;
        const matchesListed = Boolean(
          current &&
            res.canvases.some((c) => c.id === current.id || c.path === current.id),
        );
        const isEmptySynthetic =
          !current ||
          (!matchesListed && current.nodes.length === 0 && current.edges.length === 0);
        const firstTarget = res.canvases[0]!.path || res.canvases[0]!.id;
        if (isEmptySynthetic && firstTarget && autoLoadedFirstCanvasRef.current !== firstTarget) {
          autoLoadedFirstCanvasRef.current = firstTarget;
          void loadCanvas(firstTarget);
        }
      })
      .catch(() => {
        // Ignore transient list fetch errors
      });
    return () => {
      cancelled = true;
    };
  }, [client, justSaved, loadCanvas]);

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

  const canUndo = historyIndex > 0;
  const canRedo = historyIndex < history.length - 1;

  const handleUndo = useCallback(() => {
    setHistoryIndex((idx) => (idx > 0 ? idx - 1 : idx));
    setDirty(true);
  }, []);

  const handleRedo = useCallback(() => {
    setHistoryIndex((idx) => (idx < history.length - 1 ? idx + 1 : idx));
    setDirty(true);
  }, [history.length]);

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
    const newEdge: CanvasEdge = {
      id: `ce-${Date.now()}`,
      fromNode: connectFromId,
      toNode: targetId,
      fromSide: 'right',
      toSide: 'left',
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

  const commitTextEditHistory = () => {
    if (textEditSnapshotRef.current) {
      const snapDoc = textEditSnapshotRef.current;
      textEditSnapshotRef.current = null;
      setHistory((prev) => [...prev.slice(0, historyIndex), snapDoc, draft].slice(-HISTORY_LIMIT));
      setHistoryIndex((idx) => Math.min(idx + 1, HISTORY_LIMIT - 1));
    }
    setEditingNodeId(null);
  };

  const handleUpdateNodeColor = (nodeId: string, color: string) => {
    pushDraft((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => (n.id === nodeId ? { ...n, color } : n)),
    }));
  };

  const handleUpdateEdge = (edgeId: string, patch: Partial<CanvasEdge>) => {
    replaceCurrentDraft((prev) => ({
      ...prev,
      edges: prev.edges.map((e) => (e.id === edgeId ? { ...e, ...patch } : e)),
    }));
  };

  const handleSwitchCanvas = async (canvasId: string) => {
    if (!client || !canvasId) return;
    try {
      await loadCanvas(canvasId);
    } catch (err) {
      pushToast({
        id: `cvs-switch-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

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
      const saved = await saveCanvas(fresh);
      resetHistory(saved ?? fresh);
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
    setSaving(true);
    try {
      const saved = await saveCanvas(draft);
      if (saved) {
        setHistory((prev) => {
          const copy = [...prev];
          copy[historyIndex] = saved;
          return copy;
        });
      }
      setDirty(false);
      setJustSaved(true);
    } catch (err) {
      pushToast({
        id: `cvs-save-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setSaving(false);
    }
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
        const a = edgeAnchor(f, e.fromSide);
        const b = edgeAnchor(to, e.toSide);
        return `<line x1="${a.x - minX}" y1="${a.y - minY}" x2="${b.x - minX}" y2="${b.y - minY}" stroke="${strokeColor}" stroke-width="2" />`;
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
    setEditingNodeId(null);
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
      snapshot: draft,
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
      snapshot: draft,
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
      if (dx !== 0 || dy !== 0) active.moved = true;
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
      setHistory((prev) => [...prev.slice(0, historyIndex), active.snapshot, draft].slice(-HISTORY_LIMIT));
      setHistoryIndex((idx) => Math.min(idx + 1, HISTORY_LIMIT - 1));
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

  // Render groups behind regular cards
  const orderedNodes = useMemo(
    () => [...draft.nodes].sort((a, b) => Number(a.kind !== 'group') - Number(b.kind !== 'group')),
    [draft.nodes],
  );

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
                canvasList.find((c) => c.id === draft.id || c.path === draft.id)?.id ??
                draft.id
              }
              onChange={(e) => void handleSwitchCanvas(e.target.value)}
            >
              {canvasList.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.title}
                </option>
              ))}
            </select>
          ) : null}
          <span className="voice-meta view-count-summary">
            {t(`canvasStatsCards${pluralSuffix(language, draft.nodes.length)}`, {
              count: draft.nodes.length,
            })}
            {' · '}
            {t(`canvasStatsLinks${pluralSuffix(language, draft.edges.length)}`, {
              count: draft.edges.length,
            })}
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
                  onChange={(e) => handleUpdateEdge(selectedEdge.id, { label: e.target.value })}
                />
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

          <div
            ref={boardRef}
            className={`canvas-board ${snapToGrid ? 'canvas-board--grid' : ''}`.trim()}
            data-testid="canvas-board"
            data-marquee={marquee ? 'true' : undefined}
            tabIndex={0}
            onKeyDown={handleBoardKeyDown}
            onKeyUp={(e) => {
              if (e.code === 'Space') setSpaceHeld(false);
            }}
            onPointerDown={handleBoardPointerDown}
            onPointerMove={handleBoardPointerMove}
            onPointerUp={handleBoardPointerUp}
            onPointerLeave={handleBoardPointerUp}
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
              style={{
                transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
              }}
            >
              <svg className="canvas-edges-svg" aria-hidden="true">
                <defs>
                  <marker
                    id="canvas-arrowhead"
                    markerWidth="8"
                    markerHeight="8"
                    refX="7"
                    refY="4"
                    orient="auto"
                  >
                    <path d="M 0 1 L 7 4 L 0 7 z" className="canvas-edge-arrow" />
                  </marker>
                </defs>

                {draft.edges.map((edge) => {
                  const from = nodeMap.get(edge.fromNode);
                  const to = nodeMap.get(edge.toNode);
                  if (!from || !to) return null;
                  const a = edgeAnchor(from, edge.fromSide);
                  const b = edgeAnchor(to, edge.toSide);
                  const midX = (a.x + b.x) / 2;
                  const midY = (a.y + b.y) / 2;
                  const isSel = edge.id === selectedEdgeId;
                  return (
                    <g
                      key={edge.id}
                      data-edge-id={edge.id}
                      className={`canvas-edge-group ${isSel ? 'canvas-edge-group--selected' : ''}`.trim()}
                      onClick={(e) => {
                        e.stopPropagation();
                        setSelectedEdgeId(edge.id);
                        setSelectedNodeIds([]);
                      }}
                    >
                      <line
                        x1={a.x}
                        y1={a.y}
                        x2={b.x}
                        y2={b.y}
                        className="canvas-edge-line"
                        markerEnd={edge.toEnd === 'none' ? undefined : 'url(#canvas-arrowhead)'}
                      />
                      {edge.label ? (
                        <text
                          x={midX}
                          y={midY - 6}
                          textAnchor="middle"
                          className="canvas-edge-label"
                        >
                          {edge.label}
                        </text>
                      ) : null}
                    </g>
                  );
                })}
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

              {orderedNodes.map((node) => {
                const selected = selectedNodeIds.includes(node.id);
                const multiSelected = selected && selectedNodeIds.length >= 2;
                const editing = node.id === editingNodeId;
                const isGroup = node.kind === 'group';
                const isLink = node.kind === 'link' || Boolean(node.url);
                const visualColor = nodeColorClass(node.color);
                const linkedTitle = node.pageId
                  ? (pageTitleMap.get(node.pageId) ?? t('canvasOpenLinkedPage'))
                  : null;
                return (
                  <div
                    key={node.id}
                    data-testid={`canvas-node-${node.id}`}
                    data-selected={selected ? 'true' : 'false'}
                    data-multi={multiSelected ? 'true' : undefined}
                    className={`canvas-node canvas-node--${visualColor} ${
                      isGroup ? 'canvas-node--group' : ''
                    } ${selected ? 'canvas-node--selected' : ''}`.trim()}
                    style={{
                      left: node.x,
                      top: node.y,
                      width: node.width,
                      minHeight: node.height,
                      height: isGroup ? node.height : undefined,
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
                      textEditSnapshotRef.current = draft;
                      setSelectedNodeIds([node.id]);
                      setEditingNodeId(node.id);
                    }}
                  >
                    <div className="canvas-node__bar" aria-hidden="true" />
                    <div className="canvas-node__body">
                      {editing ? (
                        <textarea
                          className="canvas-node__textarea voice-reading"
                          aria-label={t('editBlockAria')}
                          autoFocus
                          value={node.text}
                          onChange={(e) => handleUpdateNodeText(node.id, e.target.value)}
                          onBlur={commitTextEditHistory}
                          onKeyDown={(e) => {
                            if (
                              e.key === 'Escape' ||
                              ((e.ctrlKey || e.metaKey) && e.key === 'Enter')
                            ) {
                              e.preventDefault();
                              commitTextEditHistory();
                            }
                          }}
                        />
                      ) : (
                        <div className="canvas-node__text voice-reading" title={t('canvasEditHint')}>
                          {isGroup
                            ? (node.label ?? node.text)
                            : renderCanvasCardMarkdown(node.text, (target) => {
                                void followLink(target);
                              })}
                        </div>
                      )}

                      {node.pageId && linkedTitle ? (
                        <button
                          type="button"
                          className="canvas-node__link"
                          aria-label={`${t('canvasOpenLinkedPage')}: ${linkedTitle}`}
                          onClick={(e) => {
                            e.stopPropagation();
                            void openPage(node.pageId!, {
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
                        </button>
                      ) : null}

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
