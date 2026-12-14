// Input rules (`->` → `→`, `--` → `—`, `...` → `…`) are asked of the backend, and the answer comes
// after the next characters when the typing is fast or `brulion-cli app type` plays a whole text
// in one go. The answer used to be thrown away whenever the text was no longer the one asked
// about, so `a -> b` kept its `->`. Here the answer is held back by the test and released after
// more was typed.
import { act, cleanup, fireEvent, render } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock, EditorInputRuleResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockItem } from './BlockItem';

const RULES: Array<[string, string]> = [
  ['<->', '↔'],
  ['->', '→'],
  ['<-', '←'],
  ['=>', '⇒'],
  ['...', '…'],
  ['--', '—'],
];

/** What `editor.inputRule` answers: the longest rule ending at the caret. */
function ruleAnswer(text: string, cursor: number): EditorInputRuleResult {
  let best: [string, string] | null = null;
  for (const rule of RULES) {
    if (text.slice(0, cursor).endsWith(rule[0]) && (!best || rule[0].length > best[0].length)) {
      best = rule;
    }
  }
  return best
    ? { matched: true, from: cursor - best[0].length, to: cursor, replace: best[1] }
    : { matched: false, from: 0, to: 0, replace: '' };
}

interface Question {
  text: string;
  cursor: number;
  answer: () => void;
}

/** The questions asked and not yet answered, oldest first. */
let questions: Question[] = [];
let previousEvaluate: ReturnType<typeof useAppStore.getState>['evaluateInputRule'];

beforeEach(() => {
  questions = [];
  previousEvaluate = useAppStore.getState().evaluateInputRule;
  useAppStore.setState({
    evaluateInputRule: vi.fn(
      (text: string, cursor: number) =>
        new Promise<EditorInputRuleResult | null>((resolve) => {
          questions.push({ text, cursor, answer: () => resolve(ruleAnswer(text, cursor)) });
        }),
    ),
  });
});

afterEach(() => {
  cleanup();
  useAppStore.setState({ evaluateInputRule: previousEvaluate });
  vi.restoreAllMocks();
  vi.useRealTimers();
});

/** Lets the backend answer: every waiting question, in the order asked or the other way round. */
async function answerAll(order: 'asked' | 'reversed' = 'asked') {
  const waiting = questions;
  questions = [];
  if (order === 'reversed') waiting.reverse();
  for (const question of waiting) {
    await act(async () => {
      question.answer();
      await Promise.resolve();
    });
  }
}

function block(text: string): EditorBlock {
  return { id: 'blk-1', indent: 0, text, hasChildren: false };
}

function editor(): HTMLTextAreaElement {
  const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]');
  if (!input) throw new Error('The block has no editor');
  return input;
}

/** Types `text` at the caret, a key at a time, as a keyboard (and `app type`) does. */
function type(text: string) {
  for (const ch of text) {
    const input = editor();
    const start = input.selectionStart;
    const value = `${input.value.slice(0, start)}${ch}${input.value.slice(input.selectionEnd)}`;
    const caret = start + ch.length;
    fireEvent.change(input, { target: { value, selectionStart: caret, selectionEnd: caret } });
  }
}

function backspace() {
  const input = editor();
  const start = input.selectionStart;
  const value = `${input.value.slice(0, start - 1)}${input.value.slice(start)}`;
  fireEvent.change(input, {
    target: { value, selectionStart: start - 1, selectionEnd: start - 1 },
  });
}

function moveCaret(to: number) {
  const input = editor();
  input.setSelectionRange(to, to);
  fireEvent.select(input);
}

function caretOf(input: HTMLTextAreaElement): [number, number] {
  return [input.selectionStart, input.selectionEnd];
}

function renderEditor(text = '') {
  return render(<BlockItem block={block(text)} editable isFocused />);
}

