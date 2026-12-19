import { fireEvent, render, renderHook, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as rpc from '@/rpc';
import type { PtyLinkDto, PtyRowDto, PtySpanDto } from '@/rpc';
import {
  computeTerminalGrid,
  openSafeTerminalUrl,
  renderTerminalRowContent,
  spanStyleAndClass,
  useTerminalInputQueue,
} from './terminalShared';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe('terminalShared', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  describe('useTerminalInputQueue', () => {
    it('serializes keystrokes per session in strict press order including Polish UTF-8 and async payloads', async () => {
      const written: Array<{ sid: string; data: string }> = [];
      const gate1 = deferred<void>();
      const gate2 = deferred<void>();

      const writer = vi.fn(async (sid: string, payload: { data?: string }) => {
        if (payload.data === 'ż') {
          await gate1.promise;
        } else if (payload.data === 'ó') {
          await gate2.promise;
        }
        written.push({ sid, data: payload.data ?? '' });
      });

      const { result } = renderHook(() => useTerminalInputQueue(writer));

      const pasteDeferred = deferred<{ data: string } | null>();
      const p1 = result.current.send('s1', { data: 'ż' });
      const p2 = result.current.send('s1', pasteDeferred.promise);
      const p3 = result.current.send('s1', { data: 'ó' });
      const pOther = result.current.send('s2', { data: 'ł' });

      // Independent session `s2` completes immediately while `s1` is blocked on `gate1`.
      await pOther;
      expect(written).toEqual([{ sid: 's2', data: 'ł' }]);

      gate1.resolve();
      pasteDeferred.resolve({ data: 'ąćę' });
      gate2.resolve();
      await Promise.all([p1, p2, p3]);

      expect(written).toEqual([
        { sid: 's2', data: 'ł' },
        { sid: 's1', data: 'ż' },
        { sid: 's1', data: 'ąćę' },
        { sid: 's1', data: 'ó' },
      ]);
    });

    it('drops queued inputs when session is dropped and recovers from null or rejected payloads', async () => {
      const written: string[] = [];
      const gate = deferred<void>();
      const firstEntered = deferred<void>();
      const writer = vi.fn(async (_sid: string, payload: { data?: string }) => {
        if (payload.data === 'first') {
          firstEntered.resolve();
          await gate.promise;
        }
        written.push(payload.data ?? '');
      });

      const { result } = renderHook(() => useTerminalInputQueue(writer));

      // Null and rejected payload promises do not break subsequent queued writes.
      await result.current.send('s-err', Promise.resolve(null));
      await expect(
        result.current.send('s-err', Promise.reject(new Error('clipboard unavailable'))),
      ).rejects.toThrow('clipboard unavailable');
      await result.current.send('s-err', { data: 'po-błędzie' });
      expect(written).toEqual(['po-błędzie']);

      // Dropping a session mid-flight lets the in-flight write finish while dropping queued items.
      const pFirst = result.current.send('s-drop', { data: 'first' });
      const pSecond = result.current.send('s-drop', { data: 'second-dropped' });
      await firstEntered.promise;
      result.current.drop('s-drop');
      gate.resolve();
      await Promise.all([pFirst, pSecond]);
      expect(written).toEqual(['po-błędzie', 'first']);
    });
  });

  describe('spanStyleAndClass', () => {
    it('maps named ANSI colors, 256-color palette/grayscale, rgb truecolor, and style flags', () => {
      const named = spanStyleAndClass({
        text: 'żółć',
        fg: 'bright_cyan',
        bg: 'bright_red',
        bold: true,
        dim: true,
        italic: true,
        underline: true,
        strike: true,
        inverse: true,
      } as PtySpanDto);
      expect(named.className).toBe(
        'cide-ansi-fg-14 cide-ansi-bg-1 cide-ansi-b cide-ansi-d cide-ansi-i cide-ansi-u cide-ansi-s cide-ansi-inv',
      );

      // Direct ANSI 0..15
      expect(spanStyleAndClass({ text: 'a', fg: 'ansi-12' } as PtySpanDto).className).toBe(
        'cide-ansi-fg-12',
      );
      // 6x6x6 cube (bright red = 196 -> index 9 or 1)
      expect(spanStyleAndClass({ text: 'a', fg: 'ansi-196' } as PtySpanDto).className).toMatch(
        /^cide-ansi-fg-\d+$/,
      );
      // Grayscale ramp 232..255 (255 -> shade 238, nearest ANSI16 ref is index 7 [229,229,229])
      expect(spanStyleAndClass({ text: 'a', fg: 'ansi-255' } as PtySpanDto).className).toBe(
        'cide-ansi-fg-7',
      );
      // RGB truecolor pure green -> nearest ANSI green
      expect(spanStyleAndClass({ text: 'a', fg: 'rgb:255,255,255' } as PtySpanDto).className).toBe(
        'cide-ansi-fg-15',
      );

      // Malformed / out-of-range colors are ignored cleanly.
      expect(
        spanStyleAndClass({ text: 'x', fg: 'ansi-999', bg: 'rgb:300,0,0' } as PtySpanDto)
          .className,
      ).toBe('');
      expect(
        spanStyleAndClass({ text: 'x', fg: 'bogus', bg: 'not-a-color' } as PtySpanDto).className,
      ).toBe('');
    });
  });

  describe('renderTerminalRowContent', () => {
    it('renders empty rows as NBSP and highlights cursor across Polish UTF-8 plain text', () => {
      const emptyRow = { text: '' } as PtyRowDto;
      const { container: emptyC } = render(
        <div>{renderTerminalRowContent(emptyRow, vi.fn(), 'hint')}</div>,
      );
      expect(emptyC.textContent).toBe('\u00A0');

      const polishRow = { text: 'Żółć 🙂' } as PtyRowDto;
      const { container } = render(
        <div>{renderTerminalRowContent(polishRow, vi.fn(), 'hint', 2)}</div>,
      );
      const cursor = container.querySelector('.cide-term__cursor');
      expect(cursor?.textContent).toBe('ł');
      expect(container.textContent).toBe('Żółć 🙂');
    });

    it('renders styled spans and splits active span cleanly at cursorCol (and pads past end)', () => {
      const row = {
        text: 'ąćęłń',
        spans: [
          { text: 'ąć', fg: 'red', bold: true },
          { text: 'ęłń', fg: 'green' },
        ],
      } as PtyRowDto;

      const { container } = render(
        <div>{renderTerminalRowContent(row, vi.fn(), 'hint', 3)}</div>,
      );
      const cursor = container.querySelector('.cide-term__cursor');
      expect(cursor?.textContent).toBe('ł');
      expect(cursor).toHaveClass('cide-ansi-fg-2', 'cide-term__cursor');

      // Cursor past last span pads spaces and appends cursor cell.
      const { container: pastEnd } = render(
        <div>{renderTerminalRowContent(row, vi.fn(), 'hint', 8)}</div>,
      );
      const endCursor = pastEnd.querySelector('.cide-term__cursor');
      expect(endCursor?.textContent).toBe('\u00A0');
    });

    it('renders file and url links, enforcing Ctrl/Meta for URLs and allowFileLinks gating', () => {
      const onOpenLink = vi.fn();
      const fileLink: PtyLinkDto = {
        kind: 'file',
        text: 'src/żółć.rs',
        target: 'src/żółć.rs',
        startCol: 0,
        endCol: 11,
      };
      const urlLink: PtyLinkDto = {
        kind: 'url',
        text: 'https://example.com',
        target: 'https://example.com',
        startCol: 12,
        endCol: 31,
      };
      const row: PtyRowDto = {
        text: 'src/żółć.rs https://example.com',
        links: [fileLink, urlLink],
      } as PtyRowDto;

      const { rerender } = render(
        <div>{renderTerminalRowContent(row, onOpenLink, 'Ctrl+Klik', null, true)}</div>,
      );
      const links = screen.getAllByRole('link');
      expect(links).toHaveLength(2);

      // File link opens on plain click.
      fireEvent.click(links[0]!);
      expect(onOpenLink).toHaveBeenCalledWith(fileLink);

      // URL link ignores plain click and opens on Ctrl+click.
      onOpenLink.mockClear();
      fireEvent.click(links[1]!);
      expect(onOpenLink).not.toHaveBeenCalled();
      fireEvent.click(links[1]!, { ctrlKey: true });
      expect(onOpenLink).toHaveBeenCalledWith(urlLink);

      // With allowFileLinks=false, only URL links are rendered as interactive links.
      rerender(<div>{renderTerminalRowContent(row, onOpenLink, 'Ctrl+Klik', null, false)}</div>);
      expect(screen.getAllByRole('link')).toHaveLength(1);
      expect(screen.getByRole('link')).toHaveTextContent('https://example.com');
    });
  });

  describe('computeTerminalGrid & openSafeTerminalUrl', () => {
    it('computes bounded terminal dimensions and returns defaults for non-positive sizes', () => {
      expect(computeTerminalGrid(0, 400, 14)).toEqual({ cols: 100, rows: 28 });
      expect(computeTerminalGrid(800, -10, 14)).toEqual({ cols: 100, rows: 28 });

      // Clamped minimums on tiny viewport
      expect(computeTerminalGrid(50, 40, 14)).toEqual({ cols: 20, rows: 5 });
      // Clamped maximums on huge viewport
      expect(computeTerminalGrid(10_000, 10_000, 10)).toEqual({ cols: 300, rows: 120 });
      // Typical desktop panel
      const mid = computeTerminalGrid(800, 400, 14);
      expect(mid.cols).toBeGreaterThan(20);
      expect(mid.cols).toBeLessThan(300);
      expect(mid.rows).toBeGreaterThan(5);
      expect(mid.rows).toBeLessThan(120);
    });

    it('opens http/https URLs and silently blocks dangerous or malformed URLs', () => {
      const openSpy = vi.spyOn(rpc, 'openExternalUrl').mockResolvedValue(undefined);

      openSafeTerminalUrl('https://brulion.example/notatki/żółć');
      openSafeTerminalUrl('http://127.0.0.1:8080/test');
      expect(openSpy).toHaveBeenCalledTimes(2);

      openSpy.mockClear();
      openSafeTerminalUrl('javascript:alert(1)');
      openSafeTerminalUrl('file:///etc/passwd');
      openSafeTerminalUrl('data:text/html,<h1>xss</h1>');
      openSafeTerminalUrl('not a url');
      expect(openSpy).not.toHaveBeenCalled();
    });
  });
});
