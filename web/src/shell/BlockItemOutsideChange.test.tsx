import { act, fireEvent, render } from '@testing-library/react';
import { Component, StrictMode, useEffect, useLayoutEffect, useState, type ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { diagGetLogs, type EditorBlock } from '@/rpc';
import { BlockItem, type BlockItemProps } from './BlockItem';
import { flushActiveEdits } from './draftFlush';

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
  | 'draftSyncVersion'
  | 'stepKeys'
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
  it('keeps the caret where it was in the text', () => {
    const ui = (text: string) => <BlockItem block={block(text)} editable isFocused />;
    const { rerender } = render(ui('kupić ser'));
    input().setSelectionRange(5, 5);
    fireEvent.select(input());
    rerender(ui('kupić ser żółty'));
    expect([input().value, input().selectionStart]).toEqual(['kupić ser żółty', 5]);
    rerender(ui('Dziś kupić ser żółty'));
    expect([input().value, input().selectionStart]).toEqual(['Dziś kupić ser żółty', 10]);
  });

  it.each([
    ['saved', '', 'cudzy', 5],
    ['typed on since', 'ż', 'ala!ż', 5],
  ])('shows what the note reads after a save, unless it was typed into (%s)', (_name, typed, shown, at) => {
    const ui = (text: string, version: number, over?: string) => (
      <BlockItem block={block(text)} editable isFocused draftSyncVersion={version} draftSyncOver={over} />
    );
    const { rerender } = render(ui('ala', 0));
    const type = (value: string) =>
      fireEvent.change(input(), { target: { value, selectionStart: value.length } });
    type('ala!');
    if (typed) type(`ala!${typed}`);
    rerender(ui('cudzy', 1, 'ala!'));
    expect([input().value, input().selectionStart]).toEqual([shown, at]);
    // One for every editor is for this one too.
    rerender(ui('cudzy', 2));
    expect(input().value).toBe('cudzy');
  });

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

  it('hands over a bracket pair typed in the very moment its view is closed', () => {
    const onDraftOrphaned = vi.fn();
    const typeAndClose = (closeView: () => void) => {
      // (At the end: a bracket before a letter gets no pair.)
      input().setSelectionRange(NEW.length, NEW.length);
      fireEvent.keyDown(input(), { key: '(' });
      closeView();
    };
    const props = { onDraftOrphaned, atOnce: typeAndClose, focused: true };
    const { rerender } = render(<Harness text={OLD} {...props} />);
    rerender(<Harness text={NEW} {...props} />);
    expect(onDraftOrphaned).toHaveBeenCalledTimes(1);
    expect(onDraftOrphaned.mock.calls[0]![1]).toContain('()');
    expect(onDraftOrphaned.mock.calls[0]![1].replace('()', '')).toBe(NEW);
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
      expect(input().value).not.toContain(OLD);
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

describe('a render that is thrown away', () => {
  /** As `ErrorBoundary`: what is typed is saved while the editors are still there. */
  class Boundary extends Component<{ children: ReactNode }, { failed: boolean }> {
    override state = { failed: false };
    static getDerivedStateFromError() {
      return { failed: true };
    }
    override componentDidCatch() {
      flushActiveEdits();
    }
    override render() {
      return this.state.failed ? null : this.props.children;
    }
  }
  const Broken = ({ now }: { now: boolean }) => {
    if (now) throw new Error('popsuty widok');
    return null;
  };

  it('does not take what was typed with it', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const typed = `${OLD} — moje`;
    const handed: string[] = [];
    const props = {
      focused: true,
      onCommitText: (_id: string, text: string) => void handed.push(text),
      onDraftOrphaned: (_id: string, text: string) => void handed.push(text),
    };
    const ui = (version: number) => (
      <Boundary>
        <Harness text={OLD} draftSyncVersion={version} {...props} />
        <Broken now={version > 0} />
      </Boundary>
    );
    const { rerender } = render(ui(0));
    fireEvent.change(input(), { target: { value: typed } });
    // The shell's text is to replace the draft, but the render that brings it fails.
    rerender(ui(1));
    expect(handed).toContain(typed);
    expect(handed).not.toContain(OLD);
    vi.restoreAllMocks();
  });
});

describe('a composition while the block is being split', () => {
  it('is no reason to miss the text that came meanwhile', async () => {
    let holding = true;
    const stepKeys: BlockItemProps['stepKeys'] = {
      isHolding: () => holding,
      isMoving: () => holding,
      ownsText: () => holding,
      waitsFor: () => holding,
      holdKey: vi.fn(() => true),
      holdChange: vi.fn(() => false),
      holdText: vi.fn(),
      copy: vi.fn(),
      noteCopyKey: vi.fn(),
      isPasteOutdated: () => false,
      placeCaret: vi.fn(),
      setComposing: vi.fn(),
      leave: () => {
        holding = false;
        return true;
      },
    };
    const onCommitText = vi.fn();
    const props = { stepKeys, onCommitText };
    const { rerender } = render(<Harness text={OLD} {...props} focused />);
    fireEvent.compositionStart(input());
    await act(async () => rerender(<Harness text={NEW} {...props} focused />));
    // The caret leaves the block, and comes back.
    fireEvent.blur(input());
    await act(async () => rerender(<Harness text={NEW} {...props} />));
    await act(async () => rerender(<Harness text={NEW} {...props} focused />));
    expect(input()).toHaveValue(NEW);
    fireEvent.blur(input());
    expect(onCommitText).not.toHaveBeenCalled();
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

  it('waits for a save on its way also when the text is typed back', async () => {
    const onCommitText = vi.fn(() => new Promise<void>(() => {}));
    const props = { onCommitText: onCommitText as BlockItemProps['onCommitText'], focused: true };
    render(<Harness text={OLD} {...props} />);
    fireEvent.change(input(), { target: { value: typed } });
    const first = requestQuit();
    fireEvent.change(input(), { target: { value: OLD } });
    expect(requestQuit()).toEqual(first);
    expect(onCommitText).toHaveBeenCalledTimes(1);
  });

  it('says a failed save in the log when nobody waits for it', async () => {
    const unhandled = vi.fn();
    process.on('unhandledRejection', unhandled);
    try {
      const onCommitText = () => Promise.reject(new Error('dysk pełny'));
      render(<Harness text={OLD} onCommitText={onCommitText} focused />);
      fireEvent.change(input(), { target: { value: typed } });
      window.dispatchEvent(new CustomEvent('brulion:flush-active-edit'));
      await act(async () => new Promise((resolve) => setTimeout(resolve, 20)));
      expect(unhandled).not.toHaveBeenCalled();
      const messages = (await diagGetLogs()).entries.map((entry) => entry.message);
      expect(messages).toContain('a typed block could not be saved yet: dysk pełny');
    } finally {
      process.off('unhandledRejection', unhandled);
    }
  });

  it('keeps a text whose save failed when the block changes elsewhere', async () => {
    const onDraftOrphaned = vi.fn();
    const props = {
      focused: true,
      onDraftOrphaned,
      onCommitText: () => Promise.reject(new Error('dysk pełny')),
    };
    const { rerender, unmount } = render(<Harness text={OLD} {...props} />);
    fireEvent.change(input(), { target: { value: typed } });
    await act(async () => void (await Promise.allSettled(requestQuit())));
    await act(async () => rerender(<Harness text={NEW} {...props} />));
    expect(input()).toHaveValue(typed);
    unmount();
    expect(onDraftOrphaned.mock.calls).toEqual([['blk-1', typed, OLD]]);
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
