import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useLayoutEffect, useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock } from '@/rpc';
import { BlockItem } from './BlockItem';

type CaretAnswer = { offsetNode: Node; offset: number } | null;

/** What the document answers for the caret under a point: jsdom lays nothing out and has none. */
let caretUnderPoint: ReturnType<typeof vi.fn<(x: number, y: number) => CaretAnswer>>;

function stubCaretUnderPoint(answer: () => CaretAnswer) {
  caretUnderPoint = vi.fn<(x: number, y: number) => CaretAnswer>(() => answer());
  (document as unknown as Record<string, unknown>).caretPositionFromPoint = caretUnderPoint;
}

afterEach(() => {
  cleanup();
  delete (document as unknown as Record<string, unknown>).caretPositionFromPoint;
  vi.restoreAllMocks();
});

function block(text: string, overrides: Partial<EditorBlock> = {}): EditorBlock {
  return { id: 'blk-1', indent: 0, text, hasChildren: false, ...overrides };
}

/** The outliner's part: the clicked block becomes the focused one. */
function Outliner({
  item,
  pendingCaretOffset = null,
  focusOnClick = true,
  onClickTag,
}: {
  item: EditorBlock;
  pendingCaretOffset?: number | null;
  focusOnClick?: boolean;
  onClickTag?: (tag: string) => void;
}) {
  const [focused, setFocused] = useState(false);
  return (
    <>
      <BlockItem
        block={item}
        editable
        isFocused={focused}
        pendingCaretOffset={focused ? pendingCaretOffset : null}
        onFocusBlock={() => {
          if (focusOnClick) setFocused(true);
        }}
        onBlurBlock={() => setFocused(false)}
        onClickTag={onClickTag}
      />
      <button type="button" data-testid="focus-by-program" onClick={() => setFocused(true)}>
        focus
      </button>
    </>
  );
}

/** The text node of the rendered block that draws `needle`, and where `needle` starts in it. */
function drawn(needle: string): { node: Node; at: number } {
  const root = document.querySelector('[data-caret-root]');
  if (!root) throw new Error('The block draws no text');
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const at = (node.nodeValue ?? '').indexOf(needle);
    if (at >= 0) return { node, at };
  }
  throw new Error(`"${needle}" is not drawn in one piece: ${root.textContent}`);
}

/** Clicks the rendered block with the caret right after the drawn `needle`; answers the editor. */
function clickAfter(needle: string): HTMLTextAreaElement {
  const { node, at } = drawn(needle);
  stubCaretUnderPoint(() => ({ offsetNode: node, offset: at + needle.length }));
  fireEvent.click(node.parentElement!, { clientX: 140, clientY: 18 });
  const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]');
  if (!input) throw new Error('The click did not open the editor');
  return input;
}

function caretOf(input: HTMLTextAreaElement): [number, number] {
  return [input.selectionStart, input.selectionEnd];
}

