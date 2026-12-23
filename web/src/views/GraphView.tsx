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
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from 'react';
import { Badge, Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useLatestWins } from '@/utils/latestWins';
import type {
  GraphColorGroupDto,
  GraphConfigDto,
  GraphDataResult,
  PageDetail,
} from '@/rpc';
import { useViewport } from '@/shell/useViewport';
import { useEncryptedTextOnScreen } from '@/shell/encryptedTextOnScreen';
import { isOpenEncryptedPage, useAppStore } from '@/store/appStore';
import '@/styles/views/GraphView.css';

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
const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5));

type DepthLevel = 1 | 2 | 3; // 1 hop, 2 hops, 3 = All

/**
 * Computes a fast, deterministic force-relaxed layout seeded on a degree-ordered
 * golden-angle spiral so even small 5–15 node vaults open in an organic, balanced
 * constellation rather than a tight rigid ring where edges cross the center.
 */
export function computeRelaxedGraphLayout(
  nodes: ReadonlyArray<{ id: string; x: number; y: number }>,
  edges: ReadonlyArray<{ source: string; target: string }>,
): Map<string, { x: number; y: number }> {
  const result = new Map<string, { x: number; y: number }>();
  const count = nodes.length;
  if (count === 0) return result;
  if (count === 1) {
    result.set(nodes[0]!.id, { x: VIEWBOX_CX, y: VIEWBOX_CY });
    return result;
  }

  const degree = new Map<string, number>();
  for (const n of nodes) degree.set(n.id, 0);
  for (const e of edges) {
    if (degree.has(e.source) && degree.has(e.target) && e.source !== e.target) {
      degree.set(e.source, (degree.get(e.source) ?? 0) + 1);
      degree.set(e.target, (degree.get(e.target) ?? 0) + 1);
    }
  }

  const ordered = [...nodes].sort(
    (a, b) => (degree.get(b.id) ?? 0) - (degree.get(a.id) ?? 0) || a.id.localeCompare(b.id),
  );

  const coords = new Map<string, { x: number; y: number }>();
  const maxInitR = Math.min(VIEWBOX_W, VIEWBOX_H) * 0.38;
  ordered.forEach((node, idx) => {
    const frac = Math.sqrt((idx + 0.5) / count);
    const radius = count <= 3 ? 64 : 18 + frac * maxInitR;
    const angle = idx * GOLDEN_ANGLE;
    coords.set(node.id, {
      x: VIEWBOX_CX + Math.cos(angle) * radius * 1.18,
      y: VIEWBOX_CY + Math.sin(angle) * radius * 0.88,
    });
  });

  const ids = ordered.map((n) => n.id);
  const idIndex = new Map<string, number>();
  ids.forEach((id, idx) => idIndex.set(id, idx));
  const iterations = Math.min(85, Math.max(28, Math.floor(4200 / Math.max(1, count))));
  const idealEdgeLen = count <= 10 ? 106 : count <= 24 ? 82 : 62;
  const repelK = count <= 12 ? 3400 : count <= 30 ? 2300 : 1400;

  for (let iter = 0; iter < iterations; iter += 1) {
    const progress = iter / iterations;
    const maxStep = 14 * (1 - progress * 0.78);
    const forces = Array.from({ length: count }, () => ({ x: 0, y: 0 }));

    // Pairwise repulsion (with extra horizontal/vertical cushion so labels never touch neighboring circles)
    for (let i = 0; i < count; i += 1) {
      const a = coords.get(ids[i]!)!;
      const fa = forces[i]!;
      for (let j = i + 1; j < count; j += 1) {
        const b = coords.get(ids[j]!)!;
        const fb = forces[j]!;
        const dx = a.x - b.x;
        const dy = a.y - b.y;
        const distSq = Math.max(160, dx * dx + dy * dy);
        const dist = Math.sqrt(distSq);
        const rep = repelK / distSq;
        let rx = (dx / dist) * rep;
        let ry = (dy / dist) * rep;
        if (Math.abs(dy) < 42 && Math.abs(dx) < 96) {
          const pushX = ((96 - Math.abs(dx)) / 96) * 1.9;
          const pushY = ((42 - Math.abs(dy)) / 42) * 1.25;
          rx += (dx >= 0 ? 1 : -1) * pushX;
          ry += (dy >= 0 ? 1 : -1) * pushY;
        }
        fa.x += rx;
        fa.y += ry;
        fb.x -= rx;
        fb.y -= ry;
      }
    }

    // Spring attraction along edges
    for (const edge of edges) {
      const i = idIndex.get(edge.source);
      const j = idIndex.get(edge.target);
      if (i === undefined || j === undefined || i === j) continue;
      const a = coords.get(edge.source)!;
      const b = coords.get(edge.target)!;
      const fa = forces[i]!;
      const fb = forces[j]!;
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const dist = Math.max(1, Math.hypot(dx, dy));
      const pull = (dist - idealEdgeLen) * 0.055;
      const px = (dx / dist) * pull;
      const py = (dy / dist) * pull;
      fa.x += px;
      fa.y += py;
      fb.x -= px;
      fb.y -= py;
    }

    // Gentle center gravity (stronger for hubs, lighter for orphans)
    for (let i = 0; i < count; i += 1) {
      const id = ids[i]!;
      const pos = coords.get(id)!;
      const f = forces[i]!;
      const deg = degree.get(id) ?? 0;
      const gravity = deg > 0 ? 0.028 + Math.min(0.03, deg * 0.005) : 0.016;
      f.x += (VIEWBOX_CX - pos.x) * gravity;
      f.y += (VIEWBOX_CY - pos.y) * gravity;

      const stepLen = Math.hypot(f.x, f.y);
      const clampedScale = stepLen > maxStep ? maxStep / stepLen : 1;
      pos.x = Math.max(54, Math.min(VIEWBOX_W - 54, pos.x + f.x * clampedScale));
      pos.y = Math.max(30, Math.min(VIEWBOX_H - 36, pos.y + f.y * clampedScale));
    }
  }

  // Fit relaxed constellation evenly inside safe label-aware bounds
  let minX = Infinity;
  let maxX = -Infinity;
  let minY = Infinity;
  let maxY = -Infinity;
  for (const pos of coords.values()) {
    if (pos.x < minX) minX = pos.x;
    if (pos.x > maxX) maxX = pos.x;
    if (pos.y < minY) minY = pos.y;
    if (pos.y > maxY) maxY = pos.y;
  }

  const padX = 56;
  const padTop = 28;
  const padBottom = 38;
  const availW = VIEWBOX_W - padX * 2;
  const availH = VIEWBOX_H - padTop - padBottom;
  const spanX = Math.max(1, maxX - minX);
  const spanY = Math.max(1, maxY - minY);
  const fitScale = Math.min(1.25, availW / spanX, availH / spanY);
  const midX = (minX + maxX) / 2;
  const midY = (minY + maxY) / 2;
  const targetMidY = padTop + availH / 2;

  for (const [id, pos] of coords) {
    const nx = VIEWBOX_CX + (pos.x - midX) * fitScale;
    const ny = targetMidY + (pos.y - midY) * fitScale;
    result.set(id, {
      x: Math.round(Math.max(padX, Math.min(VIEWBOX_W - padX, nx))),
      y: Math.round(Math.max(padTop, Math.min(VIEWBOX_H - padBottom, ny))),
    });
  }

  return result;
}

