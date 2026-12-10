import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';

const LONG_TEXT =
  'Zażółć gęślą jaźń — Brulion is a fast offline-first Markdown notebook running directly in ' +
  'your browser https://example.com/bardzo/długi/adres/bez/spacji/ąćęłńóśźż #start #brulion/wasm';

/** jsdom has no layout: model one 24px line per 40 characters at the "current width". */
let charsPerLine = 40;
let resizeCallbacks: Array<() => void> = [];

function wrappedHeight(el: HTMLTextAreaElement): number {
  const lines = el.value
    .split('\n')
    .reduce((sum, line) => sum + Math.max(1, Math.ceil(line.length / charsPerLine)), 0);
  return lines * 24;
}

function setViewport(width: number) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

async function openPageAndFocus(width: number): Promise<HTMLTextAreaElement> {
  setViewport(width);
  render(<App client={new BrulionClient(createMockTransport())} />);
  await screen.findByTestId('journal-view');
  if (width >= 1000) {
    fireEvent.click(
      within(screen.getByTestId('tab-strip')).getByRole('button', { name: 'Nocny 2 — założenia' }),
    );
    await screen.findByTestId('page-view');
  }
  const content = document.querySelector<HTMLElement>('[data-block-id] .block-content');
  if (!content) throw new Error('No block to edit');
  fireEvent.click(content);
  const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]');
  if (!input) throw new Error('Block input not found after focus');
  return input;
}

describe('BlockItem editing textarea wraps and grows (M12)', () => {
  beforeEach(() => {
    charsPerLine = 40;
    resizeCallbacks = [];
    vi.spyOn(HTMLTextAreaElement.prototype, 'scrollHeight', 'get').mockImplementation(function (
      this: HTMLTextAreaElement,
    ) {
      return wrappedHeight(this);
    });
    let width = 300;
    vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(() => width);
    vi.stubGlobal(
      'ResizeObserver',
      class {
        private readonly cb: () => void;
        constructor(cb: () => void) {
          this.cb = cb;
        }
        observe() {
          resizeCallbacks.push(() => {
            width += 1;
            this.cb();
          });
        }
        unobserve() {}
        disconnect() {}
      },
    );
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  for (const [name, width] of [
    ['Desktop 1280', 1280],
    ['Phone 390', 390],
  ] as const) {
    it(`${name}: sizes the textarea to its wrapped content on focus, input and resize`, async () => {
      const input = await openPageAndFocus(width);

      // Soft wrap is never disabled on the element itself.
      expect(input.getAttribute('wrap')).not.toBe('off');
      expect(input.style.whiteSpace).not.toBe('nowrap');
      // Fitted as soon as editing starts.
      expect(input.style.height).toBe(`${wrappedHeight(input)}px`);

      // One hard line, many soft lines: `rows` stays 1, the height follows the wrap.
      fireEvent.change(input, { target: { value: LONG_TEXT } });
      expect(input.rows).toBe(1);
      expect(wrappedHeight(input)).toBeGreaterThan(24);
      expect(input.style.height).toBe(`${wrappedHeight(input)}px`);

      // Narrower viewport (window resize): more lines, taller textarea.
      const before = wrappedHeight(input);
      charsPerLine = 20;
      act(() => {
        window.dispatchEvent(new Event('resize'));
      });
      expect(wrappedHeight(input)).toBeGreaterThan(before);
      expect(input.style.height).toBe(`${wrappedHeight(input)}px`);

      // Container width change without a window resize (sidebar toggle, keyboard).
      charsPerLine = 10;
      expect(resizeCallbacks.length).toBeGreaterThan(0);
      act(() => {
        for (const cb of resizeCallbacks) cb();
      });
      expect(input.style.height).toBe(`${wrappedHeight(input)}px`);

      // Shrinks back when the text gets short again.
      fireEvent.change(input, { target: { value: 'ąćę' } });
      expect(input.style.height).toBe('24px');
    });
  }

  it('declares matching wrap rules for the textarea and its mirror layer', () => {
    const css = readFileSync(resolve(process.cwd(), 'src/styles/editor-outliner.css'), 'utf8');
    const rule = (selector: string) => {
      const start = css.indexOf(`${selector} {`);
      expect(start).toBeGreaterThanOrEqual(0);
      return css.slice(start, css.indexOf('}', start));
    };
    for (const body of [rule('\n.block-input'), rule('.spell-layer,\n.find-layer')]) {
      expect(body).toContain('white-space: pre-wrap;');
      expect(body).toContain('overflow-wrap: break-word;');
      expect(body).toContain('word-break: break-word;');
      expect(body).not.toContain('nowrap');
    }
  });
});
