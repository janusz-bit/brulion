import { ChevronLeft, ChevronRight, Grid, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { resolveNoteAssetUrl } from './assetUrls';
import { InlineMarkdown } from './InlineMarkdown';
import { MathRenderer } from './MathRenderer';
import { CalloutCard, CodeBlockView, parseCalloutHeader, type CalloutTone } from './OfmBlocks';

type SlideBlock =
  | { kind: 'heading'; level: number; text: string }
  | { kind: 'code'; language: string; code: string }
  | { kind: 'math'; tex: string }
  | { kind: 'table'; headers: string[]; rows: string[][] }
  | { kind: 'callout'; tone: CalloutTone; title: string; fold: '+' | '-' | null; lines: string[] }
  | { kind: 'blockquote'; lines: string[] }
  | { kind: 'ol'; items: string[] }
  | { kind: 'bullet'; text: string }
  | { kind: 'spacer' }
  | { kind: 'paragraph'; text: string };

function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith('|')) trimmed = trimmed.slice(1);
  if (trimmed.endsWith('|')) trimmed = trimmed.slice(0, -1);
  return trimmed.split('|').map((c) => c.trim());
}

function isTableSeparator(line: string): boolean {
  const trimmed = line.trim();
  if (!trimmed.includes('-')) return false;
  const cells = splitTableRow(trimmed);
  return cells.length > 0 && cells.every((c) => /^:?-{3,}:?$/.test(c));
}

export function parseSlideBlocks(slide: string): SlideBlock[] {
  const lines = slide.split(/\r?\n/);
  const blocks: SlideBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i]!;
    const trimmed = line.trim();

    if (!trimmed) {
      blocks.push({ kind: 'spacer' });
      i += 1;
      continue;
    }

    // Fenced code block (``` or ~~~)
    const fenceOpen = /^(`{3,}|~{3,})(.*)$/.exec(trimmed);
    if (fenceOpen) {
      const marker = fenceOpen[1]!;
      const fenceCh = marker[0]!;
      const fenceLen = marker.length;
      const language = (fenceOpen[2] ?? '').trim().split(/\s+/)[0] ?? '';
      const closeRe = new RegExp(`^${fenceCh}{${fenceLen},}\\s*$`);
      const codeLines: string[] = [];
      i += 1;
      while (i < lines.length && !closeRe.test(lines[i]!.trim())) {
        codeLines.push(lines[i]!);
        i += 1;
      }
      if (i < lines.length) i += 1;
      blocks.push({ kind: 'code', language, code: codeLines.join('\n') });
      continue;
    }

    // Display math block ($$ ... $$)
    if (trimmed.startsWith('$$')) {
      if (trimmed.length > 4 && trimmed.endsWith('$$')) {
        blocks.push({ kind: 'math', tex: trimmed.slice(2, -2).trim() });
        i += 1;
        continue;
      }
      const mathLines: string[] = [];
      const firstTail = trimmed.slice(2).trim();
      if (firstTail) mathLines.push(firstTail);
      i += 1;
      while (i < lines.length) {
        const cur = lines[i]!.trim();
        if (cur.endsWith('$$')) {
          const before = cur.slice(0, -2).trim();
          if (before) mathLines.push(before);
          i += 1;
          break;
        }
        mathLines.push(lines[i]!);
        i += 1;
      }
      blocks.push({ kind: 'math', tex: mathLines.join('\n').trim() });
      continue;
    }

    // GFM table
    if (
      line.includes('|') &&
      i + 1 < lines.length &&
      isTableSeparator(lines[i + 1]!)
    ) {
      const headers = splitTableRow(line);
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i]!.trim().length > 0 && lines[i]!.includes('|')) {
        rows.push(splitTableRow(lines[i]!));
        i += 1;
      }
      blocks.push({ kind: 'table', headers, rows });
      continue;
    }

    // Callout or Blockquote (> ...)
    if (/^\s*>\s?/.test(line)) {
      const quoteLines: string[] = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i]!)) {
        quoteLines.push(lines[i]!.replace(/^\s*>\s?/, ''));
        i += 1;
      }
      const callout = quoteLines.length > 0 ? parseCalloutHeader(quoteLines[0]!) : null;
      if (callout) {
        blocks.push({
          kind: 'callout',
          tone: callout.tone,
          title: callout.title,
          fold: callout.fold,
          lines: quoteLines.slice(1),
        });
      } else {
        blocks.push({ kind: 'blockquote', lines: quoteLines });
      }
      continue;
    }

    // Heading
    const hMatch = /^(#{1,6})\s+(.+)$/.exec(line);
    if (hMatch) {
      blocks.push({ kind: 'heading', level: hMatch[1]!.length, text: hMatch[2]! });
      i += 1;
      continue;
    }

    // Ordered list (1. ... 2. ...)
    if (/^\s*\d+[.)]\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*\d+[.)]\s+/.test(lines[i]!)) {
        items.push(lines[i]!.replace(/^\s*\d+[.)]\s+/, ''));
        i += 1;
      }
      blocks.push({ kind: 'ol', items });
      continue;
    }

    // Unordered bullet
    if (/^\s*[-*+]\s+/.test(line)) {
      blocks.push({ kind: 'bullet', text: line.replace(/^\s*[-*+]\s+/, '') });
      i += 1;
      continue;
    }

    blocks.push({ kind: 'paragraph', text: line });
    i += 1;
  }

  return blocks;
}

export interface SlidesModalProps {
  open: boolean;
  title: string;
  markdown: string;
  onClose: () => void;
  onNavigatePage?: (titleOrId: string) => void;
}

export function splitMarkdownSlides(raw: string): string[] {
  // Strip frontmatter if present
  let body = raw.replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n?/, '');
  body = body.trim();
  if (!body) return [''];

  const lines = body.split(/\r?\n/);
  const slides: string[] = [];
  let current: string[] = [];
  let fence: { ch: string; len: number } | null = null;

  for (const line of lines) {
    const trimmed = line.trim();
    if (fence) {
      current.push(line);
      const closeMatch = new RegExp(`^${fence.ch}{${fence.len},}\\s*$`).test(trimmed);
      if (closeMatch) {
        fence = null;
      }
      continue;
    }

    const openFence = /^(`{3,}|~{3,})/.exec(trimmed);
    if (openFence) {
      const marker = openFence[1]!;
      fence = { ch: marker[0]!, len: marker.length };
      current.push(line);
      continue;
    }

    if (trimmed === '---' || trimmed === '--') {
      const chunk = current.join('\n').trim();
      if (chunk.length > 0) slides.push(chunk);
      current = [];
      continue;
    }

    current.push(line);
  }

  const tail = current.join('\n').trim();
  if (tail.length > 0) slides.push(tail);
  return slides.length > 0 ? slides : [''];
}

