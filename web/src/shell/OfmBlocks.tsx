import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from 'react';
import { createPortal } from 'react-dom';
import {
  AlertCircle,
  AlertTriangle,
  BookOpen,
  Bug,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Copy,
  Download,
  Flame,
  FolderOpen,
  HelpCircle,
  Info,
  ListChecks,
  Pencil,
  Quote,
  Share2,
  Sparkles,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { mayTakeFocus } from './focusGuard';
import {
  copyNotebookImage,
  getImageActionCapabilities,
  revealNotebookImage,
  saveNotebookImageCopy,
  shareNotebookImage,
} from './imageActions';
import { isTopOverlay, useOverlay } from './overlayStack';
import { recordQaOverlay } from './qaCoverage';
import { useViewport } from './useViewport';

// ---- Obsidian Embed Dimensions (`![[img.png|300]]`, `|300x200`, `|Alt|300x200`) ----------------

export interface ParsedEmbedDimensions {
  alt: string;
  width?: number;
  height?: number;
}

function parsePositivePx(raw: string): number | undefined {
  const s = raw.trim();
  if (!/^\d{1,5}$/.test(s)) return undefined;
  const val = Number.parseInt(s, 10);
  return val >= 1 && val <= 16384 ? val : undefined;
}

function parseDimToken(token: string): { width: number; height?: number } | null {
  const trimmed = token.trim();
  const solo = parsePositivePx(trimmed);
  if (solo !== undefined) return { width: solo };
  const match = /^(\d{1,5})\s*[xX×]\s*(\d{1,5})$/.exec(trimmed);
  if (!match) return null;
  const w = parsePositivePx(match[1]!);
  const h = parsePositivePx(match[2]!);
  if (w === undefined || h === undefined) return null;
  return { width: w, height: h };
}

export function parseEmbedDimensions(display: string): ParsedEmbedDimensions {
  const trimmed = display.trim();
  if (!trimmed) return { alt: '' };
  const whole = parseDimToken(trimmed);
  if (whole) return { alt: '', width: whole.width, height: whole.height };
  const lastPipe = trimmed.lastIndexOf('|');
  if (lastPipe >= 0) {
    const dim = parseDimToken(trimmed.slice(lastPipe + 1));
    if (dim) {
      return {
        alt: trimmed.slice(0, lastPipe).trim(),
        width: dim.width,
        height: dim.height,
      };
    }
  }
  return { alt: trimmed };
}

// ---- Obsidian Callouts (all 13 canonical types + aliases) ---------------------------------------

export type CalloutTone =
  | 'note'
  | 'abstract'
  | 'info'
  | 'todo'
  | 'tip'
  | 'success'
  | 'question'
  | 'warning'
  | 'failure'
  | 'danger'
  | 'bug'
  | 'example'
  | 'quote';

const CALLOUT_ALIAS_MAP: Record<string, CalloutTone> = {
  note: 'note',
  abstract: 'abstract',
  summary: 'abstract',
  tldr: 'abstract',
  info: 'info',
  todo: 'todo',
  tip: 'tip',
  hint: 'tip',
  important: 'tip',
  success: 'success',
  check: 'success',
  done: 'success',
  question: 'question',
  help: 'question',
  faq: 'question',
  warning: 'warning',
  caution: 'warning',
  attention: 'warning',
  failure: 'failure',
  fail: 'failure',
  missing: 'failure',
  danger: 'danger',
  error: 'danger',
  bug: 'bug',
  example: 'example',
  quote: 'quote',
  cite: 'quote',
};

export function resolveCalloutTone(rawType: string): CalloutTone {
  return CALLOUT_ALIAS_MAP[rawType.trim().toLowerCase()] ?? 'note';
}

export function parseCalloutHeader(line: string): {
  rawType: string;
  tone: CalloutTone;
  fold: '+' | '-' | null;
  title: string;
} | null {
  const match = /^\[!([A-Za-z0-9_-]+)\]([+-])?(?:\s+(.*))?$/.exec(line.trim());
  if (!match) return null;
  const rawType = match[1]!;
  const fold = (match[2] as '+' | '-' | undefined) ?? null;
  const customTitle = (match[3] ?? '').trim();
  const defaultTitle = rawType.charAt(0).toUpperCase() + rawType.slice(1).toLowerCase();
  return {
    rawType,
    tone: resolveCalloutTone(rawType),
    fold,
    title: customTitle || defaultTitle,
  };
}

function CalloutIcon({ tone }: { tone: CalloutTone }) {
  switch (tone) {
    case 'note':
      return <Pencil size={15} />;
    case 'abstract':
      return <BookOpen size={15} />;
    case 'info':
      return <Info size={15} />;
    case 'todo':
      return <CheckCircle2 size={15} />;
    case 'tip':
      return <Flame size={15} />;
    case 'success':
      return <Check size={15} />;
    case 'question':
      return <HelpCircle size={15} />;
    case 'warning':
      return <AlertTriangle size={15} />;
    case 'failure':
      return <X size={15} />;
    case 'danger':
      return <AlertCircle size={15} />;
    case 'bug':
      return <Bug size={15} />;
    case 'example':
      return <ListChecks size={15} />;
    case 'quote':
      return <Quote size={15} />;
  }
}

export interface CalloutCardProps {
  tone: CalloutTone;
  title: ReactNode;
  fold: '+' | '-' | null;
  children?: ReactNode;
}

export function CalloutCard({ tone, title, fold, children }: CalloutCardProps) {
  const [open, setOpen] = useState(fold !== '-');
  const foldable = fold === '+' || fold === '-';

  return (
    <div
      className={`ofm-callout ofm-callout--${tone}`}
      data-testid="ofm-callout"
      data-callout-tone={tone}
      data-callout-open={open ? 'true' : 'false'}
    >
      {foldable ? (
        <button
          type="button"
          className="ofm-callout__header ofm-callout__header--foldable"
          aria-expanded={open}
          onClick={() => setOpen((prev) => !prev)}
        >
          <span className="ofm-callout__icon" aria-hidden="true">
            <CalloutIcon tone={tone} />
          </span>
          <span className="ofm-callout__title">{title}</span>
          <span className="ofm-callout__chevron" aria-hidden="true">
            {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
          </span>
        </button>
      ) : (
        <div className="ofm-callout__header">
          <span className="ofm-callout__icon" aria-hidden="true">
            <CalloutIcon tone={tone} />
          </span>
          <span className="ofm-callout__title">{title}</span>
        </div>
      )}
      {open && children ? <div className="ofm-callout__body">{children}</div> : null}
    </div>
  );
}

// ---- Obsidian 6 Highlight Colors + Highlightr compatibility -------------------------------------

export type HighlightColor = 'yellow' | 'green' | 'blue' | 'pink' | 'purple' | 'orange';

export const OBSIDIAN_HIGHLIGHT_COLORS: HighlightColor[] = [
  'yellow',
  'green',
  'blue',
  'pink',
  'purple',
  'orange',
];

export function resolveHighlightColor(attrOrClass: string): HighlightColor {
  const lower = attrOrClass.toLowerCase();
  if (lower.includes('green') || lower.includes('bbf') || lower.includes('a6f')) return 'green';
  if (lower.includes('blue') || lower.includes('adcc') || lower.includes('9ec')) return 'blue';
  if (lower.includes('pink') || lower.includes('ff5582') || lower.includes('f9a')) return 'pink';
  if (lower.includes('purple') || lower.includes('violet') || lower.includes('d2cb')) {
    return 'purple';
  }
  if (lower.includes('orange') || lower.includes('ffb86c') || lower.includes('fb9')) {
    return 'orange';
  }
  return 'yellow';
}

// ---- Pure-React Syntax-Highlighted Fenced Code Block --------------------------------------------

interface CodeToken {
  kind: 'plain' | 'keyword' | 'string' | 'number' | 'comment' | 'type';
  text: string;
}

const CODE_KEYWORDS = new Set([
  'async',
  'await',
  'break',
  'case',
  'catch',
  'class',
  'const',
  'continue',
  'crate',
  'def',
  'default',
  'do',
  'elif',
  'else',
  'end',
  'enum',
  'export',
  'false',
  'finally',
  'fn',
  'for',
  'from',
  'function',
  'if',
  'impl',
  'import',
  'in',
  'interface',
  'let',
  'local',
  'loop',
  'match',
  'mod',
  'mut',
  'new',
  'nil',
  'None',
  'null',
  'pub',
  'return',
  'select',
  'self',
  'Self',
  'Some',
  'static',
  'struct',
  'switch',
  'then',
  'throw',
  'trait',
  'true',
  'try',
  'type',
  'typeof',
  'undefined',
  'use',
  'var',
  'where',
  'while',
  'with',
  'yield',
]);

function tokenizeCodeLine(line: string, lang: string): CodeToken[] {
  const tokens: CodeToken[] = [];
  const lowerLang = lang.toLowerCase();
  const hashComment = ['py', 'python', 'sh', 'bash', 'zsh', 'yaml', 'yml', 'toml', 'nix', 'r'].includes(
    lowerLang,
  );
  const dashComment = ['lua', 'luau', 'sql', 'haskell'].includes(lowerLang);

  let i = 0;
  while (i < line.length) {
    // Comments
    if (
      line.startsWith('//', i) ||
      (hashComment && line[i] === '#') ||
      (dashComment && line.startsWith('--', i))
    ) {
      tokens.push({ kind: 'comment', text: line.slice(i) });
      break;
    }
    // Strings
    if (line[i] === '"' || line[i] === "'" || line[i] === '`') {
      const q = line[i]!;
      let j = i + 1;
      while (j < line.length) {
        if (line[j] === '\\' && j + 1 < line.length) {
          j += 2;
          continue;
        }
        if (line[j] === q) {
          j += 1;
          break;
        }
        j += 1;
      }
      tokens.push({ kind: 'string', text: line.slice(i, j) });
      i = j;
      continue;
    }
    // Numbers
    if (/\d/.test(line[i]!) && (i === 0 || !/[A-Za-z0-9_]/.test(line[i - 1]!))) {
      let j = i + 1;
      while (j < line.length && /[0-9a-fA-FxX_.]/.test(line[j]!)) j += 1;
      tokens.push({ kind: 'number', text: line.slice(i, j) });
      i = j;
      continue;
    }
    // Identifiers / keywords / PascalCase types
    if (/[A-Za-z_]/.test(line[i]!)) {
      let j = i + 1;
      while (j < line.length && /[A-Za-z0-9_]/.test(line[j]!)) j += 1;
      const word = line.slice(i, j);
      const kind = CODE_KEYWORDS.has(word)
        ? 'keyword'
        : /^[A-Z][A-Za-z0-9_]*$/.test(word)
          ? 'type'
          : 'plain';
      tokens.push({ kind, text: word });
      i = j;
      continue;
    }
    // Plain punctuation / whitespace run
    let j = i + 1;
    while (
      j < line.length &&
      !/[A-Za-z0-9_"'`/#-]/.test(line[j]!)
    ) {
      j += 1;
    }
    tokens.push({ kind: 'plain', text: line.slice(i, j) });
    i = j;
  }
  return tokens;
}

export interface CodeBlockViewProps {
  language: string;
  code: string;
  showLineNumbers?: boolean;
}

export function CodeBlockView({ language, code, showLineNumbers = false }: CodeBlockViewProps) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  const lines = code.split('\n');

  const handleCopy = () => {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(code);
    }
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  };

  return (
    <div className="ofm-codeblock" data-testid="ofm-codeblock" data-language={language || 'text'}>
      <div className="ofm-codeblock__header">
        <span className="ofm-codeblock__lang">{language || 'text'}</span>
        <button
          type="button"
          className="ofm-codeblock__copy"
          onClick={handleCopy}
          aria-label={copied ? t('richInlineCopied') : t('a11yCopyCode')}
        >
          {copied ? <Check size={13} /> : <Copy size={13} />}
          <span>{copied ? t('richInlineCopied') : t('richInlineCopy')}</span>
        </button>
      </div>
      <pre className="ofm-codeblock__pre">
        <code>
          {lines.map((line, idx) => (
            <span key={idx} className="ofm-codeblock__line">
              {showLineNumbers ? (
                <span className="ofm-codeblock__ln" aria-hidden="true">
                  {idx + 1}
                </span>
              ) : null}
              <span className="ofm-codeblock__content">
                {tokenizeCodeLine(line, language).map((tok, tIdx) =>
                  tok.kind === 'plain' ? (
                    tok.text
                  ) : (
                    <span key={tIdx} className={`code-tok code-tok--${tok.kind}`}>
                      {tok.text}
                    </span>
                  ),
                )}
              </span>
              {idx < lines.length - 1 ? '\n' : null}
            </span>
          ))}
        </code>
      </pre>
    </div>
  );
}

// ---- Fullscreen Image Lightbox (Obsidian 1.13: pan/zoom + gallery navigation) -------------------

export interface LightboxImageItem {
  src: string;
  alt: string;
  /** Vault-relative path for images stored in the active notebook (e.g. `assets/photo.png`). */
  vaultPath?: string;
}

export interface ImageLightboxProps {
  images: LightboxImageItem[];
  initialIndex: number;
  onClose: () => void;
}

/** The zoom's limits: half of the fitted picture to five times it. */
export const LIGHTBOX_MIN_ZOOM = 0.5;
export const LIGHTBOX_MAX_ZOOM = 5;
/** What a double click or a double tap on a fitted picture zooms to. */
export const LIGHTBOX_TOGGLE_ZOOM = 2.5;
const LIGHTBOX_ZOOM_STEP = 0.25;
/** A press that moved less than this is a click or a tap, not a drag. */
const LIGHTBOX_DRAG_SLOP_PX = 6;
const LIGHTBOX_DOUBLE_TAP_MS = 320;
const LIGHTBOX_DOUBLE_TAP_SLOP_PX = 32;

/** The picture's zoom and its offset in px from the stage's centre. */
export interface LightboxView {
  zoom: number;
  x: number;
  y: number;
}

/** The stage's size and the picture's fitted size (its layout size at zoom 1), in px. */
export interface LightboxBounds {
  stageW: number;
  stageH: number;
  imageW: number;
  imageH: number;
}

const LIGHTBOX_FIT_VIEW: LightboxView = { zoom: 1, x: 0, y: 0 };

function clampLightboxZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 1;
  const clamped = Math.min(LIGHTBOX_MAX_ZOOM, Math.max(LIGHTBOX_MIN_ZOOM, zoom));
  return Math.round(clamped * 1000) / 1000;
}

