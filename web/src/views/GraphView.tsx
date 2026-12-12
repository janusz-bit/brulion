import {
  ExternalLink,
  Minus,
  Palette,
  Play,
  Plus,
  RotateCcw,
  Search,
  SlidersHorizontal,
  Square,
  Trash2,
  X,
} from 'lucide-react';
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type WheelEvent,
} from 'react';
import { Badge, Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { GraphColorGroupDto, GraphDataResult, PageDetail } from '@/rpc';
import { useViewport } from '@/shell/useViewport';
import { useAppStore } from '@/store/appStore';

const GROUP_COLOR_OPTIONS: Array<{ value: string; label: string }> = [
  { value: 'var(--brulion-accent)', label: 'Accent' },
  { value: 'var(--brulion-success)', label: 'Green' },
  { value: 'var(--brulion-warning-text)', label: 'Amber' },
  { value: 'var(--brulion-danger)', label: 'Red' },
  { value: 'var(--brulion-agent)', label: 'Violet' },
  { value: 'var(--brulion-link)', label: 'Blue' },
];

const VIEWBOX_W = 440;
const VIEWBOX_H = 320;
const VIEWBOX_CX = VIEWBOX_W / 2;
const VIEWBOX_CY = VIEWBOX_H / 2;
const MIN_ZOOM = 0.5;
const MAX_ZOOM = 2.5;
const ZOOM_STEP = 0.25;

type DepthLevel = 1 | 2 | 3; // 1 hop, 2 hops, 3 = All

function clampZoom(value: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round(value * 100) / 100));
}

function normalizeGraphText(input: string): string {
  return input
    .toLowerCase()
    .replaceAll('ł', 'l')
    .replaceAll('ß', 'ss')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');
}

type DragInteraction =
  | {
      kind: 'pan';
      pointerId: number;
      startClientX: number;
      startClientY: number;
      originPanX: number;
      originPanY: number;
    }
  | {
      kind: 'node';
      nodeId: string;
      pointerId: number;
      startClientX: number;
      startClientY: number;
      originX: number;
      originY: number;
      moved: boolean;
    };