export function SlidesModal({
  open,
  title,
  markdown,
  onClose,
  onNavigatePage,
}: SlidesModalProps) {
  const { t } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const attachments = useAppStore((s) => s.attachments);
  const attachmentsHydrated = useAppStore((s) => s.attachmentsHydrated);
  const tree = useAppStore((s) => s.tree);
  const openPage = useAppStore((s) => s.openPage);

  const slides = useMemo(() => splitMarkdownSlides(markdown), [markdown]);
  const [index, setIndex] = useState(0);
  const [overview, setOverview] = useState(false);
  const overlayRef = useRef<HTMLDivElement | null>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);

  useAndroidBackHandler(open, BACK_PRIORITY.MODAL, () => {
    onClose();
    return true;
  });

  useEffect(() => {
    if (open) {
      setIndex(0);
      setOverview(false);
    }
  }, [open, markdown]);

  useEffect(() => {
    if (!open) return;
    previousFocusRef.current = document.activeElement as HTMLElement | null;
    const raf = requestAnimationFrame(() => {
      overlayRef.current?.focus();
    });
    return () => {
      cancelAnimationFrame(raf);
      previousFocusRef.current?.focus();
    };
  }, [open]);

  const resolveAssetUrl = useCallback(
    (target: string) => resolveNoteAssetUrl(target, vaultPath, attachments, { attachmentsHydrated }),
    [vaultPath, attachments, attachmentsHydrated],
  );

  const handleOpenLink = useCallback(
    (linkTarget: string) => {
      onClose();
      if (onNavigatePage) {
        onNavigatePage(linkTarget);
        return;
      }
      const pages = tree?.folders.flatMap((f) => f.pages) ?? [];
      const normalized = linkTarget.trim().toLowerCase();
      const match = pages.find(
        (p) => p.id === linkTarget || p.title.toLowerCase() === normalized,
      );
      if (match) {
        void openPage(match.id);
      }
    },
    [onClose, onNavigatePage, tree, openPage],
  );

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      const isInteractive = Boolean(
        target &&
          (target.tagName === 'BUTTON' ||
            target.tagName === 'INPUT' ||
            target.tagName === 'TEXTAREA' ||
            target.tagName === 'SELECT' ||
            target.tagName === 'A' ||
            target.isContentEditable),
      );
      if (e.key === 'ArrowRight') {
        e.preventDefault();
        setIndex((i) => Math.min(slides.length - 1, i + 1));
      } else if (e.key === ' ') {
        if (isInteractive) return;
        e.preventDefault();
        setIndex((i) => Math.min(slides.length - 1, i + 1));
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        setIndex((i) => Math.max(0, i - 1));
      } else if (e.key.toLowerCase() === 'o') {
        if (isInteractive) return;
        e.preventDefault();
        setOverview((v) => !v);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, slides.length, onClose]);

  if (!open) return null;

  const current = slides[index] ?? '';
  const progress = slides.length > 0 ? ((index + 1) / slides.length) * 100 : 100;

  return (
    <div
      ref={overlayRef}
      tabIndex={-1}
      className="slides-overlay"
      data-testid="slides-modal"
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      <div
        className="slides-overlay__bar"
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 'var(--brulion-space-3)',
          padding: '12px 24px',
          borderBottom: '1px solid var(--brulion-border)',
          background: 'var(--brulion-bg-pane)',
        }}
      >
        <span className="slides-overlay__title" style={{ fontWeight: 600 }}>
          {title}
        </span>
        <div
          className="slides-overlay__controls"
          style={{ display: 'flex', alignItems: 'center', gap: 'var(--brulion-space-2)' }}
        >
          <span className="voice-meta">
            {index + 1} / {slides.length}
          </span>
          <Button
            variant={overview ? 'primary' : 'secondary'}
            size="sm"
            icon={<Grid size={14} />}
            onClick={() => setOverview((v) => !v)}
          >
            {t('slidesOverview')}
          </Button>
          <Button variant="secondary" size="sm" icon={<X size={14} />} onClick={onClose}>
            {t('slidesExit')}
          </Button>
        </div>
      </div>

      {overview ? (
        <div className="slides-overview">
          {slides.map((s, idx) => (
            <button
              key={idx}
              type="button"
              className={`slides-overview__card ${idx === index ? 'slides-overview__card--active' : ''}`.trim()}
              onClick={() => {
                setIndex(idx);
                setOverview(false);
              }}
            >
              <span className="voice-meta">#{idx + 1}</span>
              <div className="slides-overview__snippet">{s.slice(0, 140)}</div>
            </button>
          ))}
        </div>
      ) : (
        <div className="slides-stage">
          <button
            type="button"
            className="ofm-lightbox__nav ofm-lightbox__nav--prev"
            disabled={index === 0}
            aria-label={t('a11yPrevSlide')}
            onClick={() => setIndex((i) => Math.max(0, i - 1))}
          >
            <ChevronLeft size={22} />
          </button>

          <article className="slides-card voice-reading">
            {parseSlideBlocks(current).map((blk, bi) => {
              switch (blk.kind) {
                case 'heading':
                  return (
                    <div key={bi} className={`slides-heading slides-heading--h${blk.level}`}>
                      <InlineMarkdown
                        text={blk.text}
                        resolveAssetUrl={resolveAssetUrl}
                        onOpenLink={handleOpenLink}
                      />
                    </div>
                  );
                case 'code':
                  return (
                    <div key={bi} className="slides-code" data-testid="slides-code-block">
                      <CodeBlockView language={blk.language} code={blk.code} />
                    </div>
                  );
                case 'math':
                  return (
                    <div key={bi} className="slides-math" data-testid="slides-math-block">
                      <MathRenderer tex={blk.tex} display />
                    </div>
                  );
                case 'table':
                  return (
                    <div
                      key={bi}
                      className="slides-table-wrap"
                      style={{ overflowX: 'auto', margin: '12px 0' }}
                    >
                      <table
                        className="slides-table"
                        data-testid="slides-table"
                        style={{ width: '100%', borderCollapse: 'collapse' }}
                      >
                        <thead>
                          <tr>
                            {blk.headers.map((h, hi) => (
                              <th
                                key={hi}
                                style={{
                                  textAlign: 'left',
                                  padding: '8px 12px',
                                  border: '1px solid var(--brulion-border)',
                                  background: 'var(--brulion-bg-elevated)',
                                }}
                              >
                                <InlineMarkdown
                                  text={h}
                                  resolveAssetUrl={resolveAssetUrl}
                                  onOpenLink={handleOpenLink}
                                />
                              </th>
                            ))}
                          </tr>
                        </thead>
                        <tbody>
                          {blk.rows.map((row, ri) => (
                            <tr key={ri}>
                              {blk.headers.map((_, ci) => (
                                <td
                                  key={ci}
                                  style={{
                                    padding: '8px 12px',
                                    border: '1px solid var(--brulion-border)',
                                  }}
                                >
                                  <InlineMarkdown
                                    text={row[ci] ?? ''}
                                    resolveAssetUrl={resolveAssetUrl}
                                    onOpenLink={handleOpenLink}
                                  />
                                </td>
                              ))}
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  );
                case 'callout':
                  return (
                    <div key={bi} className="slides-callout" data-testid="slides-callout">
                      <CalloutCard tone={blk.tone} title={blk.title} fold={blk.fold}>
                        {blk.lines.map((cl, cli) => (
                          <p key={cli} className="slides-p">
                            <InlineMarkdown
                              text={cl}
                              resolveAssetUrl={resolveAssetUrl}
                              onOpenLink={handleOpenLink}
                            />
                          </p>
                        ))}
                      </CalloutCard>
                    </div>
                  );
                case 'blockquote':
                  return (
                    <blockquote
                      key={bi}
                      className="slides-blockquote"
                      data-testid="slides-blockquote"
                      style={{
                        borderLeft: '3px solid var(--brulion-accent)',
                        paddingLeft: '16px',
                        margin: '10px 0',
                        color: 'var(--brulion-fg-muted)',
                      }}
                    >
                      {blk.lines.map((ql, qli) => (
                        <p key={qli} className="slides-p">
                          <InlineMarkdown
                            text={ql}
                            resolveAssetUrl={resolveAssetUrl}
                            onOpenLink={handleOpenLink}
                          />
                        </p>
                      ))}
                    </blockquote>
                  );
                case 'ol':
                  return (
                    <ol
                      key={bi}
                      className="slides-ol"
                      data-testid="slides-ol"
                      style={{ paddingLeft: '24px', margin: '8px 0' }}
                    >
                      {blk.items.map((itemText, ii) => (
                        <li key={ii}>
                          <InlineMarkdown
                            text={itemText}
                            resolveAssetUrl={resolveAssetUrl}
                            onOpenLink={handleOpenLink}
                          />
                        </li>
                      ))}
                    </ol>
                  );
                case 'bullet':
                  return (
                    <div key={bi} className="slides-bullet">
                      •{' '}
                      <InlineMarkdown
                        text={blk.text}
                        resolveAssetUrl={resolveAssetUrl}
                        onOpenLink={handleOpenLink}
                      />
                    </div>
                  );
                case 'spacer':
                  return <div key={bi} className="slides-spacer" />;
                case 'paragraph':
                  return (
                    <p key={bi} className="slides-p">
                      <InlineMarkdown
                        text={blk.text}
                        resolveAssetUrl={resolveAssetUrl}
                        onOpenLink={handleOpenLink}
                      />
                    </p>
                  );
              }
            })}
          </article>

          <button
            type="button"
            className="ofm-lightbox__nav ofm-lightbox__nav--next"
            disabled={index >= slides.length - 1}
            aria-label={t('a11yNextSlide')}
            onClick={() => setIndex((i) => Math.min(slides.length - 1, i + 1))}
          >
            <ChevronRight size={22} />
          </button>
        </div>
      )}

      <div className="slides-progress">
        <div className="slides-progress__fill" style={{ width: `${progress}%` }} />
      </div>
    </div>
  );
}
