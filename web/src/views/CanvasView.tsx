import {
  Check,
  FileText,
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
import type { CanvasDocument, CanvasNode } from '@/rpc';
import { useViewport } from '@/shell/useViewport';
import { useAppStore } from '@/store/appStore';
import { DrawingBoard } from './DrawingBoard';

type BoardMode = 'canvas' | 'sketch';

const NODE_COLORS = ['default', 'accent', 'link', 'agent', 'success', 'warning'] as const;

const MIN_ZOOM = 0.5;
const MAX_ZOOM = 2.0;

export function CanvasView() {
  const { t } = useI18n();
  const activeCanvas = useAppStore((s) => s.activeCanvas);
  const tree = useAppStore((s) => s.tree);
  const saveCanvas = useAppStore((s) => s.saveCanvas);
  const openPage = useAppStore((s) => s.openPage);
  const { usesPill: compact } = useViewport();

  const [mode, setMode] = useState<BoardMode>('canvas');
  const [mobileToolsOpen, setMobileToolsOpen] = useState(false);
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
  const [editingNodeId, setEditingNodeId] = useState<string | null>(null);
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [justSaved, setJustSaved] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });

  const dragRef = useRef<
    | { kind: 'pan'; startX: number; startY: number; origX: number; origY: number }
    | { kind: 'node'; nodeId: string; startX: number; startY: number; origX: number; origY: number }
    | null
  >(null);
  const newNodeSeqRef = useRef(0);

  useEffect(() => {
    if (activeCanvas) {
      setDraft(activeCanvas);
      setDirty(false);
    }
  }, [activeCanvas]);

  const pageTitleMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const folder of tree?.folders ?? []) {
      for (const page of folder.pages) {
        map.set(page.id, page.title);
      }
    }
    return map;
  }, [tree]);

  const selectedNode = useMemo(
    () => draft.nodes.find((n) => n.id === selectedNodeId) ?? null,
    [draft.nodes, selectedNodeId],
  );

  const handleAddCard = () => {
    newNodeSeqRef.current += 1;
    const idx = draft.nodes.length + newNodeSeqRef.current;
    const newNode: CanvasNode = {
      id: `cn-new-${Date.now()}-${newNodeSeqRef.current}`,
      x: 90 + (idx % 4) * 56,
      y: 90 + (idx % 3) * 48,
      width: 220,
      height: 104,
      text: t('canvasNewCardText'),
      color: 'default',
    };
    setDraft((prev) => ({
      ...prev,
      nodes: [...prev.nodes, newNode],
    }));
    setSelectedNodeId(newNode.id);
    setDirty(true);
    setJustSaved(false);
  };

  const handleDeleteSelected = () => {
    if (!selectedNodeId) return;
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
  };

  const handleUpdateNodeText = (nodeId: string, text: string) => {
    setDraft((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => (n.id === nodeId ? { ...n, text } : n)),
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

  const handleZoomIn = () => setZoom((z) => Math.min(MAX_ZOOM, Number((z + 0.15).toFixed(2))));
  const handleZoomOut = () => setZoom((z) => Math.max(MIN_ZOOM, Number((z - 0.15).toFixed(2))));
  const handleZoomFit = () => {
    setZoom(1);
    setPan({ x: 0, y: 0 });
  };

  const handleBoardPointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    setSelectedNodeId(null);
    setEditingNodeId(null);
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
    if (target?.closest('textarea, button')) {
      return;
    }
    event.stopPropagation();
    setSelectedNodeId(node.id);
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
    } else {
      const dx = Math.round((clientX - active.startX) / zoom);
      const dy = Math.round((clientY - active.startY) / zoom);
      setDraft((prev) => ({
        ...prev,
        nodes: prev.nodes.map((n) =>
          n.id === active.nodeId
            ? { ...n, x: Math.max(0, active.origX + dx), y: Math.max(0, active.origY + dy) }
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
                loading={saving}
                icon={justSaved && !dirty ? <Check size={14} /> : <Save size={14} />}
                onClick={() => void handleSave()}
              >
                {t('canvasSave')}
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
                <div className="drawing-swatches" role="group" aria-label={t('canvasCardColorAria')}>
                  {NODE_COLORS.map((color) => (
                    <button
                      key={color}
                      type="button"
                      className={`canvas-color-dot canvas-color-dot--${color} ${
                        (selectedNode.color ?? 'default') === color ? 'canvas-color-dot--active' : ''
                      }`.trim()}
                      aria-label={color}
                      aria-pressed={(selectedNode.color ?? 'default') === color}
                      onClick={() => handleUpdateNodeColor(selectedNode.id, color)}
                    />
                  ))}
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
            ) : null}

            {!compact || mobileToolsOpen ? (
            <div className="canvas-toolbar__group">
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

          <div
            className="canvas-board"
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
                  const x1 = from.x + from.width / 2;
                  const y1 = from.y + from.height / 2;
                  const x2 = to.x + to.width / 2;
                  const y2 = to.y + to.height / 2;
                  const midX = (x1 + x2) / 2;
                  const midY = (y1 + y2) / 2;
                  return (
                    <g key={edge.id} data-edge-id={edge.id}>
                      <line
                        x1={x1}
                        y1={y1}
                        x2={x2}
                        y2={y2}
                        className="canvas-edge-line"
                        markerEnd="url(#canvas-arrowhead)"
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

              {draft.nodes.map((node) => {
                const selected = node.id === selectedNodeId;
                const editing = node.id === editingNodeId;
                const linkedTitle = node.pageId
                  ? (pageTitleMap.get(node.pageId) ?? t('canvasOpenLinkedPage'))
                  : null;
                return (
                  <div
                    key={node.id}
                    data-testid={`canvas-node-${node.id}`}
                    data-selected={selected ? 'true' : 'false'}
                    className={`canvas-node canvas-node--${node.color ?? 'default'} ${
                      selected ? 'canvas-node--selected' : ''
                    }`.trim()}
                    style={{
                      left: node.x,
                      top: node.y,
                      width: node.width,
                      minHeight: node.height,
                    }}
                    onPointerDown={(e) => handleNodePointerDown(e, node)}
                    onClick={(e) => {
                      e.stopPropagation();
                      setSelectedNodeId(node.id);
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
                            if (e.key === 'Escape' || ((e.ctrlKey || e.metaKey) && e.key === 'Enter')) {
                              e.preventDefault();
                              setEditingNodeId(null);
                            }
                          }}
                        />
                      ) : (
                        <div className="canvas-node__text voice-reading" title={t('canvasEditHint')}>
                          {node.text}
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
                          <span>{linkedTitle}</span>
                        </button>
                      ) : null}
                    </div>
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
