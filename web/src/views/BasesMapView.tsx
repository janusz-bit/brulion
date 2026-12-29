import {
  Crosshair,
  FileText,
  Globe,
  MapPin,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type WheelEvent as ReactWheelEvent,
} from 'react';
import { useI18n } from '@/i18n/useI18n';
import type { BaseColumnDto, BaseMapConfigDto, BaseRowDto } from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import '@/styles/views/BasesMapView.css';

export const MAP_WIDTH = 1000;
export const MAP_HEIGHT = 600;
const MIN_ZOOM = 1;
const MAX_ZOOM = 24;
const MILLER_MAX = 1.25 * Math.log(Math.tan(Math.PI / 4 + 0.4 * (Math.PI / 2)));
const SAFE_HEX_RE = new RegExp('^#(?:[0-9a-f]{3}|[0-9a-f]{6})$', 'i');

/**
 * Miller Cylindrical projection mapping WGS-84 `(lat, lon)` to SVG `(x, y)` coordinates.
 * Defined and finite across the full valid range `lat ∈ [-90, 90]`, `lon ∈ [-180, 180]`.
 */
export function projectLatLon(lat: number, lon: number): { x: number; y: number } {
  const clampedLat = Math.max(-90, Math.min(90, lat));
  const clampedLon = Math.max(-180, Math.min(180, lon));
  const rad = (clampedLat * Math.PI) / 180;
  const millerY = 1.25 * Math.log(Math.tan(Math.PI / 4 + 0.4 * rad));
  const x = ((clampedLon + 180) / 360) * MAP_WIDTH;
  const y = (0.5 - millerY / (2 * MILLER_MAX)) * MAP_HEIGHT;
  return { x, y };
}

/** Format WGS-84 coordinates as compact human-readable degrees (e.g. `52.2297° N, 21.0122° E`). */
export function formatCoordinates(lat: number, lon: number): string {
  const latDir = lat >= 0 ? 'N' : 'S';
  const lonDir = lon >= 0 ? 'E' : 'W';
  return `${Math.abs(lat).toFixed(4)}° ${latDir}, ${Math.abs(lon).toFixed(4)}° ${lonDir}`;
}

/** Resolve a validated marker color (hex or semantic preset) to a theme-aware CSS value. */
export function resolveMapPinColor(raw?: string): string | null {
  const clean = raw?.trim();
  if (!clean) return null;
  if (SAFE_HEX_RE.test(clean)) return clean;
  switch (clean.toLowerCase()) {
    case '1':
    case 'red':
    case 'crimson':
    case 'danger':
      return 'var(--brulion-danger)';
    case '2':
    case 'orange':
    case 'coral':
    case 'accent':
      return 'var(--brulion-accent)';
    case '3':
    case 'yellow':
    case 'amber':
    case 'warning':
      return 'var(--brulion-warning-text)';
    case '4':
    case 'green':
    case 'success':
      return 'var(--brulion-success)';
    case '5':
    case 'cyan':
      return 'var(--brulion-syntax-type)';
    case 'blue':
    case 'link':
      return 'var(--brulion-link)';
    case '6':
    case 'purple':
    case 'violet':
    case 'agent':
      return 'var(--brulion-agent)';
    default:
      return null;
  }
}

/**
 * Offline simplified world landmass polygons as `[lon, lat]` rings, projected through the exact
 * same `projectLatLon` function as note pins so coastlines and pins always align with zero
 * network requests or third-party tile servers.
 */