/** What `.brulion/graph.json` means when it is missing (the Rust side's `default_graph_config`). */
export const DEFAULT_GRAPH_CONFIG: GraphConfigDto = {
  colorGroups: [],
  showTags: false,
  showAttachments: false,
  showOrphans: true,
  showArrows: false,
  centerStrength: 0.45,
  repelStrength: 10,
  linkStrength: 0.8,
  linkDistance: 140,
};

/** The colour of a group whose colour cannot be read (the accent, like a new group's). */
const FALLBACK_GROUP_COLOR = 'var(--brulion-accent)';

/** Force sliders write the config once they rest this long, not on every step of a drag. */
const SLIDER_SAVE_DELAY_MS = 350;

function finiteOr(value: unknown, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

function boolOr(value: unknown, fallback: boolean): boolean {
  return typeof value === 'boolean' ? value : fallback;
}

function normalizeColorGroups(raw: unknown): GraphColorGroupDto[] | null {
  if (!Array.isArray(raw)) return null;
  const groups: GraphColorGroupDto[] = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== 'object') continue;
    const { query, color } = entry as { query?: unknown; color?: unknown };
    if (typeof query !== 'string' || query.trim().length === 0) continue;
    groups.push({
      query: query.trim(),
      color: typeof color === 'string' && color.trim().length > 0 ? color : FALLBACK_GROUP_COLOR,
    });
  }
  return groups;
}

