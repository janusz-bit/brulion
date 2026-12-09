import {
  Check,
  Download,
  FileText,
  FolderKanban,
  Globe,
  Grid,
  Link2,
  Maximize2,
  Plus,
  Save,
  SlidersHorizontal,
  Trash2,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { CanvasDocument, CanvasEdge, CanvasNode, CanvasSummaryDto } from '@/rpc';
import { useViewport } from '@/shell/useViewport';
import { useAppStore } from '@/store/appStore';
import { DrawingBoard } from './DrawingBoard';

type BoardMode = 'canvas' | 'sketch';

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

function nodeColorClass(color?: string): string {
  switch (color) {
    case '1':
    case 'accent':
      return 'accent';
    case '2':
    case 'warning':
      return 'warning';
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

export function CanvasView() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const activeCanvas = useAppStore((s) => s.activeCanvas);
  const tree = useAppStore((s) => s.tree);
  const saveCanvas = useAppStore((s) => s.saveCanvas);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const { usesPill: compact } = useViewport();

  const [mode, setMode] = useState<BoardMode>('canvas');
  const [mobileToolsOpen, setMobileToolsOpen] = useState(false);
  const [canvasList, setCanvasList] = useState<CanvasSummaryDto[]>([]);
  const [draft, setDraft] = useState<CanvasDocument>(
    () =>
      activeCanvas ?? {
        id: 'canvas-main',
        title: t('navCanvas'),
        nodes: [],
        edges: [],
      },
  );
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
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

  const dragRef = useRef<
    | { kind: 'pan'; startX: number; startY: number; origX: number; origY: number }
    | { kind: 'node'; nodeId: string; startX: number; startY: number; origX: number; origY: number }
    | {
        kind: 'resize';
        nodeId: string;
        startX: number;
        startY: number;
        origW: number;
        origH: number;
      }
    | null
  >(null);
  const newNodeSeqRef = useRef(0);

  useEffect(() => {
    if (activeCanvas) {
      setDraft(activeCanvas);
      setDirty(false);
    }
  }, [activeCanvas]);

  useEffect(() => {
    if (!client) return;
    void client.call('canvas.list', {}).then((res) => setCanvasList(res.canvases));
  }, [client, justSaved]);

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

  const selectedNode = useMemo(
    () => draft.nodes.find((n) => n.id === selectedNodeId) ?? null,
    [draft.nodes, selectedNodeId],
  );
  const selectedEdge = useMemo(
    () => draft.edges.find((e) => e.id === selectedEdgeId) ?? null,
    [draft.edges, selectedEdgeId],
  );

  const snap = (v: number) => (snapToGrid ? Math.round(v / GRID_STEP) * GRID_STEP : Math.round(v));

  const appendNode = (node: CanvasNode) => {
    setDraft((prev) => ({ ...prev, nodes: [...prev.nodes, node] }));
    setSelectedNodeId(node.id);
    setSelectedEdgeId(null);
    setDirty(true);
    setJustSaved(false);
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
    setDraft((prev) => ({ ...prev, edges: [...prev.edges, newEdge] }));
    setSelectedEdgeId(newEdge.id);
    setConnectFromId(null);
    setDirty(true);
    setJustSaved(false);
  };

  const handleDeleteSelected = () => {
    if (selectedNodeId) {
      setDraft((prev) => ({
        ...prev,
        nodes: prev.nodes.filter((n) => n.id !== selectedNodeId),
        edges: prev.edges.filter(
          (e) => e.fromNode !== selectedNodeId && e.toNode !== selectedNodeId,
        ),
      }));
      setSelectedNodeId(null);
      setEditingNodeId(null);
      setDirty(true);
      setJustSaved(false);
    } else if (selectedEdgeId) {
      setDraft((prev) => ({
        ...prev,
        edges: prev.edges.filter((e) => e.id !== selectedEdgeId),
      }));
      setSelectedEdgeId(null);
      setDirty(true);
      setJustSaved(false);
    }
  };

  const handleUpdateNodeText = (nodeId: string, text: string) => {
    setDraft((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => {
        if (n.id !== nodeId) return n;
        if (n.kind === 'group') return { ...n, text, label: text };
        if (n.kind === 'link') return { ...n, text, url: text };
        return { ...n, text };
      }),
    }));
    setDirty(true);
    setJustSaved(false);
  };

  const handleUpdateNodeColor = (nodeId: string, color: string) => {
    setDraft((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => (n.id === nodeId ? { ...n, color } : n)),
    }));
    setDirty(true);
    setJustSaved(false);
  };

  const handleUpdateEdge = (edgeId: string, patch: Partial<CanvasEdge>) => {
    setDraft((prev) => ({
      ...prev,
      edges: prev.edges.map((e) => (e.id === edgeId ? { ...e, ...patch } : e)),
    }));
    setDirty(true);
    setJustSaved(false);
  };

  const handleSwitchCanvas = async (canvasId: string) => {
    if (!client || !canvasId) return;
    const loaded = await client.call('canvas.read', { canvasId });
    setDraft(loaded);
    setSelectedNodeId(null);
    setSelectedEdgeId(null);
    setDirty(false);
    setJustSaved(false);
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
    const saved = await saveCanvas(fresh);
    if (saved) setDraft(saved);
    const listRes = await client.call('canvas.list', {});
    setCanvasList(listRes.canvases);
    setDirty(false);
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const saved = await saveCanvas(draft);
      if (saved) {
        setDraft(saved);
      }
      setDirty(false);
      setJustSaved(true);
    } finally {
      setSaving(false);
    }
  };

  const handleExportSvg = () => {
    if (draft.nodes.length === 0) return;
    const minX = Math.min(...draft.nodes.map((n) => n.x)) - 24;
    const minY = Math.min(...draft.nodes.map((n) => n.y)) - 24;
    const maxX = Math.max(...draft.nodes.map((n) => n.x + n.width)) + 24;
    const maxY = Math.max(...draft.nodes.map((n) => n.y + n.height)) + 24;
    const w = Math.max(320, maxX - minX);
    const h = Math.max(240, maxY - minY);
    const esc = (s: string) =>
      s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
    const edgeSvg = draft.edges
      .map((e) => {
        const f = draft.nodes.find((n) => n.id === e.fromNode);
        const to = draft.nodes.find((n) => n.id === e.toNode);
        if (!f || !to) return '';
        const a = edgeAnchor(f, e.fromSide);
        const b = edgeAnchor(to, e.toSide);
        return `<line x1="${a.x - minX}" y1="${a.y - minY}" x2="${b.x - minX}" y2="${b.y - minY}" stroke="currentColor" stroke-width="2" />`;
      })
      .join('\n');
    const nodeSvg = draft.nodes
      .map(
        (n) =>
          `<rect x="${n.x - minX}" y="${n.y - minY}" width="${n.width}" height="${n.height}" rx="8" fill="none" stroke="currentColor" stroke-width="1.5" />\n<text x="${n.x - minX + 12}" y="${n.y - minY + 24}" fill="currentColor" font-size="14">${esc(n.text.slice(0, 80))}</text>`,
      )
      .join('\n');
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">\n${edgeSvg}\n${nodeSvg}\n</svg>`;
    const blob = new Blob([svg], { type: 'image/svg+xml;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${draft.title || 'canvas'}.svg`;
    a.click();
    URL.revokeObjectURL(url);
  };

  const handleZoomIn = () => setZoom((z) => Math.min(MAX_ZOOM, Number((z + 0.15).toFixed(2))));
  const handleZoomOut = () => setZoom((z) => Math.max(MIN_ZOOM, Number((z - 0.15).toFixed(2))));
  const handleZoomFit = () => {
    setZoom(1);
    setPan({ x: 0, y: 0 });
  };

  const handleBoardPointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    setSelectedNodeId(null);
    setSelectedEdgeId(null);
    setEditingNodeId(null);
    setConnectFromId(null);
    const startX = Number.isFinite(event.clientX) ? event.clientX : 0;
    const startY = Number.isFinite(event.clientY) ? event.clientY : 0;
    dragRef.current = {
      kind: 'pan',
      startX,
      startY,
      origX: pan.x,
      origY: pan.y,
    };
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
    if (connectFromId && connectFromId !== node.id) {
      handleConnectNode(node.id);
      return;
    }
    setSelectedNodeId(node.id);
    setSelectedEdgeId(null);
    const startX = Number.isFinite(event.clientX) ? event.clientX : 0;
    const startY = Number.isFinite(event.clientY) ? event.clientY : 0;
    dragRef.current = {
      kind: 'node',
      nodeId: node.id,
      startX,
      startY,
      origX: node.x,
      origY: node.y,
    };
  };

  const handleResizePointerDown = (
    event: React.PointerEvent<HTMLDivElement>,
    node: CanvasNode,
  ) => {
    event.stopPropagation();
    setSelectedNodeId(node.id);
    dragRef.current = {
      kind: 'resize',
      nodeId: node.id,
      startX: Number.isFinite(event.clientX) ? event.clientX : 0,
      startY: Number.isFinite(event.clientY) ? event.clientY : 0,
      origW: node.width,
      origH: node.height,
    };
  };

  const handleBoardPointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    const active = dragRef.current;
    if (!active) return;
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
      setDraft((prev) => ({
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
      setDirty(true);
      setJustSaved(false);
    } else {
      const dx = Math.round((clientX - active.startX) / zoom);
      const dy = Math.round((clientY - active.startY) / zoom);
      setDraft((prev) => ({
        ...prev,
        nodes: prev.nodes.map((n) =>
          n.id === active.nodeId
            ? { ...n, x: Math.max(0, snap(active.origX + dx)), y: Math.max(0, snap(active.origY + dy)) }
            : n,
        ),
      }));
      setDirty(true);
      setJustSaved(false);
    }
  };

  const handleBoardPointerUp = () => {
    dragRef.current = null;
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
              value={draft.id}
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
            {t('canvasStats', { nodes: draft.nodes.length, edges: draft.edges.length })}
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
                  variant={snapToGrid ? 'primary' : 'icon'}
                  size="sm"
                  aria-label={t('canvasSnapGrid')}
                  title={t('canvasSnapGrid')}
                  icon={<Grid size={14} />}
                  onClick={() => setSnapToGrid((s) => !s)}
                />
                <Button
                  variant="icon"
                  aria-label={t('canvasExportSvg')}
                  title={t('canvasExportSvg')}
                  icon={<Download size={14} />}
                  onClick={handleExportSvg}
                />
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
            className={`canvas-board ${snapToGrid ? 'canvas-board--grid' : ''}`.trim()}
            data-testid="canvas-board"
            onPointerDown={handleBoardPointerDown}
            onPointerMove={handleBoardPointerMove}
            onPointerUp={handleBoardPointerUp}
            onPointerLeave={handleBoardPointerUp}
          >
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
                        setSelectedNodeId(null);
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

              {orderedNodes.map((node) => {
                const selected = node.id === selectedNodeId;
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
                      if (connectFromId && connectFromId !== node.id) {
                        handleConnectNode(node.id);
                      } else {
                        setSelectedNodeId(node.id);
                        setSelectedEdgeId(null);
                      }
                    }}
                    onDoubleClick={(e) => {
                      e.stopPropagation();
                      setSelectedNodeId(node.id);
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
                          onBlur={() => setEditingNodeId(null)}
                          onKeyDown={(e) => {
                            if (
                              e.key === 'Escape' ||
                              ((e.ctrlKey || e.metaKey) && e.key === 'Enter')
                            ) {
                              e.preventDefault();
                              setEditingNodeId(null);
                            }
                          }}
                        />
                      ) : (
                        <div className="canvas-node__text voice-reading" title={t('canvasEditHint')}>
                          {isGroup ? (node.label ?? node.text) : node.text}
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

            {draft.nodes.length === 0 ? (
              <div className="drawing-empty-hint">{t('canvasEmptyHint')}</div>
            ) : null}
          </div>
        </>
      )}
    </div>
  );
}
