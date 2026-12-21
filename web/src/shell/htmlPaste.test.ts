import { describe, expect, it, vi } from 'vitest';
import type { EditorPasteHtmlResult } from '@/rpc/protocol';
import {
  isPlainPasteKey,
  MAX_PASTE_HTML_BYTES,
  needsBlockPaste,
  PLAIN_PASTE_ARM_MS,
  PlainPasteArm,
  plainEdges,
  readHtmlPaste,
  requestHtmlPaste,
} from './htmlPaste';

/** A DataTransfer-like object jsdom can hand to `readHtmlPaste`. */
function transfer(data: Record<string, string>, files: File[] = []): DataTransfer {
  return {
    getData: (type: string) => data[type] ?? '',
    types: Object.keys(data),
    files: Object.assign(files, { item: (i: number) => files[i] ?? null }),
    items: files.map((file) => ({ kind: 'file', type: file.type, getAsFile: () => file })),
  } as unknown as DataTransfer;
}

function key(
  init: Partial<{ key: string; code: string; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }>,
) {
  return { key: 'v', code: 'KeyV', ctrlKey: false, metaKey: false, shiftKey: false, altKey: false, ...init };
}

describe('readHtmlPaste', () => {
  it('reads text/html with its plain text, line breaks made \\n', () => {
    expect(
      readHtmlPaste(
        transfer({ 'text/html': '<b>Zażółć</b> gęślą', 'text/plain': 'Zażółć\r\ngęślą\rjaźń' }),
      ),
    ).toEqual({ html: '<b>Zażółć</b> gęślą', text: 'Zażółć\ngęślą\njaźń' });
  });

  it('gives HTML without plain text an empty text', () => {
    expect(readHtmlPaste(transfer({ 'text/html': '<i>ą</i>' }))).toEqual({
      html: '<i>ą</i>',
      text: '',
    });
  });

  it('leaves plain-only, blank HTML and missing data to the plain paste', () => {
    expect(readHtmlPaste(transfer({ 'text/plain': 'żółw' }))).toBeNull();
    expect(readHtmlPaste(transfer({ 'text/html': '  \n ', 'text/plain': 'x' }))).toBeNull();
    expect(readHtmlPaste(null)).toBeNull();
    expect(readHtmlPaste(undefined)).toBeNull();
  });

  it('leaves a paste with an image file to the picture paste', () => {
    const png = new File(['png'], 'zdjęcie.png', { type: 'image/png' });
    expect(
      readHtmlPaste(transfer({ 'text/html': '<img src="https://example.pl/a.png">' }, [png])),
    ).toBeNull();
  });
});

describe('isPlainPasteKey', () => {
  it('is Ctrl+Shift+V, Cmd+Shift+V and Cmd+Option+Shift+V', () => {
    expect(isPlainPasteKey(key({ ctrlKey: true, shiftKey: true, key: 'V' }))).toBe(true);
    expect(isPlainPasteKey(key({ metaKey: true, shiftKey: true, key: 'v' }))).toBe(true);
    expect(isPlainPasteKey(key({ metaKey: true, altKey: true, shiftKey: true, key: '◊' }))).toBe(
      true,
    );
  });

  it('is not Ctrl+V, Shift+V, Ctrl+Alt+Shift+V (AltGr) or another letter', () => {
    expect(isPlainPasteKey(key({ ctrlKey: true }))).toBe(false);
    expect(isPlainPasteKey(key({ shiftKey: true, key: 'V' }))).toBe(false);
    expect(isPlainPasteKey(key({ ctrlKey: true, altKey: true, shiftKey: true }))).toBe(false);
    expect(isPlainPasteKey(key({ ctrlKey: true, shiftKey: true, key: 'B', code: 'KeyB' }))).toBe(
      false,
    );
  });

  it('follows the layout: Dvorak K on the V key is K, Cyrillic М on it is V', () => {
    expect(isPlainPasteKey(key({ ctrlKey: true, shiftKey: true, key: 'K', code: 'KeyV' }))).toBe(
      false,
    );
    expect(isPlainPasteKey(key({ ctrlKey: true, shiftKey: true, key: 'М', code: 'KeyV' }))).toBe(
      true,
    );
    // Dvorak's V sits on the physical KeyPeriod.
    expect(
      isPlainPasteKey(key({ ctrlKey: true, shiftKey: true, key: 'V', code: 'Period' })),
    ).toBe(true);
  });
});

