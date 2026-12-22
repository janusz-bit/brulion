import { act, fireEvent, render } from '@testing-library/react';
import { useEffect, useLayoutEffect, useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import type { EditorBlock } from '@/rpc';
import { BlockItem } from './BlockItem';

// Another program (Syncthing, an editor) rewrites a note that is on screen, and at that very
// moment the view is closed, a key is pressed or the app quits. The block's draft follows the new
// text one render after the block does; in between it must not pass for something typed, or the
// old text is saved over what the other program wrote.

const OLD = 'Witaj w Brulionie — dzień pierwszy';
const NEW = 'Kupić żółty ser i źdźbło trawy';

const block = (text: string): EditorBlock => ({ id: 'blk-1', indent: 0, text }) as EditorBlock;

/** The block, and what happens right after the block's own effects for the new text have run. */
function Harness({
  text,
  atOnce,
  beforeEffects,
  focused = false,
  ...spies
}: {
  text: string;
  atOnce?: (close: () => void) => void;
  beforeEffects?: () => void;
  focused?: boolean;
  onDraftOrphaned?: (id: string, text: string, base: string) => void;
  onDraftBase?: (id: string, base: string | null) => void;
  onCommitText?: (id: string, text: string) => void;
}) {
  const [open, setOpen] = useState(true);
  // A parent's effects run after its children's, in the same pass: before the next render.
  useLayoutEffect(() => {
    if (text === NEW) beforeEffects?.();
  }, [text, beforeEffects]);
  useEffect(() => {
    if (text === NEW) atOnce?.(() => setOpen(false));
  }, [text, atOnce]);
  return open ? <BlockItem block={block(text)} editable isFocused={focused} {...spies} /> : null;
}

const input = () => document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;

describe('a block another program changes', () => {
  it('hands nothing over when its view is closed before the new text is drawn', () => {
    const onDraftOrphaned = vi.fn();
    const close = (closeView: () => void) => closeView();
    const props = { onDraftOrphaned, atOnce: close };
    const { rerender, container } = render(<Harness text={OLD} {...props} />);
    rerender(<Harness text={NEW} {...props} />);
    expect(container).toBeEmptyDOMElement();
    expect(onDraftOrphaned).not.toHaveBeenCalled();
  });

  it('still hands over what was typed, with the text it was typed over', () => {
    const onDraftOrphaned = vi.fn();
    const close = (closeView: () => void) => closeView();
    const props = { onDraftOrphaned, atOnce: close, focused: true };
    const { rerender } = render(<Harness text={OLD} {...props} />);
    fireEvent.change(input(), { target: { value: `${OLD} — moje` } });
    rerender(<Harness text={NEW} {...props} />);
    expect(onDraftOrphaned.mock.calls).toEqual([['blk-1', `${OLD} — moje`, OLD]]);
  });

  it('takes a key pressed before the new text is drawn for typing over the old one', async () => {
    const bases: Array<string | null> = [];
    const onCommitText = vi.fn();
    const props = {
      focused: true,
      onCommitText,
      onDraftBase: (_id: string, base: string | null) => bases.push(base),
      atOnce: () => fireEvent.change(input(), { target: { value: `${OLD}!` } }),
    };
    const { rerender } = render(<Harness text={OLD} {...props} />);
    await act(async () => rerender(<Harness text={NEW} {...props} />));
    expect(input()).toHaveValue(`${OLD}!`);
    // The save goes with this base, so the shell sees that the block reads otherwise by now.
    expect(bases.at(-1)).toBe(OLD);
    fireEvent.blur(input());
    expect(onCommitText.mock.calls).toEqual([['blk-1', `${OLD}!`]]);
  });

  it('saves nothing for it when the app is asked to quit at that moment', () => {
    const onCommitText = vi.fn();
    const quit = () => window.dispatchEvent(new CustomEvent('brulion:flush-active-edit'));
    const props = { onCommitText, beforeEffects: quit, atOnce: quit };
    const { rerender } = render(<Harness text={OLD} {...props} />);
    rerender(<Harness text={NEW} {...props} />);
    expect(onCommitText).not.toHaveBeenCalled();
  });

  it('waits for the save of a typed text at every request to quit until it is there', async () => {
    const onCommitText = vi.fn(() => new Promise<void>(() => {}) as unknown as void);
    const props = { onCommitText, focused: true };
    const { rerender } = render(<Harness text={OLD} {...props} />);
    fireEvent.change(input(), { target: { value: `${OLD} — moje` } });
    const quit = async () => {
      const promises: Promise<unknown>[] = [];
      await act(async () => {
        window.dispatchEvent(new CustomEvent('brulion:flush-active-edit', { detail: { promises } }));
      });
      return promises.length;
    };
    expect(await quit()).toBe(1);
    expect(await quit()).toBe(1);
    rerender(<Harness text={`${OLD} — moje`} {...props} />);
    expect(await quit()).toBe(0);
  });
});