const WORLD_LAND_RINGS: ReadonlyArray<ReadonlyArray<readonly [number, number]>> = [
  // North America
  [
    [-168, 66], [-162, 70], [-141, 70], [-125, 70], [-110, 68], [-95, 68], [-82, 64],
    [-78, 52], [-64, 59], [-55, 52], [-60, 46], [-67, 45], [-70, 42], [-75, 38],
    [-81, 31], [-80, 25], [-82, 26], [-84, 30], [-90, 29], [-97, 26], [-96, 19],
    [-87, 21], [-88, 16], [-83, 15], [-83, 9], [-78, 8], [-85, 10], [-92, 15],
    [-105, 20], [-110, 24], [-114, 31], [-117, 32], [-122, 37], [-124, 42], [-124, 48],
    [-130, 54], [-138, 59], [-152, 60], [-162, 55], [-166, 60],
  ],
  // Greenland
  [
    [-44, 60], [-52, 64], [-55, 72], [-70, 77], [-60, 82], [-30, 83], [-18, 77],
    [-22, 70], [-36, 65],
  ],
  // Cuba
  [[-84.5, 22], [-79, 23], [-74.5, 20.5], [-77, 19.8], [-82, 21.5]],
  // South America
  [
    [-78, 9], [-72, 11], [-62, 10], [-50, 1], [-42, -3], [-35, -6], [-38, -13],
    [-40, -22], [-48, -26], [-53, -34], [-58, -38], [-65, -43], [-68, -52],
    [-72, -55], [-75, -50], [-73, -40], [-71, -30], [-71, -18], [-77, -12],
    [-81, -5], [-79, 2],
  ],
  // Iceland
  [[-24, 64], [-22, 66], [-14, 66], [-14, 64]],
  // Great Britain
  [[-6, 50], [-5, 54], [-5, 58], [-2, 58], [1.5, 52.5], [1, 51]],
  // Ireland
  [[-10, 52], [-9.5, 54.5], [-6, 55], [-6, 52]],
  // Eurasia (Europe + Asia)
  [
    [-9, 37], [-9, 43], [-2, 43.5], [-4.5, 48], [2, 51], [8.5, 54], [10.5, 57],
    [12, 54], [14.5, 54], [19, 54.5], [21, 56], [24, 59], [28, 60], [21, 61],
    [25, 65.5], [18, 63], [11, 59], [5, 61], [10, 64], [16, 69], [28, 71],
    [40, 67], [58, 70], [72, 73], [104, 77], [135, 72], [170, 69], [178, 66],
    [162, 60], [156, 51], [141, 54], [135, 44], [129, 35], [126, 38], [122, 40],
    [122, 31], [118, 24], [109, 20], [109, 12], [103, 1], [100, 7], [97, 16],
    [89, 22], [80, 15], [77, 8], [72, 21], [67, 25], [56, 26], [59, 22],
    [52, 16], [44, 13], [35, 29], [36, 36], [26, 39], [27, 41], [23, 38],
    [20, 40], [14, 45], [16, 41], [18, 40], [15, 38], [12, 42], [9, 44],
    [3, 43], [0, 39], [-5.5, 36],
  ],
  // Japan
  [
    [130, 31.5], [131, 34], [136, 34.5], [140, 35.5], [141.5, 38.5], [141, 41],
    [145, 43.5], [142, 45], [140, 42], [138, 37], [133, 35.5],
  ],
  // Taiwan
  [[120.2, 22.5], [121.8, 25.1], [121.4, 22.2]],
  // Philippines
  [[120, 14.5], [121, 18.5], [123, 14], [126, 8], [122, 7], [122, 12]],
  // Sumatra
  [[95.5, 5.5], [99, 3], [105.5, -5.8], [102, -3.5], [97, 2]],
  // Java
  [[105.5, -6.2], [114.4, -8], [114, -8.7], [106, -7.2]],
  // Borneo
  [[109, 1], [117, 6.5], [118.5, 1], [116, -3.5], [111, -3]],
  // New Guinea
  [[131, -1], [141, -2.5], [150, -10], [143, -8.5], [136, -5]],
  // Africa
  [
    [-6, 35.5], [10, 37], [12, 33], [20, 32], [32, 31], [35, 28], [43, 12],
    [51, 11.5], [46, 3], [40, -5], [40, -15], [35, -24], [28, -33], [19, -34.5],
    [15, -26], [12, -16], [12, -6], [9, 4], [2, 6], [-8, 5], [-16, 12],
    [-17, 15], [-16, 21], [-10, 30],
  ],
  // Madagascar
  [[44, -25], [44.5, -18], [49.5, -12], [50, -17], [47, -25]],
  // Australia
  [
    [114, -22], [122, -18], [131, -12], [136, -12], [142, -11], [146, -18],
    [153, -27], [150, -37], [140, -38], [135, -34], [128, -32], [115, -34],
    [114, -27],
  ],
  // Tasmania
  [[144.8, -41], [148.2, -41], [147, -43.5], [145.5, -43]],
  // New Zealand
  [[173, -35], [178, -38], [175, -41.5], [172, -39]],
  [[172, -41.5], [174, -42], [169, -46.5], [166.5, -45.5]],
  // Antarctica
  [
    [-180, -72], [-140, -74], [-100, -72], [-62, -64], [-55, -72], [-20, -72],
    [20, -70], [70, -69], [120, -67], [165, -72], [180, -74], [180, -86], [-180, -86],
  ],
];