describe('BlockItem: a click on the rendered text places the caret there', () => {
  it('in the middle of plain text with Polish letters, not at the start of the block', () => {
    const text = 'Łączny budżet wynosi 100 zł — zażółć gęślą jaźń';
    render(<Outliner item={block(text)} />);
    const input = clickAfter('Łączny budżet');
    expect(caretUnderPoint).toHaveBeenCalledWith(140, 18);
    expect(input).toHaveFocus();
    expect(input).toHaveValue(text);
    expect(caretOf(input)).toEqual([13, 13]);

    // What is typed next goes in there.
    fireEvent.change(input, {
      target: { value: `${text.slice(0, 13)} roczny${text.slice(13)}`, selectionStart: 20 },
    });
    expect(input).toHaveValue('Łączny budżet roczny wynosi 100 zł — zażółć gęślą jaźń');
  });

  it('past the last character: at the end of the block', () => {
    const text = 'Łączny budżet wynosi 100 zł';
    render(<Outliner item={block(text)} />);
    expect(caretOf(clickAfter('100 zł'))).toEqual([text.length, text.length]);
  });

  it('past the last character of a line: at the end of that line', () => {
    const text = 'pierwsza linia: żółć\ndruga linia\ntrzecia';
    render(<Outliner item={block(text)} />);
    expect(caretOf(clickAfter('żółć'))).toEqual([20, 20]);
  });

  it('after an emoji: past both of its code units', () => {
    const text = 'Start 🚀 misji żółwia';
    render(<Outliner item={block(text)} />);
    const at = text.indexOf('🚀') + 2;
    expect(caretOf(clickAfter('Start 🚀'))).toEqual([at, at]);
  });

  it('inside bold, inline code and after a wiki link: counting their markers', () => {
    const text = 'Budżet **łączny** z [[Plan roczny|planu]] to `100 zł` na święta';
    const cases: Array<[string, number]> = [
      ['łącz', text.indexOf('łączny') + 4],
      [' to', text.indexOf(' to') + 3],
      ['100', text.indexOf('100') + 3],
      [' na świę', text.indexOf(' na świę') + 8],
    ];
    for (const [needle, expected] of cases) {
      render(<Outliner item={block(text)} />);
      expect(caretOf(clickAfter(needle)), needle).toEqual([expected, expected]);
      cleanup();
    }
  });

  it('inside nested formatting and in later tokens on the same line', () => {
    const text = 'To **bardzo *ważna* żółć** oraz ~~stare~~ i `kod` dalej';
    const cases: Array<[string, number]> = [
      ['waż', text.indexOf('ważna') + 3],
      [' żół', text.indexOf(' żółć') + 4],
      ['sta', text.indexOf('stare') + 3],
      ['dalej', text.length],
    ];
    for (const [needle, expected] of cases) {
      render(<Outliner item={block(text)} />);
      expect(caretOf(clickAfter(needle)), needle).toEqual([expected, expected]);
      cleanup();
    }
  });

  it('in a task drawn without its date and priority tokens: counting them in the source', () => {
    const text = 'Kupić mleko 📅 2026-12-20 ⏫ i chleb żytni';
    const task = block(text, { isTask: true, done: false, due: 'jutro', priority: 'a' });
    render(<Outliner item={task} />);
    expect(document.querySelector('.block-text')).toHaveTextContent(/^Kupić mleko i chleb żytni$/);
    const expected = text.indexOf('chleb') + 3;
    expect(caretOf(clickAfter('i chl'))).toEqual([expected, expected]);
  });

  it('in a heading: counting the marks before its text', () => {
    const text = '## Założenia **budżetu**';
    render(<Outliner item={block(text)} />);
    expect(caretOf(clickAfter('Zało'))).toEqual([7, 7]);
  });

  it('in a footnote: counting its label', () => {
    const text = '[^zolw]: Pamiętaj o żółwiu';
    render(<Outliner item={block(text)} />);
    const expected = text.indexOf('żółwiu') + 3;
    expect(caretOf(clickAfter('o żół'))).toEqual([expected, expected]);
  });
});