export function GraphView() {
  const { t } = useI18n();
  const storeGraph = useAppStore((s) => s.graph);
  const activePageId = useAppStore((s) => s.activePageId);
  const tags = useAppStore((s) => s.tags);
  const client = useAppStore((s) => s.client);
  const openPage = useAppStore((s) => s.openPage);
  const pushToast = useAppStore((s) => s.pushToast);
  const { usesPill: compact } = useViewport();

  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState('');
  const [selectedTag, setSelectedTag] = useState('');
  const [depth, setDepth] = useState<DepthLevel>(3);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [isPanning, setIsPanning] = useState(false);
  const [mobileFiltersOpen, setMobileFiltersOpen] = useState(false);
  const [nodePositions, setNodePositions] = useState<Record<string, { x: number; y: number }>>({});

  // Obsidian Graph parity state
  const [localOnly, setLocalOnly] = useState(false);
  const [showTags, setShowTags] = useState(false);
  const [showAttachments, setShowAttachments] = useState(false);
  const [showOrphans, setShowOrphans] = useState(true);
  const [showArrows, setShowArrows] = useState(false);
  const [colorGroupsOpen, setColorGroupsOpen] = useState(false);
  const [colorGroups, setColorGroups] = useState<GraphColorGroupDto[]>(
    () => storeGraph.colorGroups ?? storeGraph.config?.colorGroups ?? [],
  );
  const [newGroupQuery, setNewGroupQuery] = useState('');
  const [newGroupColor, setNewGroupColor] = useState(GROUP_COLOR_OPTIONS[0]!.value);
  const [centerStrength, setCenterStrength] = useState(
    () => storeGraph.config?.centerStrength ?? 0.4,
  );
  const [repelStrength, setRepelStrength] = useState(
    () => storeGraph.config?.repelStrength ?? 10,
  );
  const [linkStrength, setLinkStrength] = useState(() => storeGraph.config?.linkStrength ?? 0.6);
  const [remoteGraph, setRemoteGraph] = useState<GraphDataResult | null>(null);
  const [configVersion, setConfigVersion] = useState(0);
  const [timelapseActive, setTimelapseActive] = useState(false);
  const [timelapseStep, setTimelapseStep] = useState<number>(0);

  const [previewPage, setPreviewPage] = useState<PageDetail | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);

  const svgRef = useRef<SVGSVGElement | null>(null);
  const dragRef = useRef<DragInteraction | null>(null);
  const suppressClickNodeIdRef = useRef<string | null>(null);

  const needsCustomFetch =
    localOnly || showTags || showAttachments || !showOrphans || colorGroups.length > 0 || configVersion > 0;

  useEffect(() => {
    if (!client || !needsCustomFetch) {
      setRemoteGraph(null);
      return;
    }
    let cancelled = false;
    const centerId = localOnly ? selectedNodeId ?? activePageId ?? undefined : undefined;
    void client
      .call('graph.data', {
        centerPageId: centerId,
        depth: localOnly ? (depth === 3 ? 2 : depth) : undefined,
        includeTags: showTags,
        includeAttachments: showAttachments,
        includeOrphans: showOrphans,
        incoming: true,
        outgoing: true,
        neighborLinks: true,
      })
      .then((res) => {
        if (!cancelled) setRemoteGraph(res);
      })
      .catch(() => {
        if (!cancelled) setRemoteGraph(null);
      });
    return () => {
      cancelled = true;
    };
  }, [
    client,
    needsCustomFetch,
    localOnly,
    selectedNodeId,
    activePageId,
    depth,
    showTags,
    showAttachments,
    showOrphans,
    configVersion,
  ]);

  const graph = remoteGraph ?? storeGraph;

  const saveGraphSettings = async (nextGroups: GraphColorGroupDto[]) => {
    setColorGroups(nextGroups);
    if (!client) return;
    try {
      await client.call('graph.saveConfig', {
        config: {
          colorGroups: nextGroups,
          showTags,
          showAttachments,
          showOrphans,
          showArrows,
          centerStrength,
          repelStrength,
          linkStrength,
          linkDistance: 120,
        },
      });
      setConfigVersion((v) => v + 1);
    } catch (err) {
      pushToast({ id: `graph-cfg-${Date.now()}`, message: String(err), tone: 'danger' });
    }
  };

  const handleAddColorGroup = () => {
    const q = newGroupQuery.trim();
    if (!q) return;
    const next = [...colorGroups, { query: q, color: newGroupColor }];
    setNewGroupQuery('');
    void saveGraphSettings(next);
  };

  const handleRemoveColorGroup = (idx: number) => {
    const next = colorGroups.filter((_, i) => i !== idx);
    void saveGraphSettings(next);
  };

  const runForceStep = () => {
    const nodes = graph.nodes;
    if (nodes.length === 0) return;
    const coords = new Map<string, { x: number; y: number }>();
    for (const n of nodes) {
      const ov = nodePositions[n.id];
      coords.set(n.id, { x: ov ? ov.x : n.x, y: ov ? ov.y : n.y });
    }
    const ids = nodes.map((n) => n.id);
    for (let iter = 0; iter < 12; iter += 1) {
      const forces = new Map<string, { fx: number; fy: number }>();
      for (const id of ids) forces.set(id, { fx: 0, fy: 0 });
      // Repulsion
      for (let i = 0; i < ids.length; i += 1) {
        for (let j = i + 1; j < ids.length; j += 1) {
          const a = coords.get(ids[i]!)!;
          const b = coords.get(ids[j]!)!;
          const dx = a.x - b.x;
          const dy = a.y - b.y;
          const dist = Math.max(12, Math.hypot(dx, dy));
          const mag = (repelStrength * 28) / (dist * dist);
          const fx = (dx / dist) * mag;
          const fy = (dy / dist) * mag;
          forces.get(ids[i]!)!.fx += fx;
          forces.get(ids[i]!)!.fy += fy;
          forces.get(ids[j]!)!.fx -= fx;
          forces.get(ids[j]!)!.fy -= fy;
        }
      }
      // Edge attraction
      for (const edge of graph.edges) {
        const a = coords.get(edge.source);
        const b = coords.get(edge.target);
        if (!a || !b) continue;
        const dx = b.x - a.x;
        const dy = b.y - a.y;
        const dist = Math.max(1, Math.hypot(dx, dy));
        const desired = 78;
        const pull = (dist - desired) * linkStrength * 0.05;
        const fx = (dx / dist) * pull;
        const fy = (dy / dist) * pull;
        forces.get(edge.source)!.fx += fx;
        forces.get(edge.source)!.fy += fy;
        forces.get(edge.target)!.fx -= fx;
        forces.get(edge.target)!.fy -= fy;
      }
      // Center gravity
      for (const id of ids) {
        const pos = coords.get(id)!;
        const f = forces.get(id)!;
        f.fx += (VIEWBOX_CX - pos.x) * centerStrength * 0.04;
        f.fy += (VIEWBOX_CY - pos.y) * centerStrength * 0.04;
        pos.x = Math.max(36, Math.min(VIEWBOX_W - 36, pos.x + Math.max(-14, Math.min(14, f.fx))));
        pos.y = Math.max(30, Math.min(VIEWBOX_H - 30, pos.y + Math.max(-14, Math.min(14, f.fy))));
      }
    }
    const nextPositions: Record<string, { x: number; y: number }> = {};
    for (const [id, pos] of coords) {
      nextPositions[id] = { x: Math.round(pos.x), y: Math.round(pos.y) };
    }
    setNodePositions(nextPositions);
  };

  // Time-lapse timer
  useEffect(() => {
    if (!timelapseActive) return;
    const total = graph.nodes.length;
    if (total === 0) {
      setTimelapseActive(false);
      return;
    }
    const timer = window.setInterval(() => {
      setTimelapseStep((prev) => {
        if (prev >= total) {
          setTimelapseActive(false);
          return total;
        }
        return prev + 1;
      });
    }, 350);
    return () => window.clearInterval(timer);
  }, [timelapseActive, graph.nodes.length]);

  // Map each pageId -> its tags (from store tags index)
  const nodeTagsMap = useMemo(() => {
    const map = new Map<string, string[]>();
    for (const entry of tags) {
      for (const pageId of entry.pageIds) {
        const list = map.get(pageId);
        if (list) {
          if (!list.includes(entry.name)) list.push(entry.name);
        } else {
          map.set(pageId, [entry.name]);
        }
      }
    }
    return map;
  }, [tags]);

  // Build undirected adjacency map for depth BFS and neighborhood highlighting
  const adjacency = useMemo(() => {
    const map = new Map<string, Set<string>>();
    for (const node of graph.nodes) {
      map.set(node.id, new Set());
    }
    for (const edge of graph.edges) {
      if (!map.has(edge.source)) map.set(edge.source, new Set());
      if (!map.has(edge.target)) map.set(edge.target, new Set());
      map.get(edge.source)!.add(edge.target);
      map.get(edge.target)!.add(edge.source);
    }
    return map;
  }, [graph]);

  // Clear stale selection if graph changes and node disappears
  useEffect(() => {
    if (selectedNodeId && !graph.nodes.some((n) => n.id === selectedNodeId)) {
      setSelectedNodeId(null);
      setPreviewPage(null);
    }
  }, [graph.nodes, selectedNodeId]);

  // Load live page preview whenever a page node is selected (never leaving graph until "Open page")
  const selectedNodeRecord = useMemo(
    () => (selectedNodeId ? graph.nodes.find((n) => n.id === selectedNodeId) ?? null : null),
    [graph.nodes, selectedNodeId],
  );
  const selectedNodeIsNonPage = Boolean(
    selectedNodeRecord &&
      (selectedNodeRecord.kind === 'tag' ||
        selectedNodeRecord.kind === 'attachment' ||
        selectedNodeRecord.id.startsWith('tag:') ||
        selectedNodeRecord.id.startsWith('attachment:')),
  );

  useEffect(() => {
    if (!selectedNodeId || !client || selectedNodeIsNonPage) {
      setPreviewPage(null);
      setPreviewLoading(false);
      return;
    }
    let cancelled = false;
    setPreviewLoading(true);
    void client
      .call('page.read', { pageId: selectedNodeId })
      .then((detail) => {
        if (!cancelled) {
          setPreviewPage(detail);
          setPreviewLoading(false);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setPreviewPage(null);
          setPreviewLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [selectedNodeId, client, selectedNodeIsNonPage]);

  const depthAnchorId = useMemo(() => {
    if (selectedNodeId && graph.nodes.some((n) => n.id === selectedNodeId)) {
      return selectedNodeId;
    }
    return graph.nodes.find((n) => n.isToday)?.id ?? graph.nodes[0]?.id ?? null;
  }, [selectedNodeId, graph.nodes]);

  const depthAllowedIds = useMemo(() => {
    if (depth === 3 || !depthAnchorId) return null;
    const visited = new Set<string>([depthAnchorId]);
    let frontier = [depthAnchorId];
    for (let hop = 0; hop < depth; hop += 1) {
      const next: string[] = [];
      for (const id of frontier) {
        for (const neighbor of adjacency.get(id) ?? []) {
          if (!visited.has(neighbor)) {
            visited.add(neighbor);
            next.push(neighbor);
          }
        }
      }
      frontier = next;
    }
    return visited;
  }, [depth, depthAnchorId, adjacency]);

  const normalizedQuery = normalizeGraphText(searchQuery.trim());

  const timelapseAllowedIds = useMemo(() => {
    if (!timelapseActive) return null;
    const ordered = [...graph.nodes].sort((a, b) => (a.mtime ?? 0) - (b.mtime ?? 0));
    return new Set(ordered.slice(0, Math.max(1, timelapseStep)).map((n) => n.id));
  }, [timelapseActive, timelapseStep, graph.nodes]);

  const visibleNodes = useMemo(() => {
    return graph.nodes.filter((node) => {
      if (timelapseAllowedIds && !timelapseAllowedIds.has(node.id)) {
        return false;
      }
      if (depthAllowedIds && !depthAllowedIds.has(node.id)) {
        return false;
      }
      if (selectedTag) {
        const nodeTags = nodeTagsMap.get(node.id) ?? [];
        if (!nodeTags.includes(selectedTag)) {
          return false;
        }
      }
      if (normalizedQuery) {
        const nodeTags = nodeTagsMap.get(node.id) ?? [];
        const hay = normalizeGraphText(`${node.title} ${nodeTags.join(' ')}`);
        if (!hay.includes(normalizedQuery)) {
          return false;
        }
      }
      return true;
    });
  }, [graph.nodes, timelapseAllowedIds, depthAllowedIds, selectedTag, nodeTagsMap, normalizedQuery]);

  const visibleNodeIds = useMemo(() => new Set(visibleNodes.map((n) => n.id)), [visibleNodes]);

  const visibleEdges = useMemo(
    () =>
      graph.edges.filter(
        (edge) => visibleNodeIds.has(edge.source) && visibleNodeIds.has(edge.target),
      ),
    [graph.edges, visibleNodeIds],
  );

  const positionedNodes = useMemo(
    () =>
      visibleNodes.map((node) => {
        const override = nodePositions[node.id];
        return {
          ...node,
          px: override ? override.x : node.x,
          py: override ? override.y : node.y,
        };
      }),
    [visibleNodes, nodePositions],
  );

  const positionedById = useMemo(
    () => new Map(positionedNodes.map((node) => [node.id, node])),
    [positionedNodes],
  );

  const activeFocusId = hoveredId ?? selectedNodeId;
  const neighborIds = useMemo(() => {
    const set = new Set<string>();
    if (!activeFocusId) return set;
    set.add(activeFocusId);
    for (const neighbor of adjacency.get(activeFocusId) ?? []) {
      set.add(neighbor);
    }
    return set;
  }, [activeFocusId, adjacency]);

  const selectedNode = useMemo(
    () => (selectedNodeId ? graph.nodes.find((n) => n.id === selectedNodeId) ?? null : null),
    [graph.nodes, selectedNodeId],
  );

  const nodeById = useMemo(() => new Map(graph.nodes.map((n) => [n.id, n])), [graph.nodes]);

  const { incomingLinks, outgoingLinks } = useMemo(() => {
    if (!selectedNodeId) {
      return {
        incomingLinks: [] as Array<{ id: string; title: string }>,
        outgoingLinks: [] as Array<{ id: string; title: string }>,
      };
    }
    const incoming: Array<{ id: string; title: string }> = [];
    const outgoing: Array<{ id: string; title: string }> = [];
    for (const edge of graph.edges) {
      if (edge.target === selectedNodeId) {
        const src = nodeById.get(edge.source);
        if (src) incoming.push({ id: src.id, title: src.title });
      } else if (edge.source === selectedNodeId) {
        const tgt = nodeById.get(edge.target);
        if (tgt) outgoing.push({ id: tgt.id, title: tgt.title });
      }
    }
    return { incomingLinks: incoming, outgoingLinks: outgoing };
  }, [selectedNodeId, graph.edges, nodeById]);

  const previewTags = useMemo(() => {
    if (!selectedNodeId) return [];
    const merged = new Set<string>([
      ...(nodeTagsMap.get(selectedNodeId) ?? []),
      ...(previewPage?.tags ?? []),
    ]);
    return Array.from(merged);
  }, [selectedNodeId, nodeTagsMap, previewPage]);

  const previewBlocks = useMemo(() => {
    if (!previewPage) return [];
    return previewPage.blocks.filter((block) => block.text.trim().length > 0).slice(0, 5);
  }, [previewPage]);

  const getSvgScale = () => {
    const rect = svgRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0 || rect.height <= 0) {
      return { sx: 1, sy: 1 };
    }
    return {
      sx: VIEWBOX_W / rect.width,
      sy: VIEWBOX_H / rect.height,
    };
  };

  const handleCanvasPointerDown = (event: PointerEvent<SVGSVGElement>) => {
    if (typeof event.button === 'number' && event.button !== 0) return;
    if ((event.target as Element | null)?.closest('[data-graph-node]')) return;
    dragRef.current = {
      kind: 'pan',
      pointerId: event.pointerId,
      startClientX: event.clientX,
      startClientY: event.clientY,
      originPanX: pan.x,
      originPanY: pan.y,
    };
    setIsPanning(true);
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // Ignore synthetic PointerEvents without active capture support.
    }
  };

  const handleNodePointerDown = (
    event: PointerEvent<SVGGElement>,
    nodeId: string,
    px: number,
    py: number,
  ) => {
    if (typeof event.button === 'number' && event.button !== 0) return;
    event.stopPropagation();
    dragRef.current = {
      kind: 'node',
      nodeId,
      pointerId: event.pointerId,
      startClientX: event.clientX,
      startClientY: event.clientY,
      originX: px,
      originY: py,
      moved: false,
    };
    try {
      svgRef.current?.setPointerCapture(event.pointerId);
    } catch {
      // Ignore synthetic PointerEvents without active capture support.
    }
  };

  const handleCanvasPointerMove = (event: PointerEvent<SVGSVGElement>) => {
    const drag = dragRef.current;
    if (!drag) return;
    const { sx, sy } = getSvgScale();
    const dx = (event.clientX - drag.startClientX) * sx;
    const dy = (event.clientY - drag.startClientY) * sy;

    if (drag.kind === 'pan') {
      setPan({ x: drag.originPanX + dx, y: drag.originPanY + dy });
    } else {
      if (Math.hypot(event.clientX - drag.startClientX, event.clientY - drag.startClientY) > 4) {
        drag.moved = true;
      }
      if (drag.moved) {
        const nextX = Math.max(24, Math.min(VIEWBOX_W - 24, drag.originX + dx / zoom));
        const nextY = Math.max(24, Math.min(VIEWBOX_H - 24, drag.originY + dy / zoom));
        setNodePositions((prev) => ({
          ...prev,
          [drag.nodeId]: { x: Math.round(nextX), y: Math.round(nextY) },
        }));
      }
    }
  };

  const handleCanvasPointerUp = (event: PointerEvent<SVGSVGElement>) => {
    const drag = dragRef.current;
    dragRef.current = null;
    setIsPanning(false);
    try {
      event.currentTarget.releasePointerCapture(event.pointerId);
    } catch {
      // Ignore synthetic PointerEvents without active capture.
    }
    if (drag?.kind === 'node' && drag.moved) {
      const draggedId = drag.nodeId;
      suppressClickNodeIdRef.current = draggedId;
      window.setTimeout(() => {
        if (suppressClickNodeIdRef.current === draggedId) {
          suppressClickNodeIdRef.current = null;
        }
      }, 0);
    }
  };

  const handleWheel = (event: WheelEvent<SVGSVGElement>) => {
    event.preventDefault();
    const delta = event.deltaY < 0 ? 0.15 : -0.15;
    setZoom((prev) => clampZoom(prev + delta));
  };

  const handleSelectNode = (nodeId: string) => {
    if (suppressClickNodeIdRef.current === nodeId) {
      suppressClickNodeIdRef.current = null;
      return;
    }
    setSelectedNodeId(nodeId);
  };

  const handleNodeKeyDown = (event: KeyboardEvent<SVGGElement>, nodeId: string) => {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      setSelectedNodeId(nodeId);
    }
  };

  const handleResetView = () => {
    setZoom(1);
    setPan({ x: 0, y: 0 });
    setNodePositions({});
    suppressClickNodeIdRef.current = null;
  };

  const zoomPercent = Math.round(zoom * 100);
  const activeFilterCount =
    (searchQuery.trim().length > 0 ? 1 : 0) + (selectedTag ? 1 : 0) + (depth !== 3 ? 1 : 0);
  const canvasTransform = `translate(${VIEWBOX_CX + pan.x} ${VIEWBOX_CY + pan.y}) scale(${zoom}) translate(${-VIEWBOX_CX} ${-VIEWBOX_CY})`;

  return (
    <div className="view-container view-container--wide" data-testid="graph-view">
      <div className="view-header">
        <div>
          <h1 className="view-title">{t('navGraph')}</h1>
          <p className="view-subtitle">{t('graphSubtitle')}</p>
        </div>
        <div className="graph-header-actions">
          <Badge data-testid="graph-stats-badge">
            {t('graphNodesCount', { nodes: visibleNodes.length, edges: visibleEdges.length })}
          </Badge>
          {compact && graph.nodes.length > 0 ? (
            <Button
              type="button"
              variant={mobileFiltersOpen || activeFilterCount > 0 ? 'primary' : 'secondary'}
              size="sm"
              data-testid="graph-mobile-filters-toggle"
              aria-expanded={mobileFiltersOpen}
              icon={<SlidersHorizontal size={14} />}
              onClick={() => setMobileFiltersOpen((prev) => !prev)}
            >
              {t('graphFiltersToggle')}
              {activeFilterCount > 0 ? ` (${activeFilterCount})` : ''}
            </Button>
          ) : null}
        </div>
      </div>

      {graph.nodes.length === 0 ? (
        <EmptyState message={t('localGraphEmpty')} />
      ) : (
        <>
          {!compact || mobileFiltersOpen ? (
          <div className="graph-cockpit-toolbar" data-testid="graph-cockpit-toolbar">
            <div className="graph-cockpit-search">
              <Search size={14} className="graph-cockpit-search__icon" aria-hidden="true" />
              <input
                type="search"
                className="b-field graph-cockpit-search__input"
                data-testid="graph-search-input"
                placeholder={t('graphSearchPlaceholder')}
                aria-label={t('graphSearchPlaceholder')}
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
              />
            </div>

            <select
              className="b-field graph-cockpit-tag-select"
              data-testid="graph-tag-filter"
              aria-label={t('graphTagFilterAria')}
              value={selectedTag}
              onChange={(e) => setSelectedTag(e.target.value)}
            >
              <option value="">{t('graphTagAll')}</option>
              {tags.map((tagEntry) => (
                <option key={tagEntry.name} value={tagEntry.name}>
                  #{tagEntry.name} ({tagEntry.count})
                </option>
              ))}
            </select>

            <div className="graph-cockpit-depth">
              <span>{t('graphDepthLabel')}</span>
              <input
                type="range"
                min={1}
                max={3}
                step={1}
                className="graph-cockpit-depth__slider"
                data-testid="graph-depth-slider"
                aria-label={t('graphDepthLabel')}
                value={depth}
                onChange={(e) => setDepth(Number(e.target.value) as DepthLevel)}
              />
              <div className="graph-cockpit-depth__steps" role="group" aria-label={t('graphDepthLabel')}>
                {([1, 2, 3] as const).map((level) => (
                  <button
                    key={level}
                    type="button"
                    className={`graph-cockpit-depth__step ${depth === level ? 'graph-cockpit-depth__step--active' : ''}`.trim()}
                    data-testid={level === 3 ? 'graph-depth-all' : `graph-depth-${level}`}
                    aria-pressed={depth === level}
                    onClick={() => setDepth(level)}
                  >
                    {level === 3 ? t('graphDepthAll') : String(level)}
                  </button>
                ))}
              </div>
            </div>

            <div className="graph-cockpit-zoom">
              <Button
                type="button"
                variant="icon"
                size="sm"
                aria-label={t('graphZoomOut')}
                data-testid="graph-zoom-out"
                disabled={zoom <= MIN_ZOOM}
                icon={<Minus size={14} />}
                onClick={() => setZoom((prev) => clampZoom(prev - ZOOM_STEP))}
              />
              <span className="voice-meta graph-cockpit-zoom__pct" data-testid="graph-zoom-indicator">
                {zoomPercent}%
              </span>
              <Button
                type="button"
                variant="icon"
                size="sm"
                aria-label={t('graphZoomIn')}
                data-testid="graph-zoom-in"
                disabled={zoom >= MAX_ZOOM}
                icon={<Plus size={14} />}
                onClick={() => setZoom((prev) => clampZoom(prev + ZOOM_STEP))}
              />
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="graph-zoom-reset"
                icon={<RotateCcw size={13} />}
                onClick={handleResetView}
              >
                {t('graphZoomReset')}
              </Button>
            </div>
          </div>
          ) : null}

          {!compact || mobileFiltersOpen ? (
            <div className="graph-obsidian-bar" data-testid="graph-obsidian-bar">
              <label className="graph-obsidian-check">
                <input
                  type="checkbox"
                  checked={localOnly}
                  data-testid="graph-local-toggle"
                  onChange={(e) => setLocalOnly(e.target.checked)}
                />
                <span>{t('graphLocalToggle')}</span>
              </label>
              <label className="graph-obsidian-check">
                <input
                  type="checkbox"
                  checked={showTags}
                  data-testid="graph-show-tags"
                  onChange={(e) => setShowTags(e.target.checked)}
                />
                <span>{t('graphShowTags')}</span>
              </label>
              <label className="graph-obsidian-check">
                <input
                  type="checkbox"
                  checked={showAttachments}
                  data-testid="graph-show-attachments"
                  onChange={(e) => setShowAttachments(e.target.checked)}
                />
                <span>{t('graphShowAttachments')}</span>
              </label>
              <label className="graph-obsidian-check">
                <input
                  type="checkbox"
                  checked={showOrphans}
                  data-testid="graph-show-orphans"
                  onChange={(e) => setShowOrphans(e.target.checked)}
                />
                <span>{t('graphShowOrphans')}</span>
              </label>
              <label className="graph-obsidian-check">
                <input
                  type="checkbox"
                  checked={showArrows}
                  data-testid="graph-show-arrows"
                  onChange={(e) => setShowArrows(e.target.checked)}
                />
                <span>{t('graphShowArrows')}</span>
              </label>

              <Button
                type="button"
                variant={colorGroupsOpen ? 'primary' : 'secondary'}
                size="sm"
                icon={<Palette size={13} />}
                data-testid="graph-color-groups-btn"
                onClick={() => setColorGroupsOpen((v) => !v)}
              >
                {t('graphColorGroupsTitle')}
                {colorGroups.length > 0 ? ` (${colorGroups.length})` : ''}
              </Button>

              <Button
                type="button"
                variant={timelapseActive ? 'primary' : 'secondary'}
                size="sm"
                icon={timelapseActive ? <Square size={12} /> : <Play size={12} />}
                data-testid="graph-timelapse-btn"
                onClick={() => {
                  if (timelapseActive) {
                    setTimelapseActive(false);
                  } else {
                    setTimelapseStep(1);
                    setTimelapseActive(true);
                  }
                }}
              >
                {t('graphTimelapseBtn')}
              </Button>
            </div>
          ) : null}

          {colorGroupsOpen ? (
            <div className="graph-groups-panel" data-testid="graph-groups-panel">
              <div className="graph-groups-panel__row">
                <input
                  type="text"
                  className="b-field"
                  placeholder="tag:#work or path:Projects"
                  value={newGroupQuery}
                  onChange={(e) => setNewGroupQuery(e.target.value)}
                />
                <select
                  className="b-field"
                  value={newGroupColor}
                  onChange={(e) => setNewGroupColor(e.target.value)}
                >
                  {GROUP_COLOR_OPTIONS.map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
                <Button variant="primary" size="sm" onClick={handleAddColorGroup}>
                  {t('graphAddGroup')}
                </Button>
              </div>
              {colorGroups.length > 0 ? (
                <div className="graph-groups-list">
                  {colorGroups.map((g, idx) => (
                    <span key={`${g.query}-${idx}`} className="graph-group-pill">
                      <span
                        className="graph-group-swatch"
                        style={{ backgroundColor: g.color }}
                        aria-hidden="true"
                      />
                      <span>{g.query}</span>
                      <button
                        type="button"
                        className="graph-group-del"
                        aria-label={t('delete')}
                        onClick={() => handleRemoveColorGroup(idx)}
                      >
                        <Trash2 size={11} />
                      </button>
                    </span>
                  ))}
                </div>
              ) : null}
              <div className="graph-forces-row">
                <label className="graph-force-slider">
                  <span>Center ({centerStrength.toFixed(1)})</span>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.1}
                    value={centerStrength}
                    onChange={(e) => setCenterStrength(Number(e.target.value))}
                  />
                </label>
                <label className="graph-force-slider">
                  <span>Repel ({repelStrength})</span>
                  <input
                    type="range"
                    min={2}
                    max={20}
                    step={1}
                    value={repelStrength}
                    onChange={(e) => setRepelStrength(Number(e.target.value))}
                  />
                </label>
                <label className="graph-force-slider">
                  <span>Link ({linkStrength.toFixed(1)})</span>
                  <input
                    type="range"
                    min={0.1}
                    max={1.5}
                    step={0.1}
                    value={linkStrength}
                    onChange={(e) => setLinkStrength(Number(e.target.value))}
                  />
                </label>
                <Button variant="secondary" size="sm" onClick={runForceStep}>
                  Layout
                </Button>
              </div>
            </div>
          ) : null}

          <div
            className={`graph-cockpit-body ${selectedNode ? 'graph-cockpit-body--with-preview' : ''}`.trim()}
          >
            <div className="graph-canvas-wrap">
              {visibleNodes.length === 0 ? (
                <EmptyState message={t('graphNoMatches')} />
              ) : (
                <svg
                  ref={svgRef}
                  viewBox={`0 0 ${VIEWBOX_W} ${VIEWBOX_H}`}
                  className={`graph-canvas graph-canvas--cockpit ${isPanning ? 'graph-canvas--panning' : ''}`.trim()}
                  role="img"
                  aria-label={t('navGraph')}
                  data-testid="graph-svg"
                  data-zoom={zoomPercent}
                  onPointerDown={handleCanvasPointerDown}
                  onPointerMove={handleCanvasPointerMove}
                  onPointerUp={handleCanvasPointerUp}
                  onPointerCancel={handleCanvasPointerUp}
                  onWheel={handleWheel}
                >
                  <defs>
                    <clipPath id="brulion-graph-viewport-clip">
                      <rect x="0" y="0" width={VIEWBOX_W} height={VIEWBOX_H} />
                    </clipPath>
                    <marker
                      id="brulion-graph-arrow"
                      viewBox="0 0 10 10"
                      refX="14"
                      refY="5"
                      markerWidth="5"
                      markerHeight="5"
                      orient="auto-start-reverse"
                    >
                      <path d="M 0 1 L 10 5 L 0 9 z" fill="var(--brulion-fg-muted)" />
                    </marker>
                  </defs>

                  <g clipPath="url(#brulion-graph-viewport-clip)">
                    <g transform={canvasTransform} data-testid="graph-transform-group">
                      {visibleEdges.map((edge) => {
                        const a = positionedById.get(edge.source);
                        const b = positionedById.get(edge.target);
                        if (!a || !b) return null;
                        const lit = activeFocusId
                          ? edge.source === activeFocusId || edge.target === activeFocusId
                          : true;
                        return (
                          <line
                            key={`${edge.source}-${edge.target}`}
                            x1={a.px}
                            y1={a.py}
                            x2={b.px}
                            y2={b.py}
                            stroke={
                              lit && activeFocusId
                                ? 'var(--brulion-accent)'
                                : lit
                                  ? 'var(--brulion-fg-muted)'
                                  : 'var(--brulion-fg-faint)'
                            }
                            strokeOpacity={lit ? 0.85 : 0.2}
                            strokeWidth={lit && activeFocusId ? 2.2 : lit ? 1.5 : 1}
                            markerEnd={showArrows ? 'url(#brulion-graph-arrow)' : undefined}
                          />
                        );
                      })}

                      {positionedNodes.map((node) => {
                        const isSelected = selectedNodeId === node.id;
                        const lit = !activeFocusId || neighborIds.has(node.id);
                        const safeX = Math.min(VIEWBOX_W - 56, Math.max(56, node.px));
                        const safeY = Math.min(VIEWBOX_H - 12, Math.max(20, node.py + 18));
                        const shortLabel =
                          node.title.length > 26 ? `${node.title.slice(0, 25)}…` : node.title;
                        const customFill =
                          node.groupColor ??
                          (node.kind === 'tag'
                            ? 'var(--brulion-warning-text)'
                            : node.kind === 'attachment'
                              ? 'var(--brulion-link)'
                              : undefined);
                        return (
                          <g
                            key={node.id}
                            data-graph-node={node.id}
                            data-testid={`graph-node-${node.id}`}
                            data-selected={isSelected ? 'true' : 'false'}
                            role="button"
                            tabIndex={0}
                            aria-label={node.title}
                            style={{ cursor: 'pointer', opacity: lit ? 1 : 0.25 }}
                            onMouseEnter={() => setHoveredId(node.id)}
                            onMouseLeave={() => setHoveredId(null)}
                            onPointerDown={(e) => handleNodePointerDown(e, node.id, node.px, node.py)}
                            onClick={() => handleSelectNode(node.id)}
                            onKeyDown={(e) => handleNodeKeyDown(e, node.id)}
                          >
                            {isSelected ? (
                              <circle
                                cx={node.px}
                                cy={node.py}
                                r={node.isToday ? 13 : 11}
                                fill="var(--brulion-accent-bg)"
                                stroke="var(--brulion-accent)"
                                strokeWidth={1.5}
                              />
                            ) : null}
                            <circle
                              cx={node.px}
                              cy={node.py}
                              r={node.isToday ? 8 : isSelected ? 7 : 6}
                              fill={
                                customFill ??
                                (node.isToday || isSelected
                                  ? 'var(--brulion-accent)'
                                  : 'var(--brulion-bg-canvas)')
                              }
                              stroke={
                                customFill ??
                                (node.isToday || isSelected
                                  ? 'var(--brulion-accent)'
                                  : 'var(--brulion-fg)')
                              }
                              strokeWidth={2}
                            />
                            <text
                              x={safeX}
                              y={safeY}
                              textAnchor="middle"
                              fill="var(--brulion-fg)"
                              fontSize="11"
                              fontWeight={isSelected ? 600 : 400}
                            >
                              {shortLabel}
                            </text>
                          </g>
                        );
                      })}
                    </g>
                  </g>
                </svg>
              )}

              {!selectedNode ? (
                <div className="graph-cockpit-hint">{t('graphPreviewEmptyHint')}</div>
              ) : null}
            </div>

            {selectedNode ? (
              <aside
                className="graph-preview-pane"
                data-testid="graph-preview-pane"
                aria-label={selectedNode.title}
              >
                <div className="graph-preview-pane__head">
                  <div>
                    <h2 className="graph-preview-pane__title" data-testid="graph-preview-title">
                      {previewPage?.title ?? selectedNode.title}
                    </h2>
                    {previewPage?.folderName ? (
                      <div className="graph-preview-pane__folder voice-meta">
                        {previewPage.folderName}
                      </div>
                    ) : null}
                  </div>
                  <Button
                    type="button"
                    variant="icon"
                    size="sm"
                    aria-label={t('close')}
                    data-testid="graph-preview-close"
                    icon={<X size={15} />}
                    onClick={() => setSelectedNodeId(null)}
                  />
                </div>

                {previewTags.length > 0 ? (
                  <div className="graph-preview-pane__tags" data-testid="graph-preview-tags">
                    {previewTags.map((tag) => (
                      <Chip
                        key={tag}
                        kind="tag"
                        onClick={() => setSelectedTag((prev) => (prev === tag ? '' : tag))}
                      >
                        #{tag}
                      </Chip>
                    ))}
                  </div>
                ) : null}

                <div className="graph-preview-pane__section">
                  <div className="graph-preview-pane__label">{t('graphPreviewIncoming')}</div>
                  <div className="graph-preview-pane__links" data-testid="graph-preview-incoming">
                    {incomingLinks.length > 0 ? (
                      incomingLinks.map((link) => (
                        <button
                          key={link.id}
                          type="button"
                          className="graph-preview-pane__link-btn"
                          onClick={() => setSelectedNodeId(link.id)}
                        >
                          {link.title}
                        </button>
                      ))
                    ) : (
                      <span className="settings-field-desc">{t('graphPreviewNoLinks')}</span>
                    )}
                  </div>
                </div>

                <div className="graph-preview-pane__section">
                  <div className="graph-preview-pane__label">{t('graphPreviewOutgoing')}</div>
                  <div className="graph-preview-pane__links" data-testid="graph-preview-outgoing">
                    {outgoingLinks.length > 0 ? (
                      outgoingLinks.map((link) => (
                        <button
                          key={link.id}
                          type="button"
                          className="graph-preview-pane__link-btn"
                          onClick={() => setSelectedNodeId(link.id)}
                        >
                          {link.title}
                        </button>
                      ))
                    ) : (
                      <span className="settings-field-desc">{t('graphPreviewNoLinks')}</span>
                    )}
                  </div>
                </div>

                {!selectedNodeIsNonPage ? (
                  <div className="graph-preview-pane__section">
                    <div className="graph-preview-pane__label">{t('graphPreviewExcerpt')}</div>
                    <div className="graph-preview-pane__excerpt" data-testid="graph-preview-excerpt">
                      {previewLoading ? (
                        <span className="settings-field-desc">{t('graphPreviewLoading')}</span>
                      ) : previewBlocks.length > 0 ? (
                        previewBlocks.map((block) => (
                          <div key={block.id} className="graph-preview-pane__block">
                            {block.isTask ? (block.done ? '☑ ' : '☐ ') : '• '}
                            {block.text}
                          </div>
                        ))
                      ) : (
                        <span className="settings-field-desc">{t('readingModeEmpty')}</span>
                      )}
                    </div>
                  </div>
                ) : null}

                {!selectedNodeIsNonPage ? (
                  <div className="graph-preview-pane__footer">
                    <Button
                      type="button"
                      variant="primary"
                      size="sm"
                      icon={<ExternalLink size={14} />}
                      data-testid="graph-preview-open-btn"
                      onClick={() => void openPage(selectedNode.id)}
                    >
                      {t('graphPreviewOpenPage')}
                    </Button>
                  </div>
                ) : null}
              </aside>
            ) : null}
          </div>
        </>
      )}
    </div>
  );
}
