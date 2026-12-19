import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockTransport, type EditorBlock, type PageRichBlocksResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { groupReadingBlocks } from '@/views/PageView';
import { journalDayRichSignature } from '@/views/journalRichBlocks';
import { InlineMarkdown } from './InlineMarkdown';
import {
  collectInlineRichKeys,
  detectInlineRichBlock,
  InlineRichBlock,
} from './InlineRichBlock';
import { hasRichBlocks, RichPageBlocks } from './RichPageBlocks';
import { XPostEmbedCard } from './XPostEmbedCard';
import {
  buildXWidgetIframeUrl,
  extractAuthorMonogram,
  parseXEmbedFallback,
  parseXPostUrl,
} from './xEmbedFallback';

const OFFICIAL_SNIPPET = `<blockquote class="twitter-tweet" data-theme="dark"><p lang="en" dir="ltr">RCO (Riemannian Constrained Optimization) has been accepted to ICLR 2027.

Want to see how we do state-of-the-art expert pruning and mixed-precision quantization for our GSQ-RCO models? https://t.co/SzGuBPL485</p>&mdash; Michael Helcig (@mhelcig) <a href="https://x.com/mhelcig/status/2134274180698808668?ref_src=twsrc%5Etfw">December 19, 2026</a></blockquote>
<script async src="https://platform.x.com/widgets.js" charset="utf-8"></script>`;

describe('xEmbedFallback parser & helpers', () => {
  it('parses allowed X/Twitter status URLs and rejects unsafe or non-X hosts', () => {
    expect(parseXPostUrl('https://x.com/mhelcig/status/2134274180698808668?ref_src=twsrc%5Etfw')).toEqual({
      statusId: '2134274180698808668',
      authorHandle: 'mhelcig',
      canonicalUrl: 'https://x.com/mhelcig/status/2134274180698808668',
    });
    expect(parseXPostUrl('https://twitter.com/janusz/statuses/1234567890')).toEqual({
      statusId: '1234567890',
      authorHandle: 'janusz',
      canonicalUrl: 'https://x.com/janusz/status/1234567890',
    });
    expect(parseXPostUrl('<https://twitter.com/janusz/statuses/1234567890>')).toBeNull();
    expect(parseXPostUrl('https://x.com/i/web/status/999888777')).toEqual({
      statusId: '999888777',
      canonicalUrl: 'https://x.com/i/status/999888777',
    });
    expect(parseXPostUrl('https://evil.example/mhelcig/status/2134274180698808668')).toBeNull();
    expect(parseXPostUrl('javascript:alert(1)')).toBeNull();
    expect(parseXPostUrl('https://x.com/mhelcig')).toBeNull();
  });

  it('parses the official X HTML snippet with blank lines, strips unsafe tags/links, and parses Obsidian syntax', () => {
    const parsed = parseXEmbedFallback(OFFICIAL_SNIPPET);
    expect(parsed).not.toBeNull();
    expect(parsed!.sourceKind).toBe('html');
    expect(parsed!.statusId).toBe('2134274180698808668');
    expect(parsed!.authorName).toBe('Michael Helcig');
    expect(parsed!.authorHandle).toBe('mhelcig');
    expect(parsed!.dateLabel).toBe('December 19, 2026');
    expect(parsed!.lang).toBe('en');
    expect(parsed!.dir).toBe('ltr');
    expect(parsed!.themeHint).toBe('dark');
    expect(parsed!.paragraphs).toHaveLength(2);
    expect(parsed!.paragraphs![1]).toContainEqual({
      kind: 'link',
      label: 'https://t.co/SzGuBPL485',
      href: 'https://t.co/SzGuBPL485',
    });

    // Hostile companion script is rejected completely.
    const hostile = `<blockquote class="twitter-tweet"><p>Hi</p>&mdash; A (@a) <a href="https://x.com/a/status/123">Dec 1</a></blockquote>\n<script src="https://evil.example/xss.js"></script>`;
    expect(parseXEmbedFallback(hostile)).toBeNull();

    // Unsafe `javascript:` link inside <p> degrades to plain text, <script> inside <p> is stripped.
    const xssInside = `<blockquote class="twitter-tweet"><p>Safe <script>alert(1)</script><a href="javascript:alert(2)">click</a></p>&mdash; A (@a) <a href="https://x.com/a/status/123">Dec 1</a></blockquote>`;
    const cleaned = parseXEmbedFallback(xssInside);
    expect(cleaned).not.toBeNull();
    const runs = cleaned!.paragraphs![0]!;
    expect(runs.every((r) => r.kind !== 'link')).toBe(true);
    expect(runs.map((r) => (r.kind === 'text' ? r.text : '')).join('')).not.toContain('alert(1)');

    // Obsidian Markdown image and wiki-embed formats.
    const mdEmbed = parseXEmbedFallback('![Praca RCO](https://x.com/mhelcig/status/2134274180698808668)');
    expect(mdEmbed?.sourceKind).toBe('markdownImage');
    expect(mdEmbed?.caption).toBe('Praca RCO');
    expect(mdEmbed?.authorHandle).toBe('mhelcig');

    const wikiEmbed = parseXEmbedFallback('![[https://twitter.com/janusz/status/777|Wątek]]');
    expect(wikiEmbed?.sourceKind).toBe('markdownImage');
    expect(wikiEmbed?.caption).toBe('Wątek');
    expect(wikiEmbed?.url).toBe('https://x.com/janusz/status/777');
  });

  it('extracts clean author monograms and builds privacy-respecting widget URLs', () => {
    expect(extractAuthorMonogram('Michael Helcig', 'mhelcig')).toBe('MH');
    expect(extractAuthorMonogram('Janusz', 'janusz')).toBe('JA');
    expect(extractAuthorMonogram(undefined, 'mhelcig')).toBe('M');
    expect(extractAuthorMonogram(undefined, undefined)).toBe('X');

    const embed = parseXEmbedFallback(OFFICIAL_SNIPPET)!;
    const url = new URL(
      buildXWidgetIframeUrl(embed, { dark: true, language: 'pl', embedId: 'brulion-x-test' }),
    );
    expect(url.origin).toBe('https://platform.twitter.com');
    expect(url.pathname).toBe('/embed/Tweet.html');
    expect(url.searchParams.get('dnt')).toBe('true');
    expect(url.searchParams.get('id')).toBe('2134274180698808668');
    expect(url.searchParams.get('theme')).toBe('dark');
    expect(url.searchParams.get('embedId')).toBe('brulion-x-test');
  });
});