describe('BlockItem: the click caret leaves everything else as it was', () => {
  it('a click on a tag goes to the tag and opens no editor', () => {
    const onClickTag = vi.fn();
    render(<Outliner item={block('Lista zakupów #dom/żółw i reszta')} onClickTag={onClickTag} />);
    stubCaretUnderPoint(() => {
      throw new Error('a control is not asked for a caret');
    });
    fireEvent.click(screen.getByRole('button', { name: '#dom/żółw' }), { clientX: 90, clientY: 18 });
    expect(onClickTag).toHaveBeenCalledWith('dom/żółw');
    expect(document.querySelector('textarea[data-block-input]')).toBeNull();
    expect(caretUnderPoint).not.toHaveBeenCalled();
  });

  it('a caret the outliner asks for comes before the click', () => {
    const text = 'Zażółć gęślą jaźń';
    render(<Outliner item={block(text)} pendingCaretOffset={3} />);
    expect(caretOf(clickAfter('Zażółć gęślą'))).toEqual([3, 3]);
  });

  it('a focus the keys or a program give is placed as before, with no caret asked', () => {
    const text = 'Zażółć gęślą jaźń';
    const { unmount } = render(<Outliner item={block(text)} />);
    fireEvent.click(screen.getByTestId('focus-by-program'));
    const untouched = caretOf(document.querySelector<HTMLTextAreaElement>('textarea')!);
    unmount();

    render(<Outliner item={block(text)} />);
    stubCaretUnderPoint(() => {
      throw new Error('nothing was clicked in the text');
    });
    fireEvent.click(screen.getByTestId('focus-by-program'));
    const input = document.querySelector<HTMLTextAreaElement>('textarea')!;
    expect(input).toHaveFocus();
    expect(caretOf(input)).toEqual(untouched);
    expect(caretUnderPoint).not.toHaveBeenCalled();
  });

  it('a click that opened no editor leaves no caret for a later focus', async () => {
    const text = 'Zażółć gęślą jaźń';
    const { unmount } = render(<Outliner item={block(text)} />);
    fireEvent.click(screen.getByTestId('focus-by-program'));
    const untouched = caretOf(document.querySelector<HTMLTextAreaElement>('textarea')!);
    unmount();

    render(<Outliner item={block(text)} focusOnClick={false} />);
    const { node, at } = drawn('gęślą');
    stubCaretUnderPoint(() => ({ offsetNode: node, offset: at + 2 }));
    fireEvent.click(node.parentElement!, { clientX: 80, clientY: 18 });
    expect(caretUnderPoint).toHaveBeenCalledTimes(1);
    expect(document.querySelector('textarea')).toBeNull();
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 5));
    });

    fireEvent.click(screen.getByTestId('focus-by-program'));
    expect(caretOf(document.querySelector<HTMLTextAreaElement>('textarea')!)).toEqual(untouched);
  });

  it('keeps the click caret when setTimeout(0) runs before the focus effect (WebKit ordering)', () => {
    const text = 'Budżet **łączny** `100 zł`.';
    const scheduled: Array<() => void> = [];
    vi.spyOn(window, 'setTimeout').mockImplementation(((fn: TimerHandler) => {
      if (typeof fn === 'function') scheduled.push(fn as () => void);
      return scheduled.length;
    }) as unknown as typeof window.setTimeout);

    // Flushes any 0ms timer right after React commits `isFocused = true` and before passive
    // `useEffect` runs — matching WebKit where a 0ms timer can run before React's passive effect.
    function RacingOutliner() {
      const [focused, setFocused] = useState(false);
      useLayoutEffect(() => {
        if (!focused) return;
        while (scheduled.length > 0) {
          scheduled.shift()!();
        }
      }, [focused]);
      return (
        <BlockItem
          block={block(text)}
          editable
          isFocused={focused}
          onFocusBlock={() => setFocused(true)}
          onBlurBlock={() => setFocused(false)}
        />
      );
    }

    render(<RacingOutliner />);
    const input = clickAfter('.');
    expect(caretOf(input)).toEqual([text.length, text.length]);
  });

  it('where the document cannot tell the caret under a point, the click focuses as before', () => {
    const text = 'Zażółć gęślą jaźń';
    const { unmount } = render(<Outliner item={block(text)} />);
    fireEvent.click(screen.getByTestId('focus-by-program'));
    const untouched = caretOf(document.querySelector<HTMLTextAreaElement>('textarea')!);
    unmount();

    render(<Outliner item={block(text)} />);
    fireEvent.click(document.querySelector('.block-content')!, { clientX: 80, clientY: 18 });
    const input = document.querySelector<HTMLTextAreaElement>('textarea')!;
    expect(input).toHaveFocus();
    expect(caretOf(input)).toEqual(untouched);
  });

  it('a click made by a program, with no point in the block, asks for no caret', () => {
    const text = 'Zażółć gęślą jaźń';
    const { unmount } = render(<Outliner item={block(text)} />);
    fireEvent.click(screen.getByTestId('focus-by-program'));
    const untouched = caretOf(document.querySelector<HTMLTextAreaElement>('textarea')!);
    unmount();

    // With a layout the block has a box; `element.click()` clicks at the window's corner.
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(
      () => new DOMRect(100, 100, 300, 24),
    );
    render(<Outliner item={block(text)} />);
    const { node, at } = drawn('gęślą');
    stubCaretUnderPoint(() => ({ offsetNode: node, offset: at + 2 }));
    fireEvent.click(document.querySelector('.block-content')!, { clientX: 0, clientY: 0 });
    const input = document.querySelector<HTMLTextAreaElement>('textarea')!;
    expect(input).toHaveFocus();
    expect(caretOf(input)).toEqual(untouched);
    expect(caretUnderPoint).not.toHaveBeenCalled();
  });

  it('a shift-click still selects the block instead of editing it', () => {
    const onToggleSelectBlock = vi.fn();
    render(
      <BlockItem
        block={block('Zażółć gęślą jaźń')}
        editable
        onToggleSelectBlock={onToggleSelectBlock}
        onFocusBlock={() => {
          throw new Error('a shift-click edits nothing');
        }}
      />,
    );
    stubCaretUnderPoint(() => null);
    fireEvent.click(document.querySelector('.block-content')!, { shiftKey: true, clientX: 80, clientY: 18 });
    expect(onToggleSelectBlock).toHaveBeenCalledWith('blk-1', true);
    expect(caretUnderPoint).not.toHaveBeenCalled();
  });
});
