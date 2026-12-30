import { describe, expect, it } from 'vitest';
import {
  buildSocialMarkdownSnippet,
  isBlueskyEmbedBlockquoteOpen,
  isBlueskyEmbedScriptLine,
  isRedditEmbedBlockquoteOpen,
  isRedditEmbedScriptLine,
  parseSocialEmbedFallback,
  parseSocialEmbedUrl,
} from './socialEmbedFallback';

describe('socialEmbedFallback URL parsing and hostile-input rejection', () => {
  it('parses valid Bluesky, Reddit, CodePen, and Figma URLs into canonical embed URLs', () => {
    const bsky = parseSocialEmbedUrl(
      'https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l',
    );
    expect(bsky).toEqual({
      provider: 'bluesky',
      itemId: 'did:plc:z72i7hdynmk6r22z27h6tvur/3l6oveex3ii2l',
      resourceKind: 'post',
      canonicalUrl:
        'https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l',
      embedUrl:
        'https://embed.bsky.app/embed/did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l',
    });

    const bskyHandle = parseSocialEmbedUrl('https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l');
    expect(bskyHandle?.authorHandle).toBe('jay.bsky.team');

    const reddit = parseSocialEmbedUrl(
      'https://old.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/',
    );
    expect(reddit).toEqual({
      provider: 'reddit',
      itemId: 'rust/1abc2de',
      resourceKind: 'post',
      community: 'r/rust',
      canonicalUrl: 'https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/',
      embedUrl: 'https://embed.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/',
    });

    const redditComment = parseSocialEmbedUrl(
      'https://www.reddit.com/r/rust/comments/1abc2de/comment/k123456/',
    );
    expect(redditComment?.resourceKind).toBe('comment');
    expect(redditComment?.itemId).toBe('rust/1abc2de/k123456');

    const codepen = parseSocialEmbedUrl('https://codepen.io/janusz/embed/preview/AbCdEf12');
    expect(codepen).toEqual({
      provider: 'codepen',
      itemId: 'janusz/AbCdEf12',
      resourceKind: 'pen',
      authorHandle: 'janusz',
      canonicalUrl: 'https://codepen.io/janusz/pen/AbCdEf12',
      embedUrl: 'https://codepen.io/janusz/embed/AbCdEf12?default-tab=result',
    });

    const figmaLegacy = parseSocialEmbedUrl(
      'https://www.figma.com/embed?embed_host=share&url=https%3A%2F%2Fwww.figma.com%2Fdesign%2FLKQ4FJ4bTnCSjedbRpk931%2FBrulion%3Fnode-id%3D1-2',
    );
    expect(figmaLegacy).toEqual({
      provider: 'figma',
      itemId: 'design/LKQ4FJ4bTnCSjedbRpk931',
      resourceKind: 'design',
      canonicalUrl: 'https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?node-id=1-2',
      embedUrl:
        'https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?embed-host=share&node-id=1-2',
    });
  });

  it('rejects spoofed hosts, userinfo, ports, javascript/data schemes, and reserved routes', () => {
    const hostile = [
      'javascript:alert(1)',
      'data:text/html,<script>alert(1)</script>',
      'https://bsky.app.evil.example/profile/jay.bsky.team/post/3l6oveex3ii2l',
      'https://user@bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l',
      'https://bsky.app:443/profile/jay.bsky.team/post/3l6oveex3ii2l',
      'https://embed.figma.com:443/design/LKQ4FJ4bTnCSjedbRpk931',
      'https://www.figma.com/embed?embed_host=share&url=https%3A%2F%2Fevil.example%2Fdesign%2FLKQ4FJ4bTnCSjedbRpk931',
      'https://codepen.io/trending/pen/AbCdEf12',
      'https://reddit.com/r/rust/comments/1abc2de/../../admin',
      'https://reddit.com/r/rust\\@evil.com/comments/1abc2de/',
    ];
    for (const url of hostile) {
      expect(parseSocialEmbedUrl(url), url).toBeNull();
    }
  });

  it('parses Bluesky and Reddit blockquotes while stripping scripts and verifying rkey', () => {
    const bskyHtml = [
      '<blockquote class="bluesky-embed" data-bluesky-uri="at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l">',
      '<p lang="pl">Cześć — ąćęłńóśźż <a href="https://brulion.app">Brulion</a><script>alert(1)</script></p>',
      '&mdash; Bluesky (@bsky.app) <a href="https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l">October 17, 2024</a>',
      '</blockquote>',
      '<script async src="https://embed.bsky.app/static/embed.js"></script>',
    ].join('\n');

    expect(isBlueskyEmbedBlockquoteOpen(bskyHtml)).toBe(true);
    expect(
      isBlueskyEmbedScriptLine(
        '<script async src="https://embed.bsky.app/static/embed.js"></script>',
      ),
    ).toBe(true);
    expect(
      isBlueskyEmbedScriptLine('<script src="https://evil.example/embed.js"></script>'),
    ).toBe(false);

    const parsedBsky = parseSocialEmbedFallback(bskyHtml, 2);
    expect(parsedBsky?.index).toBe(2);
    expect(parsedBsky?.provider).toBe('bluesky');
    expect(parsedBsky?.authorName).toBe('Bluesky');
    expect(parsedBsky?.authorHandle).toBe('bsky.app');
    expect(parsedBsky?.dateLabel).toBe('October 17, 2024');
    expect(parsedBsky?.paragraphs).toEqual([
      [
        { kind: 'text', text: 'Cześć — ąćęłńóśźż ' },
        { kind: 'link', label: 'Brulion', href: 'https://brulion.app' },
      ],
    ]);

    // Spoofed anchor rkey mismatching data-bluesky-uri must be rejected.
    const mismatched = bskyHtml.replace(
      'https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l',
      'https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/DIFFERENTRKEY',
    );
    expect(parseSocialEmbedFallback(mismatched)).toBeNull();

    const redditHtml = [
      '<blockquote class="reddit-embed-bq">',
      '<a href="https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/">Rust 2024</a>',
      '<br>by <a href="https://www.reddit.com/user/janusz">u/janusz</a> in <a href="https://www.reddit.com/r/rust/">rust</a>',
      '</blockquote>',
      '<script async src="https://embed.reddit.com/widgets.js"></script>',
    ].join('\n');
    expect(isRedditEmbedBlockquoteOpen(redditHtml)).toBe(true);
    expect(
      isRedditEmbedScriptLine('<script async src="https://embed.reddit.com/widgets.js"></script>'),
    ).toBe(true);
    const parsedReddit = parseSocialEmbedFallback(redditHtml);
    expect(parsedReddit?.provider).toBe('reddit');
    expect(parsedReddit?.community).toBe('r/rust');
    expect(parsedReddit?.authorHandle).toBe('janusz');
    expect(parsedReddit?.title).toBe('Rust 2024');
  });

  it('rejects duplicate src attributes, nested iframe HTML, and builds canonical markdown', () => {
    expect(
      parseSocialEmbedFallback(
        '<iframe src="https://codepen.io/janusz/embed/AbCdEf12" src="https://evil.example"></iframe>',
      ),
    ).toBeNull();
    expect(
      parseSocialEmbedFallback(
        '<iframe src="https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931"><div>x</div></iframe>',
      ),
    ).toBeNull();

    const wiki = parseSocialEmbedFallback('![[https://codepen.io/janusz/pen/AbCdEf12|Animacja — ąćęłńóśźż]]');
    expect(wiki?.caption).toBe('Animacja — ąćęłńóśźż');
    expect(wiki?.sourceKind).toBe('markdownImage');

    const snippet = buildSocialMarkdownSnippet(
      'https://figma.com/design/LKQ4FJ4bTnCSjedbRpk931/UI?node-id=1-2',
      'Makieta [UI]',
    );
    expect(snippet?.markdown).toBe(
      '![Makieta  UI](https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?node-id=1-2)',
    );
  });
});