const LAND_PATHS: readonly string[] = WORLD_LAND_RINGS.map((ring) => {
  const pts = ring.map(([lon, lat]) => {
    const p = projectLatLon(lat, lon);
    return `${p.x.toFixed(1)},${p.y.toFixed(1)}`;
  });
  return `M ${pts.join(' L ')} Z`;
});

const GRATICULE_LONS = [-150, -120, -90, -60, -30, 0, 30, 60, 90, 120, 150];
const GRATICULE_LATS = [-60, -30, 0, 30, 60];

interface MapViewport {
  centerX: number;
  centerY: number;
  zoom: number;
}

interface PinnedRow {
  row: BaseRowDto;
  lat: number;
  lon: number;
  x: number;
  y: number;
  pinColor: string | null;
}

function clampViewport(vp: MapViewport): MapViewport {
  const zoom = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, vp.zoom));
  const halfW = MAP_WIDTH / (2 * zoom);
  const halfH = MAP_HEIGHT / (2 * zoom);
  const centerX = Math.max(halfW, Math.min(MAP_WIDTH - halfW, vp.centerX));
  const centerY = Math.max(halfH, Math.min(MAP_HEIGHT - halfH, vp.centerY));
  return { centerX, centerY, zoom };
}

function computeFitViewport(pins: readonly PinnedRow[]): MapViewport {
  if (pins.length === 0) {
    return { centerX: MAP_WIDTH / 2, centerY: MAP_HEIGHT / 2, zoom: 1 };
  }
  if (pins.length === 1) {
    return clampViewport({ centerX: pins[0]!.x, centerY: pins[0]!.y, zoom: 4 });
  }
  let minX = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  for (const p of pins) {
    minX = Math.min(minX, p.x);
    maxX = Math.max(maxX, p.x);
    minY = Math.min(minY, p.y);
    maxY = Math.max(maxY, p.y);
  }
  const spanX = Math.max(24, (maxX - minX) * 1.45);
  const spanY = Math.max(18, (maxY - minY) * 1.45);
  const zoom = Math.min(12, Math.max(1, Math.min(MAP_WIDTH / spanX, MAP_HEIGHT / spanY)));
  return clampViewport({
    centerX: (minX + maxX) / 2,
    centerY: (minY + maxY) / 2,
    zoom: Number(zoom.toFixed(2)),
  });
}

function initialViewportFromConfig(
  pins: readonly PinnedRow[],
  mapConfig?: BaseMapConfigDto | null,
): MapViewport {
  if (mapConfig?.defaultCenter || mapConfig?.defaultZoom) {
    const base = computeFitViewport(pins);
    const center = mapConfig.defaultCenter
      ? projectLatLon(mapConfig.defaultCenter.lat, mapConfig.defaultCenter.lon)
      : { x: base.centerX, y: base.centerY };
    const zoom = mapConfig.defaultZoom
      ? Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, Math.pow(1.45, mapConfig.defaultZoom - 1)))
      : base.zoom;
    return clampViewport({ centerX: center.x, centerY: center.y, zoom: Number(zoom.toFixed(2)) });
  }
  return computeFitViewport(pins);
}

export interface BasesMapViewProps {
  rows: readonly BaseRowDto[];
  columns: readonly BaseColumnDto[];
  mapConfig?: BaseMapConfigDto | null;
  localizeColumnLabel: (col: BaseColumnDto) => string;
  onOpenPage?: (pageId: string) => void;
}

/** How far a finger may move between press and release and still tap a pin. */
const TAP_SLOP_PX = 10;

/** How long after a drag ended the browser may still send that drag's own click. */
const DRAG_CLICK_MS = 400;

/**
 * The pin a click on a pin's `<g>` means. Its invisible touch area (44 px, on the phone) can lie
 * over the markers of pins next to it, so a tap there means the pin whose marker is the nearest;
 * a tap on a marker or a label means that pin.
 */
