import '@testing-library/jest-dom/vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type {
  RichMediaEmbedBlock,
  RichSocialEmbedBlock,
  RichXEmbedBlock,
  RichYouTubeEmbedBlock,
} from '@/rpc';
import { MediaEmbedCard } from './MediaEmbedCard';
import { SocialEmbedCard } from './SocialEmbedCard';
import { XPostEmbedCard } from './XPostEmbedCard';
import { YouTubeEmbedCard } from './YouTubeEmbedCard';

afterEach(() => {
  cleanup();
});

const baseXEmbed: RichXEmbedBlock = {
  index: 0,
  startLine: 0,
  source: '![](https://x.com/rustlang/status/1234567890)',
  sourceKind: 'markdownImage',
  statusId: '1234567890',
  url: 'https://x.com/rustlang/status/1234567890',
  authorHandle: 'rustlang',
};

const baseSocialEmbed: RichSocialEmbedBlock = {
  index: 0,
  startLine: 0,
  source: '![](https://bsky.app/profile/rust-lang.org/post/3abc123)',
  sourceKind: 'markdownImage',
  provider: 'bluesky',
  resourceKind: 'post',
  itemId: '3abc123',
  url: 'https://bsky.app/profile/rust-lang.org/post/3abc123',
  embedUrl: 'https://embed.bsky.app/embed/did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3abc123',
  authorHandle: 'rust-lang.org',
};

const baseYouTubeEmbed: RichYouTubeEmbedBlock = {
  index: 0,
  startLine: 0,
  source: '![](https://www.youtube.com/watch?v=dQw4w9WgXcQ)',
  sourceKind: 'markdownImage',
  videoId: 'dQw4w9WgXcQ',
  url: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
  embedUrl: 'https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0',
};

const baseMediaEmbed: RichMediaEmbedBlock = {
  index: 0,
  startLine: 0,
  source: '![](https://vimeo.com/123456789)',
  sourceKind: 'markdownImage',
  provider: 'vimeo',
  resourceKind: 'video',
  itemId: '123456789',
  url: 'https://vimeo.com/123456789',
  embedUrl: 'https://player.vimeo.com/video/123456789?dnt=1',
};

describe('Offline archive buttons on embed cards', () => {
  it('renders Save offline on URL-form XPostEmbedCard and hides it on html blockquote form', () => {
    const onSaveOffline = vi.fn();
    render(<XPostEmbedCard embed={baseXEmbed} onSaveOffline={onSaveOffline} />);
    fireEvent.click(screen.getByTestId('x-embed-save-offline'));
    expect(onSaveOffline).toHaveBeenCalledTimes(1);

    cleanup();
    render(
      <XPostEmbedCard
        embed={{ ...baseXEmbed, sourceKind: 'html' }}
        onSaveOffline={onSaveOffline}
      />,
    );
    expect(screen.queryByTestId('x-embed-save-offline')).not.toBeInTheDocument();
  });

  it('shows disabled loading state on XPostEmbedCard while savingOffline is true', () => {
    render(
      <XPostEmbedCard embed={baseXEmbed} onSaveOffline={vi.fn()} savingOffline />,
    );
    const btn = screen.getByTestId('x-embed-save-offline');
    expect(btn).toBeDisabled();
  });

  it('renders Save offline on URL-form SocialEmbedCard and hides it on html blockquote form', () => {
    const onSaveOffline = vi.fn();
    render(<SocialEmbedCard embed={baseSocialEmbed} onSaveOffline={onSaveOffline} />);
    fireEvent.click(screen.getByTestId('social-embed-save-offline'));
    expect(onSaveOffline).toHaveBeenCalledTimes(1);

    cleanup();
    render(
      <SocialEmbedCard
        embed={{ ...baseSocialEmbed, sourceKind: 'html' }}
        onSaveOffline={onSaveOffline}
      />,
    );
    expect(screen.queryByTestId('social-embed-save-offline')).not.toBeInTheDocument();
  });

  it('renders Save offline on YouTubeEmbedCard and invokes callback', () => {
    const onSaveOffline = vi.fn();
    render(<YouTubeEmbedCard embed={baseYouTubeEmbed} onSaveOffline={onSaveOffline} />);
    fireEvent.click(screen.getByTestId('youtube-embed-save-offline'));
    expect(onSaveOffline).toHaveBeenCalledTimes(1);
  });

  it('renders Save offline on MediaEmbedCard and invokes callback', () => {
    const onSaveOffline = vi.fn();
    render(<MediaEmbedCard embed={baseMediaEmbed} onSaveOffline={onSaveOffline} />);
    fireEvent.click(screen.getByTestId('media-embed-save-offline'));
    expect(onSaveOffline).toHaveBeenCalledTimes(1);
  });
});
