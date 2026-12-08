import type { MouseEvent, ReactNode } from 'react';
import { BrulionIcon } from '@/components';
import { isSafeExternalUrl, isTauriRuntime, openExternalUrl } from '@/rpc';
import { LinkHoverPreview } from './LinkHoverPreview';

export interface InlineMarkdownProps {
  text: string;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
}

interface ParsedFlashcard {
  question: string;
  answer: string;
  bidirectional: boolean;
}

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
 * while safely skipping backtick inline code spans, wiki-links, and URLs.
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

/**
 * Pure React inline Markdown renderer (no dangerouslySetInnerHTML).
 * Supports `**bold**`, `*italic*`, `` `code` ``, `~~strike~~`,
 * clickable `[[Wikilink]]` / `[[Page|Alias]]` with hover preview,
 * clickable `#tag` chips, `[label](https://...)` links, bare `http(s)://` URLs,
 * clean flashcard pills (`question::answer` / `question:::answer`),
 * and muted trailing block IDs (`^abc123`).
 */
function parseInlineNodes(
  text: string,
  onOpenLink: ((title: string) => void) | undefined,
  onClickTag: ((tag: string) => void) | undefined,
  depth: number,
  keyPrefix: string,
): ReactNode[] {
  if (!text) return [];
  if (depth > 4) return [text];

  const tokenRegex =
    /(`[^`\n]+`|\[\[[^\]\n]+\]\]|\[[^\]\n]+\]\([^\s)]+\)|https?:\/\/[^\s<>]+|\*\*\*[^\n]+?\*\*\*|\*\*[^\n]+?\*\*|~~[^\n]+?~~|\*[^*\s](?:[^*\n]*?[^*\s])?\*|(^|[\s([,])(#[\p{L}\p{N}_/-]+))/gu;

  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null = tokenRegex.exec(text);

  while (match !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }

    const token = match[0];
    const key = `${keyPrefix}-${match.index}`;

    if (token.startsWith('`') && token.endsWith('`') && token.length >= 3) {
      nodes.push(
        <code key={key} className="inline-code">
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith('[[') && token.endsWith(']]')) {
      const raw = token.slice(2, -2);
      const pipe = raw.indexOf('|');
      const target = (pipe >= 0 ? raw.slice(0, pipe) : raw).trim();
      const label = (pipe >= 0 ? raw.slice(pipe + 1) : raw).trim();
      nodes.push(
        <LinkHoverPreview
          key={key}
          target={target}
          label={label || target}
          onOpenLink={onOpenLink}
        />,
      );
    } else if (token.startsWith('[')) {
      const mdLink = /^\[([^\]\n]+)\]\(([^\s)]+)\)$/.exec(token);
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
      } else {
        nodes.push(token);
      }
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
    } else if (token.startsWith('***') && token.endsWith('***') && token.length > 6) {
      const inner = token.slice(3, -3);
      nodes.push(
        <strong key={key} className="inline-bold">
          <em className="inline-italic">
            {parseInlineNodes(inner, onOpenLink, onClickTag, depth + 1, `${key}-bi`)}
          </em>
        </strong>,
      );
    } else if (token.startsWith('**') && token.endsWith('**') && token.length > 4) {
      const inner = token.slice(2, -2);
      nodes.push(
        <strong key={key} className="inline-bold">
          {parseInlineNodes(inner, onOpenLink, onClickTag, depth + 1, `${key}-b`)}
        </strong>,
      );
    } else if (token.startsWith('~~') && token.endsWith('~~') && token.length > 4) {
      const inner = token.slice(2, -2);
      nodes.push(
        <del key={key} className="inline-strike">
          {parseInlineNodes(inner, onOpenLink, onClickTag, depth + 1, `${key}-s`)}
        </del>,
      );
    } else if (token.startsWith('*') && token.endsWith('*') && token.length > 2) {
      const inner = token.slice(1, -1);
      nodes.push(
        <em key={key} className="inline-italic">
          {parseInlineNodes(inner, onOpenLink, onClickTag, depth + 1, `${key}-i`)}
        </em>,
      );
    } else if (match[3]?.startsWith('#')) {
      const leading = match[2] ?? '';
      const rawTag = match[3];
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
            onClickTag?.(tag);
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

export function InlineMarkdown({ text, onOpenLink, onClickTag }: InlineMarkdownProps) {
  const { body, blockId } = extractTrailingBlockId(text);
  const flashcard = parseFlashcardLine(body);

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
            {parseInlineNodes(flashcard.question, onOpenLink, onClickTag, 0, 'fc-q')}
          </span>
          <span className="inline-flashcard__arrow" aria-hidden="true">
            {flashcard.bidirectional ? '↔' : '→'}
          </span>
          <span className="inline-flashcard__a">
            {parseInlineNodes(flashcard.answer, onOpenLink, onClickTag, 0, 'fc-a')}
          </span>
        </span>
      ) : (
        parseInlineNodes(body, onOpenLink, onClickTag, 0, 'md')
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