function clampSymmetric(value: number, limit: number): number {
  // `+ 0` turns a negative zero into zero, which would print as "-0px".
  return Math.min(limit, Math.max(-limit, Number.isFinite(value) ? value : 0)) + 0;
}

/**
 * Keeps the zoom within its limits and the offset within what the zoomed picture overflows the
 * stage by, so no edge of it can be dragged past the stage's middle. A picture that is not zoomed
 * in sits in the centre.
 */
export function clampLightboxView(view: LightboxView, bounds: LightboxBounds): LightboxView {
  const zoom = clampLightboxZoom(view.zoom);
  if (zoom <= 1) return { zoom, x: 0, y: 0 };
  const maxX = Math.max(0, (bounds.imageW * zoom - bounds.stageW) / 2);
  const maxY = Math.max(0, (bounds.imageH * zoom - bounds.stageH) / 2);
  return { zoom, x: clampSymmetric(view.x, maxX), y: clampSymmetric(view.y, maxY) };
}

/**
 * Zooms to `nextZoom` keeping the picture's point under `focal` (px from the stage's centre) where
 * it is on the screen, as far as the offset's limits allow.
 */
export function zoomLightboxViewAt(
  view: LightboxView,
  nextZoom: number,
  focal: { x: number; y: number },
  bounds: LightboxBounds,
): LightboxView {
  const zoom = clampLightboxZoom(nextZoom);
  const ratio = view.zoom > 0 ? zoom / view.zoom : 1;
  return clampLightboxView(
    {
      zoom,
      x: focal.x - (focal.x - view.x) * ratio,
      y: focal.y - (focal.y - view.y) * ratio,
    },
    bounds,
  );
}

