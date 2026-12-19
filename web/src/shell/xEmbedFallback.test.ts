import { describe, expect, it } from 'vitest';
import {
  buildXWidgetIframeUrl,
  decodeHtmlEntities,
  extractAuthorMonogram,
  isXEmbedBlockquoteOpen,
  isXPostStatusUrl,
  isXWidgetsScriptLine,
  parseXEmbedFallback,
  parseXPostUrl,
} from './xEmbedFallback';

describe('xEmbedFallback — Rust↔TS parser parity & edge cases', () => {
  describe('parseXPostUrl / isXPostStatusUrl', () => {
    it('accepts official X/Twitter and mirror hosts and canonicalizes URLs', () => {
      const hosts = [
        'x.com',
        'www.x.com',
        'mobile.x.com',
        'twitter.com',
        'www.twitter.com',
        'mobile.twitter.com',
        'm.twitter.com',
        'fxtwitter.com',
        'vxtwitter.com',
        'fixupx.com',
      ];
      for (const host of hosts) {
        const parsed = parseXPostUrl(`https://${host}/janusz_pl/status/1234567890123456789?s=20#top`);
        expect(parsed, `host=${host}`).toEqual({
          statusId: '1234567890123456789',
          authorHandle: 'janusz_pl',
          canonicalUrl: 'https://x.com/janusz_pl/status/1234567890123456789',
        });
        expect(isXPostStatusUrl(`https://${host}/janusz_pl/statuses/42`)).toBe(true);
      }

      expect(parseXPostUrl('https://x.com/i/status/987654321')).toEqual({
        statusId: '987654321',
        canonicalUrl: 'https://x.com/i/status/987654321',
      });
      expect(parseXPostUrl('https://x.com/i/web/statuses/987654321/')).toEqual({
        statusId: '987654321',
        canonicalUrl: 'https://x.com/i/status/987654321',
      });
    });

    it('enforces max statusId length of 25 ASCII digits (matching xembed.rs)', () => {
      const id25 = '1234567890123456789012345';
      const id26 = '12345678901234567890123456';
      expect(id25).toHaveLength(25);
      expect(id26).toHaveLength(26);
      expect(parseXPostUrl(`https://x.com/user/status/${id25}`)?.statusId).toBe(id25);
      expect(parseXPostUrl(`https://x.com/user/status/${id26}`)).toBeNull();
      expect(parseXPostUrl('https://x.com/user/status/12345.png')).toBeNull();
    });

    it('whitelists subpaths after /status/<id> identically to xembed.rs', () => {
      for (const sub of ['photo', 'video', 'history', 'analytics', 'quotes', 'retweets', 'likes']) {
        expect(
          parseXPostUrl(`https://x.com/user/status/42/${sub}/1`)?.statusId,
          `subpath=${sub}`,
        ).toBe('42');
        expect(
          parseXPostUrl(`https://x.com/i/web/status/42/${sub.toUpperCase()}`)?.statusId,
          `subpath=${sub.toUpperCase()}`,
        ).toBe('42');
      }
      expect(parseXPostUrl('https://x.com/user/status/42/evil.png')).toBeNull();
      expect(parseXPostUrl('https://x.com/user/status/42/download')).toBeNull();
      expect(parseXPostUrl('https://x.com/i/status/42/unknown')).toBeNull();
    });

    it('rejects authority containing @ credentials or :port (matching xembed.rs)', () => {
      expect(parseXPostUrl('https://user@x.com/user/status/42')).toBeNull();
      expect(parseXPostUrl('https://user:pass@x.com/user/status/42')).toBeNull();
      expect(parseXPostUrl('https://@x.com/user/status/42')).toBeNull();
      expect(parseXPostUrl('https://x.com:443/user/status/42')).toBeNull();
      expect(parseXPostUrl('https://x.com:8443/user/status/42')).toBeNull();
      expect(parseXPostUrl('http://twitter.com:80/user/status/42')).toBeNull();
    });

    it('does not strip angle brackets on raw URLs (only Markdown link syntax does)', () => {
      expect(parseXPostUrl('<https://x.com/janusz/status/1234567890>')).toBeNull();
      const md = parseXEmbedFallback('![](<https://x.com/janusz/status/1234567890>)');
      expect(md?.statusId).toBe('1234567890');
      expect(md?.url).toBe('https://x.com/janusz/status/1234567890');
    });
  });

  describe('HTML entities (17 named + numeric + malformed)', () => {
    it('decodes all 17 named entities and valid numeric entities while preserving malformed ones', () => {
      const sample =
        '&amp;&lt;&gt;&quot;&apos;&nbsp;&mdash;&ndash;&hellip;&lsquo;&rsquo;&ldquo;&rdquo;&laquo;&raquo;&copy;&middot;';
      expect(decodeHtmlEntities(sample)).toBe('&<>"\'\u00a0—–…‘’“”«»©·');

      // Valid decimal & hex code points (including Polish diacritics & emoji)
      expect(decodeHtmlEntities('&#321;ukasz &#x17B;&#xF3;&#x142;&#x107; &#x1F680;')).toBe(
        'Łukasz Żółć 🚀',
      );

      // Invalid / dangerous numeric entities are left untouched (matching xembed.rs)
      expect(decodeHtmlEntities('&#0;')).toBe('&#0;');
      expect(decodeHtmlEntities('&#x0;')).toBe('&#x0;');
      expect(decodeHtmlEntities('&#xD800;')).toBe('&#xD800;');
      expect(decodeHtmlEntities('&#xDFFF;')).toBe('&#xDFFF;');
      expect(decodeHtmlEntities('&#55296;')).toBe('&#55296;');
      expect(decodeHtmlEntities('&#x110000;')).toBe('&#x110000;');
      expect(decodeHtmlEntities('&#999999999999;')).toBe('&#999999999999;');
      // Unknown entities stay literal
      expect(decodeHtmlEntities('&unknownEntity;')).toBe('&unknownEntity;');
    });
  });

  describe('Markdown & Obsidian embed syntax parity', () => {
    it('supports titles, angle-bracket destinations, escaped brackets, and Obsidian |size dimensions', () => {
      const withTitle = parseXEmbedFallback(
        '![Wpis o żółwiu|400](https://x.com/lukasz/status/123456 "Tytuł ąćęłńóśźż")',
      );
      expect(withTitle).not.toBeNull();
      expect(withTitle?.caption).toBe('Wpis o żółwiu');
      expect(withTitle?.statusId).toBe('123456');

      const withSingleTitle = parseXEmbedFallback(
        "![Opis|640x480](<https://fxtwitter.com/lukasz/status/123456> 'Tytuł')",
      );
      expect(withSingleTitle?.caption).toBe('Opis');
      expect(withSingleTitle?.url).toBe('https://x.com/lukasz/status/123456');

      const sizeOnly = parseXEmbedFallback('![400](https://vxtwitter.com/lukasz/status/123456)');
      expect(sizeOnly).not.toBeNull();
      expect(sizeOnly?.caption).toBeUndefined();

      const sizeMatrixOnly = parseXEmbedFallback(
        '![400×300](https://fixupx.com/lukasz/status/123456 (title))',
      );
      expect(sizeMatrixOnly).not.toBeNull();
      expect(sizeMatrixOnly?.caption).toBeUndefined();

      const wikiWithSize = parseXEmbedFallback(
        '![[https://x.com/lukasz/status/123456|Notatka żółć|500]]',
      );
      expect(wikiWithSize?.caption).toBe('Notatka żółć');

      const wikiSizeOnly = parseXEmbedFallback('![[https://x.com/lukasz/status/123456|500]]');
      expect(wikiSizeOnly?.caption).toBeUndefined();

      const escapedAlt = parseXEmbedFallback(
        '![Wpis \\[ICLR\\]](https://x.com/lukasz/status/123456)',
      );
      expect(escapedAlt?.caption).toBe('Wpis \\[ICLR\\]');

      // Garbage tail after URL must be rejected
      expect(
        parseXEmbedFallback('![alt](https://x.com/lukasz/status/123456 unquoted-junk)'),
      ).toBeNull();
      // Nested brackets in wiki embed rejected
      expect(
        parseXEmbedFallback('![[https://x.com/lukasz/status/123456|[[nested]]]]'),
      ).toBeNull();
    });
  });

  describe('Official HTML embed parity (blockquote + optional widgets.js)', () => {
    it('supports twitter-video, protocol-relative widgets.js, data-lang, data-cards, dir=rtl, and Polish diacritics', () => {
      const html = `<blockquote class="twitter-video" data-lang="pl" data-cards="hidden" data-conversation="none" data-theme="light"><p dir="rtl">Zażółć gęślą jaźń &laquo;ąćęłńóśźż&raquo; &middot; &copy; 2026</p>&mdash; Łukasz Żółć (@lukasz_zolc) <a href="https://vxtwitter.com/lukasz_zolc/status/777888999/video/1">19 grudnia 2026</a></blockquote>
<script async src="//platform.twitter.com/widgets.js" charset="utf-8"></script>`;

      expect(isXEmbedBlockquoteOpen('<blockquote class="twitter-video">')).toBe(true);
      expect(isXEmbedBlockquoteOpen('    <blockquote class="twitter-tweet">')).toBe(false);
      expect(isXWidgetsScriptLine('<script async src="//platform.twitter.com/widgets.js"></script>')).toBe(true);
      expect(isXWidgetsScriptLine('<script async src="//platform.x.com/widgets.js"></script>')).toBe(true);
      expect(isXWidgetsScriptLine('<script async src="https://platform.x.com/widgets.js?v=1"></script>')).toBe(false);

      const parsed = parseXEmbedFallback(html);
      expect(parsed).not.toBeNull();
      expect(parsed?.statusId).toBe('777888999');
      expect(parsed?.url).toBe('https://x.com/lukasz_zolc/status/777888999');
      expect(parsed?.authorName).toBe('Łukasz Żółć');
      expect(parsed?.authorHandle).toBe('lukasz_zolc');
      expect(parsed?.lang).toBe('pl');
      expect(parsed?.dir).toBe('rtl');
      expect(parsed?.hideCards).toBe(true);
      expect(parsed?.hideThread).toBe(true);
      expect(parsed?.themeHint).toBe('light');
      expect(parsed?.dateLabel).toBe('19 grudnia 2026');
      expect(parsed?.paragraphs).toEqual([
        [{ kind: 'text', text: 'Zażółć gęślą jaźń «ąćęłńóśźż» · © 2026' }],
      ]);
      expect(extractAuthorMonogram(parsed?.authorName, parsed?.authorHandle)).toBe('ŁŻ');
    });

    it('parses multiple <p> elements inside <blockquote> (matching xembed.rs)', () => {
      const html = `<blockquote class="twitter-tweet"><p lang="pl">Pierwszy akapit ąćęłńóśźż.</p><p>Drugi akapit z <a href="https://example.com/a">linkiem</a>.</p>&mdash; Łukasz Żółć (@lukasz) <a href="https://x.com/lukasz/status/555">19 gru 2026</a></blockquote>`;
      const parsed = parseXEmbedFallback(html);
      expect(parsed).not.toBeNull();
      expect(parsed?.paragraphs).toHaveLength(2);
      expect(parsed?.paragraphs?.[0]).toEqual([
        { kind: 'text', text: 'Pierwszy akapit ąćęłńóśźż.' },
      ]);
      expect(parsed?.paragraphs?.[1]).toEqual([
        { kind: 'text', text: 'Drugi akapit z ' },
        { kind: 'link', label: 'linkiem', href: 'https://example.com/a' },
        { kind: 'text', text: '.' },
      ]);
    });

    it('converts single newlines to break runs and preserves balanced )/] in Wikipedia autolinks', () => {
      const html = `<blockquote class="twitter-tweet"><p>Linia 1: https://en.wikipedia.org/wiki/Rust_(programming_language).
Linia 2 (https://example.com/path[1]).</p>&mdash; @jan_dev <a href="https://x.com/jan_dev/status/999">https://x.com/jan_dev/status/999</a></blockquote>`;
      const parsed = parseXEmbedFallback(html);
      expect(parsed).not.toBeNull();
      // Standalone @handle footer sets authorHandle without polluting authorName
      expect(parsed?.authorName).toBeUndefined();
      expect(parsed?.authorHandle).toBe('jan_dev');
      // Bare X URL as dateLabel is rejected (undefined)
      expect(parsed?.dateLabel).toBeUndefined();
      expect(parsed?.paragraphs).toEqual([
        [
          { kind: 'text', text: 'Linia 1: ' },
          {
            kind: 'link',
            label: 'https://en.wikipedia.org/wiki/Rust_(programming_language)',
            href: 'https://en.wikipedia.org/wiki/Rust_(programming_language)',
          },
          { kind: 'text', text: '.' },
          { kind: 'break' },
          { kind: 'text', text: 'Linia 2 (' },
          {
            kind: 'link',
            label: 'https://example.com/path[1]',
            href: 'https://example.com/path[1]',
          },
          { kind: 'text', text: ').' },
        ],
      ]);
    });

    it('rejects unclosed <blockquote> and preserves malformed entities safely inside text', () => {
      const unclosed = `<blockquote class="twitter-tweet"><p>Niedomknięty wpis ąćęłńóśźż</p><a href="https://x.com/a/status/123">Dec 1</a>`;
      expect(parseXEmbedFallback(unclosed)).toBeNull();

      const badEntities = `<blockquote class="twitter-tweet"><p>Błędne: &#xD800; &#x110000; &#0;</p>&mdash; Łukasz (@lukasz) <a href="https://x.com/lukasz/status/123">Dec 1</a></blockquote>`;
      const parsed = parseXEmbedFallback(badEntities);
      expect(parsed?.paragraphs).toEqual([
        [{ kind: 'text', text: 'Błędne: &#xD800; &#x110000; &#0;' }],
      ]);

      const iframeUrl = new URL(
        buildXWidgetIframeUrl(parsed!, { dark: false, language: 'pl', embedId: 'id-1' }),
      );
      expect(iframeUrl.searchParams.get('theme')).toBe('light');
      expect(iframeUrl.searchParams.get('lang')).toBe('pl');
    });
  });
});