/**
 * The graph settings a payload carries, every field checked (the file comes from sync and from
 * Obsidian), or `null` when it carries none — then nothing is known about the file yet.
 */
export function normalizeGraphConfig(
  rawConfig: unknown,
  rawGroups?: unknown,
): GraphConfigDto | null {
  if (!rawConfig || typeof rawConfig !== 'object' || Array.isArray(rawConfig)) return null;
  const c = rawConfig as Record<string, unknown>;
  const d = DEFAULT_GRAPH_CONFIG;
  return {
    colorGroups: normalizeColorGroups(c.colorGroups) ?? normalizeColorGroups(rawGroups) ?? [],
    showTags: boolOr(c.showTags, d.showTags),
    showAttachments: boolOr(c.showAttachments, d.showAttachments),
    showOrphans: boolOr(c.showOrphans, d.showOrphans),
    showArrows: boolOr(c.showArrows, d.showArrows),
    centerStrength: finiteOr(c.centerStrength, d.centerStrength),
    repelStrength: finiteOr(c.repelStrength, d.repelStrength),
    linkStrength: finiteOr(c.linkStrength, d.linkStrength),
    linkDistance: finiteOr(c.linkDistance, d.linkDistance),
  };
}

function graphConfigKey(config: GraphConfigDto): string {
  return JSON.stringify(config);
}

