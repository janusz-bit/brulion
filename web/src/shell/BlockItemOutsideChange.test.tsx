import { act, fireEvent, render } from '@testing-library/react';
import { StrictMode, useEffect, useLayoutEffect, useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import type { EditorBlock } from '@/rpc';
import { BlockItem, type BlockItemProps } from './BlockItem';

// Another program (Syncthing, an editor) rewrites a note that is on screen, and at that very
// moment the view is closed, the caret leaves, a key is pressed or the app quits. The old text must
// not pass for something typed then, or it is saved over what the other program wrote.

const OLD = 'Witaj w Brulionie — dzień pierwszy';
const NEW = 'Kupić żółty ser i źdźbło trawy';

const block = (text: string): EditorBlock => ({ id: 'blk-1', indent: 0, text }) as EditorBlock;

type Spies = Pick<
  BlockItemProps,
  | 'onDraftOrphaned'
  | 'onDraftBase'
  | 'onCommitText'
  | 'onIndentBlock'
  | 'onSplitBlock'
  | 'onFocusBlock'
  | 'onBlurBlock'
>;

/**
 * A block, and what happens in the first moments after the render that brings its new text: a
 * parent's effects run after its children's, in the same pass, before any other render.
 */
function Harness({
  text,
  beforeEffects,
  atOnce,
  focused = false,
  ...spies
}: {
  text: string;
  /** Before the passive effects of that render. */
  beforeEffects?: () => void;
  /** Right after them. */
  atOnce?: (close: () => void) => void;
  focused?: boolean;
} & Spies) {
  const [open, setOpen] = useState(true);
  useLayoutEffect(() => {
    if (text === NEW) beforeEffects?.();
  }, [text, beforeEffects]);
  useEffect(() => {
    if (text === NEW) atOnce?.(() => setOpen(false));
  }, [text, atOnce]);
  return open ? <BlockItem block={block(text)} editable isFocused={focused} {...spies} /> : null;
}

const input = () => document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;

const close = (closeView: () => void) => closeView();

function requestQuit(): Promise<unknown>[] {
  const promises: Promise<unknown>[] = [];
  window.dispatchEvent(new CustomEvent('brulion:flush-active-edit', { detail: { promises } }));
  return promises;
}

describe('a block another program changes', () => {
  it.each([
    ['', false],
    [' (StrictMode)', true],
  ])('hands nothing over when its view is closed at once%s', (_name, strict) => {
    const onDraftOrphaned = vi.fn();
    const ui = (text: string) => <Harness text={text} onDraftOrphaned={onDraftOrphaned} atOnce={close} />;
    const wrap = (text: string) => (strict ? <StrictMode>{ui(text)}</StrictMode> : ui(text));
    const { rerender, container } = render(wrap(OLD));
    rerender(wrap(NEW));
    expect(container).toBeEmptyDOMElement();
    expect(onDraftOrphaned).not.toHaveBeenCalled();
  });

  it('still hands over what was typed, with the text it was typed over', () => {
    const onDraftOrphaned = vi.fn();
    const props = { onDraftOrphaned, atOnce: close, focused: true };
    const { rerender } = render(<Harness text={OLD} {...props} />);
    fireEvent.change(input(), { target: { value: `${OLD} — moje` } });
    rerender(<Harness text={NEW} {...props} />);
    expect(onDraftOrphaned.mock.calls).toEqual([['blk-1', `${OLD} — moje`, OLD]]);
  });

  it('hands over a letter typed in the very moment its view is closed', () => {
    const onDraftOrphaned = vi.fn();
    const typeAndClose = (closeView: () => void) => {
      fireEvent.change(input(), { target: { value: `${NEW}!` } });
      closeView();
    };
    const props = { onDraftOrphaned, atOnce: typeAndClose, focused: true };
    const { rerender } = render(<Harness text={OLD} {...props} />);
    rerender(<Harness text={NEW} {...props} />);
    expect(onDraftOrphaned.mock.calls).toEqual([['blk-1', `${NEW}!`, NEW]]);
  });

  const moments = ['beforeEffects', 'atOnce'] as const;
  const actions: Array<[string, () => void]> = [
    ['the caret leaves it', () => fireEvent.blur(input())],
    ['Tab is pressed', () => fireEvent.keyDown(input(), { key: 'Tab' })],
    ['Enter is pressed', () => fireEvent.keyDown(input(), { key: 'Enter' })],
    ['a bracket is typed', () => fireEvent.keyDown(input(), { key: '(' })],
    ['the app is asked to quit', () => void requestQuit()],
  ];
  it.each(moments.flatMap((moment) => actions.map(([name, run]) => [name, moment, run] as const)))(
    'gives its old text to nobody when %s in the first moment (%s)',
    async (_name, moment, run) => {
      const given: string[] = [];
      const bases: Array<string | null> = [];
      let shown = '';
      const props = {
        focused: true,
        onCommitText: (_id: string, text: string) => void given.push(text),
        onIndentBlock: (_id: string, text?: string) => void given.push(text ?? ''),
        onSplitBlock: (_id: string, _at: number, text?: string) => void given.push(text ?? ''),
        onDraftBase: (_id: string, base: string | null) => void bases.push(base),
        [moment]: () => {
          shown = input().value;
          run();
        },
      };
      const { rerender } = render(<Harness text={OLD} {...props} />);
      await act(async () => rerender(<Harness text={NEW} {...props} />));
      expect(shown).toBe(NEW);
      expect(given.filter((text) => text.includes(OLD))).toEqual([]);
      expect(bases.at(-1)).toBe(NEW);
    },
  );

  it('keeps the old text as the base of what was typed over it', async () => {
    const bases: Array<string | null> = [];
    const onCommitText = vi.fn();
    const props = {
      focused: true,
      onCommitText,
      onDraftBase: (_id: string, base: string | null) => void bases.push(base),
    };
    const { rerender } = render(<Harness text={OLD} {...props} />);
    fireEvent.change(input(), { target: { value: `${OLD} — moje` } });
    await act(async () => rerender(<Harness text={NEW} {...props} />));
    expect(input()).toHaveValue(`${OLD} — moje`);
    fireEvent.blur(input());
    expect(onCommitText.mock.calls).toEqual([['blk-1', `${OLD} — moje`]]);
    // The save goes with this base, so the shell sees that the block reads otherwise by now.
    expect(bases).toEqual([OLD]);
  });
});

describe('a request to quit', () => {
  const typed = `${OLD} — moje`;

  it('saves a typed text once, and every request waits for that save', async () => {
    let saved: () => void = () => {};
    const onCommitText = vi.fn(() => new Promise<void>((resolve) => (saved = resolve)));
    const props = { onCommitText: onCommitText as BlockItemProps['onCommitText'], focused: true };
    const { rerender } = render(<Harness text={OLD} {...props} />);
    fireEvent.change(input(), { target: { value: typed } });
    const first = requestQuit();
    const second = requestQuit();
    expect(onCommitText).toHaveBeenCalledTimes(1);
    expect(first).toHaveLength(1);
    expect(second).toEqual(first);
    rerender(<Harness text={typed} {...props} />);
    await act(async () => saved());
    expect(requestQuit()).toEqual([]);

    // Later the block is rewritten elsewhere: the old save is no reason to save again.
    rerender(<Harness text={NEW} {...props} beforeEffects={() => void requestQuit()} />);
    expect(onCommitText).toHaveBeenCalledTimes(1);
  });

  it('saves the text again after a save that failed', async () => {
    const onCommitText = vi.fn(() => Promise.reject(new Error('dysk pełny')));
    const props = { onCommitText: onCommitText as unknown as BlockItemProps['onCommitText'] };
    render(<Harness text={OLD} {...props} focused />);
    fireEvent.change(input(), { target: { value: typed } });
    const [failed] = requestQuit();
    await expect(failed).rejects.toThrow('dysk pełny');
    const again = requestQuit();
    expect(again).toHaveLength(1);
    await expect(again[0]).rejects.toThrow('dysk pełny');
    expect(onCommitText.mock.calls).toEqual([
      ['blk-1', typed],
      ['blk-1', typed],
    ]);
  });
});
