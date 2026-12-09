import type { MouseEvent, ReactNode } from 'react';
import { BrulionIcon } from '@/components';
import { isSafeExternalUrl, isTauriRuntime, openExternalUrl } from '@/rpc';
import { LinkHoverPreview } from './LinkHoverPreview';
import { MathRenderer } from './MathRenderer';
import {
  parseEmbedDimensions,
  resolveHighlightColor,
  type ParsedFootnoteItem,
} from './OfmBlocks';

export interface InlineMarkdownProps {
  text: string;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  onOpenImage?: (src: string, alt: string) => void;
  onClickFootnote?: (id: string) => void;
  resolveAssetUrl?: (target: string) => string | null;
  footnotes?: Map<string, ParsedFootnoteItem>;
  refLinks?: Map<string, string>;
}

interface ParsedFlashcard {
  question: string;
  answer: string;
  bidirectional: boolean;
}

const IMAGE_EXT_RE = /\.(?:png|jpe?g|gif|webp|svg|bmp|avif|ico)$/i;
const AUDIO_EXT_RE = /\.(?:mp3|m4a|wav|ogg|opus|flac|webm|3gp)$/i;
const VIDEO_EXT_RE = /\.(?:mp4|mov|mkv|ogv|m4v)$/i;
const PDF_EXT_RE = /\.pdf$/i;

function handleExternalLinkClick(event: MouseEvent<HTMLAnchorElement>, href: string): void {
  event.stopPropagation();
  if (isTauriRuntime()) {
    event.preventDefault();
    void openExternalUrl(href);
  }
}

function stripTrailingPunctuation(url: string): { cleanUrl: string; trailing: string } {
  let cleanUrl = url;
  let trailing = '';
  while (cleanUrl.length > 0 && /[.,;:!?)]$/.test(cleanUrl)) {
    const last = cleanUrl[cleanUrl.length - 1]!;
    if (last === ')' && (cleanUrl.match(/\(/g)?.length ?? 0) >= (cleanUrl.match(/\)/g)?.length ?? 0)) {
      break;
    }
    cleanUrl = cleanUrl.slice(0, -1);
    trailing = `${last}${trailing}`;
  }
  return { cleanUrl, trailing };
}

/**
 * Strips Obsidian `%%...%%` and HTML `<!-- ... -->` comments outside inline backtick code spans.
 */
function stripCommentsOutsideCode(text: string): string {
  if (!text.includes('%%') && !text.includes('<!--')) return text;
  let out = '';
  let i = 0;
  while (i < text.length) {
    if (text[i] === '`') {
      const end = text.indexOf('`', i + 1);
      if (end > i) {
        out += text.slice(i, end + 1);
        i = end + 1;
        continue;
      }
    }
    if (text[i] === '\\' && i + 1 < text.length) {
      out += text.slice(i, i + 2);
      i += 2;
      continue;
    }
    if (text.startsWith('%%', i)) {
      const end = text.indexOf('%%', i + 2);
      if (end >= i + 2) {
        i = end + 2;
        continue;
      }
    }
    if (text.startsWith('<!--', i)) {
      const end = text.indexOf('-->', i + 4);
      if (end >= i + 4) {
        i = end + 3;
        continue;
      }
    }
    out += text[i]!;
    i += 1;
  }
  return out;
}

/**
 * Extracts a trailing block ID (`^abc123`) when present at the end of a block outside inline code.
 */
function extractTrailingBlockId(text: string): { body: string; blockId: string | null } {
  const match = /(?:^|\s)(\^[A-Za-z0-9][A-Za-z0-9_-]{1,31})\s*$/.exec(text);
  if (!match || !match[1]) {
    return { body: text, blockId: null };
  }
  const token = match[1];
  const tokenIdx = text.lastIndexOf(token);
  const body = text.slice(0, tokenIdx).trimEnd();
  return { body, blockId: token };
}

/**
 * Detects inline flashcard syntax (`question::answer` or bidirectional `question:::answer`)
 * while safely skipping backtick inline code spans, wiki-links, math, and URLs.
 */