describe('XPostEmbedCard — Variant A offline-first card & opt-in live widget', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'en', dark: true });
  });

  afterEach(() => {
    cleanup();
  });

  it('renders offline card with zero iframe by default, then mounts sandboxed iframe on demand with origin-checked resize', () => {
    const embed = parseXEmbedFallback(OFFICIAL_SNIPPET)!;
    const onEditSource = vi.fn();

    render(<XPostEmbedCard embed={embed} onEditSource={onEditSource} />);

    const card = screen.getByTestId('x-embed-card');
    expect(card).toHaveAttribute('data-live', 'false');
    expect(card).toHaveTextContent('MH');
    expect(card).toHaveTextContent('Michael Helcig');
    expect(card).toHaveTextContent('@mhelcig');
    expect(card).toHaveTextContent('RCO (Riemannian Constrained Optimization)');
    expect(card).toHaveTextContent('December 19, 2026');
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();

    const openLink = screen.getByTestId('x-embed-open-link');
    expect(openLink).toHaveAttribute('href', 'https://x.com/mhelcig/status/2134274180698808668');

    fireEvent.click(screen.getByTestId('x-embed-edit-source'));
    expect(onEditSource).toHaveBeenCalledTimes(1);

    // Click "Load X widget" -> mounts isolated sandboxed iframe
    const toggleBtn = screen.getByTestId('x-embed-toggle-widget');
    expect(toggleBtn).toHaveTextContent('Load X widget');
    fireEvent.click(toggleBtn);

    expect(card).toHaveAttribute('data-live', 'true');
    expect(toggleBtn).toHaveTextContent('Offline card');
    const iframe = screen.getByTestId('x-embed-iframe') as HTMLIFrameElement;
    expect(iframe.src).toContain('https://platform.twitter.com/embed/Tweet.html');
    expect(iframe.src).toContain('dnt=true');
    expect(iframe.src).toContain('id=2134274180698808668');
    expect(iframe.src).toContain('theme=dark');
    expect(iframe.getAttribute('sandbox')).toBe(
      'allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox',
    );
    expect(iframe.getAttribute('referrerpolicy')).toBe('no-referrer');

    const embedId = new URL(iframe.src).searchParams.get('embedId')!;

    // Untrusted origin resize message must be ignored
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://evil.example',
          data: { 'twttr.embed': { method: 'twttr.private.resize', id: embedId, params: [{ height: 999 }] } },
        }),
      );
    });
    expect(iframe.style.height).toBe('420px');

    // Trusted platform.twitter.com resize message updates height cleanly
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://platform.twitter.com',
          data: { 'twttr.embed': { method: 'twttr.private.resize', id: embedId, params: [{ height: 612 }] } },
        }),
      );
    });
    expect(iframe.style.height).toBe('612px');

    // Switch back to offline card -> unmounts iframe
    fireEvent.click(toggleBtn);
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();
    expect(card).toHaveAttribute('data-live', 'false');
  });

  it('renders Obsidian URL-only X embed with caption and hint instead of a broken image', () => {
    const embed = parseXEmbedFallback('![ICLR 2027 paper](https://x.com/mhelcig/status/2134274180698808668)')!;
    render(<XPostEmbedCard embed={embed} />);
    expect(screen.getByTestId('x-embed-card')).toHaveTextContent('@mhelcig');
    expect(screen.getByTestId('x-embed-card')).toHaveTextContent('ICLR 2027 paper');
    expect(screen.queryByRole('img')).toBeNull();
  });

  it('renders Polish diacritics (Łukasz Żółć, ąćęłńóśźż), monogram ŁŻ, and custom testId override cleanly', () => {
    const polishSnippet = `<blockquote class="twitter-tweet" data-lang="pl"><p>Zażółć gęślą jaźń — ąćęłńóśźż &laquo;test&raquo;</p>&mdash; Łukasz Żółć (@lukasz_zolc) <a href="https://fxtwitter.com/lukasz_zolc/status/9876543210">19 grudnia 2026</a></blockquote>`;
    const embed = parseXEmbedFallback(polishSnippet, 3)!;
    render(<XPostEmbedCard embed={embed} testId="x-embed-polish-3" />);
    const card = screen.getByTestId('x-embed-polish-3');
    expect(card).toHaveAttribute('data-embed-index', '3');
    expect(card).toHaveTextContent('ŁŻ');
    expect(card).toHaveTextContent('Łukasz Żółć');
    expect(card).toHaveTextContent('@lukasz_zolc');
    expect(card).toHaveTextContent('Zażółć gęślą jaźń — ąćęłńóśźż «test»');
    expect(card).toHaveTextContent('19 grudnia 2026');
  });
});

