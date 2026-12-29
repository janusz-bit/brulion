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
import { YouTubeEmbedCard } from './YouTubeEmbedCard';
import { parseYouTubeEmbedFallback } from './youtubeEmbedFallback';

describe('YouTubeEmbedCard offline-first rendering & opt-in nocookie player', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'pl' });
  });

  afterEach(() => {
    cleanup();
  });

  it('renders an offline card with zero iframe by default and mounts a sandboxed nocookie iframe on click', () => {
    const embed = parseYouTubeEmbedFallback(
      '![Wykład o Rust](https://youtu.be/dQw4w9WgXcQ?t=1m23s)',
    )!;
    const onEditSource = vi.fn();

    render(<YouTubeEmbedCard embed={embed} onEditSource={onEditSource} />);

    expect(screen.getByTestId('youtube-embed-card')).toBeInTheDocument();
    expect(screen.getAllByText('Wykład o Rust').length).toBeGreaterThanOrEqual(1);
    expect(screen.getByTestId('youtube-embed-timestamp')).toHaveTextContent('1:23');
    expect(document.querySelector('iframe')).toBeNull();

    const openLink = screen.getByTestId('youtube-embed-open-link');
    expect(openLink).toHaveAttribute(
      'href',
      'https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s',
    );
    expect(openLink).toHaveAttribute('target', '_blank');

    // Edit source button calls callback
    fireEvent.click(screen.getByTestId('youtube-embed-edit-source'));
    expect(onEditSource).toHaveBeenCalledTimes(1);

    // Clicking Play mounts the sandboxed privacy-enhanced iframe with strict-origin-when-cross-origin
    fireEvent.click(screen.getByTestId('youtube-embed-toggle-player'));
    const iframe = screen.getByTestId('youtube-embed-iframe') as HTMLIFrameElement;
    expect(iframe.tagName).toBe('IFRAME');
    expect(iframe.src).toBe(
      'https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=83',
    );
    expect(iframe.getAttribute('referrerpolicy')).toBe('strict-origin-when-cross-origin');
    expect(iframe.getAttribute('sandbox')).toContain('allow-scripts');
    expect(iframe.getAttribute('sandbox')).toContain('allow-same-origin');

    // Clicking toggle again returns to the offline card and unmounts the iframe
    fireEvent.click(screen.getByTestId('youtube-embed-toggle-player'));
    expect(document.querySelector('iframe')).toBeNull();
    expect(screen.getByTestId('youtube-embed-play-btn')).toBeInTheDocument();

    // Clicking the offline play stage also loads the player
    fireEvent.click(screen.getByTestId('youtube-embed-play-btn'));
    expect(screen.getByTestId('youtube-embed-iframe')).toBeInTheDocument();
  });

  it('shows Shorts badge and preserves /shorts/ canonical URL for YouTube Shorts embeds', () => {
    const embed = parseYouTubeEmbedFallback('![[https://www.youtube.com/shorts/9bZkp7q19f0]]')!;
    render(<YouTubeEmbedCard embed={embed} />);
    expect(screen.getByText('Shorts')).toBeInTheDocument();
    expect(screen.getByTestId('youtube-embed-open-link')).toHaveAttribute(
      'href',
      'https://www.youtube.com/shorts/9bZkp7q19f0',
    );
  });
});

