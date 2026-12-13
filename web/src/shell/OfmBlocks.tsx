import { useState, type ReactNode } from 'react';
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
  Flame,
  HelpCircle,
  Info,
  ListChecks,
  Pencil,
  Quote,
  Sparkles,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { useI18n } from '@/i18n/useI18n';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';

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
}

export interface ImageLightboxProps {
  images: LightboxImageItem[];
  initialIndex: number;
  onClose: () => void;
}

export function ImageLightbox({ images, initialIndex, onClose }: ImageLightboxProps) {
  const { t } = useI18n();
  const [index, setIndex] = useState(() =>
    Math.max(0, Math.min(initialIndex, Math.max(0, images.length - 1))),
  );
  const [zoom, setZoom] = useState(1);
  const current = images[index];

  useAndroidBackHandler(Boolean(current), BACK_PRIORITY.MODAL, () => {
    onClose();
    return true;
  });

  if (!current) return null;

  const prev = () => {
    setZoom(1);
    setIndex((i) => (i - 1 + images.length) % images.length);
  };
  const next = () => {
    setZoom(1);
    setIndex((i) => (i + 1) % images.length);
  };

  return (
    <div
      className="ofm-lightbox"
      data-testid="ofm-image-lightbox"
      role="dialog"
      aria-modal="true"
      aria-label={current.alt || t('a11yImageViewer')}
      onClick={onClose}
      onKeyDown={(e) => {
        if (e.key === 'Escape') onClose();
        else if (e.key === 'ArrowLeft' && images.length > 1) prev();
        else if (e.key === 'ArrowRight' && images.length > 1) next();
        else if (e.key === '+' || e.key === '=') setZoom((z) => Math.min(4, +(z + 0.25).toFixed(2)));
        else if (e.key === '-') setZoom((z) => Math.max(0.5, +(z - 0.25).toFixed(2)));
      }}
      tabIndex={-1}
    >
      <div className="ofm-lightbox__toolbar" onClick={(e) => e.stopPropagation()}>
        <span className="ofm-lightbox__caption">
          {current.alt || 'Image'}
          {images.length > 1 ? ` (${index + 1}/${images.length})` : ''}
        </span>
        <div className="ofm-lightbox__actions">
          <button
            type="button"
            className="ofm-lightbox__btn"
            onClick={() => setZoom((z) => Math.max(0.5, +(z - 0.25).toFixed(2)))}
            aria-label={t('canvasZoomOut')}
          >
            <ZoomOut size={16} />
          </button>
          <span className="ofm-lightbox__zoom">{Math.round(zoom * 100)}%</span>
          <button
            type="button"
            className="ofm-lightbox__btn"
            onClick={() => setZoom((z) => Math.min(4, +(z + 0.25).toFixed(2)))}
            aria-label={t('canvasZoomIn')}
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

      <div className="ofm-lightbox__stage" onClick={(e) => e.stopPropagation()}>
        {images.length > 1 ? (
          <button
            type="button"
            className="ofm-lightbox__nav ofm-lightbox__nav--prev"
            onClick={prev}
            aria-label={t('a11yPrevImage')}
          >
            <ChevronLeft size={22} />
          </button>
        ) : null}
        <img
          src={current.src}
          alt={current.alt}
          className="ofm-lightbox__img"
          style={{ transform: `scale(${zoom})` }}
        />
        {images.length > 1 ? (
          <button
            type="button"
            className="ofm-lightbox__nav ofm-lightbox__nav--next"
            onClick={next}
            aria-label={t('a11yNextImage')}
          >
            <ChevronRight size={22} />
          </button>
        ) : null}
      </div>
    </div>
  );
}

// ---- Footnote Extraction Helper (for Reading View & Footnotes Inspector) ------------------------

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

  let i = 0;
  let inFence = false;
  while (i < lines.length) {
    const trimmed = lines[i]!.trim();
    if (trimmed.startsWith('```') || trimmed.startsWith('~~~')) {
      inFence = !inFence;
      i += 1;
      continue;
    }
    if (!inFence) {
      const m = /^\s{0,3}\[\^([^\s\]^:]+)\]:\s*(.*)$/.exec(lines[i]!);
      if (m) {
        const id = m[1]!;
        const bodyLines: string[] = [];
        if (m[2]) bodyLines.push(m[2]);
        const startLine = i;
        defLineIndices.add(i);
        i += 1;
        while (i < lines.length && (lines[i]!.startsWith('    ') || lines[i]!.startsWith('\t'))) {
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

  inFence = false;
  for (let ln = 0; ln < lines.length; ln += 1) {
    const line = lines[ln]!;
    const trimmed = line.trim();
    if (trimmed.startsWith('```') || trimmed.startsWith('~~~')) {
      inFence = !inFence;
      continue;
    }
    if (inFence || defLineIndices.has(ln)) continue;

    // Mask inline code
    const masked = line.replace(/`[^`]+`/g, (seg) => ' '.repeat(seg.length));
    const re = /\[\^([^\s\]^:]+)\](?!:)|\^\[([^\]]+)\]/g;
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
      } else if (match[2]) {
        inlineSeq += 1;
        const id = `inline-${inlineSeq}`;
        const rawText = line.slice(match.index + 2, match.index + match[0].length - 1).trim();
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
  let inFence = false;
  for (const line of markdown.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed.startsWith('```') || trimmed.startsWith('~~~')) {
      inFence = !inFence;
      continue;
    }
    if (inFence) continue;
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
