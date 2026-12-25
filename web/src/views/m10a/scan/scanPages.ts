import type { NormalizedCornerDto } from '@/rpc';

export type ScanLook = 'original' | 'color' | 'gray' | 'bw';
export type ScanCorner = 'tl' | 'tr' | 'br' | 'bl';
export type ScanQuad = Record<ScanCorner, { x: number; y: number }>;
export type ScanRotation = 0 | 90 | 180 | 270;

export interface ScanPage {
  id: string;
  sourceUrl: string;
  /** The page as it will be saved, small; the photo until it is made. */
  previewUrl: string;
  /** The corners, in shares of the photo. */
  quad: ScanQuad;
  look: ScanLook;
  rotation: ScanRotation;
  brightness: number;
  contrast: number;
  /** The imported file's name, to say which one could not be read. */
  name?: string;
  /** What `previewUrl` was made from (`previewKey`). */
  previewKey?: string;
  /** The corners are to be looked for. What is found goes in only while the page has those of `from`. */
  search: { from: ScanQuad; asked: boolean } | null;
}

/** The pages of a scan. The one just taken is `draft` until it is kept. */
export interface ScanWork {
  pages: ScanPage[];
  draft: ScanPage | null;
  /** The page of `pages` on the stage, when there is no draft. */
  currentId: string | null;
}

export const NO_WORK: ScanWork = { pages: [], draft: null, currentId: null };

export const DEFAULT_QUAD: ScanQuad = {
  tl: { x: 0.06, y: 0.06 },
  tr: { x: 0.94, y: 0.06 },
  br: { x: 0.94, y: 0.94 },
  bl: { x: 0.06, y: 0.94 },
};

export const FULL_FRAME_QUAD: ScanQuad = {
  tl: { x: 0, y: 0 },
  tr: { x: 1, y: 0 },
  br: { x: 1, y: 1 },
  bl: { x: 0, y: 1 },
};

export const CORNERS_ORDER: ScanCorner[] = ['tl', 'tr', 'br', 'bl'];

export type CornerTuple = [NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto];

export function newScanPage(id: string, sourceUrl: string, name?: string): ScanPage {
  return {
    id,
    sourceUrl,
    previewUrl: sourceUrl,
    quad: DEFAULT_QUAD,
    look: 'color',
    rotation: 0,
    brightness: 0,
    contrast: 0,
    search: { from: DEFAULT_QUAD, asked: false },
    ...(name ? { name } : {}),
  };
}

// ---- The pages -----------------------------------------------------------------------------------

/** Every page there is, in the order they are saved. */
export function allPages({ pages, draft }: ScanWork): ScanPage[] {
  return draft ? [...pages, draft] : pages;
}

/** The page on the stage goes to the others, so that another can take its place. */
export function withDraftKept(work: ScanWork): ScanWork {
  return work.draft ? { pages: allPages(work), draft: null, currentId: null } : work;
}

export function withPageChanged(work: ScanWork, id: string, change: (page: ScanPage) => ScanPage): ScanWork {
  const changed = (p: ScanPage) => (p.id === id ? change(p) : p);
  return { ...work, pages: work.pages.map(changed), draft: work.draft && changed(work.draft) };
}

export function withoutPages(work: ScanWork, ids: ReadonlySet<string>): ScanWork {
  return {
    ...work,
    pages: work.pages.filter((p) => !ids.has(p.id)),
    draft: work.draft && ids.has(work.draft.id) ? null : work.draft,
  };
}

/** Everything a page's preview is made from (its photo never changes). */
export function previewKey({ look, rotation, brightness, contrast, quad }: ScanPage): string {
  const corners = quadToTuple(quad)
    .map(({ x, y }) => `${x.toFixed(4)},${y.toFixed(4)}`)
    .join(',');
  return `${look}:${rotation}:${brightness}:${contrast}:${corners}`;
}

// ---- The corners ---------------------------------------------------------------------------------

export function clamp01(v: number): number {
  return Math.min(1, Math.max(0, v));
}

/** Where a point of the photo, in shares of it, is drawn once it is turned clockwise by `rotation`. */
export function turnedShare({ x, y }: { x: number; y: number }, rotation: ScanRotation) {
  switch (rotation) {
    case 90:
      return { x: 1 - y, y: x };
    case 180:
      return { x: 1 - x, y: 1 - y };
    case 270:
      return { x: y, y: 1 - x };
    default:
      return { x, y };
  }
}

/** The point of the photo that is drawn at `shown` of the turned photo. */
export function photoShare(shown: { x: number; y: number }, rotation: ScanRotation) {
  return turnedShare(shown, ((360 - rotation) % 360) as ScanRotation);
}

export function quadToTuple(quad: ScanQuad): CornerTuple {
  return [quad.tl, quad.tr, quad.br, quad.bl];
}

export function tupleToQuad([tl, tr, br, bl]: CornerTuple): ScanQuad {
  const inside = ({ x, y }: NormalizedCornerDto) => ({ x: clamp01(x), y: clamp01(y) });
  return { tl: inside(tl), tr: inside(tr), br: inside(br), bl: inside(bl) };
}

/** The least a page's outline turns at a corner: that of a page of about 3 % by 3 % of the photo. */
const LEAST_TURN = 0.001;

/** The corners outline a page: none crossed over another, none inside the other three, not flat. */
export function outlinesPage(quad: ScanQuad): boolean {
  const corners = quadToTuple(quad);
  return corners.every((a, i) => {
    const b = corners[(i + 1) % 4]!;
    const c = corners[(i + 2) % 4]!;
    return (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x) >= LEAST_TURN;
  });
}

/** `corner` moved towards `to`, as far as the four still outline a page. */
export function withCornerMoved(quad: ScanQuad, corner: ScanCorner, to: { x: number; y: number }): ScanQuad {
  const from = quad[corner];
  const moved = (part: number): ScanQuad => ({
    ...quad,
    [corner]: { x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part },
  });
  const whole = { ...quad, [corner]: to };
  if (outlinesPage(whole)) return whole;
  // Where a corner may stand is convex: from where it is, one stretch of the way is good.
  let good = 0;
  let bad = 1;
  for (let i = 0; i < 12; i += 1) {
    const middle = (good + bad) / 2;
    if (outlinesPage(moved(middle))) good = middle;
    else bad = middle;
  }
  return good > 0 ? moved(good) : quad;
}