describe('YouTube embed integration across InlineRichBlock, InlineMarkdown, RichPageBlocks, PageView, Journal, and mock transport', () => {
  afterEach(() => {
    cleanup();
  });

  it('detects standalone YouTube embeds in InlineRichBlock, prefers backend payload, and avoids duplicate footer cards', () => {
    const mdText = '![Demo](https://youtu.be/dQw4w9WgXcQ?t=42)';
    const iframeText =
      '<iframe src="https://www.youtube.com/embed/9bZkp7q19f0" title="Live demo"></iframe>';
    const macroText = '{{video https://www.youtube.com/watch?v=AbCdEf_12-9}}';

    const detectedMd = detectInlineRichBlock(mdText);
    expect(detectedMd?.kind).toBe('youtubeEmbed');
    expect(detectInlineRichBlock(iframeText)?.kind).toBe('youtubeEmbed');
    expect(detectInlineRichBlock(macroText)?.kind).toBe('youtubeEmbed');

    const richBlocks: PageRichBlocksResult = {
      pageId: 'p1',
      calcBlocks: [],
      inlineCalcs: [],
      tables: [],
      dataviews: [],
      diagrams: [],
      charts: [],
      transclusions: [],
      youtubeEmbeds: [parseYouTubeEmbedFallback(mdText, 0)!],
    };
    expect(hasRichBlocks(richBlocks, false)).toBe(true);

    const blocks: EditorBlock[] = [
      { id: 'b1', text: mdText, indent: 0, kind: 'paragraph' },
    ];
    const inlineKeys = collectInlineRichKeys(blocks, richBlocks);
    expect(inlineKeys.has('youtubeEmbed:0')).toBe(true);
    expect(hasRichBlocks(richBlocks, false, inlineKeys)).toBe(false);

    const detectedWithBackend = detectInlineRichBlock(mdText, richBlocks, 0)!;
    expect(detectedWithBackend.richKey).toBe('youtubeEmbed:0');

    render(
      <>
        <InlineRichBlock block={blocks[0]!} detected={detectedWithBackend} onEditSource={vi.fn()} />
        <RichPageBlocks richBlocks={richBlocks} excludeKeys={inlineKeys} />
      </>,
    );
    // Rendered once inline, excluded from footer RichPageBlocks
    expect(screen.getAllByTestId('youtube-embed-card')).toHaveLength(1);
  });

  it('renders inline YouTube Markdown, wiki, and {{video}} embeds in InlineMarkdown without broken img elements', () => {
    render(
      <div>
        <InlineMarkdown text="Zobacz ![Filmik](https://youtu.be/dQw4w9WgXcQ)" />
        <InlineMarkdown text="Oraz ![[https://www.youtube.com/shorts/9bZkp7q19f0|Krótki]]" />
        <InlineMarkdown text="Makro: {{video https://www.youtube.com/watch?v=AbCdEf_12-9}}" />
      </div>,
    );
    expect(screen.getAllByTestId('youtube-embed-card')).toHaveLength(3);
    expect(document.querySelectorAll('img')).toHaveLength(0);
  });

  it('preserves YouTube embeds in groupReadingBlocks and triggers journal rich hint', () => {
    const blocks: EditorBlock[] = [
      {
        id: 'b1',
        text: '![Wykład](https://youtu.be/dQw4w9WgXcQ?t=10)',
        indent: 0,
      },
      {
        id: 'b2',
        text: '<iframe src="https://www.youtube.com/embed/9bZkp7q19f0"></iframe>',
        indent: 0,
      },
    ];
    const grouped = groupReadingBlocks(blocks);
    expect(grouped).toHaveLength(2);
    expect(detectInlineRichBlock(grouped[0]!.text, null)?.kind).toBe('youtubeEmbed');
    expect(detectInlineRichBlock(grouped[1]!.text, null)?.kind).toBe('youtubeEmbed');

    expect(
      journalDayRichSignature({
        blocks: [{ id: 'j1', indent: 0, text: '![Wideo](https://youtu.be/dQw4w9WgXcQ)' }],
      }),
    ).not.toBeNull();
    expect(
      journalDayRichSignature({
        blocks: [{ id: 'j2', indent: 0, text: '{{video https://youtu.be/dQw4w9WgXcQ}}' }],
      }),
    ).not.toBeNull();
  });

  it('extracts youtubeEmbeds and excludes them from transclusions in mock transport', async () => {
    const transport = createMockTransport();
    const created = (await transport.call('page.create', {
      title: 'Filmy YouTube Test',
    })) as { id: string };
    await transport.call('page.write', {
      pageId: created.id,
      content: [
        '# Filmy YouTube Test',
        '![Wykład](https://youtu.be/dQw4w9WgXcQ?t=1m23s)',
        '![[https://www.youtube.com/shorts/9bZkp7q19f0|Short]]',
        '{{video https://www.youtube.com/watch?v=AbCdEf_12-9}}',
      ].join('\n\n'),
    });

    const rb = (await transport.call('page.richBlocks', {
      pageId: created.id,
    })) as PageRichBlocksResult;

    expect(rb.transclusions).toHaveLength(0);
    expect(rb.youtubeEmbeds).toHaveLength(3);
    expect(rb.youtubeEmbeds?.[0]?.videoId).toBe('dQw4w9WgXcQ');
    expect(rb.youtubeEmbeds?.[0]?.startSeconds).toBe(83);
    expect(rb.youtubeEmbeds?.[1]?.isShorts).toBe(true);
    expect(rb.youtubeEmbeds?.[2]?.sourceKind).toBe('macro');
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

describe('YouTubeEmbedCard — opt-in lazy auto-load', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState({
      language: 'pl',
      settings: mockAppSettings({ language: 'pl', autoLoadYouTubeEmbeds: false }),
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

  it('keeps zero iframe when autoLoadYouTubeEmbeds is off even if intersecting', () => {
    const io = installMockIntersectionObserver();
    const embed = parseYouTubeEmbedFallback('![Wykład — ąćęłńóśźż](https://youtu.be/dQw4w9WgXcQ)')!;

    render(<YouTubeEmbedCard embed={embed} />);
    io.triggerAll(true);

    expect(screen.getByTestId('youtube-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('youtube-embed-iframe')).toBeNull();
  });

  it('lazily mounts sandboxed youtube-nocookie iframe without autoplay=1, allows per-card offline override, and unmounts when turned off', () => {
    const io = installMockIntersectionObserver();
    useAppStore.setState({
      settings: mockAppSettings({ language: 'pl', autoLoadYouTubeEmbeds: true }),
    });
    const embed = parseYouTubeEmbedFallback(
      '![Wykład o bezpieczeństwie — ąćęłńóśźż](https://youtu.be/dQw4w9WgXcQ?t=1m23s)',
    )!;

    render(<YouTubeEmbedCard embed={embed} />);
    // Not intersecting yet -> offline card with intact Polish caption and zero iframe.
    expect(screen.getByTestId('youtube-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.getAllByText('Wykład o bezpieczeństwie — ąćęłńóśźż').length).toBeGreaterThanOrEqual(1);
    expect(screen.queryByTestId('youtube-embed-iframe')).toBeNull();

    // Enters viewport -> mounts privacy-enhanced nocookie iframe with NO autoplay=1.
    io.triggerAll(true);
    expect(screen.getByTestId('youtube-embed-card')).toHaveAttribute('data-live', 'true');
    const iframe = screen.getByTestId('youtube-embed-iframe') as HTMLIFrameElement;
    expect(iframe.src).toBe('https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=83');
    expect(iframe.src).not.toContain('autoplay=1');
    expect(iframe.getAttribute('loading')).toBe('lazy');
    expect(iframe.getAttribute('referrerpolicy')).toBe('strict-origin-when-cross-origin');
    expect(iframe.getAttribute('sandbox')).toContain('allow-scripts');
    expect(iframe.getAttribute('sandbox')).toContain('allow-same-origin');

    // Per-card collapse back to Offline card overrides auto-load cleanly.
    fireEvent.click(screen.getByTestId('youtube-embed-toggle-player'));
    expect(screen.getByTestId('youtube-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('youtube-embed-iframe')).toBeNull();

    // Fresh card auto-loads, then turning setting off immediately unmounts the iframe.
    cleanup();
    render(<YouTubeEmbedCard embed={embed} />);
    io.triggerAll(true);
    expect(screen.getByTestId('youtube-embed-iframe')).toBeInTheDocument();

    act(() => {
      useAppStore.setState({
        settings: mockAppSettings({ language: 'pl', autoLoadYouTubeEmbeds: false }),
      });
    });
    expect(screen.getByTestId('youtube-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('youtube-embed-iframe')).toBeNull();
  });

  it('never auto-loads while App Lock is active or inside a locked encrypted note', () => {
    const io = installMockIntersectionObserver();
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadYouTubeEmbeds: true }),
      lockStatus: { ...initialState.lockStatus, locked: true },
    });
    const embed = parseYouTubeEmbedFallback('![Demo](https://youtu.be/dQw4w9WgXcQ)')!;

    render(<YouTubeEmbedCard embed={embed} />);
    io.triggerAll(true);
    expect(screen.getByTestId('youtube-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('youtube-embed-iframe')).toBeNull();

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
    expect(screen.getByTestId('youtube-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('youtube-embed-iframe')).toBeNull();

    // Unlocking encrypted note lets it auto-load on intersection.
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
    expect(screen.getByTestId('youtube-embed-iframe')).toBeInTheDocument();

    // Re-engaging App Lock immediately unmounts the iframe.
    act(() => {
      useAppStore.setState({
        lockStatus: { ...initialState.lockStatus, locked: true },
      });
    });
    expect(screen.getByTestId('youtube-embed-card')).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('youtube-embed-iframe')).toBeNull();
  });
});
