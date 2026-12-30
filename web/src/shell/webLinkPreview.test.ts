import { describe, expect, it } from 'vitest';
import { isPrivatePreviewHost, parseStandaloneWebBookmark } from './webLinkPreview';

describe('isPrivatePreviewHost', () => {
  it('blocks loopback, RFC1918, link-local, CGNAT, ULA, local DNS, and obfuscated IPs', () => {
    for (const host of [
      'localhost',
      'sub.localhost',
      '127.0.0.1',
      '127.255.255.254',
      '0.0.0.0',
      '10.0.0.1',
      '172.16.5.4',
      '192.168.1.10',
      '169.254.169.254',
      '100.64.0.1',
      '2130706433', // 127.0.0.1 integer form
      '0x7f000001', // 127.0.0.1 hex form
      '0177.0.0.1', // 127.0.0.1 octal form
      '[::1]',
      '::1',
      '[::]',
      '[fe80::1]',
      '[fc00::1]',
      '[fd12:3456::1]',
      '[::ffff:127.0.0.1]',
      '[::ffff:7f00:1]',
      'router',
      'printer.local',
      'service.internal',
      'nas.home.arpa',
      'box.fritz.box',
    ]) {
      expect(isPrivatePreviewHost(host), `expected ${host} to be private`).toBe(true);
    }
  });

  it('allows public hostnames and public IPs', () => {
    for (const host of [
      'example.com',
      'www.rust-lang.org',
      'pl.wikipedia.org',
      '93.184.216.34',
      '[2606:2800:220:1:248:1893:25c8:1946]',
    ]) {
      expect(isPrivatePreviewHost(host), `expected ${host} to be public`).toBe(false);
    }
  });
});

describe('parseStandaloneWebBookmark', () => {
  it('parses bare URLs, angle-bracket autolinks, and standalone markdown links', () => {
    const bare = parseStandaloneWebBookmark('https://example.org/artykul');
    expect(bare).toEqual({
      url: 'https://example.org/artykul',
      label: undefined,
      hostname: 'example.org',
      isPrivateHost: false,
    });

    const angle = parseStandaloneWebBookmark('<https://example.org/docs>');
    expect(angle?.url).toBe('https://example.org/docs');

    const md = parseStandaloneWebBookmark('[Artykuł — ąćęłńóśźż](https://example.org/pl "Tytuł")');
    expect(md).toEqual({
      url: 'https://example.org/pl',
      label: 'Artykuł — ąćęłńóśźż',
      hostname: 'example.org',
      isPrivateHost: false,
    });
  });

  it('marks standalone private-network URLs as isPrivateHost: true', () => {
    const local = parseStandaloneWebBookmark('http://127.0.0.1:8080/secret');
    expect(local).not.toBeNull();
    expect(local?.isPrivateHost).toBe(true);
    expect(local?.hostname).toBe('127.0.0.1');
  });

  it('excludes inline prose links, dedicated embed providers, direct media, credentials, and non-http schemes', () => {
    const excluded = [
      'Check out [Example](https://example.com) in prose',
      'https://example.com\nhttps://example.org',
      'https://x.com/janusz/status/1234567890',
      'https://twitter.com/janusz/status/1234567890',
      'https://youtu.be/dQw4w9WgXcQ',
      'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
      'https://vimeo.com/76979871',
      'https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC',
      'https://soundcloud.com/janusz-bit/track-1',
      'https://www.loom.com/share/0123456789abcdef0123456789abcdef',
      'https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l',
      'https://www.reddit.com/r/rust/comments/1abc2de/rust_2024/',
      'https://codepen.io/janusz/pen/AbCdEf12',
      'https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931/Brulion',
      'https://example.com/photo.png',
      'https://example.com/song.mp3',
      'https://example.com/clip.mp4',
      'https://example.com/file.pdf',
      'https://user:pass@example.com/private',
      'javascript:alert(1)',
      'data:text/html,<script>alert(1)</script>',
      'file:///etc/passwd',
    ];
    for (const input of excluded) {
      expect(parseStandaloneWebBookmark(input), `expected null for: ${input}`).toBeNull();
    }
  });
});