function parseFlashcardLine(text: string): ParsedFlashcard | null {
  let i = 0;
  while (i < text.length) {
    const ch = text[i]!;
    if (ch === '`') {
      const end = text.indexOf('`', i + 1);
      if (end > i) {
        i = end + 1;
        continue;
      }
    }
    if (ch === '$') {
      const end = text.indexOf('$', i + 1);
      if (end > i) {
        i = end + 1;
        continue;
      }
    }
    if (text.startsWith('[[', i)) {
      const end = text.indexOf(']]', i + 2);
      if (end > i) {
        i = end + 2;
        continue;
      }
    }
    if (text.startsWith('http://', i) || text.startsWith('https://', i)) {
      let end = i;
      while (end < text.length && !/\s/.test(text[end]!)) {
        end += 1;
      }
      i = end;
      continue;
    }
    if (text.startsWith('::', i)) {
      const bidirectional = text.startsWith(':::', i);
      const delimLen = bidirectional ? 3 : 2;
      const question = text.slice(0, i).trim();
      const answer = text.slice(i + delimLen).trim();
      if (question.length > 0 && answer.length > 0) {
        return { question, answer, bidirectional };
      }
      return null;
    }
    i += 1;
  }
  return null;
}

interface InlineRenderCtx {
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  onOpenImage?: (src: string, alt: string) => void;
  onClickFootnote?: (id: string) => void;
  resolveAssetUrl?: (target: string) => string | null;
  footnotes?: Map<string, ParsedFootnoteItem>;
  refLinks?: Map<string, string>;
}

