import { describe, expect, it } from 'vitest';
import { extractArchivableStandaloneUrl } from './offlineArchiveTrigger';

describe('extractArchivableStandaloneUrl', () => {
  it('detects standalone public URLs and URL-form embeds', () => {
    expect(extractArchivableStandaloneUrl('https://x.com/user/status/123')).toBe(
      'https://x.com/user/status/123',
    );
    expect(extractArchivableStandaloneUrl('<https://example.org/artykul>')).toBe(
      'https://example.org/artykul',
    );
    expect(extractArchivableStandaloneUrl('![](https://x.com/user/status/456)')).toBe(
      'https://x.com/user/status/456',
    );
    expect(extractArchivableStandaloneUrl('![[https://youtu.be/dQw4w9WgXcQ|Film]]')).toBe(
      'https://youtu.be/dQw4w9WgXcQ',
    );
    expect(
      extractArchivableStandaloneUrl('{{video https://vimeo.com/123456789}}'),
    ).toBe('https://vimeo.com/123456789');
  });

  it('ignores blockquotes, private hosts, credentials, multiline text, and direct binaries', () => {
    expect(
      extractArchivableStandaloneUrl('<blockquote class="twitter-tweet"><p>Hi</p></blockquote>'),
    ).toBeNull();
    expect(extractArchivableStandaloneUrl('http://127.0.0.1:8080/secret')).toBeNull();
    expect(extractArchivableStandaloneUrl('http://localhost/admin')).toBeNull();
    expect(extractArchivableStandaloneUrl('http://192.168.1.5/page')).toBeNull();
    expect(extractArchivableStandaloneUrl('https://user:pass@example.org/post')).toBeNull();
    expect(extractArchivableStandaloneUrl('https://example.org/a\nhttps://example.org/b')).toBeNull();
    expect(extractArchivableStandaloneUrl('See https://example.org for details')).toBeNull();
    expect(extractArchivableStandaloneUrl('https://example.org/photo.jpg')).toBeNull();
    expect(extractArchivableStandaloneUrl('https://example.org/doc.pdf')).toBeNull();
  });
});
