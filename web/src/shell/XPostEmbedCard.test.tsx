import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockTransport, mockAppSettings, type EditorBlock, type PageRichBlocksResult } from '@/rpc';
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
  sanitizeXWidgetEmbedId,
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
      buildXWidgetIframeUrl(embed, { dark: true, language: 'pl', embedId: 'brulion-x-_r_0_-test' }),
    );
    expect(url.origin).toBe('https://platform.twitter.com');
    expect(url.pathname).toBe('/embed/Tweet.html');
    expect(url.searchParams.get('dnt')).toBe('true');
    expect(url.searchParams.get('id')).toBe('2134274180698808668');
    expect(url.searchParams.get('theme')).toBe('dark');
    // Tweet.html validates embedId against /^[a-zA-Z0-9-]+$/ (underscores fall back to "embed-0").
    expect(url.searchParams.get('embedId')).toBe('brulion-x-r-0-test');
    expect(url.searchParams.get('embedId')).toMatch(/^[A-Za-z0-9-]+$/);
    expect(sanitizeXWidgetEmbedId('___:::___', '20')).toBe('brulion-x-20');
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
    expect(iframe.getAttribute('scrolling')).toBe('no');

    const embedId = new URL(iframe.src).searchParams.get('embedId')!;
    expect(embedId).toMatch(/^[A-Za-z0-9-]+$/);
    expect(embedId).not.toContain('_');

    // Untrusted origin resize message must be ignored even with matching contentWindow & embedId
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://evil.example',
          source: iframe.contentWindow,
          data: { 'twttr.embed': { method: 'twttr.private.resize', id: embedId, params: [{ height: 999 }] } },
        }),
      );
    });
    expect(iframe.style.height).toBe('240px');

    // Trusted platform.twitter.com resize message updates height cleanly (grow & shrink)
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://platform.twitter.com',
          source: iframe.contentWindow,
          data: { 'twttr.embed': { method: 'twttr.private.resize', id: embedId, params: [{ height: 612 }] } },
        }),
      );
    });
    expect(iframe.style.height).toBe('612px');
    expect(screen.queryByTestId('x-embed-widget-loading')).toBeNull();

    // Resizes down cleanly below initial height, including when Twitter falls back to "embed-0"
    // or serializes the payload as JSON string, as long as event.source matches our iframe.
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://platform.twitter.com',
          source: iframe.contentWindow,
          data: JSON.stringify({
            'twttr.embed': { method: 'twttr.private.resize', id: 'embed-0', params: [{ height: 196.2 }] },
          }),
        }),
      );
    });
    expect(iframe.style.height).toBe('197px');

    // Clamps very small heights to MIN_IFRAME_HEIGHT (120px) and ignores malformed JSON strings
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://platform.twitter.com',
          source: iframe.contentWindow,
          data: '{not-valid-json',
        }),
      );
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://platform.twitter.com',
          source: iframe.contentWindow,
          data: { 'twttr.embed': { method: 'twttr.private.resize', id: embedId, params: [{ height: 42 }] } },
        }),
      );
    });
    expect(iframe.style.height).toBe('120px');

    // Switch back to offline card -> unmounts iframe
    fireEvent.click(toggleBtn);
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();
    expect(card).toHaveAttribute('data-live', 'false');
  });

  it('isolates resize messages between multiple live X embeds via event.source and rejects mismatched synthetic ids', () => {
    const first = parseXEmbedFallback(OFFICIAL_SNIPPET, 0)!;
    const second = parseXEmbedFallback('![Second](https://x.com/jack/status/20)', 1)!;

    render(
      <>
        <XPostEmbedCard embed={first} testId="x-card-1" />
        <XPostEmbedCard embed={second} testId="x-card-2" />
      </>,
    );

    const toggles = screen.getAllByTestId('x-embed-toggle-widget');
    fireEvent.click(toggles[0]!);
    fireEvent.click(toggles[1]!);

    const iframes = screen.getAllByTestId('x-embed-iframe') as HTMLIFrameElement[];
    const iframe1 = iframes[0]!;
    const iframe2 = iframes[1]!;
    const embedId1 = new URL(iframe1.src).searchParams.get('embedId')!;

    // A message coming from iframe2's contentWindow must NOT resize iframe1, even if it claims embedId1.
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://platform.twitter.com',
          source: iframe2.contentWindow,
          data: { 'twttr.embed': { method: 'twttr.private.resize', id: embedId1, params: [{ height: 310 }] } },
        }),
      );
    });
    expect(iframe1.style.height).toBe('240px');
    expect(iframe2.style.height).toBe('310px');

    // Synthetic message with source: null and mismatched id ("embed-0") must be ignored by both.
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://platform.twitter.com',
          data: { 'twttr.embed': { method: 'twttr.private.resize', id: 'embed-0', params: [{ height: 500 }] } },
        }),
      );
    });
    expect(iframe1.style.height).toBe('240px');
    expect(iframe2.style.height).toBe('310px');
  });

  it('pins iframe color-scheme: light and transparent background in CSS to prevent dark-mode white canvas mismatch', () => {
    const css = readFileSync(resolve(__dirname, '../styles/rich-blocks-views.css'), 'utf8').replace(
      /\/\*[\s\S]*?\*\//g,
      '',
    );
    const iframeRule = css.match(/\.x-embed-card__iframe\s*\{([^}]*)\}/);
    expect(iframeRule).not.toBeNull();
    expect(iframeRule![1]).toMatch(/color-scheme:\s*light\s*;/);
    expect(iframeRule![1]).toMatch(/background:\s*transparent\s*;/);
    expect(iframeRule![1]).toMatch(/overflow:\s*hidden\s*;/);

    const wrapRule = css.match(/\.x-embed-card__widget-wrap\s*\{([^}]*)\}/);
    expect(wrapRule).not.toBeNull();
    expect(wrapRule![1]).toMatch(/overflow:\s*hidden\s*;/);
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

