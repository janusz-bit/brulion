import { describe, expect, it } from 'vitest';
import {
  buildMediaMarkdownSnippet,
  isMediaEmbedUrl,
  isSoundCloudApiEmbedUrl,
  parseLoomUrl,
  parseMediaEmbedFallback,
  parseSoundCloudUrl,
  parseSpotifyUrl,
  parseVimeoUrl,
} from './mediaEmbedFallback';

describe('mediaEmbedFallback', () => {
  it('parses Vimeo URLs with privacy hash and timestamp, forcing dnt=1 and never autoplay', () => {
    const basic = parseVimeoUrl('https://vimeo.com/76979871#t=1m30s');
    expect(basic).toEqual({
      provider: 'vimeo',
      itemId: '76979871',
      resourceKind: 'video',
      startSeconds: 90,
      canonicalUrl: 'https://vimeo.com/76979871#t=90s',
      embedUrl: 'https://player.vimeo.com/video/76979871?dnt=1#t=90s',
    });

    const unlisted = parseVimeoUrl('https://vimeo.com/12345678/abcdef1234?autoplay=1');
    expect(unlisted?.embedUrl).toBe('https://player.vimeo.com/video/12345678?h=abcdef1234&dnt=1');
    expect(unlisted?.embedUrl).not.toContain('autoplay=1');

    expect(parseVimeoUrl('https://user:pass@vimeo.com/76979871')).toBeNull();
    expect(parseVimeoUrl('https://vimeo.com:8443/76979871')).toBeNull();
    expect(parseVimeoUrl('https://evilvimeo.com/76979871')).toBeNull();
  });

  it('parses Spotify track/album/playlist/episode/show URLs including intl-xx and embed-podcast', () => {
    const track = parseSpotifyUrl('https://open.spotify.com/intl-pl/track/4uLU6hMCjMI75M1A2tKUQC?t=30');
    expect(track).toEqual({
      provider: 'spotify',
      itemId: '4uLU6hMCjMI75M1A2tKUQC',
      resourceKind: 'track',
      startSeconds: 30,
      canonicalUrl: 'https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?t=30',
      embedUrl: 'https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC?t=30',
    });

    const podcast = parseSpotifyUrl(
      'https://open.spotify.com/embed-podcast/episode/4uLU6hMCjMI75M1A2tKUQC',
    );
    expect(podcast?.resourceKind).toBe('episode');
    expect(
      parseSpotifyUrl('https://open.spotify.com/embed-podcast/track/4uLU6hMCjMI75M1A2tKUQC'),
    ).toBeNull();
    expect(parseSpotifyUrl('https://open.spotify.com/track/too-short')).toBeNull();
  });

  it('parses SoundCloud web and api player URLs, forcing auto_play=false', () => {
    const web = parseSoundCloudUrl('https://soundcloud.com/janusz-bit/sets/ulubione');
    expect(web?.provider).toBe('soundcloud');
    expect(web?.resourceKind).toBe('set');
    expect(web?.itemId).toBe('janusz-bit/sets/ulubione');
    expect(web?.embedUrl).toContain('auto_play=false');
    expect(isSoundCloudApiEmbedUrl(web!.canonicalUrl)).toBe(false);

    const api = parseSoundCloudUrl(
      'https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F987654&auto_play=true',
    );
    expect(api?.provider).toBe('soundcloud');
    expect(api?.itemId).toBe('tracks/987654');
    expect(api?.embedUrl).toContain('auto_play=false');
    expect(api?.embedUrl).not.toContain('auto_play=true');
    expect(isSoundCloudApiEmbedUrl(api!.canonicalUrl)).toBe(true);

    // Reject reserved routes & spoofed inner targets.
    expect(parseSoundCloudUrl('https://soundcloud.com/discover/sets')).toBeNull();
    expect(parseSoundCloudUrl('https://soundcloud.com/janusz-bit/likes')).toBeNull();
    expect(
      parseSoundCloudUrl('https://w.soundcloud.com/player/?url=https%3A%2F%2Fevil.example%2Ftrack'),
    ).toBeNull();
  });

  it('parses Loom share and embed URLs', () => {
    const loom = parseLoomUrl('https://www.loom.com/share/0123456789ABCDEF0123456789abcdef?t=1m5s');
    expect(loom).toEqual({
      provider: 'loom',
      itemId: '0123456789abcdef0123456789abcdef',
      resourceKind: 'video',
      startSeconds: 65,
      canonicalUrl: 'https://www.loom.com/share/0123456789abcdef0123456789abcdef?t=65',
      embedUrl: 'https://www.loom.com/embed/0123456789abcdef0123456789abcdef?t=65',
    });
    expect(parseLoomUrl('https://www.loom.com/share/not-hex')).toBeNull();
  });

  it('parses Markdown, wiki, macro (Vimeo/Loom only), and official iframe snippets', () => {
    const md = parseMediaEmbedFallback('![Wykład — ąćęłńóśźż](https://vimeo.com/76979871)', 0);
    expect(md?.sourceKind).toBe('markdownImage');
    expect(md?.caption).toBe('Wykład — ąćęłńóśźż');

    const wiki = parseMediaEmbedFallback(
      '![[https://open.spotify.com/album/4uLU6hMCjMI75M1A2tKUQC|Nowy album]]',
      1,
    );
    expect(wiki?.sourceKind).toBe('markdownImage');
    expect(wiki?.provider).toBe('spotify');
    expect(wiki?.caption).toBe('Nowy album');

    // Macro works for video providers only (Vimeo, Loom).
    expect(parseMediaEmbedFallback('{{video https://vimeo.com/76979871}}')?.sourceKind).toBe(
      'macro',
    );
    expect(
      parseMediaEmbedFallback('{{video https://www.loom.com/share/0123456789abcdef0123456789abcdef}}')
        ?.sourceKind,
    ).toBe('macro');
    expect(
      parseMediaEmbedFallback('{{video https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC}}'),
    ).toBeNull();
    expect(
      parseMediaEmbedFallback('{{video https://soundcloud.com/janusz-bit/track-1}}'),
    ).toBeNull();

    // Generic player titles are suppressed; duplicate src and trailing markup are rejected.
    const iframe = parseMediaEmbedFallback(
      '<iframe src="https://player.vimeo.com/video/76979871" title="Vimeo video player"></iframe>',
      2,
    );
    expect(iframe?.sourceKind).toBe('html');
    expect(iframe?.caption).toBeUndefined();

    expect(
      parseMediaEmbedFallback(
        '<iframe src="https://player.vimeo.com/video/76979871" src="https://evil.test"></iframe>',
      ),
    ).toBeNull();
    expect(
      parseMediaEmbedFallback(
        '<iframe src="https://player.vimeo.com/video/76979871"></iframe><script>alert(1)</script>',
      ),
    ).toBeNull();
  });

  it('builds clean Markdown snippets for /media slash picker and exposes isMediaEmbedUrl', () => {
    expect(isMediaEmbedUrl('https://vimeo.com/76979871')).toBe(true);
    expect(isMediaEmbedUrl('https://youtu.be/dQw4w9WgXcQ')).toBe(false);

    const built = buildMediaMarkdownSnippet(
      '<iframe src="https://player.vimeo.com/video/76979871" title="Prezentacja [v2]"></iframe>',
    );
    expect(built?.markdown).toBe('![Prezentacja \\[v2\\]](https://vimeo.com/76979871)');
  });
});