/** Tells the store what the file now holds, so the next visit to the graph starts from it. */
function publishGraphConfig(config: GraphConfigDto) {
  useAppStore.setState((s) => ({
    graph: { ...s.graph, config, colorGroups: config.colorGroups },
  }));
}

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
  const { t, tp } = useI18n();
  const storeGraph = useAppStore((s) => s.graph);
  const activePageId = useAppStore((s) => s.activePageId);
  const tags = useAppStore((s) => s.tags);
  const client = useAppStore((s) => s.client);
  const openPage = useAppStore((s) => s.openPage);
  const { usesPill: compact } = useViewport();

  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const [focusedNodeId, setFocusedNodeId] = useState<string | null>(null);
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
  const [colorGroupsOpen, setColorGroupsOpen] = useState(false);
  const [newGroupQuery, setNewGroupQuery] = useState('');
  const [newGroupColor, setNewGroupColor] = useState(GROUP_COLOR_OPTIONS[0]!.value);
  const [remoteGraph, setRemoteGraph] = useState<GraphDataResult | null>(null);
  const [configVersion, setConfigVersion] = useState(0);
  const [timelapseActive, setTimelapseActive] = useState(false);
  const [timelapseStep, setTimelapseStep] = useState<number>(0);

  // The settings kept in `.brulion/graph.json`. `graph.saveConfig` replaces the whole file, so every
  // write starts from what the file holds: the view takes each config that arrives (from the store
  // or its own `graph.data`) unless the user's own edit is still on its way to the file.
  const [initialConfig] = useState(() =>
    normalizeGraphConfig(storeGraph.config, storeGraph.colorGroups),
  );
  const [graphConfig, setGraphConfig] = useState<GraphConfigDto>(
    () => initialConfig ?? DEFAULT_GRAPH_CONFIG,
  );
  const configRef = useRef<GraphConfigDto>(graphConfig);
  /** The key of the last config known to be in the file; `null` until one is known. */
  const fileConfigKeyRef = useRef<string | null>(
    initialConfig ? graphConfigKey(initialConfig) : null,
  );
  /** Edits made here that the file does not hold yet. */
  const unsavedEditsRef = useRef(0);
  const saveChainRef = useRef<Promise<void>>(Promise.resolve());
  const sliderTimerRef = useRef<number | null>(null);
  const baseFetchRef = useRef<Promise<void> | null>(null);
  /** Tracks writes of the config: a fetch begun before a write carries the file as it was. */
  const configWrites = useLatestWins({ keepAfterUnmount: true });
  const mountedRef = useRef(true);
  const {
    colorGroups,
    showTags,
    showAttachments,
    showOrphans,
    showArrows,
    centerStrength,
    repelStrength,
    linkStrength,
  } = graphConfig;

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
    const writesAtStart = configWrites.watch();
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
        if (cancelled) return;
        // The settings this answer read may be older than a write made meanwhile: keep its
        // nodes, not its config.
        setRemoteGraph(
          writesAtStart.isCurrent()
            ? res
            : { nodes: res.nodes, edges: res.edges },
        );
      })
      .catch(() => {
        if (!cancelled) setRemoteGraph(null);
      });
    return () => {
      cancelled = true;
    };
  }, [
    client,
    configWrites,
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

  const adoptFileConfig = useCallback((incoming: GraphConfigDto | null) => {
    if (!incoming) return;
    const key = graphConfigKey(incoming);
    if (key === fileConfigKeyRef.current) return;
    // An edit of the user's is on its way to the file: what arrives now is older than it.
    if (unsavedEditsRef.current > 0) return;
    fileConfigKeyRef.current = key;
    configRef.current = incoming;
    setGraphConfig(incoming);
  }, []);

  const storeConfig = useMemo(
    () => normalizeGraphConfig(storeGraph.config, storeGraph.colorGroups),
    [storeGraph.config, storeGraph.colorGroups],
  );
  const remoteConfig = useMemo(
    () => normalizeGraphConfig(remoteGraph?.config, remoteGraph?.colorGroups),
    [remoteGraph],
  );
  useEffect(() => adoptFileConfig(storeConfig), [adoptFileConfig, storeConfig]);
  useEffect(() => adoptFileConfig(remoteConfig), [adoptFileConfig, remoteConfig]);

  /** Writes what the view now shows; writes run one after another, each with the latest settings. */
  const persistGraphConfig = useCallback((): Promise<void> => {
    const run = async () => {
      const covered = unsavedEditsRef.current;
      const config = configRef.current;
      const { client: rpc, pushToast: toast } = useAppStore.getState();
      try {
        if (!rpc) return;
        if (fileConfigKeyRef.current === null) {
          // Writing now could replace colour groups this view has never seen.
          throw new Error('graph settings are not loaded yet');
        }
        configWrites.invalidate();
        const saved = await rpc.call('graph.saveConfig', { config });
        const fileConfig = normalizeGraphConfig(saved) ?? config;
        fileConfigKeyRef.current = graphConfigKey(fileConfig);
        publishGraphConfig(fileConfig);
        if (mountedRef.current) {
          setRemoteGraph((prev) =>
            prev ? { ...prev, config: fileConfig, colorGroups: fileConfig.colorGroups } : prev,
          );
          setConfigVersion((v) => v + 1);
        }
      } catch (err) {
        toast({ id: `graph-cfg-${Date.now()}`, message: String(err), tone: 'danger' });
      } finally {
        unsavedEditsRef.current = Math.max(0, unsavedEditsRef.current - covered);
      }
    };
    saveChainRef.current = saveChainRef.current.then(run, run);
    return saveChainRef.current;
  }, [configWrites]);

  /** Learns what the file holds before the first edit when no config has arrived yet. */
  const loadFileConfig = useCallback((): Promise<void> => {
    const rpc = useAppStore.getState().client;
    if (fileConfigKeyRef.current !== null || !rpc) return Promise.resolve();
    baseFetchRef.current ??= rpc
      .call('graph.data', {})
      .then((res) => {
        const fileConfig = normalizeGraphConfig(res.config, res.colorGroups);
        if (fileConfig && fileConfigKeyRef.current === null) {
          fileConfigKeyRef.current = graphConfigKey(fileConfig);
          configRef.current = fileConfig;
        }
      })
      .catch(() => undefined)
      .finally(() => {
        baseFetchRef.current = null;
      });
    return baseFetchRef.current;
  }, []);

  const editGraphConfig = (
    edit: (config: GraphConfigDto) => GraphConfigDto,
    when: 'now' | 'debounced',
  ) => {
    unsavedEditsRef.current += 1;
    const apply = () => {
      const next = edit(configRef.current);
      configRef.current = next;
      if (mountedRef.current) setGraphConfig(next);
      if (sliderTimerRef.current !== null) window.clearTimeout(sliderTimerRef.current);
      sliderTimerRef.current = null;
      if (when === 'now') {
        void persistGraphConfig();
      } else {
        sliderTimerRef.current = window.setTimeout(() => {
          sliderTimerRef.current = null;
          void persistGraphConfig();
        }, SLIDER_SAVE_DELAY_MS);
      }
    };
    if (fileConfigKeyRef.current === null && client) {
      void loadFileConfig().then(apply);
    } else {
      apply();
    }
  };

  // A slider moved just before leaving the view is still written.
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (sliderTimerRef.current !== null) {
        window.clearTimeout(sliderTimerRef.current);
        sliderTimerRef.current = null;
        void persistGraphConfig();
      }
    };
  }, [persistGraphConfig]);

  const setGraphFlag = (
    flag: 'showTags' | 'showAttachments' | 'showOrphans' | 'showArrows',
    value: boolean,
  ) => editGraphConfig((c) => ({ ...c, [flag]: value }), 'now');

  const setGraphForce = (
    force: 'centerStrength' | 'repelStrength' | 'linkStrength',
    value: number,
  ) => {
    if (!Number.isFinite(value)) return;
    editGraphConfig((c) => ({ ...c, [force]: value }), 'debounced');
  };

  const handleAddColorGroup = () => {
    const q = newGroupQuery.trim();
    if (!q) return;
    const color = newGroupColor;
    setNewGroupQuery('');
    editGraphConfig(
      (c) => ({ ...c, colorGroups: [...c.colorGroups, { query: q, color }] }),
      'now',
    );
  };

  const handleRemoveColorGroup = (group: GraphColorGroupDto, idx: number) => {
    editGraphConfig((c) => {
      // Find the group by what it is: the list may have changed since it was drawn.
      const at =
        c.colorGroups[idx]?.query === group.query && c.colorGroups[idx]?.color === group.color
          ? idx
          : c.colorGroups.findIndex((g) => g.query === group.query && g.color === group.color);
      if (at < 0) return c;
      return { ...c, colorGroups: c.colorGroups.filter((_, i) => i !== at) };
    }, 'now');
  };

  const baseLayout = useMemo(
    () => computeRelaxedGraphLayout(graph.nodes, graph.edges),
    [graph.nodes, graph.edges],
  );

  const runForceStep = () => {
    const nodes = graph.nodes;
    if (nodes.length === 0) return;
    const coords = new Map<string, { x: number; y: number }>();
    for (const n of nodes) {
      const ov = nodePositions[n.id];
      const base = baseLayout.get(n.id);
      coords.set(n.id, {
        x: ov ? ov.x : base ? base.x : n.x,
        y: ov ? ov.y : base ? base.y : n.y,
      });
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

  // Encrypted notes were locked: the text of one goes at once, and the page is read as locked.
  const encryptionLockRevision = useAppStore((s) => s.encryptionLockRevision);
  useEffect(() => {
    setPreviewPage((page) => (page?.encrypted ? null : page));
  }, [encryptionLockRevision]);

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
  }, [selectedNodeId, client, selectedNodeIsNonPage, encryptionLockRevision]);
  useEncryptedTextOnScreen(previewPage && isOpenEncryptedPage(previewPage) ? [previewPage.id] : []);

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

  const hasCanvas = visibleNodes.length > 0;
  // Wheel zoom needs a native non-passive listener: React attaches `onWheel` as
  // passive, so its preventDefault() cannot stop the surrounding panel scrolling.
  useEffect(() => {
    const svg = svgRef.current;
    if (!hasCanvas || !svg) return;
    const onWheel = (event: globalThis.WheelEvent) => {
      event.preventDefault();
      const delta = event.deltaY < 0 ? 0.15 : -0.15;
      setZoom((prev) => clampZoom(prev + delta));
    };
    svg.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      svg.removeEventListener('wheel', onWheel);
      // The canvas is gone: a drag it was tracking can never end on it.
      dragRef.current = null;
      setIsPanning(false);
    };
  }, [hasCanvas]);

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
        const base = baseLayout.get(node.id);
        return {
          ...node,
          px: override ? override.x : base ? base.x : node.x,
          py: override ? override.y : base ? base.y : node.y,
        };
      }),
    [visibleNodes, nodePositions, baseLayout],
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

  /**
   * Whether another pointer still drags. A drag whose pointer the canvas no longer
   * captures (its pointerup was lost) is stale and may be replaced; the same pointer
   * pressing again (a mouse's id never changes) always replaces its own drag.
   */
  const hasLiveDrag = (pointerId: number) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId === pointerId) return false;
    const svg = svgRef.current;
    if (svg && typeof svg.hasPointerCapture === 'function') {
      try {
        return svg.hasPointerCapture(drag.pointerId);
      } catch {
        return true;
      }
    }
    return true;
  };

  const handleCanvasPointerDown = (event: PointerEvent<SVGSVGElement>) => {
    if (typeof event.button === 'number' && event.button !== 0) return;
    if ((event.target as Element | null)?.closest('[data-graph-node]')) return;
    // One drag at a time: a second finger must not take over the first one's drag.
    if (hasLiveDrag(event.pointerId)) return;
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
    event: PointerEvent<SVGElement>,
    nodeId: string,
    px: number,
    py: number,
  ) => {
    if (typeof event.button === 'number' && event.button !== 0) return;
    event.stopPropagation();
    if (hasLiveDrag(event.pointerId)) return;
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
    if (!drag || event.pointerId !== drag.pointerId) return;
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
    if (!drag || event.pointerId !== drag.pointerId) return;
    dragRef.current = null;
    setIsPanning(false);
    try {
      event.currentTarget.releasePointerCapture(event.pointerId);
    } catch {
      // Ignore synthetic PointerEvents without active capture.
    }
    if (drag.kind === 'node') {
      const targetId = drag.nodeId;
      if (!drag.moved) {
        setSelectedNodeId(targetId);
      }
      suppressClickNodeIdRef.current = targetId;
      window.setTimeout(() => {
        if (suppressClickNodeIdRef.current === targetId) {
          suppressClickNodeIdRef.current = null;
        }
      }, 0);
    }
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
    <div className="view-container view-container--wide graph-view" data-testid="graph-view">
      <div className="view-header">
        <div>
          <h1 className="view-title">{t('navGraph')}</h1>
          <p className="view-subtitle">{t('graphSubtitle')}</p>
        </div>
        <div className="graph-header-actions">
          <Badge data-testid="graph-stats-badge">
            {t('graphNodesCount', {
              nodes: tp('countNodes', visibleNodes.length),
              edges: tp('graphConnections', visibleEdges.length),
            })}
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
                className="b-field b-field--page graph-cockpit-search__input"
                data-testid="graph-search-input"
                placeholder={t('graphSearchPlaceholder')}
                aria-label={t('graphSearchPlaceholder')}
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
              />
            </div>

            <select
              className="b-field b-field--page graph-cockpit-tag-select"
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
                  onChange={(e) => setGraphFlag('showTags', e.target.checked)}
                />
                <span>{t('graphShowTags')}</span>
              </label>
              <label className="graph-obsidian-check">
                <input
                  type="checkbox"
                  checked={showAttachments}
                  data-testid="graph-show-attachments"
                  onChange={(e) => setGraphFlag('showAttachments', e.target.checked)}
                />
                <span>{t('graphShowAttachments')}</span>
              </label>
              <label className="graph-obsidian-check">
                <input
                  type="checkbox"
                  checked={showOrphans}
                  data-testid="graph-show-orphans"
                  onChange={(e) => setGraphFlag('showOrphans', e.target.checked)}
                />
                <span>{t('graphShowOrphans')}</span>
              </label>
              <label className="graph-obsidian-check">
                <input
                  type="checkbox"
                  checked={showArrows}
                  data-testid="graph-show-arrows"
                  onChange={(e) => setGraphFlag('showArrows', e.target.checked)}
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
                  placeholder={t('graphGroupQueryPlaceholder')}
                  data-testid="graph-group-query"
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
                <Button
                  variant="primary"
                  size="sm"
                  data-testid="graph-group-add"
                  onClick={handleAddColorGroup}
                >
                  {t('graphAddGroup')}
                </Button>
              </div>
              {colorGroups.length > 0 ? (
                <div className="graph-groups-list" data-testid="graph-groups-list">
                  {colorGroups.map((g, idx) => (
                    <span
                      key={`${g.query}-${idx}`}
                      className="graph-group-pill"
                      data-testid="graph-group-pill"
                    >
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
                        onClick={() => handleRemoveColorGroup(g, idx)}
                      >
                        <Trash2 size={11} />
                      </button>
                    </span>
                  ))}
                </div>
              ) : null}
              <div className="graph-forces-row">
                <label className="graph-force-slider">
                  <span>{t('graphForceCenter', { value: centerStrength.toFixed(1) })}</span>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.1}
                    data-testid="graph-force-center"
                    value={centerStrength}
                    onChange={(e) => setGraphForce('centerStrength', Number(e.target.value))}
                  />
                </label>
                <label className="graph-force-slider">
                  <span>{t('graphForceRepel', { value: repelStrength })}</span>
                  <input
                    type="range"
                    min={2}
                    max={20}
                    step={1}
                    data-testid="graph-force-repel"
                    value={repelStrength}
                    onChange={(e) => setGraphForce('repelStrength', Number(e.target.value))}
                  />
                </label>
                <label className="graph-force-slider">
                  <span>{t('graphForceLink', { value: linkStrength.toFixed(1) })}</span>
                  <input
                    type="range"
                    min={0.1}
                    max={1.5}
                    step={0.1}
                    data-testid="graph-force-link"
                    value={linkStrength}
                    onChange={(e) => setGraphForce('linkStrength', Number(e.target.value))}
                  />
                </label>
                <Button variant="secondary" size="sm" onClick={runForceStep}>
                  {t('graphForceLayout')}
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
                  role="group"
                  aria-label={t('navGraph')}
                  data-testid="graph-svg"
                  data-zoom={zoomPercent}
                  onPointerDown={handleCanvasPointerDown}
                  onPointerMove={handleCanvasPointerMove}
                  onPointerUp={handleCanvasPointerUp}
                  onPointerCancel={handleCanvasPointerUp}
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
                        const isFocusEdge = Boolean(activeFocusId && lit);
                        return (
                          <line
                            key={`${edge.source}-${edge.target}`}
                            x1={a.px}
                            y1={a.py}
                            x2={b.px}
                            y2={b.py}
                            stroke={
                              isFocusEdge
                                ? 'var(--brulion-accent)'
                                : lit
                                  ? 'var(--brulion-fg-muted)'
                                  : 'var(--brulion-fg-faint)'
                            }
                            strokeOpacity={isFocusEdge ? 0.92 : lit ? 0.38 : 0.14}
                            strokeWidth={isFocusEdge ? 2.2 : lit ? 1.35 : 1}
                            markerEnd={showArrows ? 'url(#brulion-graph-arrow)' : undefined}
                          />
                        );
                      })}

                      {(() => {
                        const sortedNodes = [...positionedNodes].sort((a, b) => {
                          const aTop = a.id === activeFocusId ? 2 : neighborIds.has(a.id) ? 1 : 0;
                          const bTop = b.id === activeFocusId ? 2 : neighborIds.has(b.id) ? 1 : 0;
                          return aTop - bTop;
                        });
                        return (
                          <>
                            <g className="graph-nodes-hit-layer">
                              {sortedNodes.map((node) => {
                                const isSelected = selectedNodeId === node.id;
                                return (
                                  <g
                                    key={node.id}
                                    data-graph-node={node.id}
                                    data-testid={`graph-node-${node.id}`}
                                    data-selected={isSelected ? 'true' : 'false'}
                                    role="button"
                                    tabIndex={0}
                                    aria-label={node.title}
                                    style={{ cursor: 'pointer' }}
                                    onMouseEnter={() => setHoveredId(node.id)}
                                    onMouseLeave={() => setHoveredId(null)}
                                    onFocus={() => setFocusedNodeId(node.id)}
                                    onBlur={() =>
                                      setFocusedNodeId((cur) => (cur === node.id ? null : cur))
                                    }
                                    onPointerDown={(e) =>
                                      handleNodePointerDown(e, node.id, node.px, node.py)
                                    }
                                    onClick={() => handleSelectNode(node.id)}
                                    onKeyDown={(e) => handleNodeKeyDown(e, node.id)}
                                  >
                                    <circle
                                      className="graph-node-hit"
                                      cx={node.px}
                                      cy={node.py}
                                      r={0}
                                      fill="transparent"
                                    />
                                  </g>
                                );
                              })}
                            </g>
                            <g className="graph-nodes-visual-layer" aria-hidden="true">
                              {sortedNodes.map((node) => {
                                const isSelected = selectedNodeId === node.id;
                                const isHovered = hoveredId === node.id;
                                const isFocused = focusedNodeId === node.id;
                                const lit = !activeFocusId || neighborIds.has(node.id);
                                const nodeRadius = node.isToday
                                  ? 8
                                  : isSelected || isHovered
                                    ? 7
                                    : 6;
                                const safeX = Math.min(VIEWBOX_W - 52, Math.max(52, node.px));
                                const safeY = Math.min(
                                  VIEWBOX_H - 10,
                                  Math.max(22, node.py + nodeRadius + 15),
                                );
                                const shortLabel =
                                  node.title.length > 26
                                    ? `${node.title.slice(0, 25)}…`
                                    : node.title;
                                const customFill =
                                  node.groupColor ??
                                  (node.kind === 'tag'
                                    ? 'var(--brulion-warning-text)'
                                    : node.kind === 'attachment'
                                      ? 'var(--brulion-link)'
                                      : undefined);
                                return (
                                  <g key={node.id} style={{ opacity: lit ? 1 : 0.25 }}>
                                    {isSelected ? (
                                      <circle
                                        cx={node.px}
                                        cy={node.py}
                                        r={node.isToday ? 13 : 11}
                                        fill="var(--brulion-accent-bg)"
                                        stroke="var(--brulion-accent)"
                                        strokeWidth={1.5}
                                        pointerEvents="none"
                                      />
                                    ) : null}
                                    {isFocused ? (
                                      <circle
                                        data-testid={`graph-node-focus-ring-${node.id}`}
                                        cx={node.px}
                                        cy={node.py}
                                        r={nodeRadius + 5}
                                        fill="none"
                                        stroke="var(--brulion-focus-ring)"
                                        strokeWidth={2}
                                        pointerEvents="none"
                                      />
                                    ) : null}
                                    <circle
                                      data-testid={`graph-node-dot-${node.id}`}
                                      cx={node.px}
                                      cy={node.py}
                                      r={nodeRadius}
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
                                      style={{ cursor: 'pointer' }}
                                      onMouseEnter={() => setHoveredId(node.id)}
                                      onMouseLeave={() => setHoveredId(null)}
                                      onPointerDown={(e) =>
                                        handleNodePointerDown(e, node.id, node.px, node.py)
                                      }
                                    />
                                    <text
                                      x={safeX}
                                      y={safeY}
                                      textAnchor="middle"
                                      className="graph-node-label"
                                      data-testid={`graph-node-label-${node.id}`}
                                      fill="var(--brulion-fg)"
                                      stroke="var(--brulion-bg-canvas)"
                                      strokeWidth={4}
                                      strokeLinejoin="round"
                                      paintOrder="stroke"
                                      fontSize="10.5"
                                      fontWeight={isSelected || isHovered ? 600 : 500}
                                      pointerEvents="none"
                                      style={{ paintOrder: 'stroke' }}
                                    >
                                      {shortLabel}
                                    </text>
                                  </g>
                                );
                              })}
                            </g>
                          </>
                        );
                      })()}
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
                        ariaPressed={selectedTag === tag}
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