function renderEmbedElement(
  rawInner: string,
  key: string,
  ctx: InlineRenderCtx,
): ReactNode {
  const pipe = rawInner.indexOf('|');
  const rawTarget = (pipe >= 0 ? rawInner.slice(0, pipe) : rawInner).trim();
  const rawDisplay = pipe >= 0 ? rawInner.slice(pipe + 1).trim() : '';
  const hashIdx = rawTarget.indexOf('#');
  const filePart = (hashIdx >= 0 ? rawTarget.slice(0, hashIdx) : rawTarget).trim();
  const fragPart = hashIdx >= 0 ? rawTarget.slice(hashIdx + 1).trim() : '';
  const dims = parseEmbedDimensions(rawDisplay);
  const alt = dims.alt || filePart.split('/').pop() || rawTarget;
  const resolvedUrl =
    isSafeExternalUrl(filePart) ? filePart : ctx.resolveAssetUrl?.(filePart) ?? null;

  if (IMAGE_EXT_RE.test(filePart)) {
    if (resolvedUrl) {
      return (
        <span key={key} className="ofm-embed ofm-embed--image" data-testid="ofm-embed-image">
          <img
            src={resolvedUrl}
            alt={alt}
            width={dims.width}
            height={dims.height}
            style={{
              width: dims.width ? `${dims.width}px` : undefined,
              height: dims.height ? `${dims.height}px` : undefined,
            }}
            className="ofm-embed__img"
            loading="lazy"
            onClick={(e) => {
              e.stopPropagation();
              ctx.onOpenImage?.(resolvedUrl, alt);
            }}
          />
        </span>
      );
    }
    return (
      <span
        key={key}
        className="ofm-embed ofm-embed--placeholder"
        data-testid="ofm-embed-image-placeholder"
        data-embed-width={dims.width ?? ''}
        data-embed-height={dims.height ?? ''}
      >
        <BrulionIcon name="image" size={14} />
        <span>{alt}</span>
        {dims.width ? (
          <span className="ofm-embed__dim">
            {dims.height ? `${dims.width}×${dims.height}` : `${dims.width}px`}
          </span>
        ) : null}
      </span>
    );
  }

  if (AUDIO_EXT_RE.test(filePart) && resolvedUrl) {
    return (
      <span key={key} className="ofm-embed ofm-embed--audio" data-testid="ofm-embed-audio">
        <audio controls src={fragPart ? `${resolvedUrl}#${fragPart}` : resolvedUrl} />
      </span>
    );
  }

  if (VIDEO_EXT_RE.test(filePart) && resolvedUrl) {
    return (
      <span key={key} className="ofm-embed ofm-embed--video" data-testid="ofm-embed-video">
        <video
          controls
          src={fragPart ? `${resolvedUrl}#${fragPart}` : resolvedUrl}
          width={dims.width}
          height={dims.height}
        />
      </span>
    );
  }

  if (PDF_EXT_RE.test(filePart)) {
    return (
      <button
        key={key}
        type="button"
        className="ofm-embed ofm-embed--pdf"
        data-testid="ofm-embed-pdf"
        onClick={(e) => {
          e.stopPropagation();
          ctx.onOpenLink?.(rawTarget);
        }}
      >
        <BrulionIcon name="file-text" size={14} />
        <span>{alt}</span>
        {fragPart ? <span className="ofm-embed__frag">#{fragPart}</span> : null}
      </button>
    );
  }

  return (
    <button
      key={key}
      type="button"
      className="ofm-embed ofm-embed--note"
      data-testid="ofm-embed-note"
      onClick={(e) => {
        e.stopPropagation();
        ctx.onOpenLink?.(rawTarget);
      }}
    >
      <BrulionIcon name="layers" size={13} />
      <span>{dims.alt || rawTarget}</span>
    </button>
  );
}

/**
 * Pure React Obsidian Flavored Markdown inline renderer (zero dangerouslySetInnerHTML).
 * Supports:
 * - `**bold**`, `__bold__`, `*italic*`, `_italic_`, `***both***`, `___both___`
 * - `~~strike~~`, `~strike~`, `` `code` ``, `==highlight==`, 6-color `<mark>` / Highlightr
 * - `%%comments%%` & `<!-- comments -->` stripped cleanly, backslash escapes `\*`
 * - `$inline math$` & `$$display math$$` (pure React MathRenderer)
 * - `[^footnote]` & inline `^[footnote]` badges
 * - `![[embed|300x200]]` & `![alt|300](url)` (images with sizing + Lightbox, audio, video, PDF, notes)
 * - `[[Wikilink]]` / `[[Page|Alias]]` / `[[Page#Heading]]` with hover preview
 * - `[label](url)`, `[label][ref]`, bare `https://`, `www.`, and `email@domain` autolinks
 * - Allowlisted safe inline HTML (`<u>`, `<sub>`, `<sup>`, `<kbd>`, `<s>`, `<del>`, `<ins>`, `<small>`, `<br>`)
 * - Clickable nested `#tag` chips, flashcard pills, and muted trailing `^block-id`.
 */
function parseInlineNodes(
  text: string,
  ctx: InlineRenderCtx,
  depth: number,
  keyPrefix: string,
): ReactNode[] {
  if (!text) return [];
  if (depth > 5) return [text];

  const tokenRegex =
    /(?:\\[\\`*_{}[\]()#+\-.!~=$<>|]|`[^`\n]+`|\$\$[^$\n]+?\$\$|\$(?!\s)(?:[^$\n\\]|\\.)+?(?<!\s)\$|!\[\[[^\]\n]+\]\]|\[\[[^\]\n]+\]\]|!\[[^\]\n]*\]\([^\s)]+\)|\[[^\]\n]+\]\([^\s)]+\)|\[[^\]\n]+\]\[[^\]\n]+\]|\[\^[^\s\]^:]+\](?!:)|\^\[[^\]\n]+\]|<mark(?:\s+[^>\n]*)?>[\s\S]*?<\/mark>|<br\s*\/?>|<(u|sub|sup|kbd|s|del|ins|small)>([^<\n]*?)<\/\1>|https?:\/\/[^\s<>]+|\bwww\.[^\s<>]+|\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b|\*\*\*[^\n]+?\*\*\*|___[^\n]+?___|\*\*[^\n]+?\*\*|__[^\n]+?__|==[^=\n]+?==|~~[^\n]+?~~|~[^~\s](?:[^~\n]*?[^~\s])?~|\*[^*\s](?:[^*\n]*?[^*\s])?\*|(?<![\p{L}\p{N}])_[^_\s](?:[^_\n]*?[^_\s])?_(?![\p{L}\p{N}])|(^|[\s([,])(#[\p{L}\p{N}_/-]+))/gu;

  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null = tokenRegex.exec(text);

  while (match !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }

    const token = match[0];
    const key = `${keyPrefix}-${match.index}`;

    if (token.length === 2 && token[0] === '\\') {
      nodes.push(token[1]!);
    } else if (token.startsWith('`') && token.endsWith('`') && token.length >= 3) {
      nodes.push(
        <code key={key} className="inline-code">
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith('$$') && token.endsWith('$$') && token.length > 4) {
      nodes.push(<MathRenderer key={key} tex={token.slice(2, -2)} display />);
    } else if (token.startsWith('$') && token.endsWith('$') && token.length > 2) {
      nodes.push(<MathRenderer key={key} tex={token.slice(1, -1)} />);
    } else if (token.startsWith('![[') && token.endsWith(']]')) {
      nodes.push(renderEmbedElement(token.slice(3, -2), key, ctx));
    } else if (token.startsWith('[[') && token.endsWith(']]')) {
      const raw = token.slice(2, -2);
      const pipe = raw.indexOf('|');
      const target = (pipe >= 0 ? raw.slice(0, pipe) : raw).replace(/\\$/, '').trim();
      const label = (pipe >= 0 ? raw.slice(pipe + 1) : raw).trim();
      nodes.push(
        <LinkHoverPreview
          key={key}
          target={target}
          label={label || target}
          onOpenLink={ctx.onOpenLink}
        />,
      );
    } else if (token.startsWith('![')) {
      const imgMatch = /^!\[([^\]\n]*)\]\(([^\s)]+)\)$/.exec(token);
      if (imgMatch) {
        const dims = parseEmbedDimensions(imgMatch[1] ?? '');
        const rawSrc = imgMatch[2] ?? '';
        const src = isSafeExternalUrl(rawSrc) ? rawSrc : ctx.resolveAssetUrl?.(rawSrc) ?? null;
        if (src) {
          nodes.push(
            <span key={key} className="ofm-embed ofm-embed--image" data-testid="ofm-md-image">
              <img
                src={src}
                alt={dims.alt}
                width={dims.width}
                height={dims.height}
                style={{
                  width: dims.width ? `${dims.width}px` : undefined,
                  height: dims.height ? `${dims.height}px` : undefined,
                }}
                className="ofm-embed__img"
                loading="lazy"
                onClick={(e) => {
                  e.stopPropagation();
                  ctx.onOpenImage?.(src, dims.alt);
                }}
              />
            </span>,
          );
        } else {
          nodes.push(
            <span key={key} className="ofm-embed ofm-embed--placeholder">
              {dims.alt || rawSrc}
            </span>,
          );
        }
      } else {
        nodes.push(token);
      }
    } else if (token.startsWith('[^') && token.endsWith(']')) {
      const fnId = token.slice(2, -1);
      const entry = ctx.footnotes?.get(fnId);
      const displayNum = entry ? String(entry.index) : fnId;
      nodes.push(
        <sup key={key} className="inline-footnote">
          <button
            type="button"
            className="inline-footnote-ref"
            data-testid="inline-footnote-ref"
            data-footnote-id={fnId}
            title={entry?.text || `Footnote ${fnId}`}
            onClick={(e) => {
              e.stopPropagation();
              ctx.onClickFootnote?.(fnId);
            }}
          >
            [{displayNum}]
          </button>
        </sup>,
      );
    } else if (token.startsWith('^[') && token.endsWith(']')) {
      const inlineBody = token.slice(2, -1).trim();
      nodes.push(
        <sup key={key} className="inline-footnote">
          <button
            type="button"
            className="inline-footnote-ref inline-footnote-ref--inline"
            data-testid="inline-footnote-inline"
            title={inlineBody}
            onClick={(e) => {
              e.stopPropagation();
              ctx.onClickFootnote?.(inlineBody);
            }}
          >
            [*]
          </button>
        </sup>,
      );
    } else if (token.startsWith('[')) {
      const mdLink = /^\[([^\]\n]+)\]\(([^\s)]+)\)$/.exec(token);
      const refLink = !mdLink ? /^\[([^\]\n]+)\]\[([^\]\n]+)\]$/.exec(token) : null;
      if (mdLink && isSafeExternalUrl(mdLink[2] ?? '')) {
        const label = mdLink[1] ?? '';
        const href = mdLink[2] ?? '';
        nodes.push(
          <a
            key={key}
            href={href}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-link inline-link--external"
            onClick={(e) => handleExternalLinkClick(e, href)}
          >
            {label}
          </a>,
        );
      } else if (refLink) {
        const label = refLink[1] ?? '';
        const refId = (refLink[2] ?? '').trim().toLowerCase();
        const href = ctx.refLinks?.get(refId);
        if (href && isSafeExternalUrl(href)) {
          nodes.push(
            <a
              key={key}
              href={href}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-link inline-link--external"
              onClick={(e) => handleExternalLinkClick(e, href)}
            >
              {label}
            </a>,
          );
        } else {
          nodes.push(token);
        }
      } else {
        nodes.push(token);
      }
    } else if (/^<mark(?:\s+[^>\n]*)?>[\s\S]*<\/mark>$/i.test(token)) {
      const openEnd = token.indexOf('>');
      const attrs = token.slice(5, openEnd);
      const inner = token.slice(openEnd + 1, token.length - 7);
      const color = resolveHighlightColor(attrs);
      nodes.push(
        <mark
          key={key}
          className={`inline-highlight inline-highlight--${color}`}
          data-highlight-color={color}
        >
          {parseInlineNodes(inner, ctx, depth + 1, `${key}-mk`)}
        </mark>,
      );
    } else if (/^<br\s*\/?>$/i.test(token)) {
      nodes.push(<br key={key} />);
    } else if (match[1] && match[2] !== undefined) {
      const tag = match[1].toLowerCase();
      const inner = parseInlineNodes(match[2], ctx, depth + 1, `${key}-html`);
      if (tag === 'u') nodes.push(<u key={key}>{inner}</u>);
      else if (tag === 'sub') nodes.push(<sub key={key}>{inner}</sub>);
      else if (tag === 'sup') nodes.push(<sup key={key}>{inner}</sup>);
      else if (tag === 'kbd') nodes.push(<kbd key={key} className="inline-kbd">{inner}</kbd>);
      else if (tag === 's' || tag === 'del') {
        nodes.push(<del key={key} className="inline-strike">{inner}</del>);
      } else if (tag === 'ins') nodes.push(<ins key={key}>{inner}</ins>);
      else if (tag === 'small') nodes.push(<small key={key}>{inner}</small>);
      else nodes.push(token);
    } else if (token.startsWith('http://') || token.startsWith('https://')) {
      const { cleanUrl, trailing } = stripTrailingPunctuation(token);
      if (isSafeExternalUrl(cleanUrl)) {
        nodes.push(
          <a
            key={key}
            href={cleanUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-link inline-link--external"
            onClick={(e) => handleExternalLinkClick(e, cleanUrl)}
          >
            {cleanUrl}
          </a>,
        );
        if (trailing) nodes.push(trailing);
      } else {
        nodes.push(token);
      }
    } else if (token.startsWith('www.')) {
      const { cleanUrl, trailing } = stripTrailingPunctuation(token);
      const href = `https://${cleanUrl}`;
      nodes.push(
        <a
          key={key}
          href={href}
          target="_blank"
          rel="noopener noreferrer"
          className="inline-link inline-link--external"
          onClick={(e) => handleExternalLinkClick(e, href)}
        >
          {cleanUrl}
        </a>,
      );
      if (trailing) nodes.push(trailing);
    } else if (/^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$/.test(token)) {
      const href = `mailto:${token}`;
      nodes.push(
        <a
          key={key}
          href={href}
          className="inline-link inline-link--external"
          onClick={(e) => handleExternalLinkClick(e, href)}
        >
          {token}
        </a>,
      );
    } else if (
      (token.startsWith('***') && token.endsWith('***') && token.length > 6) ||
      (token.startsWith('___') && token.endsWith('___') && token.length > 6)
    ) {
      const inner = token.slice(3, -3);
      nodes.push(
        <strong key={key} className="inline-bold">
          <em className="inline-italic">
            {parseInlineNodes(inner, ctx, depth + 1, `${key}-bi`)}
          </em>
        </strong>,
      );
    } else if (
      (token.startsWith('**') && token.endsWith('**') && token.length > 4) ||
      (token.startsWith('__') && token.endsWith('__') && token.length > 4)
    ) {
      const inner = token.slice(2, -2);
      nodes.push(
        <strong key={key} className="inline-bold">
          {parseInlineNodes(inner, ctx, depth + 1, `${key}-b`)}
        </strong>,
      );
    } else if (token.startsWith('==') && token.endsWith('==') && token.length > 4) {
      const inner = token.slice(2, -2);
      nodes.push(
        <mark key={key} className="inline-highlight inline-highlight--yellow" data-highlight-color="yellow">
          {parseInlineNodes(inner, ctx, depth + 1, `${key}-hl`)}
        </mark>,
      );
    } else if (token.startsWith('~~') && token.endsWith('~~') && token.length > 4) {
      const inner = token.slice(2, -2);
      nodes.push(
        <del key={key} className="inline-strike">
          {parseInlineNodes(inner, ctx, depth + 1, `${key}-s`)}
        </del>,
      );
    } else if (token.startsWith('~') && token.endsWith('~') && token.length > 2) {
      const inner = token.slice(1, -1);
      nodes.push(
        <del key={key} className="inline-strike">
          {parseInlineNodes(inner, ctx, depth + 1, `${key}-s1`)}
        </del>,
      );
    } else if (
      (token.startsWith('*') && token.endsWith('*') && token.length > 2) ||
      (token.startsWith('_') && token.endsWith('_') && token.length > 2)
    ) {
      const inner = token.slice(1, -1);
      nodes.push(
        <em key={key} className="inline-italic">
          {parseInlineNodes(inner, ctx, depth + 1, `${key}-i`)}
        </em>,
      );
    } else if (match[4]?.startsWith('#')) {
      const leading = match[3] ?? '';
      const rawTag = match[4];
      const tag = rawTag.slice(1);
      if (leading) {
        nodes.push(leading);
      }
      nodes.push(
        <button
          key={key}
          type="button"
          className="inline-tag"
          onClick={(e) => {
            e.stopPropagation();
            ctx.onClickTag?.(tag);
          }}
        >
          {rawTag}
        </button>,
      );
    } else {
      nodes.push(token);
    }

    lastIndex = tokenRegex.lastIndex;
    match = tokenRegex.exec(text);
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }

  return nodes;
}