/**
 * The pictures a view shows (`img.ofm-embed__img` under `root`, in reading order) as a gallery
 * opened at the tapped one; the tapped picture alone when the view does not hold it.
 */
export function collectLightboxGallery(
  root: ParentNode | null | undefined,
  tapped: LightboxImageItem,
  tappedElement?: Element | null,
): { images: LightboxImageItem[]; index: number } {
  const images: LightboxImageItem[] = [];
  let index = -1;
  for (const node of root?.querySelectorAll('img.ofm-embed__img') ?? []) {
    const src = node.getAttribute('src');
    if (!src) continue;
    if (node === tappedElement && src === tapped.src) index = images.length;
    const vaultPath = node.getAttribute('data-vault-path')?.trim() || undefined;
    images.push(
      vaultPath
        ? { src, alt: node.getAttribute('alt') ?? '', vaultPath }
        : { src, alt: node.getAttribute('alt') ?? '' },
    );
  }
  if (index < 0) index = images.findIndex((i) => i.src === tapped.src && i.alt === tapped.alt);
  if (index < 0) index = images.findIndex((i) => i.src === tapped.src);
  if (index < 0) return { images: [tapped], index: 0 };
  if (tapped.vaultPath && !images[index]!.vaultPath) {
    images[index] = { ...images[index]!, vaultPath: tapped.vaultPath };
  }
  return { images, index };
}

interface LightboxGesture {
  /** The pointers that are down on the stage, by id, at their last position. */
  pointers: Map<number, { x: number; y: number }>;
  mode: 'idle' | 'press' | 'drag' | 'pinch';
  startX: number;
  startY: number;
  startView: LightboxView;
  startDist: number;
  startMid: { x: number; y: number };
  /** The press began on the picture. */
  onImage: boolean;
  /** The press became a drag or a pinch: the click that follows it closes nothing. */
  moved: boolean;
  lastTap: { time: number; x: number; y: number } | null;
  lastToggleAt: number;
}