function tappedPinPath(e: ReactMouseEvent<SVGGElement>, ownPath: string): string {
  const target = e.target instanceof Element ? e.target : null;
  // A click made by a key or a screen reader has no place on the screen.
  if (e.detail === 0 || !target?.classList.contains('base-map__pin-hit')) return ownPath;
  const distanceTo = (pin: Element): number => {
    const box = pin.querySelector('.base-map__pin-drop')?.getBoundingClientRect();
    if (!box) return Number.POSITIVE_INFINITY;
    return Math.hypot(
      e.clientX - (box.left + box.width / 2),
      e.clientY - (box.top + box.height / 2),
    );
  };
  let nearest = ownPath;
  let nearestDistance = distanceTo(e.currentTarget);
  for (const pin of e.currentTarget.parentElement?.querySelectorAll('.base-map__pin') ?? []) {
    const distance = distanceTo(pin);
    if (distance < nearestDistance) {
      nearest = pin.getAttribute('data-pin-path') ?? ownPath;
      nearestDistance = distance;
    }
  }
  return nearest;
}

export function BasesMapView({
  rows,
  columns,
  mapConfig,
  localizeColumnLabel,
  onOpenPage,
}: BasesMapViewProps) {
  const { t } = useI18n();

  const pinnedRows = useMemo<PinnedRow[]>(() => {
    const out: PinnedRow[] = [];
    for (const row of rows) {
      const c = row.coordinates;
      if (!c || !Number.isFinite(c.lat) || !Number.isFinite(c.lon)) continue;
      if (c.lat < -90 || c.lat > 90 || c.lon < -180 || c.lon > 180) continue;
      const pt = projectLatLon(c.lat, c.lon);
      out.push({
        row,
        lat: c.lat,
        lon: c.lon,
        x: pt.x,
        y: pt.y,
        pinColor: resolveMapPinColor(row.markerColor),
      });
    }
    return out;
  }, [rows]);

  const [viewport, setViewport] = useState<MapViewport>(() =>
    initialViewportFromConfig(pinnedRows, mapConfig),
  );
  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);

  const stageRef = useRef<HTMLDivElement | null>(null);
  const [stageSize, setStageSize] = useState<{ width: number; height: number }>(() => {
    const winW = typeof window !== 'undefined' && window.innerWidth > 0 ? window.innerWidth : 1200;
    return {
      width: Math.max(180, winW - 44),
      height: winW <= 600 ? 310 : 480,
    };
  });

  useLayoutEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const measure = () => {
      const rect = el.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        setStageSize((prev) =>
          Math.abs(prev.width - rect.width) < 0.5 && Math.abs(prev.height - rect.height) < 0.5
            ? prev
            : { width: rect.width, height: rect.height },
        );
      }
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // The pin whose touch area a drag of the map began on, and when that drag ended: the click the
  // browser sends to it right after selects nothing. A click on another pin, or a later one without
  // a press of its own (a screen reader's), does.
  const draggedPinRef = useRef<{ path: string; at: number } | null>(null);
  const dragRef = useRef<{
    pointerId: number;
    pinPath: string | null;
    startClientX: number;
    startClientY: number;
    startCenterX: number;
    startCenterY: number;
    moved: boolean;
  } | null>(null);

  const pinsSignature = useMemo(
    () => pinnedRows.map((p) => `${p.row.path}:${p.lat.toFixed(4)},${p.lon.toFixed(4)}`).join('|'),
    [pinnedRows],
  );
  const configSignature = `${mapConfig?.defaultZoom ?? ''}|${mapConfig?.defaultCenter?.lat ?? ''},${mapConfig?.defaultCenter?.lon ?? ''}`;
  const lastInitSigRef = useRef<string>(`${pinsSignature}@@${configSignature}`);

  useEffect(() => {
    const nextSig = `${pinsSignature}@@${configSignature}`;
    if (nextSig !== lastInitSigRef.current) {
      lastInitSigRef.current = nextSig;
      setViewport(initialViewportFromConfig(pinnedRows, mapConfig));
    }
  }, [pinsSignature, configSignature, pinnedRows, mapConfig]);

  useEffect(() => {
    if (selectedPath && !pinnedRows.some((p) => p.row.path === selectedPath)) {
      setSelectedPath(null);
    }
  }, [pinnedRows, selectedPath]);

  useAndroidBackHandler(selectedPath !== null, BACK_PRIORITY.POPOVER, () => {
    setSelectedPath(null);
  });

  const selectedPin = useMemo(
    () => (selectedPath ? pinnedRows.find((p) => p.row.path === selectedPath) ?? null : null),
    [pinnedRows, selectedPath],
  );

  const handleZoomIn = useCallback(() => {
    setViewport((vp) => clampViewport({ ...vp, zoom: Number((vp.zoom * 1.45).toFixed(2)) }));
  }, []);

  const handleZoomOut = useCallback(() => {
    setViewport((vp) => clampViewport({ ...vp, zoom: Number((vp.zoom / 1.45).toFixed(2)) }));
  }, []);

  const handleFitPins = useCallback(() => {
    setViewport(computeFitViewport(pinnedRows));
  }, [pinnedRows]);

  const handleResetWorld = useCallback(() => {
    setViewport({ centerX: MAP_WIDTH / 2, centerY: MAP_HEIGHT / 2, zoom: 1 });
  }, []);

  const handleWheel = (e: ReactWheelEvent<HTMLDivElement>) => {
    if (!Number.isFinite(e.deltaY) || e.deltaY === 0) return;
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.2 : 1 / 1.2;
    setViewport((vp) => clampViewport({ ...vp, zoom: Number((vp.zoom * factor).toFixed(2)) }));
  };

  const handlePointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    // A second finger does not take the map from the one that drags it.
    if (dragRef.current && e.isPrimary === false) return;
    draggedPinRef.current = null;
    dragRef.current = null;
    setDragging(false);
    const target = e.target instanceof Element ? e.target : null;
    // A pin's invisible touch area is map as well: with pins close together it covers much of it.
    if (
      target?.closest('.base-map__popup, .base-map__pin, button') &&
      !target.classList.contains('base-map__pin-hit')
    ) {
      return;
    }
    if (e.button !== 0 && e.pointerType === 'mouse') return;
    dragRef.current = {
      pointerId: e.pointerId,
      pinPath: target?.closest('.base-map__pin')?.getAttribute('data-pin-path') ?? null,
      startClientX: e.clientX,
      startClientY: e.clientY,
      startCenterX: viewport.centerX,
      startCenterY: viewport.centerY,
      moved: false,
    };
    setDragging(true);
  };

  const handlePointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    const active = dragRef.current;
    if (!active || active.pointerId !== e.pointerId) return;
    const dxPx = e.clientX - active.startClientX;
    const dyPx = e.clientY - active.startClientY;
    if (Math.hypot(dxPx, dyPx) > TAP_SLOP_PX) {
      active.moved = true;
    }
    const rect = stageRef.current?.getBoundingClientRect();
    const stageW = rect && rect.width > 0 ? rect.width : 800;
    const stageH = rect && rect.height > 0 ? rect.height : 480;
    const viewW = MAP_WIDTH / viewport.zoom;
    const viewH = MAP_HEIGHT / viewport.zoom;
    const dxMap = (dxPx / stageW) * viewW;
    const dyMap = (dyPx / stageH) * viewH;
    setViewport((vp) =>
      clampViewport({
        ...vp,
        centerX: active.startCenterX - dxMap,
        centerY: active.startCenterY - dyMap,
      }),
    );
  };

  const handlePointerUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    const active = dragRef.current;
    if (!active || active.pointerId !== e.pointerId) return;
    // No click follows a cancelled gesture, nor a pointer that left the map.
    if (active.moved && active.pinPath !== null && e.type === 'pointerup') {
      draggedPinRef.current = { path: active.pinPath, at: performance.now() };
    }
    dragRef.current = null;
    setDragging(false);
  };

  const handleStageKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'Escape' && selectedPath) {
      e.preventDefault();
      setSelectedPath(null);
    } else if (e.key === '+' || e.key === '=') {
      e.preventDefault();
      handleZoomIn();
    } else if (e.key === '-') {
      e.preventDefault();
      handleZoomOut();
    }
  };

  const viewW = MAP_WIDTH / viewport.zoom;
  const viewH = MAP_HEIGHT / viewport.zoom;
  const viewX = viewport.centerX - viewW / 2;
  const viewY = viewport.centerY - viewH / 2;
  const invScale = 1 / viewport.zoom;

  // Render the selected pin last so its marker and label sit cleanly above neighbors,
  // and skip labels on clustered unselected pins whose boxes would overlap in screen space.
  const { orderedPins, visibleLabelPaths } = useMemo(() => {
    const ordered = selectedPath
      ? [
          ...pinnedRows.filter((p) => p.row.path !== selectedPath),
          ...pinnedRows.filter((p) => p.row.path === selectedPath),
        ]
      : pinnedRows;

    const visible = new Set<string>();
    const placed: Array<{ x1: number; y1: number; x2: number; y2: number }> = [];
    const consider = (pin: PinnedRow, force: boolean) => {
      const shortTitle =
        pin.row.title.length > 18 ? `${pin.row.title.slice(0, 17)}…` : pin.row.title;
      const labelW = Math.max(44, shortTitle.length * 6.5 + 12);
      const sx = (pin.x - viewX) * viewport.zoom;
      const sy = (pin.y - viewY) * viewport.zoom;
      const box = {
        x1: sx + 8,
        y1: sy - 30,
        x2: sx + 14 + labelW,
        y2: sy - 6,
      };
      if (!force) {
        for (const prev of placed) {
          if (box.x1 < prev.x2 && box.x2 > prev.x1 && box.y1 < prev.y2 && box.y2 > prev.y1) {
            return;
          }
        }
      }
      visible.add(pin.row.path);
      placed.push(box);
    };

    if (selectedPath) {
      const sel = pinnedRows.find((p) => p.row.path === selectedPath);
      if (sel) consider(sel, true);
    }
    if (pinnedRows.length <= 18) {
      for (const pin of pinnedRows) {
        if (pin.row.path === selectedPath) continue;
        consider(pin, false);
      }
    }
    return { orderedPins: ordered, visibleLabelPaths: visible };
  }, [pinnedRows, selectedPath, viewX, viewY, viewport.zoom]);

  const popupProps = useMemo(() => {
    if (!selectedPin) return [];
    const items: Array<{ label: string; value: string }> = [];
    for (let i = 0; i < columns.length; i += 1) {
      const col = columns[i]!;
      const colId = col.id.toLowerCase();
      if (colId === 'file.name' || colId === 'title') continue;
      const cell = selectedPin.row.cells[i];
      if (!cell || cell.empty || !cell.text.trim()) continue;
      items.push({ label: localizeColumnLabel(col), value: cell.text.trim() });
      if (items.length >= 5) break;
    }
    return items;
  }, [columns, localizeColumnLabel, selectedPin]);

  return (
    <div className="base-map" data-testid="base-map-view">
      <div className="base-map__toolbar">
        <span className="base-map__count" data-testid="base-map-count">
          {t('baseMapPinnedCount', { pinned: pinnedRows.length, total: rows.length })}
        </span>
        <div className="base-map__controls">
          <button
            type="button"
            className="rbv-icon-btn"
            data-testid="base-map-zoom-out"
            aria-label={t('baseMapZoomOut')}
            title={t('baseMapZoomOut')}
            disabled={viewport.zoom <= MIN_ZOOM}
            onClick={handleZoomOut}
          >
            <ZoomOut size={14} aria-hidden="true" />
          </button>
          <span className="base-map__zoom-label" data-testid="base-map-zoom-value">
            {Math.round(viewport.zoom * 100)}%
          </span>
          <button
            type="button"
            className="rbv-icon-btn"
            data-testid="base-map-zoom-in"
            aria-label={t('baseMapZoomIn')}
            title={t('baseMapZoomIn')}
            disabled={viewport.zoom >= MAX_ZOOM}
            onClick={handleZoomIn}
          >
            <ZoomIn size={14} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="rbv-quiet-pill"
            data-testid="base-map-fit"
            disabled={pinnedRows.length === 0}
            onClick={handleFitPins}
          >
            <Crosshair size={12} aria-hidden="true" />
            <span>{t('baseMapFitPins')}</span>
          </button>
          <button
            type="button"
            className="rbv-quiet-pill"
            data-testid="base-map-reset"
            onClick={handleResetWorld}
          >
            <Globe size={12} aria-hidden="true" />
            <span>{t('baseMapResetWorld')}</span>
          </button>
        </div>
      </div>

      {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not */}
      <div
        ref={stageRef}
        className="base-map__stage"
        data-testid="base-map-stage"
        data-dragging={dragging ? 'true' : undefined}
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
        tabIndex={0}
        role="region"
        aria-label={t('baseMapAria')}
        onWheel={handleWheel}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
        onPointerLeave={handlePointerUp}
        onKeyDown={handleStageKeyDown}
      >
        <svg
          className="base-map__svg"
          data-testid="base-map-svg"
          viewBox={`${viewX.toFixed(2)} ${viewY.toFixed(2)} ${viewW.toFixed(2)} ${viewH.toFixed(2)}`}
          preserveAspectRatio="xMidYMid meet"
        >
          <rect
            x={0}
            y={0}
            width={MAP_WIDTH}
            height={MAP_HEIGHT}
            className="base-map__ocean"
          />

          {/* Offline graticule grid */}
          <g className="base-map__graticule-layer" aria-hidden="true">
            {GRATICULE_LONS.map((lon) => {
              const x = projectLatLon(0, lon).x;
              return (
                <line
                  key={`lon-${lon}`}
                  x1={x}
                  y1={0}
                  x2={x}
                  y2={MAP_HEIGHT}
                  vectorEffect="non-scaling-stroke"
                  className={
                    lon === 0
                      ? 'base-map__graticule base-map__graticule--major'
                      : 'base-map__graticule'
                  }
                />
              );
            })}
            {GRATICULE_LATS.map((lat) => {
              const y = projectLatLon(lat, 0).y;
              return (
                <line
                  key={`lat-${lat}`}
                  x1={0}
                  y1={y}
                  x2={MAP_WIDTH}
                  y2={y}
                  vectorEffect="non-scaling-stroke"
                  className={
                    lat === 0
                      ? 'base-map__graticule base-map__graticule--major'
                      : 'base-map__graticule'
                  }
                />
              );
            })}
          </g>

          {/* Offline vector world landmass outlines */}
          <g className="base-map__land-layer" aria-hidden="true">
            {LAND_PATHS.map((d, idx) => (
              <path
                key={`land-${idx}`}
                d={d}
                vectorEffect="non-scaling-stroke"
                className="base-map__land"
              />
            ))}
          </g>

          {/* Interactive pin markers */}
          <g className="base-map__pins-layer">
            {orderedPins.map((pin) => {
              const isSelected = selectedPath === pin.row.path;
              const showLabel = visibleLabelPaths.has(pin.row.path);
              const pinScale = invScale * (isSelected ? 1.2 : 1);
              const baseUnitPx = Math.max(
                0.05,
                Math.min(stageSize.width / MAP_WIDTH, stageSize.height / MAP_HEIGHT),
              );
              const hitRadius = Math.max(
                22,
                Math.ceil(22.5 / (baseUnitPx * (isSelected ? 1.2 : 1))),
              );
              const coordLabel = formatCoordinates(pin.lat, pin.lon);
              const shortTitle =
                pin.row.title.length > 18 ? `${pin.row.title.slice(0, 17)}…` : pin.row.title;
              const labelW = Math.max(44, shortTitle.length * 6.5 + 12);
              return (
                <g
                  key={pin.row.path}
                  role="button"
                  tabIndex={0}
                  className="base-map__pin"
                  data-testid={`base-map-pin-${pin.row.path}`}
                  data-pin-path={pin.row.path}
                  data-selected={isSelected ? 'true' : 'false'}
                  data-lat={pin.lat}
                  data-lon={pin.lon}
                  aria-label={t('baseMapPinAria', {
                    title: pin.row.title,
                    coords: coordLabel,
                  })}
                  style={
                    pin.pinColor
                      ? ({ '--map-pin-color': pin.pinColor } as CSSProperties)
                      : undefined
                  }
                  transform={`translate(${pin.x.toFixed(2)}, ${pin.y.toFixed(2)}) scale(${pinScale.toFixed(4)})`}
                  onClick={(e) => {
                    e.stopPropagation();
                    const dragged = draggedPinRef.current;
                    if (dragged?.path === pin.row.path) {
                      draggedPinRef.current = null;
                      if (e.detail > 0 && performance.now() - dragged.at < DRAG_CLICK_MS) return;
                    }
                    const path = tappedPinPath(e, pin.row.path);
                    setSelectedPath((prev) => (prev === path ? null : path));
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      e.stopPropagation();
                      setSelectedPath((prev) => (prev === pin.row.path ? null : pin.row.path));
                    }
                  }}
                >
                  <circle cx={0} cy={-10} r={hitRadius} className="base-map__pin-hit" />
                  <circle cx={0} cy={-10} r={14} className="base-map__pin-halo" />
                  <path
                    d="M 0 0 C -5 -7 -8 -11 -8 -15 A 8 8 0 1 1 8 -15 C 8 -11 5 -7 0 0 Z"
                    className="base-map__pin-drop"
                  />
                  <circle cx={0} cy={-15} r={2.8} className="base-map__pin-dot" />
                  {showLabel ? (
                    <g transform="translate(11, -19)">
                      <rect
                        x={0}
                        y={-9}
                        width={labelW}
                        height={18}
                        rx={5}
                        className="base-map__pin-label-bg"
                      />
                      <text x={6} y={4} fontSize={10.5} className="base-map__pin-label">
                        {shortTitle}
                      </text>
                    </g>
                  ) : null}
                </g>
              );
            })}
          </g>
        </svg>

        {pinnedRows.length === 0 ? (
          <div className="base-map__empty" data-testid="base-map-empty">
            <MapPin size={20} className="base-map__empty-icon" aria-hidden="true" />
            <p className="base-map__empty-title">{t('baseMapEmptyTitle')}</p>
            <p className="base-map__empty-hint">{t('baseMapEmptyHint')}</p>
          </div>
        ) : null}

        {selectedPin ? (
          <div
            className="base-map__popup"
            role="region"
            aria-label={selectedPin.row.title}
            data-testid="base-map-popup"
            onPointerDown={(e) => e.stopPropagation()}
          >
            <div className="base-map__popup-head">
              <div className="base-map__popup-title-wrap">
                <button
                  type="button"
                  className="base-map__popup-title"
                  data-testid="base-map-popup-title"
                  onClick={() => onOpenPage?.(selectedPin.row.path)}
                >
                  <FileText size={14} aria-hidden="true" />
                  <span>{selectedPin.row.title}</span>
                </button>
                <span className="base-map__popup-coords" data-testid="base-map-popup-coords">
                  {formatCoordinates(selectedPin.lat, selectedPin.lon)}
                </span>
                {selectedPin.row.markerIcon ? (
                  <span className="base-map__popup-badge">{selectedPin.row.markerIcon}</span>
                ) : null}
              </div>
              <button
                type="button"
                className="base-map__popup-close"
                data-testid="base-map-popup-close"
                aria-label={t('baseMapPopupClose')}
                onClick={() => setSelectedPath(null)}
              >
                <X size={14} aria-hidden="true" />
              </button>
            </div>

            {popupProps.length > 0 ? (
              <dl className="base-map__popup-props">
                {popupProps.map((prop) => (
                  <div key={prop.label} className="base-map__popup-prop">
                    <dt>{prop.label}</dt>
                    <dd>{prop.value}</dd>
                  </div>
                ))}
              </dl>
            ) : null}

            <div className="base-map__popup-foot">
              <button
                type="button"
                className="base-map__popup-open"
                data-testid="base-map-popup-open"
                onClick={() => onOpenPage?.(selectedPin.row.path)}
              >
                <span>{t('baseMapOpenNote')}</span>
                <span aria-hidden="true">↗</span>
              </button>
            </div>
          </div>
        ) : null}
      </div>

      {pinnedRows.length > 0 ? (
        <div className="base-map__strip" data-testid="base-map-pin-strip">
          {pinnedRows.map((pin) => {
            const isSelected = selectedPath === pin.row.path;
            return (
              <button
                key={pin.row.path}
                type="button"
                className="base-map__chip"
                data-testid={`base-map-chip-${pin.row.path}`}
                data-selected={isSelected ? 'true' : 'false'}
                style={
                  pin.pinColor
                    ? ({ '--map-pin-color': pin.pinColor } as CSSProperties)
                    : undefined
                }
                onClick={() => {
                  setSelectedPath(pin.row.path);
                  setViewport((vp) =>
                    clampViewport({
                      centerX: pin.x,
                      centerY: pin.y,
                      zoom: Math.max(vp.zoom, 3.5),
                    }),
                  );
                }}
              >
                <span className="base-map__chip-dot" aria-hidden="true" />
                <span>{pin.row.title}</span>
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
