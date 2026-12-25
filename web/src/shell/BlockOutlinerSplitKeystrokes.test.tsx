import { act, cleanup, fireEvent, render, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { blockChanges, type EditorBlock, type EditorCommand, type EditorStateResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockOutliner } from './BlockOutliner';

interface PendingCommand {
  pageId: string;
  command: EditorCommand;
  resolve: (result: EditorStateResult | null) => void;
  reject: (error: unknown) => void;
}

function makeBlock(id: string, text: string, overrides: Partial<EditorBlock> = {}): EditorBlock {
  return {
    id,
    indent: 0,
    text,
    hasChildren: false,
    ...overrides,
  };
}

/**
 * Simulates typing a single key on the currently focused textarea (or a fallback target),
 * mirroring real browser / `ipcDomInput.ts` behavior: `keydown` fires first, and the textarea's
 * value is only mutated + `change` fired if `keydown` was NOT `preventDefault()`-ed.
 */
function pressTypingKey(
  target: HTMLTextAreaElement,
  key: string,
  mods: { ctrlKey?: boolean; altKey?: boolean; shiftKey?: boolean; metaKey?: boolean } = {},
) {
  const notPrevented = fireEvent.keyDown(target, { key, ...mods });
  if (!notPrevented) return;
  if (key === 'Backspace') {
    const start = target.selectionStart ?? target.value.length;
    const end = target.selectionEnd ?? start;
    if (start !== end) {
      const nextValue = `${target.value.slice(0, start)}${target.value.slice(end)}`;
      fireEvent.change(target, {
        target: { value: nextValue, selectionStart: start, selectionEnd: start },
      });
    } else if (start > 0) {
      const nextValue = `${target.value.slice(0, start - 1)}${target.value.slice(start)}`;
      fireEvent.change(target, {
        target: { value: nextValue, selectionStart: start - 1, selectionEnd: start - 1 },
      });
    }
    return;
  }
  if (Array.from(key).length === 1 && !mods.metaKey) {
    const start = target.selectionStart ?? target.value.length;
    const end = target.selectionEnd ?? start;
    const nextValue = `${target.value.slice(0, start)}${key}${target.value.slice(end)}`;
    const nextCaret = start + key.length;
    fireEvent.change(target, {
      target: { value: nextValue, selectionStart: nextCaret, selectionEnd: nextCaret },
    });
  }
}

function typeFast(target: HTMLTextAreaElement, text: string) {
  for (const ch of text) {
    const active =
      document.activeElement instanceof HTMLTextAreaElement ? document.activeElement : target;
    pressTypingKey(active, ch);
  }
}

function caretOf(input: HTMLTextAreaElement): [number, number] {
  return [input.selectionStart ?? 0, input.selectionEnd ?? 0];
}

function activeBlockInput(container: HTMLElement): HTMLTextAreaElement {
  const el = container.querySelector<HTMLTextAreaElement>('textarea[data-block-input]');
  if (!el) throw new Error('Expected an active block textarea');
  return el;
}

function focusBlock(container: HTMLElement, blockId: string): HTMLTextAreaElement {
  const row = container.querySelector<HTMLElement>(`[data-block-id="${blockId}"]`);
  if (!row) throw new Error(`Block row not found: ${blockId}`);
  fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
  const input = row.querySelector<HTMLTextAreaElement>(`textarea[data-block-input="${blockId}"]`);
  if (!input) throw new Error(`Block input not found after click: ${blockId}`);
  return input;
}

describe('BlockOutliner: preserving keystrokes typed immediately after Enter during block split', () => {
  let previousRunEditorCommand: ReturnType<typeof useAppStore.getState>['runEditorCommand'];
  let pendingCommands: PendingCommand[];
  let appliedCommands: Array<{ pageId: string; command: EditorCommand }>;
  let nextCreatedId: number;

  beforeEach(() => {
    pendingCommands = [];
    appliedCommands = [];
    nextCreatedId = 1;
    previousRunEditorCommand = useAppStore.getState().runEditorCommand;
  });

  afterEach(async () => {
    cleanup();
    // (What a test left unanswered ends with it: the next one opens the same page.)
    await act(async () => {
      while (pendingCommands.length > 0) {
        pendingCommands.shift()!.reject(new Error('the test is over'));
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
    });
    useAppStore.setState({ runEditorCommand: previousRunEditorCommand });
    vi.restoreAllMocks();
  });

  /**
   * Mounts `BlockOutliner` backed by a controllable `runEditorCommand` queue where `splitBlock`
   * (and optionally `updateBlock`) stays pending until the test explicitly resolves or rejects it.
   */
  function renderOutliner(
    initialBlocks: EditorBlock[],
    options: { holdUpdateBlock?: boolean; initialPageId?: string } = {},
  ) {
    let currentBlocks = initialBlocks.map((b) => ({ ...b }));
    let setBlocksExternal: ((next: EditorBlock[]) => void) | null = null;
    let setPageExternal: ((nextPageId: string, nextBlocks: EditorBlock[]) => void) | null = null;

    const applyToState = (command: EditorCommand): EditorStateResult => {
      const blocksBefore = currentBlocks;
      if (command.type === 'updateBlock') {
        currentBlocks = currentBlocks.map((b) =>
          b.id === command.blockId ? { ...b, text: command.text } : b,
        );
      } else if (command.type === 'splitBlock') {
        const idx = currentBlocks.findIndex((b) => b.id === command.blockId);
        if (idx >= 0) {
          const cur = currentBlocks[idx]!;
          const clamped = Math.max(0, Math.min(cur.text.length, command.offset));
          const before = cur.text.slice(0, clamped);
          const after = cur.text.slice(clamped);
          const created = makeBlock(`blk-new-${nextCreatedId++}`, after, {
            indent: cur.indent,
            isTask: cur.isTask,
          });
          currentBlocks = [
            ...currentBlocks.slice(0, idx),
            { ...cur, text: before },
            created,
            ...currentBlocks.slice(idx + 1),
          ];
        }
      } else if (command.type === 'mergeWithPrevious') {
        const idx = currentBlocks.findIndex((b) => b.id === command.blockId);
        const [above, cur] = [currentBlocks[idx - 1]!, currentBlocks[idx]!];
        currentBlocks = [
          ...currentBlocks.slice(0, idx - 1),
          { ...above, text: `${above.text}${cur.text}` },
          ...currentBlocks.slice(idx + 1),
        ];
      } else if (command.type === 'deleteBlock') {
        currentBlocks = currentBlocks.filter((b) => b.id !== command.blockId);
      }
      setBlocksExternal?.(currentBlocks);
      return {
        pageId: options.initialPageId ?? 'page-1',
        mode: 'outline',
        source: currentBlocks.map((b) => `- ${b.text}`).join('\n'),
        blocks: currentBlocks,
        changes: blockChanges(blocksBefore, currentBlocks),
      };
    };

    const runEditorCommand = vi.fn(
      (pageId: string, command: EditorCommand): Promise<EditorStateResult | null> => {
        appliedCommands.push({ pageId, command });
        const shouldHold =
          command.type === 'splitBlock' ||
          (options.holdUpdateBlock === true && command.type === 'updateBlock');
        if (!shouldHold) {
          return Promise.resolve(applyToState(command));
        }
        return new Promise<EditorStateResult | null>((resolve, reject) => {
          pendingCommands.push({
            pageId,
            command,
            resolve: (override) => {
              if (override !== undefined) {
                resolve(override);
              } else {
                resolve(applyToState(command));
              }
            },
            reject,
          });
        });
      },
    );

    useAppStore.setState({ runEditorCommand });

    function Harness() {
      const [pageState, setPageState] = useState({
        pageId: options.initialPageId ?? 'page-1',
        blocks: currentBlocks,
      });
      setBlocksExternal = (next) =>
        setPageState((prev) => ({
          ...prev,
          blocks: next,
        }));
      setPageExternal = (nextPageId, nextBlocks) => {
        currentBlocks = nextBlocks;
        setPageState({ pageId: nextPageId, blocks: nextBlocks });
      };
      return <BlockOutliner pageId={pageState.pageId} pageTitle="Test" blocks={pageState.blocks} />;
    }

    const rendered = render(<Harness />);

    const resolveNextPending = async (type?: EditorCommand['type']) => {
      const idx = type
        ? pendingCommands.findIndex((entry) => entry.command.type === type)
        : 0;
      if (idx < 0) throw new Error(`No pending command${type ? ` of type ${type}` : ''}`);
      const [entry] = pendingCommands.splice(idx, 1);
      await act(async () => {
        entry!.resolve(undefined as unknown as EditorStateResult | null);
        await Promise.resolve();
      });
    };

    const resolveNextWith = async (result: EditorStateResult | null) => {
      const entry = pendingCommands.shift();
      if (!entry) throw new Error('No pending command');
      await act(async () => {
        entry.resolve(result);
        await Promise.resolve();
      });
    };

    const rejectNextPending = async (error: Error) => {
      const entry = pendingCommands.shift();
      if (!entry) throw new Error('No pending command');
      await act(async () => {
        entry.reject(error);
        await Promise.resolve();
      });
    };

    const switchPage = (nextPageId: string, nextBlocks: EditorBlock[]) => {
      act(() => {
        setPageExternal?.(nextPageId, nextBlocks);
      });
    };

    return {
      ...rendered,
      getBlocks: () => currentBlocks,
      resolveNextPending,
      resolveNextWith,
      rejectNextPending,
      switchPage,
    };
  }

  it('preserves fast typing with Polish diacritics after Enter at end of block while splitBlock is pending', async () => {
    const { container, getBlocks, resolveNextPending } = renderOutliner([
      makeBlock('b1', 'Pierwszy blok'),
    ]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(input.value.length, input.value.length);

    // Press Enter — splitBlock RPC stays pending
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );

    // Fast real typing arrives before splitBlock resolves
    typeFast(input, 'Żółć gęślą');

    // Old block's textarea must remain uncorrupted while split is in flight
    expect(input.value).toBe('Pierwszy blok');

    // Now splitBlock resolves
    await resolveNextPending('splitBlock');

    // New block is focused with the buffered Polish text and caret at the end
    const newInput = activeBlockInput(container);
    expect(newInput.dataset.blockInput).toBe('blk-new-1');
    expect(newInput).toHaveFocus();
    expect(newInput.value).toBe('Żółć gęślą');
    expect(caretOf(newInput)).toEqual(['Żółć gęślą'.length, 'Żółć gęślą'.length]);

    // Old block stays clean in rendered view and backend state
    expect(getBlocks().find((b) => b.id === 'b1')?.text).toBe('Pierwszy blok');
    expect(container.querySelector('[data-block-id="b1"]')?.textContent).toContain('Pierwszy blok');
    expect(container.querySelector('[data-block-id="b1"]')?.textContent).not.toContain('Żółć');

    // Continued typing appends right after the preserved characters and persists cleanly on blur
    typeFast(newInput, ' jaźń');
    expect(newInput.value).toBe('Żółć gęślą jaźń');
    fireEvent.blur(newInput);

    await waitFor(() => {
      expect(getBlocks().map((b) => b.text)).toEqual(['Pierwszy blok', 'Żółć gęślą jaźń']);
    });
  });

  it('preserves keystrokes typed while flushTextIfDirty (updateBlock) and splitBlock are both pending', async () => {
    const { container, getBlocks, resolveNextPending } = renderOutliner(
      [makeBlock('b1', 'Start')],
      { holdUpdateBlock: true },
    );

    const input = focusBlock(container, 'b1');
    fireEvent.change(input, { target: { value: 'Start dopisek', selectionStart: 13, selectionEnd: 13 } });
    input.setSelectionRange(13, 13);

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'updateBlock')).toBe(true),
    );

    // Type during updateBlock (before splitBlock has even been sent)
    typeFast(input, 'Ąćę ');
    await resolveNextPending('updateBlock');

    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );
    // Type more while splitBlock is in flight
    typeFast(input, 'łńóśźż');
    await resolveNextPending('splitBlock');

    const newInput = activeBlockInput(container);
    expect(newInput.dataset.blockInput).toBe('blk-new-1');
    expect(newInput.value).toBe('Ąćę łńóśźż');
    expect(caretOf(newInput)).toEqual(['Ąćę łńóśźż'.length, 'Ąćę łńóśźż'.length]);
    expect(getBlocks().find((b) => b.id === 'b1')?.text).toBe('Start dopisek');
  });

  it('prepends fast typing before the moved tail when splitting in the middle of a block', async () => {
    const { container, getBlocks, resolveNextPending } = renderOutliner([
      makeBlock('b1', 'ZażółćGęślą'),
    ]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(6, 6); // Between "Zażółć" and "Gęślą"

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );

    // Fast typing arrives before splitBlock resolves
    typeFast(input, 'Żółw ');

    // Old block stays clean during pending split
    expect(input.value).toBe('ZażółćGęślą');

    await resolveNextPending('splitBlock');

    const newInput = activeBlockInput(container);
    expect(newInput.dataset.blockInput).toBe('blk-new-1');
    expect(newInput).toHaveFocus();
    expect(newInput.value).toBe('Żółw Gęślą');
    // Caret sits right after the typed characters and right before the moved tail
    expect(caretOf(newInput)).toEqual(['Żółw '.length, 'Żółw '.length]);

    // Old block keeps only the prefix before the split offset
    expect(getBlocks().find((b) => b.id === 'b1')?.text).toBe('Zażółć');
    expect(container.querySelector('[data-block-id="b1"]')?.textContent).toBe('Zażółć');

    // Subsequent typing inserts right between the buffered prefix and the moved tail
    typeFast(newInput, 'i ');
    expect(newInput.value).toBe('Żółw i Gęślą');
    fireEvent.blur(newInput);

    await waitFor(() => {
      expect(getBlocks().map((b) => b.text)).toEqual(['Zażółć', 'Żółw i Gęślą']);
    });
  });

  it('handles Backspace typed during a pending split: in the new text, and as the join that takes the Enter back', async () => {
    const { container, getBlocks, resolveNextPending } = renderOutliner([
      makeBlock('b1', 'Stary'),
    ]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(input.value.length, input.value.length);

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );

    // Type with a typo and fix it
    typeFast(input, 'Żółx');
    pressTypingKey(input, 'Backspace');
    typeFast(input, 'ć');

    expect(input.value).toBe('Stary');

    await resolveNextPending('splitBlock');

    const newInput = activeBlockInput(container);
    expect(newInput.dataset.blockInput).toBe('blk-new-1');
    expect(newInput.value).toBe('Żółć');
    expect(caretOf(newInput)).toEqual([4, 4]);
    expect(getBlocks().find((b) => b.id === 'b1')?.text).toBe('Stary');

    // Enter, and Backspace at once: the new block goes, and what is typed goes on where it was
    fireEvent.keyDown(newInput, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );
    pressTypingKey(newInput, 'Backspace');
    typeFast(newInput, '!');
    await resolveNextPending('splitBlock');
    await waitFor(() => expect(activeBlockInput(container).value).toBe('Żółć!'));
    expect(getBlocks().map((b) => b.text)).toEqual(['Stary', 'Żółć']);
  });

  it('supports AltGr (Windows Ctrl+Alt) and Option (macOS Alt) Polish diacritics during split', async () => {
    const { container, resolveNextPending } = renderOutliner([makeBlock('b1', 'Linia')]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(input.value.length, input.value.length);
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );

    pressTypingKey(input, 'ą', { ctrlKey: true, altKey: true });
    pressTypingKey(input, 'ż', { altKey: true });
    pressTypingKey(input, 'ł');

    await resolveNextPending('splitBlock');

    const newInput = activeBlockInput(container);
    expect(newInput.dataset.blockInput).toBe('blk-new-1');
    expect(newInput.value).toBe('ążł');
    expect(caretOf(newInput)).toEqual([3, 3]);
  });

  it('preserves direct change/input events (e.g. soft keyboard / paste) including repeated characters', async () => {
    const { container, getBlocks, resolveNextPending } = renderOutliner([
      makeBlock('b1', 'Linia'),
    ]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(input.value.length, input.value.length);
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );

    // Direct change events without keydown (soft keyboard / paste), including identical repeated char
    fireEvent.change(input, { target: { value: 'Liniał' } });
    fireEvent.change(input, { target: { value: 'Liniał' } });
    fireEvent.change(input, { target: { value: 'Liniaó' } });

    await resolveNextPending('splitBlock');

    const newInput = activeBlockInput(container);
    expect(newInput.dataset.blockInput).toBe('blk-new-1');
    expect(newInput.value).toBe('łłó');
    expect(caretOf(newInput)).toEqual([3, 3]);
    expect(getBlocks().find((b) => b.id === 'b1')?.text).toBe('Linia');
  });

  it('keeps IME composition safe when composition spans across splitBlock resolution', async () => {
    const { container, getBlocks, resolveNextPending } = renderOutliner([
      makeBlock('b1', 'AkapitTail'),
    ]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(6, 6);
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );

    // Start an IME composition before splitBlock resolves
    fireEvent.compositionStart(input);
    fireEvent.change(input, { target: { value: "Akapit'Tail" } });

    // splitBlock resolves while IME composition is STILL active — must not destroy composition
    await resolveNextPending('splitBlock');
    expect(container.querySelector('textarea[data-block-input="b1"]')).not.toBeNull();

    // User finishes composing "ć"
    fireEvent.change(input, { target: { value: 'AkapitćTail' } });
    fireEvent.compositionEnd(input, { data: 'ć' });

    const newInput = activeBlockInput(container);
    expect(newInput.dataset.blockInput).toBe('blk-new-1');
    expect(newInput).toHaveFocus();
    expect(newInput.value).toBe('ćTail');
    expect(caretOf(newInput)).toEqual([1, 1]);
    expect(getBlocks().find((b) => b.id === 'b1')?.text).toBe('Akapit');
  });

  it('keeps what was typed in the block it was typed in if splitBlock fails, without leaking to another block', async () => {
    const { container, getBlocks, rejectNextPending } = renderOutliner([
      makeBlock('b1', 'Pierwszy'),
      makeBlock('b2', 'Drugi'),
    ]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(input.value.length, input.value.length);
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );

    typeFast(input, ' dalej');
    expect(input.value).toBe('Pierwszy');

    await rejectNextPending(new Error('disk full'));

    // There is no new block: the letters go on where the caret is
    expect(activeBlockInput(container).dataset.blockInput).toBe('b1');
    expect(activeBlockInput(container).value).toBe('Pierwszy dalej');

    // An unrelated block must NOT receive them
    fireEvent.blur(activeBlockInput(container));
    const secondInput = focusBlock(container, 'b2');
    expect(secondInput.value).toBe('Drugi');
    await waitFor(() => expect(getBlocks().map((b) => b.text)).toEqual(['Pierwszy dalej', 'Drugi']));

    // Typing normally in the original block after failure works cleanly again
    const refocusedFirst = focusBlock(container, 'b1');
    refocusedFirst.setSelectionRange(refocusedFirst.value.length, refocusedFirst.value.length);
    typeFast(refocusedFirst, ' OK');
    expect(refocusedFirst.value).toBe('Pierwszy dalej OK');
  });

  it('cleans up pending buffer cleanly on unmount or page switch while splitBlock is pending', async () => {
    // 1. Unmount while splitBlock is pending
    const first = renderOutliner([makeBlock('b1', 'Pierwszy')]);
    const input = focusBlock(first.container, 'b1');
    input.setSelectionRange(input.value.length, input.value.length);
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );
    typeFast(input, 'PoOdmontowaniu');

    first.unmount();
    // Resolving after unmount must not throw or leak state
    await first.resolveNextPending('splitBlock');

    // 2. Page switch while splitBlock is pending
    const second = renderOutliner([makeBlock('p1-b1', 'Strona 1')], {
      initialPageId: 'page-1',
    });
    const input2 = focusBlock(second.container, 'p1-b1');
    input2.setSelectionRange(input2.value.length, input2.value.length);
    fireEvent.keyDown(input2, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );
    typeFast(input2, 'NieWycieka');

    second.switchPage('page-2', [makeBlock('p2-b1', 'Strona 2')]);
    await second.resolveNextWith({
      pageId: 'page-1',
      mode: 'outline',
      source: '- Strona 1\n- ',
      blocks: [makeBlock('p1-b1', 'Strona 1'), makeBlock('p1-new', '')],
      changes: [{ blockId: 'p1-new', to: '' }],
    });

    // Unrelated block on page-2 stays untouched and clean
    const page2Input = focusBlock(second.container, 'p2-b1');
    expect(page2Input.value).toBe('Strona 2');
    expect(appliedCommands.some((c) => c.pageId === 'page-2')).toBe(false);
  });

  it('handles IME composition finishing before splitBlock resolves (including WebKit trailing input) and ignores composing Enter', async () => {
    const { container, getBlocks, resolveNextPending } = renderOutliner([
      makeBlock('b1', 'Tekst'),
    ]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(input.value.length, input.value.length);

    // Enter while composing must NOT trigger a split
    fireEvent.compositionStart(input);
    const composingEnter = new KeyboardEvent('keydown', {
      key: 'Enter',
      bubbles: true,
      cancelable: true,
    });
    Object.defineProperty(composingEnter, 'isComposing', { value: true });
    act(() => {
      input.dispatchEvent(composingEnter);
    });
    expect(pendingCommands).toHaveLength(0);
    fireEvent.compositionEnd(input);

    // Real Enter triggers split; then WebKit-style compositionEnd(data) followed by trailing change
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );

    fireEvent.compositionStart(input);
    fireEvent.compositionEnd(input, { data: 'ź' });
    // Trailing WebKit input carrying the same committed text must NOT duplicate 'ź'
    fireEvent.change(input, { target: { value: 'Tekstź' } });
    typeFast(input, 'dźbło');

    await resolveNextPending('splitBlock');

    const newInput = activeBlockInput(container);
    expect(newInput.dataset.blockInput).toBe('blk-new-1');
    expect(newInput.value).toBe('źdźbło');
    expect(caretOf(newInput)).toEqual([6, 6]);
    expect(getBlocks().find((b) => b.id === 'b1')?.text).toBe('Tekst');
  });

  it('chains a second rapid Enter typed while the first splitBlock is still pending', async () => {
    const { container, getBlocks, resolveNextPending } = renderOutliner([
      makeBlock('b1', 'PierwszyOgon'),
    ]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(8, 8); // "Pierwszy|Ogon"
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );

    // Type second line, press Enter again, and type third line before RPC 1 returns
    typeFast(input, 'Drugi');
    fireEvent.keyDown(input, { key: 'Enter' });
    typeFast(input, 'Trzeci ');

    // Resolve first split, then resolve the chained second split
    await resolveNextPending('splitBlock');
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );
    await resolveNextPending('splitBlock');

    const newInput = activeBlockInput(container);
    expect(newInput.dataset.blockInput).toBe('blk-new-2');
    expect(newInput).toHaveFocus();
    expect(newInput.value).toBe('Trzeci Ogon');
    expect(caretOf(newInput)).toEqual(['Trzeci '.length, 'Trzeci '.length]);
    expect(getBlocks().map((b) => b.text)).toEqual(['Pierwszy', 'Drugi', 'Ogon']);
  });

  it('saves what was typed for the new block when the user clicks another block before splitBlock resolves', async () => {
    const { container, getBlocks, resolveNextPending } = renderOutliner([
      makeBlock('b1', 'Pierwszy'),
      makeBlock('b2', 'Inny blok'),
    ]);

    const input = focusBlock(container, 'b1');
    input.setSelectionRange(input.value.length, input.value.length);
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'splitBlock')).toBe(true),
    );
    typeFast(input, 'Przerwane');

    // User clicks b2 before splitBlock finishes
    fireEvent.blur(input);
    const otherInput = focusBlock(container, 'b2');
    expect(otherInput.value).toBe('Inny blok');

    // splitBlock resolves later — must NOT steal focus from b2 or leak buffered text
    await resolveNextPending('splitBlock');
    expect(activeBlockInput(container).dataset.blockInput).toBe('b2');
    expect(activeBlockInput(container).value).toBe('Inny blok');
    await waitFor(() =>
      expect(getBlocks().map((b) => b.text)).toEqual(['Pierwszy', 'Przerwane', 'Inny blok']),
    );
  });

  it('goes on in the block that holds the text if the split is not taken due to a draftKeptAs conflict', async () => {
    const { container, resolveNextWith, switchPage } = renderOutliner(
      [makeBlock('b1', 'Stara wersja'), makeBlock('b2', 'Drugi')],
      { holdUpdateBlock: true },
    );

    const input = focusBlock(container, 'b1');
    fireEvent.change(input, { target: { value: 'Moja wersja', selectionStart: 11, selectionEnd: 11 } });
    input.setSelectionRange(11, 11);

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(pendingCommands.some((c) => c.command.type === 'updateBlock')).toBe(true),
    );
    typeFast(input, ' i dalej');

    // Simulate backend conflict (`draftKeptAs`) aborting the split
    const blocks = [
      makeBlock('b1', 'Zewnętrzna'),
      makeBlock('b-kept', 'Moja wersja'),
      makeBlock('b2', 'Drugi'),
    ];
    switchPage('page-1', blocks);
    await resolveNextWith({
      pageId: 'page-1',
      mode: 'outline',
      source: '- Zewnętrzna\n- Moja wersja\n- Drugi',
      blocks,
      draftKeptAs: 'b-kept',
    });

    // The block kept beside the changed one has the typing; b2 has nothing of it
    expect(activeBlockInput(container).dataset.blockInput).toBe('b-kept');
    expect(activeBlockInput(container).value).toBe('Moja wersja i dalej');
    const secondInput = focusBlock(container, 'b2');
    expect(secondInput.value).toBe('Drugi');
  });
});