function installMockIntersectionObserver() {
  const observers: Array<{
    callback: IntersectionObserverCallback;
    elements: Set<Element>;
    disconnect: ReturnType<typeof vi.fn>;
  }> = [];

  class MockIntersectionObserver {
    callback: IntersectionObserverCallback;
    elements = new Set<Element>();
    disconnect = vi.fn(() => {
      this.elements.clear();
    });
    observe = vi.fn((el: Element) => {
      this.elements.add(el);
    });
    unobserve = vi.fn((el: Element) => {
      this.elements.delete(el);
    });
    takeRecords = vi.fn(() => []);
    root = null;
    rootMargin = '';
    thresholds: number[] = [];

    constructor(callback: IntersectionObserverCallback) {
      this.callback = callback;
      observers.push(this);
    }
  }

  vi.stubGlobal('IntersectionObserver', MockIntersectionObserver);

  return {
    observers,
    triggerAll(isIntersecting: boolean) {
      for (const obs of observers) {
        const entries = Array.from(obs.elements).map(
          (target) => ({ target, isIntersecting }) as IntersectionObserverEntry,
        );
        if (entries.length > 0) {
          act(() => {
            obs.callback(entries, obs as unknown as IntersectionObserver);
          });
        }
      }
    },
  };
}

describe('XPostEmbedCard — opt-in lazy auto-load', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState({
      language: 'pl',
      dark: true,
      settings: mockAppSettings({ language: 'pl', autoLoadXEmbeds: false }),
      lockStatus: { ...initialState.lockStatus, locked: false },
      activeDestination: 'journal',
      activePage: null,
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    cleanup();
    useAppStore.setState(initialState, true);
  });

  it('keeps zero iframe when autoLoadXEmbeds is off even if intersecting', () => {
    const io = installMockIntersectionObserver();
    const embed = parseXEmbedFallback(OFFICIAL_SNIPPET)!;

    render(<XPostEmbedCard embed={embed} />);
    io.triggerAll(true);

    expect(screen.getByTestId('x-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();
  });

  it('lazily mounts sandboxed dnt=true iframe when enabled and intersecting, allows per-card offline override, and unmounts when turned off', () => {
    const io = installMockIntersectionObserver();
    useAppStore.setState({
      settings: mockAppSettings({ language: 'pl', autoLoadXEmbeds: true }),
    });
    const polishSnippet = `<blockquote class="twitter-tweet" data-lang="pl"><p>Zażółć gęślą jaźń — ąćęłńóśźż</p>&mdash; Łukasz Żółć (@lukasz_zolc) <a href="https://x.com/lukasz_zolc/status/9876543210">19 grudnia 2026</a></blockquote>`;
    const embed = parseXEmbedFallback(polishSnippet)!;

    render(<XPostEmbedCard embed={embed} />);
    // Not intersecting yet -> still offline card, no iframe mounted.
    expect(screen.getByTestId('x-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.getByTestId('x-embed-card')).toHaveTextContent('Zażółć gęślą jaźń — ąćęłńóśźż');
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();

    // Enters viewport -> mounts sandboxed iframe with dnt=true and loading="lazy".
    io.triggerAll(true);
    expect(screen.getByTestId('x-embed-card')).toHaveAttribute('data-live', 'true');
    const iframe = screen.getByTestId('x-embed-iframe') as HTMLIFrameElement;
    expect(iframe.src).toContain('https://platform.twitter.com/embed/Tweet.html');
    expect(iframe.src).toContain('dnt=true');
    expect(iframe.getAttribute('loading')).toBe('lazy');
    expect(iframe.getAttribute('sandbox')).toBe(
      'allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox',
    );
    expect(iframe.getAttribute('referrerpolicy')).toBe('no-referrer');

    // Per-card collapse back to Offline card overrides auto-load cleanly.
    const toggleBtn = screen.getByTestId('x-embed-toggle-widget');
    fireEvent.click(toggleBtn);
    expect(screen.getByTestId('x-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();
    expect(screen.getByTestId('x-embed-card')).toHaveTextContent('Zażółć gęślą jaźń — ąćęłńóśźż');

    // Re-mounting fresh card with setting on auto-loads, then turning setting off unmounts immediately.
    cleanup();
    render(<XPostEmbedCard embed={embed} />);
    io.triggerAll(true);
    expect(screen.getByTestId('x-embed-iframe')).toBeInTheDocument();

    act(() => {
      useAppStore.setState({
        settings: mockAppSettings({ language: 'pl', autoLoadXEmbeds: false }),
      });
    });
    expect(screen.getByTestId('x-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();
  });

  it('never auto-loads while App Lock is active or inside a locked encrypted note', () => {
    const io = installMockIntersectionObserver();
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadXEmbeds: true }),
      lockStatus: { ...initialState.lockStatus, locked: true },
    });
    const embed = parseXEmbedFallback(OFFICIAL_SNIPPET)!;

    render(<XPostEmbedCard embed={embed} />);
    io.triggerAll(true);
    expect(screen.getByTestId('x-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();

    // Unlock App Lock while activePage is a locked encrypted .mdenc note.
    act(() => {
      useAppStore.setState({
        lockStatus: { ...initialState.lockStatus, locked: false },
        activeDestination: 'page',
        activePage: {
          id: 'Secret.mdenc',
          title: 'Secret',
          path: 'Secret.mdenc',
          encrypted: true,
          unlocked: false,
          blocks: [],
          tags: [],
          aliases: [],
          frontmatter: {},
          mode: 'outline',
          hash: 'h',
        } as never,
      });
    });
    io.triggerAll(true);
    expect(screen.getByTestId('x-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();

    // Unlocks when the encrypted note is unlocked -> auto-loads on intersection.
    act(() => {
      useAppStore.setState({
        activePage: {
          id: 'Secret.mdenc',
          title: 'Secret',
          path: 'Secret.mdenc',
          encrypted: true,
          unlocked: true,
          blocks: [],
          tags: [],
          aliases: [],
          frontmatter: {},
          mode: 'outline',
          hash: 'h',
        } as never,
      });
    });
    io.triggerAll(true);
    expect(screen.getByTestId('x-embed-iframe')).toBeInTheDocument();

    // Engaging App Lock immediately unmounts the iframe.
    act(() => {
      useAppStore.setState({
        lockStatus: { ...initialState.lockStatus, locked: true },
      });
    });
    expect(screen.getByTestId('x-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('x-embed-iframe')).toBeNull();
  });
});
