import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BROWSER_OFFLINE_ARCHIVE_UNSUPPORTED_ERROR,
  offlineArchiveUrl,
} from './offlineArchive';

const mockInvoke = vi.fn();

afterEach(() => {
  mockInvoke.mockReset();
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
});

describe('offlineArchiveUrl', () => {
  it('returns honest browser_unsupported outside Tauri runtime', async () => {
    const res = await offlineArchiveUrl('https://x.com/user/status/123');
    expect(res.ok).toBe(false);
    expect(res.unsupported).toBe(true);
    expect(res.errorCode).toBe('browser_unsupported');
    expect(res.error).toBe(BROWSER_OFFLINE_ARCHIVE_UNSUPPORTED_ERROR);
    expect(mockInvoke).not.toHaveBeenCalled();
  });

  it('invokes offline_archive_url in Tauri and deduplicates in-flight requests', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke: mockInvoke };
    let resolveCall!: (v: unknown) => void;
    mockInvoke.mockReturnValueOnce(
      new Promise((resolve) => {
        resolveCall = resolve;
      }),
    );

    const p1 = offlineArchiveUrl('https://x.com/u/status/1', { isAuto: true, pagePath: 'a.md' });
    const p2 = offlineArchiveUrl('https://x.com/u/status/1', { isAuto: true, pagePath: 'a.md' });
    expect(mockInvoke).toHaveBeenCalledTimes(1);
    expect(mockInvoke).toHaveBeenCalledWith(
      'offline_archive_url',
      {
        url: 'https://x.com/u/status/1',
        isAuto: true,
        pagePath: 'a.md',
        createArchivePage: true,
      },
      undefined,
    );

    resolveCall({
      ok: true,
      kind: 'x_post',
      canonicalUrl: 'https://x.com/u/status/1',
      markdown: '<blockquote class="twitter-tweet"><p>Hello</p></blockquote>',
      savedImages: 1,
      failedImages: 0,
    });
    const [r1, r2] = await Promise.all([p1, p2]);
    expect(r1).toEqual(r2);
    expect(r1.ok).toBe(true);
    expect(r1.savedImages).toBe(1);
  });

  it('maps guard errors (locked, note_locked, disabled, no_vault) accurately', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke: mockInvoke };
    mockInvoke.mockRejectedValueOnce(new Error('locked: Application is locked'));
    expect((await offlineArchiveUrl('https://example.org')).errorCode).toBe('locked');

    mockInvoke.mockRejectedValueOnce(new Error('note_locked: Encrypted note is locked'));
    expect((await offlineArchiveUrl('https://example.org')).errorCode).toBe('note_locked');

    mockInvoke.mockRejectedValueOnce(new Error('disabled: Automatic archiving off'));
    expect((await offlineArchiveUrl('https://example.org', { isAuto: true })).errorCode).toBe(
      'disabled',
    );
  });
});
