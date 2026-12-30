import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RichMediaEmbedBlock } from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { journalDayRichSignature } from '@/views/journalRichBlocks';
import { MediaEmbedCard } from './MediaEmbedCard';

const VIMEO_EMBED: RichMediaEmbedBlock = {
  index: 0,
  startLine: 0,
  source: '![Wykład — ąćęłńóśźż](https://vimeo.com/76979871#t=1m30s)',
  sourceKind: 'markdownImage',
  provider: 'vimeo',
  itemId: '76979871',
  resourceKind: 'video',
  url: 'https://vimeo.com/76979871#t=90s',
  embedUrl: 'https://player.vimeo.com/video/76979871?dnt=1#t=90s',
  caption: 'Wykład — ąćęłńóśźż',
  startSeconds: 90,
};

const SPOTIFY_EMBED: RichMediaEmbedBlock = {
  index: 1,
  startLine: 2,
  source: '![[https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC|Ulubiony utwór]]',
  sourceKind: 'markdownImage',
  provider: 'spotify',
  itemId: '4uLU6hMCjMI75M1A2tKUQC',
  resourceKind: 'track',
  url: 'https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC',
  embedUrl: 'https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC',
  caption: 'Ulubiony utwór',
};

const SOUNDCLOUD_API_EMBED: RichMediaEmbedBlock = {
  index: 2,
  startLine: 4,
  source:
    '<iframe src="https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F987654"></iframe>',
  sourceKind: 'html',
  provider: 'soundcloud',
  itemId: 'tracks/987654',
  resourceKind: 'track',
  url: 'https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F987654&auto_play=false',
  embedUrl:
    'https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F987654&auto_play=false',
};

describe('MediaEmbedCard', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState({
      language: 'en',
      settings: mockAppSettings({ language: 'en', autoLoadMediaEmbeds: false }),
      lockStatus: {
        ...initialState.lockStatus,
        locked: false,
      },
      activeDestination: 'journal',
      activePage: null,
    });
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    useAppStore.setState(initialState, true);
  });

  it('renders offline-first with zero iframe by default and mounts sandboxed Vimeo iframe on click', () => {
    const onEditSource = vi.fn();
    render(<MediaEmbedCard embed={VIMEO_EMBED} onEditSource={onEditSource} />);

    const card = screen.getByTestId('media-embed-card');
    expect(card).toHaveAttribute('data-provider', 'vimeo');
    expect(card).toHaveAttribute('data-live', 'false');
    expect(screen.queryByTestId('media-embed-iframe')).toBeNull();
    expect(screen.getByTestId('media-embed-timestamp')).toHaveTextContent('1:30');
    expect(screen.getByTestId('media-embed-open-link')).toHaveAttribute(
      'href',
      'https://vimeo.com/76979871#t=90s',
    );

    fireEvent.click(screen.getByTestId('media-embed-edit-source'));
    expect(onEditSource).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByTestId('media-embed-toggle-player'));
    const iframe = screen.getByTestId('media-embed-iframe') as HTMLIFrameElement;
    expect(iframe.src).toBe('https://player.vimeo.com/video/76979871?dnt=1#t=90s');
    expect(iframe.src).not.toContain('autoplay=1');
    expect(iframe).toHaveAttribute('referrerpolicy', 'no-referrer');
    expect(iframe).toHaveAttribute('loading', 'lazy');
    expect(iframe).toHaveAttribute(
      'sandbox',
      'allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox',
    );

    // Collapsing back returns to offline card.
    fireEvent.click(screen.getByTestId('media-embed-toggle-player'));
    expect(screen.queryByTestId('media-embed-iframe')).toBeNull();
    expect(screen.getByTestId('media-embed-card')).toHaveAttribute('data-live', 'false');
  });

  it('uses minimal audio sandbox for Spotify and handles SoundCloud api.soundcloud.com URLs gracefully', () => {
    render(<MediaEmbedCard embed={SPOTIFY_EMBED} />);
    fireEvent.click(screen.getByTestId('media-embed-play-btn'));
    const spIframe = screen.getByTestId('media-embed-iframe') as HTMLIFrameElement;
    expect(spIframe.src).toBe('https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC');
    expect(spIframe).toHaveAttribute(
      'sandbox',
      'allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox',
    );
    expect(spIframe.getAttribute('allow')).toContain('encrypted-media');

    cleanup();
    render(<MediaEmbedCard embed={SOUNDCLOUD_API_EMBED} />);
    expect(screen.getByTestId('media-embed-card')).toHaveTextContent('api.soundcloud.com · tracks/987654');
    expect(screen.getByTestId('media-embed-open-link')).toHaveTextContent('Open player');
  });

  it('lazily auto-loads when enabled and visible, and collapses when auto-load is disabled', () => {
    let fireIntersect: ((entries: Array<{ isIntersecting: boolean }>) => void) | null = null;
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        constructor(cb: (entries: Array<{ isIntersecting: boolean }>) => void) {
          fireIntersect = cb;
        }
        observe() {}
        disconnect() {}
      },
    );

    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadMediaEmbeds: true }),
    });
    render(<MediaEmbedCard embed={VIMEO_EMBED} />);
    expect(screen.queryByTestId('media-embed-iframe')).toBeNull();

    act(() => {
      fireIntersect?.([{ isIntersecting: true }]);
    });
    expect(screen.getByTestId('media-embed-iframe')).toBeInTheDocument();

    // Disabling auto-load immediately unmounts the iframe.
    act(() => {
      useAppStore.setState({
        settings: mockAppSettings({ language: 'en', autoLoadMediaEmbeds: false }),
      });
    });
    expect(screen.queryByTestId('media-embed-iframe')).toBeNull();
  });

  it('refuses to auto-load while App Lock is active or inside a locked encrypted note', () => {
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        constructor(cb: (entries: Array<{ isIntersecting: boolean }>) => void) {
          cb([{ isIntersecting: true }]);
        }
        observe() {}
        disconnect() {}
      },
    );

    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadMediaEmbeds: true }),
      lockStatus: { ...initialState.lockStatus, locked: true },
    });
    render(<MediaEmbedCard embed={VIMEO_EMBED} />);
    expect(screen.queryByTestId('media-embed-iframe')).toBeNull();
    expect(screen.getByTestId('media-embed-card')).toHaveAttribute('data-live', 'false');

    cleanup();
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadMediaEmbeds: true }),
      lockStatus: { ...initialState.lockStatus, locked: false },
      activeDestination: 'page',
      activePage: {
        id: 'Secret.mdenc',
        title: 'Secret',
        content: '',
        blocks: [],
        encrypted: true,
        unlocked: false,
      } as never,
    });
    render(<MediaEmbedCard embed={VIMEO_EMBED} />);
    expect(screen.queryByTestId('media-embed-iframe')).toBeNull();
  });

  it('journal RICH_HINT recognizes Vimeo, Spotify, SoundCloud, and Loom Markdown embeds', () => {
    expect(
      journalDayRichSignature({ blocks: [{ text: '![](https://vimeo.com/76979871)' }] } as never),
    ).not.toBeNull();
    expect(
      journalDayRichSignature({
        blocks: [{ text: '![](https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC)' }],
      } as never),
    ).not.toBeNull();
    expect(
      journalDayRichSignature({
        blocks: [{ text: '![](https://soundcloud.com/janusz-bit/track-1)' }],
      } as never),
    ).not.toBeNull();
    expect(
      journalDayRichSignature({
        blocks: [{ text: '![](https://www.loom.com/share/0123456789abcdef0123456789abcdef)' }],
      } as never),
    ).not.toBeNull();
  });
});