export function ImageLightbox({ images, initialIndex, onClose }: ImageLightboxProps) {
  const { t } = useI18n();
  const viewport = useViewport();
  const platform = useAppStore((s) => s.platform);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const [index, setIndex] = useState(() =>
    Math.max(0, Math.min(initialIndex, Math.max(0, images.length - 1))),
  );
  const [view, setView] = useState<LightboxView>(LIGHTBOX_FIT_VIEW);
  // A zoom by a button, a key, the wheel or a double tap glides; a drag or a pinch follows the
  // fingers at once, and so does the next picture of the gallery.
  const [smooth, setSmooth] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [copied, setCopied] = useState(false);
  const [actionBusy, setActionBusy] = useState<'copy' | 'share' | 'save' | null>(null);
  const [statusBanner, setStatusBanner] = useState<{
    kind: 'ok' | 'error';
    message: string;
  } | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const viewRef = useRef<LightboxView>(LIGHTBOX_FIT_VIEW);
  const copiedTimerRef = useRef<number | null>(null);
  const statusTimerRef = useRef<number | null>(null);
  const gestureRef = useRef<LightboxGesture>({
    pointers: new Map(),
    mode: 'idle',
    startX: 0,
    startY: 0,
    startView: LIGHTBOX_FIT_VIEW,
    startDist: 1,
    startMid: { x: 0, y: 0 },
    onImage: false,
    moved: false,
    lastTap: null,
    lastToggleAt: -Infinity,
  });
  const current = images[Math.min(index, images.length - 1)];
  const hasImage = Boolean(current);
  const many = images.length > 1;
  const isPhone = viewport.mode === 'phone';
  const caps = getImageActionCapabilities(platform, Boolean(current?.vaultPath));
  const showActionButtons = caps.canCopy || caps.canShare || caps.canSaveCopy || caps.canReveal;

  const clearFeedbackTimers = () => {
    if (copiedTimerRef.current !== null) {
      window.clearTimeout(copiedTimerRef.current);
      copiedTimerRef.current = null;
    }
    if (statusTimerRef.current !== null) {
      window.clearTimeout(statusTimerRef.current);
      statusTimerRef.current = null;
    }
  };

  useEffect(() => () => clearFeedbackTimers(), []);

  const overlayId = useOverlay(hasImage, {
    blocking: true,
    onEscape: () => {
      onClose();
      return true;
    },
  });

  useAndroidBackHandler(hasImage, BACK_PRIORITY.MODAL, () => {
    onClose();
    return true;
  });

  const showStatus = (kind: 'ok' | 'error', message: string) => {
    if (statusTimerRef.current !== null) {
      window.clearTimeout(statusTimerRef.current);
    }
    setStatusBanner({ kind, message });
    statusTimerRef.current = window.setTimeout(
      () => {
        setStatusBanner(null);
        statusTimerRef.current = null;
      },
      kind === 'error' ? 4000 : 2600,
    );
  };

  /** The stage's centre on the screen, its size and the picture's fitted size. */
  const measure = (): LightboxBounds & { cx: number; cy: number } => {
    const rect = stageRef.current?.getBoundingClientRect();
    const img = imgRef.current;
    return {
      stageW: rect?.width ?? 0,
      stageH: rect?.height ?? 0,
      imageW: img?.offsetWidth ?? 0,
      imageH: img?.offsetHeight ?? 0,
      cx: rect ? rect.left + rect.width / 2 : 0,
      cy: rect ? rect.top + rect.height / 2 : 0,
    };
  };

  const commit = (next: LightboxView, animate: boolean) => {
    viewRef.current = next;
    setView(next);
    setSmooth(animate);
  };

  const zoomAt = (nextZoom: number, clientX: number, clientY: number, animate: boolean) => {
    const m = measure();
    commit(
      zoomLightboxViewAt(viewRef.current, nextZoom, { x: clientX - m.cx, y: clientY - m.cy }, m),
      animate,
    );
  };

  /** One step in or out on the 25 % grid, about the stage's centre. */
  const zoomStep = (direction: 1 | -1) => {
    const steps = viewRef.current.zoom / LIGHTBOX_ZOOM_STEP;
    const next =
      direction > 0 ? Math.floor(steps + 1e-6) + 1 : Math.ceil(steps - 1e-6) - 1;
    const m = measure();
    commit(
      zoomLightboxViewAt(viewRef.current, next * LIGHTBOX_ZOOM_STEP, { x: 0, y: 0 }, m),
      true,
    );
  };

  const resetView = (animate: boolean) => commit(LIGHTBOX_FIT_VIEW, animate);

  const toggleZoomAt = (clientX: number, clientY: number) => {
    if (viewRef.current.zoom !== 1) resetView(true);
    else zoomAt(LIGHTBOX_TOGGLE_ZOOM, clientX, clientY, true);
  };

  const go = (delta: number) => {
    const g = gestureRef.current;
    g.pointers.clear();
    g.mode = 'idle';
    g.lastTap = null;
    setDragging(false);
    clearFeedbackTimers();
    setCopied(false);
    setStatusBanner(null);
    resetView(false);
    setIndex((i) => (Math.min(i, images.length - 1) + delta + images.length) % images.length);
  };

  const handleCopyImage = async () => {
    if (!current || actionBusy) return;
    setActionBusy('copy');
    const outcome = await copyNotebookImage(
      {
        src: current.src,
        vaultPath: current.vaultPath,
        alt: current.alt,
        imgElement: imgRef.current,
      },
      platform,
    );
    setActionBusy(null);
    if (outcome.ok) {
      setCopied(true);
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
      }
      copiedTimerRef.current = window.setTimeout(() => {
        setCopied(false);
        copiedTimerRef.current = null;
      }, 1800);
      showStatus('ok', t('mediaImageCopied'));
    } else {
      showStatus(
        'error',
        outcome.error ? `${t('mediaImageCopyFailed')}: ${outcome.error}` : t('mediaImageCopyFailed'),
      );
    }
  };

  const handleShareImage = async () => {
    if (!current || actionBusy) return;
    setActionBusy('share');
    const outcome = await shareNotebookImage(
      {
        src: current.src,
        vaultPath: current.vaultPath,
        alt: current.alt,
        imgElement: imgRef.current,
      },
      { chooserTitle: t('mediaImageShare'), platform },
    );
    setActionBusy(null);
    if (!outcome.ok && !outcome.cancelled) {
      showStatus(
        'error',
        outcome.error
          ? `${t('mediaImageShareFailed')}: ${outcome.error}`
          : t('mediaImageShareFailed'),
      );
    }
  };

  const handleSaveImage = async () => {
    if (!current || actionBusy) return;
    setActionBusy('save');
    const outcome = await saveNotebookImageCopy(
      {
        src: current.src,
        vaultPath: current.vaultPath,
        alt: current.alt,
        imgElement: imgRef.current,
      },
      { dialogTitle: t('mediaImageSaveCopy'), platform },
    );
    setActionBusy(null);
    if (outcome.ok) {
      showStatus('ok', t('mediaImageSavedCopy'));
    } else if (!outcome.cancelled) {
      showStatus(
        'error',
        outcome.error ? `${t('mediaImageSaveFailed')}: ${outcome.error}` : t('mediaImageSaveFailed'),
      );
    }
  };

  const handleRevealImage = async () => {
    if (!current) return;
    const ok = await revealNotebookImage(
      { src: current.src, vaultPath: current.vaultPath, alt: current.alt },
      platform,
    );
    if (!ok) {
      showStatus('error', t('mediaImageRevealFailed'));
    }
  };

  // The wheel and a resize are heard on the elements themselves: React's wheel listener is
  // passive, and a passive one cannot keep Ctrl + wheel (a touchpad's pinch) from zooming the
  // whole page.
  const nativeRef = useRef({ wheel: (_event: WheelEvent) => {}, resize: () => {} });
  nativeRef.current = {
    wheel: (event) => {
      event.preventDefault();
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? 400 : 1;
      const raw = -event.deltaY * unit * (event.ctrlKey ? 0.01 : 0.002);
      const exponent = Math.max(-0.5, Math.min(0.5, raw));
      if (!exponent) return;
      zoomAt(
        viewRef.current.zoom * Math.exp(exponent),
        event.clientX,
        event.clientY,
        Math.abs(exponent) >= 0.08,
      );
    },
    resize: () => commit(clampLightboxView(viewRef.current, measure()), false),
  };

  useEffect(() => {
    if (!hasImage) return;
    const stage = stageRef.current;
    const onWheel = (event: WheelEvent) => nativeRef.current.wheel(event);
    const onResize = () => nativeRef.current.resize();
    stage?.addEventListener('wheel', onWheel, { passive: false });
    window.addEventListener('resize', onResize);
    return () => {
      stage?.removeEventListener('wheel', onWheel);
      window.removeEventListener('resize', onResize);
    };
  }, [hasImage]);

  // The keys work as soon as the picture is up; what had the focus gets it back, unless that is a
  // field (on a phone its keyboard would come up over the note).
  useEffect(() => {
    if (!hasImage) return;
    recordQaOverlay('media-fullscreen');
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    rootRef.current?.focus({ preventScroll: true });
    return () => {
      if (
        previous &&
        previous.isConnected &&
        previous !== document.body &&
        !previous.matches('input, textarea, select, [contenteditable]')
      ) {
        previous.focus({ preventScroll: true });
      }
    };
  }, [hasImage]);

  // Restore focus to the lightbox after App Lock unlocks over it so keyboard navigation and Tab
  // keep working without requiring a click.
  const wasLockedRef = useRef(false);
  useEffect(() => {
    const wasLocked = wasLockedRef.current;
    wasLockedRef.current = locked;
    if (!hasImage || !wasLocked || locked || !isTopOverlay(overlayId)) return;
    const active = document.activeElement;
    if (
      (!active || active === document.body || active === document.documentElement) &&
      rootRef.current &&
      mayTakeFocus(rootRef.current)
    ) {
      rootRef.current.focus({ preventScroll: true });
    }
  }, [hasImage, locked, overlayId]);

  const handleKeyAction = (event: KeyboardEvent): boolean => {
    if (
      (event.ctrlKey || event.metaKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === 'c'
    ) {
      void handleCopyImage();
      return true;
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return false;
    if (event.key === 'Escape') onClose();
    else if (event.key === 'ArrowLeft' && many) go(-1);
    else if (event.key === 'ArrowRight' && many) go(1);
    else if (event.key === '+' || event.key === '=') zoomStep(1);
    else if (event.key === '-' || event.key === '_') zoomStep(-1);
    else if (event.key === '0') resetView(true);
    else return false;
    return true;
  };
  const keyActionRef = useRef(handleKeyAction);
  keyActionRef.current = handleKeyAction;

  // Listen on window while the lightbox is the top overlay so keys (arrows, zoom, Escape, copy)
  // still work even if focus falls to document.body (e.g. after unlocking App Lock over it).
  useEffect(() => {
    if (!hasImage) return;
    const onWindowKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || !isTopOverlay(overlayId)) return;
      if (keyActionRef.current(event)) {
        event.preventDefault();
        event.stopPropagation();
      }
    };
    window.addEventListener('keydown', onWindowKeyDown);
    return () => window.removeEventListener('keydown', onWindowKeyDown);
  }, [hasImage, overlayId]);

  if (!current) return null;

  const beginPinch = () => {
    const g = gestureRef.current;
    const [a, b] = [...g.pointers.values()];
    if (!a || !b) return;
    const m = measure();
    g.mode = 'pinch';
    g.moved = true;
    g.lastTap = null;
    g.startDist = Math.max(1, Math.hypot(a.x - b.x, a.y - b.y));
    g.startMid = { x: (a.x + b.x) / 2 - m.cx, y: (a.y + b.y) / 2 - m.cy };
    g.startView = viewRef.current;
    setDragging(true);
  };

  const handlePointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    const g = gestureRef.current;
    const target = event.target as Element;
    if (target.closest('button')) return;
    if (event.pointerType === 'mouse' && event.button !== 0) return;
    // The first pointer of its kind is down, so none before it still is: one whose release was
    // never heard (lifted outside the window) must not turn this press into a pinch.
    if (event.isPrimary) g.pointers.clear();
    if (g.pointers.size >= 2 && !g.pointers.has(event.pointerId)) return;
    g.pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (g.pointers.size === 1) {
      g.mode = 'press';
      g.moved = false;
      g.onImage = target === imgRef.current;
      g.startX = event.clientX;
      g.startY = event.clientY;
      g.startView = viewRef.current;
    } else {
      beginPinch();
    }
  };

  const handlePointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const g = gestureRef.current;
    const pointer = g.pointers.get(event.pointerId);
    if (!pointer) return;
    pointer.x = event.clientX;
    pointer.y = event.clientY;

    if (g.mode === 'pinch') {
      // Two fingers: their distance zooms, their midpoint carries the picture along. Always
      // worked out from where the pinch began, so nothing adds up into a drift.
      const [a, b] = [...g.pointers.values()];
      if (!a || !b) return;
      const m = measure();
      const zoom = clampLightboxZoom(
        (g.startView.zoom * Math.hypot(a.x - b.x, a.y - b.y)) / g.startDist,
      );
      const ratio = zoom / g.startView.zoom;
      const midX = (a.x + b.x) / 2 - m.cx;
      const midY = (a.y + b.y) / 2 - m.cy;
      commit(
        clampLightboxView(
          {
            zoom,
            x: midX - (g.startMid.x - g.startView.x) * ratio,
            y: midY - (g.startMid.y - g.startView.y) * ratio,
          },
          m,
        ),
        false,
      );
      return;
    }

    const dx = event.clientX - g.startX;
    const dy = event.clientY - g.startY;
    if (g.mode === 'press') {
      if (Math.hypot(dx, dy) < LIGHTBOX_DRAG_SLOP_PX) return;
      g.mode = 'drag';
      g.moved = true;
      g.lastTap = null;
      // Captured only now: a plain click keeps its own target, a drag goes on over the toolbar.
      try {
        event.currentTarget.setPointerCapture?.(event.pointerId);
      } catch {
        // The pointer is already gone; the drag ends with its `pointerup` either way.
      }
      setDragging(true);
    }
    if (g.mode === 'drag' && g.startView.zoom > 1) {
      commit(
        clampLightboxView(
          { zoom: g.startView.zoom, x: g.startView.x + dx, y: g.startView.y + dy },
          measure(),
        ),
        false,
      );
    }
  };

  const handlePointerEnd = (event: ReactPointerEvent<HTMLDivElement>, cancelled: boolean) => {
    const g = gestureRef.current;
    if (!g.pointers.delete(event.pointerId)) return;
    const [rest] = [...g.pointers.values()];
    if (rest) {
      // One finger of a pinch lifted: the other goes on dragging from where the picture is now.
      g.mode = 'drag';
      g.startX = rest.x;
      g.startY = rest.y;
      g.startView = viewRef.current;
      return;
    }
    const wasTap = g.mode === 'press' && !cancelled;
    g.mode = 'idle';
    setDragging(false);
    // A mouse's double click arrives as `dblclick`; a finger's second tap is found here, as a
    // WebView does not promise a `dblclick` for it.
    if (!wasTap || !g.onImage || event.pointerType === 'mouse') return;
    const last = g.lastTap;
    if (
      last &&
      event.timeStamp - last.time <= LIGHTBOX_DOUBLE_TAP_MS &&
      Math.hypot(event.clientX - last.x, event.clientY - last.y) <= LIGHTBOX_DOUBLE_TAP_SLOP_PX
    ) {
      g.lastTap = null;
      g.lastToggleAt = event.timeStamp;
      toggleZoomAt(event.clientX, event.clientY);
    } else {
      g.lastTap = { time: event.timeStamp, x: event.clientX, y: event.clientY };
    }
  };

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (!isTopOverlay(overlayId)) return;
    if (event.key === 'Tab') {
      // The focus stays among the viewer's buttons.
      const buttons = Array.from(rootRef.current?.querySelectorAll<HTMLElement>('button') ?? []);
      const first = buttons[0];
      const last = buttons[buttons.length - 1];
      const active = document.activeElement;
      if (event.shiftKey && (active === first || active === rootRef.current)) {
        event.preventDefault();
        last?.focus();
      } else if (!event.shiftKey && active === last) {
        event.preventDefault();
        first?.focus();
      }
      return;
    }
    if (keyActionRef.current(event.nativeEvent)) {
      // Handled here: neither the view under the viewer (a drawer that also closes on Escape) nor
      // the window listener acts on it a second time.
      event.preventDefault();
      event.stopPropagation();
    }
  };

  const percent = Math.round(view.zoom * 100);
  const canZoomOut = view.zoom > LIGHTBOX_MIN_ZOOM;
  const canZoomIn = view.zoom < LIGHTBOX_MAX_ZOOM;
  const copyShortcutHint = platform === 'macos' ? '⌘C' : 'Ctrl+C';
  const showFooter = isPhone && showActionButtons;

  // On the body: `position: fixed` covers the window only when no ancestor is transformed or
  // contained, which a view cannot promise.
  return createPortal(
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
    <div
      ref={rootRef}
      className={`ofm-lightbox ofm-lightbox--viewer${showFooter ? ' ofm-lightbox--has-footer' : ''}`}
      data-testid="ofm-image-lightbox"
      role="dialog"
      aria-modal="true"
      aria-label={current.alt || t('a11yImageViewer')}
      tabIndex={-1}
      onKeyDown={handleKeyDown}
      // A portal's events still bubble to the view that opened it: a click in the viewer is not a
      // click on the note under it.
      onClick={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
      onMouseDown={(e) => e.stopPropagation()}
    >
      <div className="ofm-lightbox__toolbar">
        <span className="ofm-lightbox__caption">
          {current.alt || t('a11yImageViewer')}
          {many ? ` (${index + 1}/${images.length})` : ''}
        </span>
        <div className="ofm-lightbox__actions">
          {!isPhone && showActionButtons ? (
            <>
              {caps.canCopy ? (
                <button
                  type="button"
                  className={`ofm-lightbox__btn ofm-lightbox__btn--label${copied ? ' ofm-lightbox__btn--copied' : ''}`}
                  data-testid="ofm-lightbox-copy"
                  aria-label={t('mediaImageCopy')}
                  title={`${t('mediaImageCopy')} (${copyShortcutHint})`}
                  aria-busy={actionBusy === 'copy' ? true : undefined}
                  onClick={() => void handleCopyImage()}
                >
                  {copied ? <Check size={15} /> : <Copy size={15} />}
                  <span>{copied ? t('mediaImageCopiedShort') : t('mediaImageCopyShort')}</span>
                </button>
              ) : null}
              {caps.canShare ? (
                <button
                  type="button"
                  className="ofm-lightbox__btn ofm-lightbox__btn--label"
                  data-testid="ofm-lightbox-share"
                  aria-label={t('mediaImageShare')}
                  title={t('mediaImageShare')}
                  aria-busy={actionBusy === 'share' ? true : undefined}
                  onClick={() => void handleShareImage()}
                >
                  <Share2 size={15} />
                  <span>{t('mediaImageShare')}</span>
                </button>
              ) : null}
              {caps.canSaveCopy ? (
                <button
                  type="button"
                  className="ofm-lightbox__btn ofm-lightbox__btn--label"
                  data-testid="ofm-lightbox-save"
                  aria-label={t('mediaImageSaveCopy')}
                  title={t('mediaImageSaveCopy')}
                  aria-busy={actionBusy === 'save' ? true : undefined}
                  onClick={() => void handleSaveImage()}
                >
                  <Download size={15} />
                  <span>{t('mediaImageSaveShort')}</span>
                </button>
              ) : null}
              {caps.canReveal ? (
                <button
                  type="button"
                  className="ofm-lightbox__btn"
                  data-testid="ofm-lightbox-reveal"
                  aria-label={t('mediaImageReveal')}
                  title={t('mediaImageReveal')}
                  onClick={() => void handleRevealImage()}
                >
                  <FolderOpen size={15} />
                </button>
              ) : null}
              <span className="ofm-lightbox__sep" aria-hidden="true" />
            </>
          ) : null}
          <button
            type="button"
            className="ofm-lightbox__btn"
            onClick={() => zoomStep(-1)}
            aria-label={t('canvasZoomOut')}
            aria-disabled={canZoomOut ? undefined : true}
          >
            <ZoomOut size={16} />
          </button>
          <button
            type="button"
            className="ofm-lightbox__btn ofm-lightbox__zoom"
            data-testid="ofm-lightbox-zoom-value"
            onClick={() => resetView(true)}
            aria-label={t('drawingZoomValueAria', { percent })}
            title={t('drawingZoomReset')}
          >
            {percent}%
          </button>
          <button
            type="button"
            className="ofm-lightbox__btn"
            onClick={() => zoomStep(1)}
            aria-label={t('canvasZoomIn')}
            aria-disabled={canZoomIn ? undefined : true}
          >
            <ZoomIn size={16} />
          </button>
          <button
            type="button"
            className="ofm-lightbox__btn"
            onClick={onClose}
            aria-label={t('close')}
          >
            <X size={16} />
          </button>
        </div>
      </div>

      <div
        role="presentation"
        ref={stageRef}
        className="ofm-lightbox__stage"
        data-testid="ofm-lightbox-stage"
        data-zoomed={view.zoom > 1 ? 'true' : undefined}
        data-dragging={dragging ? 'true' : undefined}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={(e) => handlePointerEnd(e, false)}
        onPointerCancel={(e) => handlePointerEnd(e, true)}
        onClick={(e) => {
          const g = gestureRef.current;
          if (g.moved) {
            // The click that ends a drag or a pinch.
            g.moved = false;
            return;
          }
          if (e.target === e.currentTarget) onClose();
        }}
        onDoubleClick={(e) => {
          if (e.target !== imgRef.current) return;
          // A double tap was already answered from its pointer events.
          if (e.timeStamp - gestureRef.current.lastToggleAt < 600) return;
          toggleZoomAt(e.clientX, e.clientY);
        }}
      >
        <img
          key={index}
          ref={imgRef}
          src={current.src}
          alt={current.alt}
          className={`ofm-lightbox__img${smooth ? ' ofm-lightbox__img--smooth' : ''}`}
          draggable={false}
          onLoad={() => nativeRef.current.resize()}
          style={{ transform: `translate3d(${view.x}px, ${view.y}px, 0) scale(${view.zoom})` }}
        />
        {many ? (
          <button
            type="button"
            className="ofm-lightbox__nav ofm-lightbox__nav--prev"
            onClick={() => go(-1)}
            aria-label={t('a11yPrevImage')}
          >
            <ChevronLeft size={22} />
          </button>
        ) : null}
        {many ? (
          <button
            type="button"
            className="ofm-lightbox__nav ofm-lightbox__nav--next"
            onClick={() => go(1)}
            aria-label={t('a11yNextImage')}
          >
            <ChevronRight size={22} />
          </button>
        ) : null}
        {statusBanner ? (
          <div
            className={`ofm-lightbox__status${statusBanner.kind === 'error' ? ' ofm-lightbox__status--error' : ''}`}
            data-testid="ofm-lightbox-status"
            role={statusBanner.kind === 'error' ? 'alert' : 'status'}
            aria-live="polite"
          >
            {statusBanner.message}
          </div>
        ) : null}
      </div>

      {showFooter ? (
        <div
          className="ofm-lightbox__footer"
          data-testid="ofm-lightbox-footer"
          role="toolbar"
          aria-label={current.alt || t('a11yImageViewer')}
        >
          {caps.canCopy ? (
            <button
              type="button"
              className={`ofm-lightbox__footer-btn${copied ? ' ofm-lightbox__footer-btn--copied' : ''}`}
              data-testid="ofm-lightbox-copy"
              aria-label={t('mediaImageCopy')}
              aria-busy={actionBusy === 'copy' ? true : undefined}
              onClick={() => void handleCopyImage()}
            >
              {copied ? <Check size={16} /> : <Copy size={16} />}
              <span>{copied ? t('mediaImageCopiedShort') : t('mediaImageCopy')}</span>
            </button>
          ) : null}
          {caps.canShare ? (
            <button
              type="button"
              className="ofm-lightbox__footer-btn ofm-lightbox__footer-btn--accent"
              data-testid="ofm-lightbox-share"
              aria-label={t('mediaImageShare')}
              aria-busy={actionBusy === 'share' ? true : undefined}
              onClick={() => void handleShareImage()}
            >
              <Share2 size={16} />
              <span>{t('mediaImageShare')}</span>
            </button>
          ) : null}
          {caps.canSaveCopy ? (
            <button
              type="button"
              className="ofm-lightbox__footer-btn ofm-lightbox__footer-btn--accent"
              data-testid="ofm-lightbox-save"
              aria-label={t('mediaImageSaveCopy')}
              aria-busy={actionBusy === 'save' ? true : undefined}
              onClick={() => void handleSaveImage()}
            >
              <Download size={16} />
              <span>{t('mediaImageSaveCopy')}</span>
            </button>
          ) : null}
          {caps.canReveal ? (
            <button
              type="button"
              className="ofm-lightbox__footer-btn ofm-lightbox__footer-btn--icon"
              data-testid="ofm-lightbox-reveal"
              aria-label={t('mediaImageReveal')}
              title={t('mediaImageReveal')}
              onClick={() => void handleRevealImage()}
            >
              <FolderOpen size={16} />
            </button>
          ) : null}
        </div>
      ) : null}
    </div>,
    document.body,
  );
}

