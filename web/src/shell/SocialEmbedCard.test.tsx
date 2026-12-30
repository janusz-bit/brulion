import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { RichSocialEmbedBlock } from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock/theme';
import { useAppStore } from '@/store/appStore';
import { parseSocialResizeHeight, SocialEmbedCard } from './SocialEmbedCard';

const BSKY_EMBED: RichSocialEmbedBlock = {
  index: 0,
  startLine: 1,
  source: '<blockquote class="bluesky-embed">…</blockquote>',
  sourceKind: 'html',
  provider: 'bluesky',
  itemId: 'jay.bsky.team/3l6oveex3ii2l',
  resourceKind: 'post',
  url: 'https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l',
  embedUrl: 'https://embed.bsky.app/embed/jay.bsky.team/app.bsky.feed.post/3l6oveex3ii2l',
  authorName: 'Jay',
  authorHandle: 'jay.bsky.team',
  dateLabel: 'October 17, 2024',
  lang: 'pl',
  dir: 'ltr',
  paragraphs: [
    [
      { kind: 'text', text: 'Cześć z Bluesky — ąćęłńóśźż ' },
      { kind: 'link', label: 'Brulion', href: 'https://brulion.app' },
      { kind: 'text', text: ' ' },
      { kind: 'link', label: 'evil', href: 'javascript:alert(1)' },
    ],
  ],
};

const CODEPEN_EMBED: RichSocialEmbedBlock = {
  index: 1,
  startLine: 5,
  source: '![Animacja CSS](https://codepen.io/janusz/pen/AbCdEf12)',
  sourceKind: 'markdownImage',
  provider: 'codepen',
  itemId: 'janusz/AbCdEf12',
  resourceKind: 'pen',
  authorHandle: 'janusz',
  url: 'https://codepen.io/janusz/pen/AbCdEf12',
  embedUrl: 'https://codepen.io/janusz/embed/AbCdEf12?default-tab=result',
  caption: 'Animacja CSS',
};

const initialState = useAppStore.getState();

class FakeIntersectionObserver {
  static instances: FakeIntersectionObserver[] = [];
  callback: IntersectionObserverCallback;
  observed: Element[] = [];
  disconnected = false;

  constructor(callback: IntersectionObserverCallback) {
    this.callback = callback;
    FakeIntersectionObserver.instances.push(this);
  }

  observe(el: Element) {
    this.observed.push(el);
  }

  unobserve() {}

  disconnect() {
    this.disconnected = true;
  }

  trigger(isIntersecting: boolean) {
    this.callback(
      this.observed.map((target) => ({ isIntersecting, target }) as IntersectionObserverEntry),
      this as unknown as IntersectionObserver,
    );
  }
}

describe('SocialEmbedCard', () => {
  beforeEach(() => {
    FakeIntersectionObserver.instances = [];
    vi.stubGlobal('IntersectionObserver', FakeIntersectionObserver);
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadSocialEmbeds: false }),
      language: 'en',
      lockStatus: { ...initialState.lockStatus, locked: false },
    });
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    useAppStore.setState(initialState, true);
  });

  it('renders offline blockquote content with zero iframe and strips unsafe links', () => {
    render(<SocialEmbedCard embed={BSKY_EMBED} />);
    const card = screen.getByTestId('social-embed-card');
    expect(card).toHaveAttribute('data-live', 'false');
    expect(card).toHaveAttribute('data-provider', 'bluesky');
    expect(screen.queryByTestId('social-embed-iframe')).toBeNull();
    expect(card.textContent).toContain('Cześć z Bluesky — ąćęłńóśźż');
    expect(screen.getByRole('link', { name: 'Brulion' })).toHaveAttribute(
      'href',
      'https://brulion.app',
    );
    expect(screen.queryByRole('link', { name: 'evil' })).toBeNull();
  });

  it('mounts a sandboxed EmbedFrame on click and collapses back offline', () => {
    render(<SocialEmbedCard embed={CODEPEN_EMBED} />);
    expect(screen.queryByTestId('social-embed-iframe')).toBeNull();

    fireEvent.click(screen.getByTestId('social-embed-load-btn'));
    const iframe = screen.getByTestId('social-embed-iframe');
    expect(iframe).toHaveAttribute(
      'src',
      'https://codepen.io/janusz/embed/AbCdEf12?default-tab=result',
    );
    expect(iframe).toHaveAttribute('referrerpolicy', 'no-referrer');
    expect(iframe).toHaveAttribute('loading', 'lazy');
    expect(iframe.getAttribute('sandbox')).not.toContain('allow-top-navigation');
    expect(screen.getByTestId('social-embed-card')).toHaveAttribute('data-live', 'true');

    fireEvent.click(screen.getByTestId('social-embed-toggle'));
    expect(screen.queryByTestId('social-embed-iframe')).toBeNull();
    expect(screen.getByTestId('social-embed-card')).toHaveAttribute('data-live', 'false');
  });

  it('enforces strict origin and source checks on postMessage resize events', () => {
    expect(parseSocialResizeHeight('bluesky', 'https://embed.bsky.app', { height: 512 })).toBe(512);
    expect(parseSocialResizeHeight('bluesky', 'https://evil.example', { height: 512 })).toBeNull();
    expect(
      parseSocialResizeHeight('reddit', 'https://embed.reddit.com', {
        type: 'resize.embed',
        data: 640,
      }),
    ).toBe(640);
    expect(
      parseSocialResizeHeight('reddit', 'https://embed.bsky.app', {
        type: 'resize.embed',
        data: 640,
      }),
    ).toBeNull();
    expect(parseSocialResizeHeight('bluesky', 'https://embed.bsky.app', { height: 99999 })).toBe(
      2400,
    );

    render(<SocialEmbedCard embed={BSKY_EMBED} />);
    fireEvent.click(screen.getByTestId('social-embed-toggle'));
    const iframe = screen.getByTestId('social-embed-iframe') as HTMLIFrameElement;

    // Wrong origin must be ignored.
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://evil.example',
          source: iframe.contentWindow,
          data: { height: 777 },
        }),
      );
    });
    expect(iframe.style.height).toBe('280px');

    // Wrong source must be ignored even with matching origin.
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          origin: 'https://embed.bsky.app',
          source: window,
          data: { height: 777 },
        }),
      );
    });
    expect(iframe.style.height).toBe('280px');
  });

  it('lazy auto-loads when enabled, blocks under App Lock, and unmounts when disabled', () => {
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoLoadSocialEmbeds: true }),
    });
    render(<SocialEmbedCard embed={CODEPEN_EMBED} />);
    expect(screen.queryByTestId('social-embed-iframe')).toBeNull();

    const observer = FakeIntersectionObserver.instances[0]!;
    act(() => observer.trigger(true));
    expect(screen.getByTestId('social-embed-iframe')).toBeInTheDocument();

    // Turning auto-load off immediately unmounts the iframe.
    act(() => {
      useAppStore.setState({
        settings: mockAppSettings({ language: 'en', autoLoadSocialEmbeds: false }),
      });
    });
    expect(screen.queryByTestId('social-embed-iframe')).toBeNull();

    // App Lock blocks lazy auto-loading completely.
    act(() => {
      useAppStore.setState({
        settings: mockAppSettings({ language: 'en', autoLoadSocialEmbeds: true }),
        lockStatus: { ...initialState.lockStatus, locked: true },
      });
    });
    expect(screen.queryByTestId('social-embed-iframe')).toBeNull();
  });
});