describe('BlockItem: an input rule answered after more was typed', () => {
  it('replaces `->` in `a -> b` typed before the answer came, the caret staying at the end', async () => {
    renderEditor();
    type('a -> b');
    expect(editor()).toHaveValue('a -> b');
    await answerAll();
    expect(editor()).toHaveValue('a → b');
    expect(caretOf(editor())).toEqual([5, 5]);

    // What is typed next goes where the caret is.
    type('c');
    expect(editor()).toHaveValue('a → bc');
  });

  it('replaces at once, with the caret after the arrow, when nothing was typed meanwhile', async () => {
    renderEditor();
    type('a ->');
    await answerAll();
    expect(editor()).toHaveValue('a →');
    expect(caretOf(editor())).toEqual([3, 3]);
    type(' b');
    expect(editor()).toHaveValue('a → b');
  });

  it('replaces between Polish words: `żółć -> gęś`, `zażółć--gęślą`, `jaźń...`', async () => {
    renderEditor();
    type('żółć -> gęś, zażółć--gęślą jaźń... i dalej');
    await answerAll();
    expect(editor()).toHaveValue('żółć → gęś, zażółć—gęślą jaźń… i dalej');
    const end = 'żółć → gęś, zażółć—gęślą jaźń… i dalej'.length;
    expect(caretOf(editor())).toEqual([end, end]);
  });

  it('replaces every rule of one burst, each at its own place', async () => {
    renderEditor();
    type('a -> b -- c ... d => e');
    await answerAll();
    expect(editor()).toHaveValue('a → b — c … d ⇒ e');
  });

  it('replaces every rule of one burst when the answers come in the other order', async () => {
    renderEditor();
    type('a -> b -- c ... d => e');
    await answerAll('reversed');
    expect(editor()).toHaveValue('a → b — c … d ⇒ e');
    const end = 'a → b — c … d ⇒ e'.length;
    expect(caretOf(editor())).toEqual([end, end]);
  });

  it('replaces on text that was already in the block', async () => {
    renderEditor('Wstęp: ');
    moveCaret(7);
    type('ąę -> ół');
    await answerAll();
    expect(editor()).toHaveValue('Wstęp: ąę → ół');
  });

  it('leaves the caret where it is typing when that is before the replaced text', async () => {
    renderEditor();
    type('a ->');
    moveCaret(0);
    type('Żó');
    expect(editor()).toHaveValue('Żóa ->');
    await answerAll();
    // What was typed before the match is kept, the match found where it moved to.
    expect(editor()).toHaveValue('Żóa →');
    expect(caretOf(editor())).toEqual([2, 2]);
    type('ł');
    expect(editor()).toHaveValue('Żóła →');
  });

  it('does not replace a match that was typed into', async () => {
    renderEditor();
    type('a ->');
    moveCaret(3);
    type('ż');
    expect(editor()).toHaveValue('a -ż>');
    await answerAll();
    expect(editor()).toHaveValue('a -ż>');
    expect(caretOf(editor())).toEqual([4, 4]);
  });

  it('does not replace a match whose last character was deleted, nor what was typed there', async () => {
    renderEditor();
    type('a ->');
    backspace();
    type('ó');
    expect(editor()).toHaveValue('a -ó');
    await answerAll();
    expect(editor()).toHaveValue('a -ó');
  });

  it('does not replace a match that was deleted and typed again elsewhere', async () => {
    renderEditor();
    type('->');
    backspace();
    backspace();
    type('ab');
    expect(editor()).toHaveValue('ab');
    await answerAll();
    expect(editor()).toHaveValue('ab');
  });

  it('gives overlapping matches the result slow typing gives: `....` is `….`', async () => {
    renderEditor();
    type('....');
    await answerAll();
    expect(editor()).toHaveValue('….');
    expect(caretOf(editor())).toEqual([2, 2]);
  });

  it('applies only one of two answers about the same characters', async () => {
    renderEditor();
    type('<->');
    await answerAll('reversed');
    expect(editor()).toHaveValue('↔');
    cleanup();

    renderEditor();
    type('<->');
    await answerAll();
    // Slow typing: `<-` became `←` before the `>` came.
    expect(editor()).toHaveValue('←>');
  });

  it('keeps a selection made in the text typed after the match', async () => {
    renderEditor();
    type('a -> żółw');
    const input = editor();
    input.setSelectionRange(5, 9);
    fireEvent.select(input);
    await answerAll();
    expect(editor()).toHaveValue('a → żółw');
    expect(caretOf(editor())).toEqual([4, 8]);
  });

  it('replaces before a bracket the editor closed by itself meanwhile', async () => {
    renderEditor();
    type('a -> ');
    // `(` is not typed into the field: the editor writes `()` and puts the caret between them.
    fireEvent.keyDown(editor(), { key: '(' });
    expect(editor()).toHaveValue('a -> ()');
    type('żółw');
    await answerAll();
    expect(editor()).toHaveValue('a → (żółw)');
    expect(caretOf(editor())).toEqual([9, 9]);
  });

  it('drops the answer when the text was changed by something else than typing', async () => {
    function Synced() {
      const [state, setState] = useState({ text: '', version: 0 });
      return (
        <>
          <BlockItem block={block(state.text)} editable isFocused draftSyncVersion={state.version} />
          <button
            type="button"
            data-testid="sync"
            onClick={() => setState({ text: 'x -> zażółć', version: 1 })}
          >
            sync
          </button>
        </>
      );
    }
    render(<Synced />);
    type('a -> b');
    fireEvent.click(document.querySelector('[data-testid="sync"]')!);
    expect(editor()).toHaveValue('x -> zażółć');
    await answerAll();
    expect(editor()).toHaveValue('x -> zażółć');
  });

  it('waits for an IME composition to end before it changes the text', async () => {
    vi.useFakeTimers();
    renderEditor();
    type('a -> ');
    fireEvent.compositionStart(editor());
    type('z');
    await answerAll();
    // The composed text is the IME's: nothing is put into the field under it.
    expect(editor()).toHaveValue('a -> z');
    type('ż');
    fireEvent.compositionEnd(editor());
    await act(async () => {
      vi.runAllTimers();
    });
    expect(editor()).toHaveValue('a → zż');
    expect(caretOf(editor())).toEqual([6, 6]);
  });

  it('replaces at once during a composition when nothing was typed after the match', async () => {
    renderEditor();
    fireEvent.compositionStart(editor());
    type('zażółć ->');
    await answerAll();
    expect(editor()).toHaveValue('zażółć →');
    expect(caretOf(editor())).toEqual([8, 8]);
  });

  it('leaves a block that lost the caret as it was saved', async () => {
    const onCommitText = vi.fn();
    function Outliner() {
      const [focused, setFocused] = useState(true);
      return (
        <>
          <BlockItem
            block={block('')}
            editable
            isFocused={focused}
            onCommitText={onCommitText}
            onBlurBlock={() => setFocused(false)}
          />
          <button type="button" data-testid="focus" onClick={() => setFocused(true)}>
            focus
          </button>
        </>
      );
    }
    render(<Outliner />);
    type('a ->');
    fireEvent.blur(editor());
    expect(onCommitText).toHaveBeenCalledWith('blk-1', 'a ->');
    await answerAll();
    fireEvent.click(document.querySelector('[data-testid="focus"]')!);
    // The draft is what was saved, not a text nobody saved.
    expect(editor()).toHaveValue('a ->');
  });
});