export function InlineMarkdown({
  text,
  onOpenLink,
  onClickTag,
  onOpenImage,
  onClickFootnote,
  resolveAssetUrl,
  footnotes,
  refLinks,
}: InlineMarkdownProps) {
  const cleaned = stripCommentsOutsideCode(text);
  const { body, blockId } = extractTrailingBlockId(cleaned);
  const flashcard = parseFlashcardLine(body);
  const ctx: InlineRenderCtx = {
    onOpenLink,
    onClickTag,
    onOpenImage,
    onClickFootnote,
    resolveAssetUrl,
    footnotes,
    refLinks,
  };

  return (
    <>
      {flashcard ? (
        <span
          className="inline-flashcard"
          data-testid="inline-flashcard"
          data-flashcard-kind={flashcard.bidirectional ? 'bidirectional' : 'basic'}
        >
          <BrulionIcon
            name="layers"
            size={13}
            strokeWidth={1.9}
            className="inline-flashcard__icon"
          />
          <span className="inline-flashcard__q">
            {parseInlineNodes(flashcard.question, ctx, 0, 'fc-q')}
          </span>
          <span className="inline-flashcard__arrow" aria-hidden="true">
            {flashcard.bidirectional ? '↔' : '→'}
          </span>
          <span className="inline-flashcard__a">
            {parseInlineNodes(flashcard.answer, ctx, 0, 'fc-a')}
          </span>
        </span>
      ) : (
        parseInlineNodes(body, ctx, 0, 'md')
      )}
      {blockId ? (
        <span
          className="inline-block-id"
          data-testid="inline-block-id"
          data-block-ref-id={blockId.slice(1)}
          title={blockId}
          aria-label={blockId}
        >
          #
        </span>
      ) : null}
    </>
  );
}