// ---- Footnote Extraction Helper (for Reading View & Footnotes Inspector) ------------------------

interface CodeFence {
  char: '`' | '~';
  length: number;
}

/** A CommonMark fenced-code opening line (up to 3 spaces of indent), or null. */
function openingCodeFence(line: string): CodeFence | null {
  const m = /^ {0,3}(`{3,}|~{3,})(.*)$/.exec(line);
  if (!m) return null;
  const marker = m[1]!;
  const char = marker[0] as '`' | '~';
  // A backtick fence's info string may not contain backticks.
  if (char === '`' && m[2]!.includes('`')) return null;
  return { char, length: marker.length };
}

/** Whether `line` closes `fence`: same character, at least as long, nothing after but spaces. */
function closesCodeFence(line: string, fence: CodeFence): boolean {
  const m = /^ {0,3}(`{3,}|~{3,})[ \t\r]*$/.exec(line);
  return m !== null && m[1]![0] === fence.char && m[1]!.length >= fence.length;
}

/** For each line, whether it is a fence line or inside fenced code (an unclosed fence runs to the end). */
function fencedLineMask(lines: readonly string[]): boolean[] {
  const mask: boolean[] = [];
  let fence: CodeFence | null = null;
  for (const line of lines) {
    if (fence) {
      mask.push(true);
      if (closesCodeFence(line, fence)) fence = null;
    } else {
      fence = openingCodeFence(line);
      mask.push(fence !== null);
    }
  }
  return mask;
}

/**
 * The index just past the `]` that closes the `[` at `open`, counting nested brackets and
 * skipping backslash-escaped ones, or -1 when the bracket is never closed on this line.
 */
function matchingBracketEnd(text: string, open: number): number {
  let depth = 0;
  for (let k = open; k < text.length; k += 1) {
    const ch = text[k];
    if (ch === '\\') {
      k += 1;
    } else if (ch === '[') {
      depth += 1;
    } else if (ch === ']') {
      depth -= 1;
      if (depth === 0) return k + 1;
    }
  }
  return -1;
}

export interface ParsedFootnoteItem {
  id: string;
  index: number;
  text: string;
  line: number;
  inline: boolean;
}

export function extractNoteFootnotes(markdown: string): {
  definitions: ParsedFootnoteItem[];
  defMap: Map<string, ParsedFootnoteItem>;
  defLineIndices: Set<number>;
} {
  const lines = markdown.split(/\r?\n/);
  const explicitDefs = new Map<string, { text: string; line: number }>();
  const defOrder: string[] = [];
  const defLineIndices = new Set<number>();

  const fenced = fencedLineMask(lines);
  let i = 0;
  while (i < lines.length) {
    if (!fenced[i]) {
      const m = /^\s{0,3}\[\^([^\s\]^:]+)\]:\s*(.*)$/.exec(lines[i]!);
      if (m) {
        const id = m[1]!;
        const bodyLines: string[] = [];
        if (m[2]) bodyLines.push(m[2]);
        const startLine = i;
        defLineIndices.add(i);
        i += 1;
        while (
          i < lines.length &&
          !fenced[i] &&
          (lines[i]!.startsWith('    ') || lines[i]!.startsWith('\t'))
        ) {
          bodyLines.push(lines[i]!.replace(/^(?:    |\t)/, ''));
          defLineIndices.add(i);
          i += 1;
        }
        if (!explicitDefs.has(id)) {
          defOrder.push(id);
          explicitDefs.set(id, { text: bodyLines.join('\n').trim(), line: startLine });
        }
        continue;
      }
    }
    i += 1;
  }

  const definitions: ParsedFootnoteItem[] = [];
  const defMap = new Map<string, ParsedFootnoteItem>();
  let nextIdx = 1;
  let inlineSeq = 0;

  for (let ln = 0; ln < lines.length; ln += 1) {
    const line = lines[ln]!;
    if (fenced[ln] || defLineIndices.has(ln)) continue;

    // Mask inline code
    const masked = line.replace(/`[^`]+`/g, (seg) => ' '.repeat(seg.length));
    const re = /\[\^([^\s\]^:]+)\](?!:)|\^(?=\[)/g;
    let match = re.exec(masked);
    while (match !== null) {
      if (match[1]) {
        const id = match[1];
        if (!defMap.has(id)) {
          const found = explicitDefs.get(id);
          const entry: ParsedFootnoteItem = {
            id,
            index: nextIdx++,
            text: found?.text ?? '',
            line: found?.line ?? ln,
            inline: false,
          };
          definitions.push(entry);
          defMap.set(id, entry);
        }
      } else {
        // `^[` — an inline footnote, its brackets balanced so `[[wikilinks]]` and `[label](url)`
        // inside stay whole. An unclosed one is plain text: scanning resumes after its `^[`.
        const end = matchingBracketEnd(masked, match.index + 1);
        if (end < 0) {
          re.lastIndex = match.index + 2;
          match = re.exec(masked);
          continue;
        }
        re.lastIndex = end;
        const rawText = line.slice(match.index + 2, end - 1).trim();
        if (!rawText) {
          match = re.exec(masked);
          continue;
        }
        inlineSeq += 1;
        const id = `inline-${inlineSeq}`;
        const entry: ParsedFootnoteItem = {
          id,
          index: nextIdx++,
          text: rawText,
          line: ln,
          inline: true,
        };
        definitions.push(entry);
        defMap.set(id, entry);
      }
      match = re.exec(masked);
    }
  }

  for (const id of defOrder) {
    if (!defMap.has(id)) {
      const found = explicitDefs.get(id)!;
      const entry: ParsedFootnoteItem = {
        id,
        index: nextIdx++,
        text: found.text,
        line: found.line,
        inline: false,
      };
      definitions.push(entry);
      defMap.set(id, entry);
    }
  }

  return { definitions, defMap, defLineIndices };
}

export function extractReferenceLinks(markdown: string): Map<string, string> {
  const map = new Map<string, string>();
  const lines = markdown.split(/\r?\n/);
  const fenced = fencedLineMask(lines);
  for (const [ln, line] of lines.entries()) {
    if (fenced[ln]) continue;
    const m = /^\s{0,3}\[([^\]^][^\]]*)\]:\s*<?(\S+?)>?(?:\s+["'(].*["')])?\s*$/.exec(line);
    if (m) {
      map.set(m[1]!.trim().toLowerCase(), m[2]!);
    }
  }
  return map;
}

export function slugifyHeading(text: string): string {
  return text
    .toLowerCase()
    .replaceAll('ł', 'l')
    .replaceAll('ß', 'ss')
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '') || 'heading';
}

export function HighlightSparkleIcon() {
  return <Sparkles size={13} />;
}