describe('InlineRichBlock, InlineMarkdown, Reading mode, Journal, and Mock transport integration', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'en', dark: true });
  });

  afterEach(() => {
    cleanup();
  });

  it('detects official HTML and Obsidian X embeds in InlineRichBlock and deduplicates via collectInlineRichKeys', () => {
    const htmlParsed = parseXEmbedFallback(OFFICIAL_SNIPPET, 0)!;
    const wikiText = '![[https://x.com/mhelcig/status/2134274180698808668|Wpis]]';
    const wikiParsed = parseXEmbedFallback(wikiText, 1)!;

    const richBlocks: PageRichBlocksResult = {
      pageId: 'X.md',
      calcBlocks: [],
      inlineCalcs: [],
      tables: [],
      dataviews: [],
      diagrams: [],
      charts: [],
      transclusions: [],
      xEmbeds: [htmlParsed, wikiParsed],
    };

    const detectedHtml = detectInlineRichBlock(OFFICIAL_SNIPPET, richBlocks, 0);
    expect(detectedHtml?.kind).toBe('xEmbed');
    expect(detectedHtml?.richKey).toBe('xEmbed:0');

    const detectedWiki = detectInlineRichBlock(wikiText, richBlocks, 1);
    expect(detectedWiki?.kind).toBe('xEmbed');
    expect(detectedWiki?.richKey).toBe('xEmbed:1');

    const blocks: EditorBlock[] = [
      { id: 'b1', indent: 0, text: OFFICIAL_SNIPPET, kind: 'html' },
      { id: 'b2', indent: 0, text: wikiText, kind: 'paragraph' },
    ];
    const keys = collectInlineRichKeys(blocks, richBlocks);
    expect(keys.has('xEmbed:0')).toBe(true);
    expect(keys.has('xEmbed:1')).toBe(true);
    expect(hasRichBlocks(richBlocks, false, keys)).toBe(false);

    // Without excludeKeys, RichPageBlocks renders indexed containers around each card.
    expect(hasRichBlocks(richBlocks, false)).toBe(true);
    const { unmount } = render(<RichPageBlocks richBlocks={richBlocks} />);
    const cards = screen.getAllByTestId('x-embed-card');
    expect(cards).toHaveLength(2);
    expect(cards[0]).toHaveAttribute('data-embed-index', '0');
    expect(cards[1]).toHaveAttribute('data-embed-index', '1');
    expect(screen.getByTestId('rich-x-embed-block-0')).toContainElement(cards[0]!);
    expect(screen.getByTestId('rich-x-embed-block-1')).toContainElement(cards[1]!);
    unmount();

    // Keyboard Enter triggers onEditSource on InlineRichBlock.
    const onEditSource = vi.fn();
    render(
      <InlineRichBlock
        block={blocks[0]!}
        detected={detectedHtml!}
        onEditSource={onEditSource}
      />,
    );
    const host = screen.getByTestId('inline-rich-block-b1');
    fireEvent.keyDown(host, { key: 'Enter' });
    expect(onEditSource).toHaveBeenCalledTimes(1);
  });

  it('renders inline mid-sentence Obsidian X embeds via InlineMarkdown without broken img elements', () => {
    render(
      <InlineMarkdown text="Zobacz wpis: ![RCO](https://x.com/mhelcig/status/2134274180698808668) i ![[https://twitter.com/janusz/status/1234567890|Wątek]]" />,
    );
    expect(screen.getAllByTestId('x-embed-card')).toHaveLength(2);
    expect(document.querySelectorAll('img')).toHaveLength(0);
  });

  it('signals journalDayRichSignature for days containing X embeds', () => {
    expect(
      journalDayRichSignature({
        blocks: [{ id: 'b1', indent: 0, text: OFFICIAL_SNIPPET }],
      }),
    ).not.toBeNull();
    expect(
      journalDayRichSignature({
        blocks: [{ id: 'b1', indent: 0, text: '![](https://x.com/mhelcig/status/2134274180698808668)' }],
      }),
    ).not.toBeNull();
    expect(
      journalDayRichSignature({
        blocks: [{ id: 'b1', indent: 0, text: 'Ordinary journal line' }],
      }),
    ).toBeNull();
  });

  it('groups split multi-block X embeds in groupReadingBlocks', () => {
    const split: EditorBlock[] = [
      { id: 'b1', indent: 0, text: '<blockquote class="twitter-tweet"><p>Para 1' },
      { id: 'b2', indent: 0, text: 'Para 2</p>&mdash; Michael Helcig (@mhelcig) <a href="https://x.com/mhelcig/status/2134274180698808668">Dec 19</a></blockquote>' },
      { id: 'b3', indent: 0, text: '<script async src="https://platform.x.com/widgets.js" charset="utf-8"></script>' },
      { id: 'b4', indent: 0, text: 'After note' },
    ];
    const grouped = groupReadingBlocks(split);
    expect(grouped).toHaveLength(2);
    const detected = detectInlineRichBlock(grouped[0]!.text, null);
    expect(detected?.kind).toBe('xEmbed');
    expect(detected?.xEmbedBlock?.paragraphs).toHaveLength(2);
    expect(grouped[1]!.text).toBe('After note');
  });

  it('keeps official X embed atomic and exposes xEmbeds via mock transport page.write + page.richBlocks', async () => {
    const transport = createMockTransport();
    const created = (await transport.call('page.create', {
      title: 'XTest',
    })) as { id: string };
    const note = `# X Test\n\n${OFFICIAL_SNIPPET}\n\n![[https://x.com/mhelcig/status/2134274180698808668|Link]]\n`;
    const written = (await transport.call('page.write', {
      pageId: created.id,
      content: note,
    })) as { blocks: EditorBlock[] };

    const htmlBlocks = written.blocks.filter((b) => b.kind === 'html');
    expect(htmlBlocks).toHaveLength(1);
    expect(htmlBlocks[0]!.text).toContain('Michael Helcig');
    expect(htmlBlocks[0]!.text).toContain('platform.x.com/widgets.js');

    const rich = (await transport.call('page.richBlocks', {
      pageId: created.id,
    })) as PageRichBlocksResult;
    expect(rich.transclusions).toHaveLength(0);
    expect(rich.xEmbeds).toHaveLength(2);
    expect(rich.xEmbeds![0]!.statusId).toBe('2134274180698808668');
    expect(rich.xEmbeds![1]!.sourceKind).toBe('markdownImage');
  });
});
