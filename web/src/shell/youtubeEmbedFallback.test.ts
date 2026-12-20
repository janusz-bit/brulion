import { describe, expect, it } from 'vitest';
import { buildXEmbedMarkdownSnippet } from './xEmbedFallback';
import {
  buildCanonicalYouTubeWatchUrl,
  buildYouTubeEmbedIframeUrl,
  buildYouTubeMarkdownSnippet,
  formatYouTubeTimestamp,
  isYouTubeUrl,
  parseYouTubeEmbedFallback,
  parseYouTubeTimestamp,
  parseYouTubeUrl,
} from './youtubeEmbedFallback';

describe('youtubeEmbedFallback parser and builders', () => {
  it('parses all supported YouTube URL formats and canonicalizes them', () => {
    expect(parseYouTubeUrl('https://www.youtube.com/watch?v=dQw4w9WgXcQ')).toEqual({
      videoId: 'dQw4w9WgXcQ',
      isShorts: false,
      canonicalUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
      embedUrl: 'https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0',
    });

    expect(parseYouTubeUrl('https://youtu.be/dQw4w9WgXcQ?t=1m23s')).toEqual({
      videoId: 'dQw4w9WgXcQ',
      startSeconds: 83,
      isShorts: false,
      canonicalUrl: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s',
      embedUrl: 'https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=83',
    });

    expect(
      parseYouTubeUrl('https://m.youtube.com/watch?v=AbCdEf_12-9&start=95&list=PL1234567890'),
    ).toEqual({
      videoId: 'AbCdEf_12-9',
      startSeconds: 95,
      playlistId: 'PL1234567890',
      isShorts: false,
      canonicalUrl: 'https://www.youtube.com/watch?v=AbCdEf_12-9&t=95s&list=PL1234567890',
      embedUrl: 'https://www.youtube-nocookie.com/embed/AbCdEf_12-9?rel=0&start=95&list=PL1234567890',
    });

    expect(parseYouTubeUrl('https://www.youtube.com/shorts/9bZkp7q19f0')).toEqual({
      videoId: '9bZkp7q19f0',
      isShorts: true,
      canonicalUrl: 'https://www.youtube.com/shorts/9bZkp7q19f0',
      embedUrl: 'https://www.youtube-nocookie.com/embed/9bZkp7q19f0?rel=0',
    });

    expect(parseYouTubeUrl('https://music.youtube.com/watch?v=dQw4w9WgXcQ#t=1:02:03')?.startSeconds).toBe(
      3723,
    );
    expect(parseYouTubeUrl('https://www.youtube.com/live/dQw4w9WgXcQ?time_continue=12')?.startSeconds).toBe(
      12,
    );
    expect(parseYouTubeUrl('http://youtube-nocookie.com/embed/dQw4w9WgXcQ?start=42')?.startSeconds).toBe(
      42,
    );
  });

  it('rejects non-YouTube hosts, invalid IDs, userinfo, custom ports, and unsafe schemes', () => {
    const invalid = [
      '',
      'javascript:alert(1)',
      'ftp://www.youtube.com/watch?v=dQw4w9WgXcQ',
      'https://evil-youtube.com/watch?v=dQw4w9WgXcQ',
      'https://youtube.com.evil.test/watch?v=dQw4w9WgXcQ',
      'https://user:pass@www.youtube.com/watch?v=dQw4w9WgXcQ',
      'https://www.youtube.com:8443/watch?v=dQw4w9WgXcQ',
      'https://youtu.be/abc',
      'https://youtu.be/dQw4w9WgXcQ123',
      'https://www.youtube.com/watch?v=dQw4w9WgXc$',
      'https://www.youtube.com/channel/UC1234567890',
      'https://x.com/janusz/status/1234567890',
    ];
    for (const url of invalid) {
      expect(isYouTubeUrl(url), url).toBe(false);
      expect(parseYouTubeUrl(url), url).toBeNull();
    }
  });

  it('parses and formats timestamps within bounds', () => {
    expect(parseYouTubeTimestamp('83')).toBe(83);
    expect(parseYouTubeTimestamp('83s')).toBe(83);
    expect(parseYouTubeTimestamp('1m23s')).toBe(83);
    expect(parseYouTubeTimestamp('1h2m3s')).toBe(3723);
    expect(parseYouTubeTimestamp('1:23')).toBe(83);
    expect(parseYouTubeTimestamp('1:02:03')).toBe(3723);
    expect(parseYouTubeTimestamp('0')).toBeUndefined();
    expect(parseYouTubeTimestamp('999999')).toBeUndefined();

    expect(formatYouTubeTimestamp(45)).toBe('0:45');
    expect(formatYouTubeTimestamp(83)).toBe('1:23');
    expect(formatYouTubeTimestamp(3723)).toBe('1:02:03');
  });

  it('parses Obsidian Markdown/wiki, Logseq {{video}}, and official <iframe> HTML embeds safely', () => {
    const md = parseYouTubeEmbedFallback(
      '![Wykład o żółwiach|640](https://youtu.be/dQw4w9WgXcQ?t=2m5s "Tytuł")',
    );
    expect(md?.sourceKind).toBe('markdownImage');
    expect(md?.videoId).toBe('dQw4w9WgXcQ');
    expect(md?.startSeconds).toBe(125);
    expect(md?.caption).toBe('Wykład o żółwiach');

    const wiki = parseYouTubeEmbedFallback(
      '![[https://www.youtube.com/shorts/9bZkp7q19f0|Krótki film]]',
    );
    expect(wiki?.sourceKind).toBe('markdownImage');
    expect(wiki?.isShorts).toBe(true);
    expect(wiki?.caption).toBe('Krótki film');

    const mac = parseYouTubeEmbedFallback(
      '{{video https://www.youtube.com/watch?v=AbCdEf_12-9&list=PL123}}',
    );
    expect(mac?.sourceKind).toBe('macro');
    expect(mac?.playlistId).toBe('PL123');

    const html = parseYouTubeEmbedFallback(
      '<iframe width="560" height="315" src="https://www.youtube.com/embed/dQw4w9WgXcQ?start=42" title="Zażółć &amp; Rust" allowfullscreen></iframe>',
    );
    expect(html?.sourceKind).toBe('html');
    expect(html?.videoId).toBe('dQw4w9WgXcQ');
    expect(html?.startSeconds).toBe(42);
    expect(html?.caption).toBe('Zażółć & Rust');

    // Reject unclosed, nested, trailing, and non-YouTube iframes
    expect(
      parseYouTubeEmbedFallback('<iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ">'),
    ).toBeNull();
    expect(
      parseYouTubeEmbedFallback(
        '<iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ"><script>alert(1)</script></iframe>',
      ),
    ).toBeNull();
    expect(
      parseYouTubeEmbedFallback(
        '<iframe src="https://www.youtube.com/embed/dQw4w9WgXcQ"></iframe><script>alert(1)</script>',
      ),
    ).toBeNull();
    expect(
      parseYouTubeEmbedFallback('<iframe src="https://evil.example/embed/dQw4w9WgXcQ"></iframe>'),
    ).toBeNull();
  });

  it('builds canonical watch and nocookie iframe URLs', () => {
    expect(buildCanonicalYouTubeWatchUrl('dQw4w9WgXcQ', 83, 'PL1', false)).toBe(
      'https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s&list=PL1',
    );
    expect(buildCanonicalYouTubeWatchUrl('9bZkp7q19f0', undefined, undefined, true)).toBe(
      'https://www.youtube.com/shorts/9bZkp7q19f0',
    );
    expect(
      buildYouTubeEmbedIframeUrl('dQw4w9WgXcQ', { startSeconds: 83, playlistId: 'PL1' }),
    ).toBe('https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=83&list=PL1');
  });

  it('builds clean Markdown snippets from YouTube URLs and official iframes without double-escaping brackets', () => {
    const fromUrl = buildYouTubeMarkdownSnippet(
      'https://youtu.be/dQw4w9WgXcQ?t=1m23s',
      'Część [1] — żółw',
    );
    expect(fromUrl?.caption).toBe('Część [1] — żółw');
    expect(fromUrl?.markdown).toBe(
      '![Część \\[1\\] — żółw](https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=83s)',
    );
    // Round-trip back through parser
    const reparsed = parseYouTubeEmbedFallback(fromUrl!.markdown);
    expect(reparsed?.videoId).toBe('dQw4w9WgXcQ');
    expect(reparsed?.startSeconds).toBe(83);

    const fromIframe = buildYouTubeMarkdownSnippet(
      '<iframe src="https://www.youtube.com/embed/9bZkp7q19f0?start=30" title="Prezentacja"></iframe>',
    );
    expect(fromIframe?.markdown).toBe(
      '![Prezentacja](https://www.youtube.com/watch?v=9bZkp7q19f0&t=30s)',
    );

    expect(buildYouTubeMarkdownSnippet('https://example.com/not-youtube')).toBeNull();
  });

  it('builds clean X embed Markdown/HTML snippets and strips companion widgets.js scripts', () => {
    const fromUrl = buildXEmbedMarkdownSnippet(
      'https://twitter.com/januszbit/status/1842180754984915022?s=20',
      'Wpis [1]',
    );
    expect(fromUrl?.markdown).toBe(
      '![Wpis \\[1\\]](https://x.com/januszbit/status/1842180754984915022)',
    );
    expect(fromUrl?.embed.authorHandle).toBe('januszbit');

    const official = `<blockquote class="twitter-tweet"><p lang="pl">Zażółć gęślą jaźń</p>&mdash; Janusz (@januszbit) <a href="https://x.com/januszbit/status/1842180754984915022">Dec 20, 2026</a></blockquote>\n<script async src="https://platform.twitter.com/widgets.js" charset="utf-8"></script>`;
    const fromHtml = buildXEmbedMarkdownSnippet(official);
    expect(fromHtml).not.toBeNull();
    expect(fromHtml!.embed.sourceKind).toBe('html');
    expect(fromHtml!.markdown).toContain('<blockquote class="twitter-tweet">');
    expect(fromHtml!.markdown).not.toContain('<script');

    expect(buildXEmbedMarkdownSnippet('https://example.com/nope')).toBeNull();
  });
});