describe('PlainPasteArm', () => {
  it('is taken once, and runs out on its own', () => {
    let now = 1_000;
    const arm = new PlainPasteArm(() => now);
    expect(arm.consume()).toBe(false);
    arm.arm();
    expect(arm.armed).toBe(true);
    expect(arm.consume()).toBe(true);
    expect(arm.consume()).toBe(false);

    arm.arm();
    now += PLAIN_PASTE_ARM_MS - 1;
    expect(arm.armed).toBe(true);
    now += 1;
    expect(arm.armed).toBe(false);
    expect(arm.consume()).toBe(false);
  });

  it('uses the clock by default', () => {
    vi.useFakeTimers();
    try {
      vi.setSystemTime(new Date('2026-12-21T09:00:00Z'));
      const arm = new PlainPasteArm();
      arm.arm();
      vi.setSystemTime(new Date('2026-12-21T09:00:01.500Z'));
      expect(arm.consume()).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('requestHtmlPaste', () => {
  const converted: EditorPasteHtmlResult = {
    outcome: 'converted',
    markdown: '- **ą**',
    droppedImages: 0,
  };

  it('gives the shell’s answer', async () => {
    const convert = vi.fn().mockResolvedValue(converted);
    await expect(requestHtmlPaste(convert, '<b>ą</b>', 'ą')).resolves.toEqual({
      kind: 'result',
      result: converted,
    });
    expect(convert).toHaveBeenCalledWith('<b>ą</b>', 'ą');
  });

  it('never asks about more than 4 MiB, and takes the shell’s tooLarge as such', async () => {
    const convert = vi.fn().mockResolvedValue(converted);
    const exact = 'a'.repeat(MAX_PASTE_HTML_BYTES);
    await expect(requestHtmlPaste(convert, exact, '')).resolves.toMatchObject({ kind: 'result' });
    await expect(requestHtmlPaste(convert, `${exact}a`, '')).resolves.toEqual({
      kind: 'tooLarge',
    });
    await expect(requestHtmlPaste(convert, '<b>a</b>', `${exact}a`)).resolves.toEqual({
      kind: 'tooLarge',
    });
    expect(convert).toHaveBeenCalledTimes(1);

    // Polish letters are two UTF-8 bytes: the shell may still find it too large.
    const tooLarge = vi
      .fn()
      .mockResolvedValue({ outcome: 'tooLarge', droppedImages: 0 } satisfies EditorPasteHtmlResult);
    await expect(requestHtmlPaste(tooLarge, 'ż'.repeat(3_000_000), '')).resolves.toEqual({
      kind: 'tooLarge',
    });
  });

  it('turns a failure into an answer', async () => {
    const error = new Error('Brak połączenia');
    await expect(
      requestHtmlPaste(vi.fn().mockRejectedValue(error), '<b>ą</b>', 'ą'),
    ).resolves.toEqual({ kind: 'failed', error });
  });
});

describe('needsBlockPaste', () => {
  it('is Markdown with lines or a block at its start', () => {
    expect(needsBlockPaste('- ą')).toBe(true);
    expect(needsBlockPaste('1. pierwszy')).toBe(true);
    expect(needsBlockPaste('## Nagłówek')).toBe(true);
    expect(needsBlockPaste('> cytat')).toBe(true);
    expect(needsBlockPaste('```rust')).toBe(true);
    expect(needsBlockPaste('| a | b |')).toBe(true);
    expect(needsBlockPaste('a\nb')).toBe(true);
  });

  it('is not inline Markdown or escaped block marks', () => {
    expect(needsBlockPaste('**Zażółć** [gęślą](https://example.pl) jaźń')).toBe(false);
    expect(needsBlockPaste('\\- nie lista')).toBe(false);
    expect(needsBlockPaste('2025\\. rok')).toBe(false);
    expect(needsBlockPaste('\\# nie nagłówek')).toBe(false);
  });
});

describe('plainEdges', () => {
  it('counts the spaces and tabs at the plain text’s edges, not its line breaks', () => {
    expect(plainEdges(' kliknij tutaj')).toEqual({ lead: 1, trail: 0 });
    expect(plainEdges('\t gęś  ')).toEqual({ lead: 2, trail: 2 });
    expect(plainEdges('\nżółw\n')).toEqual({ lead: 0, trail: 0 });
    expect(plainEdges('ąę')).toEqual({ lead: 0, trail: 0 });
  });

  it('gives blank text to the lead alone', () => {
    expect(plainEdges('   ')).toEqual({ lead: 3, trail: 0 });
    expect(plainEdges('')).toEqual({ lead: 0, trail: 0 });
  });
});
