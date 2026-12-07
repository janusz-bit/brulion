import type { MouseEvent, ReactNode } from 'react';
import { isSafeExternalUrl, isTauriRuntime, openExternalUrl } from '@/rpc';

export interface InlineMarkdownProps {
  text: string;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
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
 * Pure React inline Markdown renderer (no dangerouslySetInnerHTML).
 * Supports `**bold**`, `*italic*`, `` `code` ``, `~~strike~~`,
 * clickable `[[Wikilink]]` / `[[Page|Alias]]`, clickable `#tag` chips,
 * `[label](https://...)` links, and bare `http(s)://` URLs.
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
        <button
          key={key}
          type="button"
          className="inline-link"
          onClick={(e) => {
            e.stopPropagation();
            onOpenLink?.(target);
          }}
        >
          {label || target}
        </button>,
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
  return <>{parseInlineNodes(text, onOpenLink, onClickTag, 0, 'md')}</>;
}
