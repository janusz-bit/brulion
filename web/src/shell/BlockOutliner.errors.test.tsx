import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { blockChanges, type EditorBlock, type EditorCommand, type EditorStateResult } from '@/rpc';
import type { ToastItem } from '@/components';
import { useAppStore } from '@/store/appStore';
import { BlockOutliner, type BlockOutlinerProps } from './BlockOutliner';

/**
 * Commands the outliner fires without waiting on them (a drop, the delete of an empty block on
 * blur, the AI writing dialog's apply, the unfold of a find match, the task / date menus…) must
 * say so in a danger toast when `editor.command` fails, and never leave an unhandled rejection.
 */

const POLISH_ERROR = 'Zażółć gęślą jaźń — ąćęłńóśźż';
const GENERATED = 'Wygenerowany tekst: źdźbło, żółw i łódź';

function makeBlock(id: string, text: string, overrides: Partial<EditorBlock> = {}): EditorBlock {
  return { id, indent: 0, text, hasChildren: false, ...overrides };
}

function makePointerEvent(
  type: string,
  init: {
    clientX?: number;
    clientY?: number;
    pointerId?: number;
    buttons?: number;
    shiftKey?: boolean;
  } = {},
): MouseEvent {
  const ev = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    button: 0,
    buttons: init.buttons ?? 1,
    clientX: init.clientX ?? 0,
    clientY: init.clientY ?? 0,
    shiftKey: init.shiftKey ?? false,
  });
  Object.defineProperty(ev, 'pointerType', { value: 'mouse' });
  Object.defineProperty(ev, 'pointerId', { value: init.pointerId ?? 1 });
  return ev;
}

/** Lets pending promise callbacks (and their unhandled-rejection reports) run. */
async function settle() {
  await act(async () => {
    for (let i = 0; i < 5; i += 1) {
      await new Promise<void>((resolve) => setTimeout(resolve, 0));
    }
  });
}

describe('BlockOutliner: failures of fire-and-forget commands', () => {
  let saved: Partial<ReturnType<typeof useAppStore.getState>>;
  let commands: EditorCommand[];
  let failing: Set<EditorCommand['type']>;
  let toasts: ToastItem[];
  let unhandled: unknown[];
  const onNodeUnhandled = (reason: unknown) => {
    unhandled.push(reason);
  };
  const onWindowUnhandled = (event: PromiseRejectionEvent) => {
    unhandled.push(event.reason);
    event.preventDefault();
  };

  beforeEach(() => {
    const s = useAppStore.getState();
    saved = {
      runEditorCommand: s.runEditorCommand,
      pushToast: s.pushToast,
      writingDialog: s.writingDialog,
    };
    commands = [];
    failing = new Set();
    toasts = [];
    unhandled = [];
    process.on('unhandledRejection', onNodeUnhandled);
    window.addEventListener('unhandledrejection', onWindowUnhandled);
    useAppStore.setState({
      pushToast: vi.fn((toast: ToastItem) => {
        toasts.push(toast);
      }),
    });
  });

  afterEach(async () => {
    await settle();
    process.off('unhandledRejection', onNodeUnhandled);
    window.removeEventListener('unhandledrejection', onWindowUnhandled);
    cleanup();
    useAppStore.setState(saved);
    vi.restoreAllMocks();
  });

  /** Mounts the outliner over blocks that the mocked `editor.command` keeps up to date. */
  function renderOutliner(initial: EditorBlock[], props: Partial<BlockOutlinerProps> = {}) {
    let current = initial.map((b) => ({ ...b }));
    let push: ((next: EditorBlock[]) => void) | null = null;
    let nextId = 1;
    const apply = (command: EditorCommand) => {
      if (command.type === 'updateBlock') {
        current = current.map((b) => (b.id === command.blockId ? { ...b, text: command.text } : b));
      } else if (command.type === 'splitBlock') {
        const idx = current.findIndex((b) => b.id === command.blockId);
        const cur = current[idx]!;
        const created = makeBlock(`blk-new-${nextId++}`, cur.text.slice(command.offset), {
          indent: cur.indent,
        });
        current = [
          ...current.slice(0, idx),
          { ...cur, text: cur.text.slice(0, command.offset) },
          created,
          ...current.slice(idx + 1),
        ];
      } else if (command.type === 'insertBlockAfter') {
        const idx = current.findIndex((b) => b.id === command.afterBlockId);
        current = [
          ...current.slice(0, idx + 1),
          makeBlock(`blk-new-${nextId++}`, command.text ?? '', { indent: command.indent }),
          ...current.slice(idx + 1),
        ];
      }
      push?.(current);
    };
    useAppStore.setState({
      runEditorCommand: vi.fn(async (pageId: string, command: EditorCommand) => {
        commands.push(command);
        if (failing.has(command.type)) {
          throw new Error(POLISH_ERROR);
        }
        const before = current;
        apply(command);
        return {
          pageId,
          mode: 'outline',
          source: current.map((b) => `- ${b.text}`).join('\n'),
          blocks: current,
          changes: blockChanges(before, current),
        } as EditorStateResult;
      }),
    });
    function Harness() {
      const [blocks, setBlocks] = useState(current);
      push = setBlocks;
      return <BlockOutliner pageId="page-1" pageTitle="Notatka" blocks={blocks} {...props} />;
    }
    return { ...render(<Harness />), getBlocks: () => current };
  }

  function dangerToasts() {
    return toasts.filter((t) => t.tone === 'danger');
  }

  function expectDangerToast() {
    const danger = dangerToasts();
    expect(danger.length).toBeGreaterThan(0);
    expect(danger[danger.length - 1]!.message).toContain(POLISH_ERROR);
  }

  function dragBullet(container: HTMLElement, blockId: string) {
    const handle = container.querySelector<HTMLElement>(`[data-testid="block-handle-${blockId}"]`)!;
    fireEvent(handle, makePointerEvent('pointerdown', { clientX: 10, clientY: 10 }));
    fireEvent(window, makePointerEvent('pointermove', { clientX: 10, clientY: 60 }));
    fireEvent(window, makePointerEvent('pointermove', { clientX: 10, clientY: 80 }));
    fireEvent(window, makePointerEvent('pointerup', { clientX: 10, clientY: 80, buttons: 0 }));
  }

  it('a failed drop of one block (moveBlockTo) shows a danger toast, no unhandled rejection', async () => {
    failing.add('moveBlockTo');
    const { container } = renderOutliner([
      makeBlock('b1', 'Pierwszy — żółw'),
      makeBlock('b2', 'Drugi — łódź'),
    ]);
    dragBullet(container, 'b1');
    await settle();
    expect(commands.some((c) => c.type === 'moveBlockTo')).toBe(true);
    expectDangerToast();
    expect(unhandled).toEqual([]);
  });

  it('a failed drop of a selected range (moveRange) shows a danger toast, no unhandled rejection', async () => {
    failing.add('moveRange');
    const { container } = renderOutliner([
      makeBlock('b1', 'Pierwszy — żółw'),
      makeBlock('b2', 'Drugi — łódź'),
      makeBlock('b3', 'Trzeci — źdźbło'),
    ]);
    // Shift + press on the bullets selects the range b1..b2.
    for (const id of ['b1', 'b2']) {
      fireEvent(
        screen.getByTestId(`block-handle-${id}`),
        makePointerEvent('pointerdown', { shiftKey: true }),
      );
    }
    await waitFor(() => expect(container.querySelectorAll('.block-row--selected')).toHaveLength(2));
    dragBullet(container, 'b1');
    await settle();
    expect(commands.some((c) => c.type === 'moveRange')).toBe(true);
    expectDangerToast();
    expect(unhandled).toEqual([]);
  });

  it('a failed delete of an empty block on blur shows a danger toast, no unhandled rejection', async () => {
    failing.add('deleteBlock');
    const { container } = renderOutliner([
      makeBlock('b1', 'Zażółć'),
      makeBlock('b2', 'Drugi'),
    ]);
    const row = container.querySelector<HTMLElement>('[data-block-id="b1"]')!;
    fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
    const input = row.querySelector<HTMLTextAreaElement>('textarea[data-block-input="b1"]')!;
    input.setSelectionRange(input.value.length, input.value.length);
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(container.querySelector('textarea[data-block-input="blk-new-1"]')).not.toBeNull(),
    );
    fireEvent.blur(container.querySelector('textarea[data-block-input="blk-new-1"]')!);
    await settle();
    expect(commands.some((c) => c.type === 'deleteBlock')).toBe(true);
    expectDangerToast();
    expect(unhandled).toEqual([]);
  });

  it('a failed unfold of a find match shows a danger toast, no unhandled rejection', async () => {
    failing.add('toggleBlockFold');
    renderOutliner(
      [
        makeBlock('p', 'Rodzic', { hasChildren: true, collapsed: true }),
        makeBlock('c', 'Ukryty gęślą', { indent: 1 }),
      ],
      { findQuery: 'gęślą', activeFindGlobalIndex: 0 },
    );
    await settle();
    expect(commands.some((c) => c.type === 'toggleBlockFold')).toBe(true);
    expectDangerToast();
    expect(unhandled).toEqual([]);
  });

  async function openAiWriting(blockId: string) {
    fireEvent.click(screen.getByTestId(`block-actions-${blockId}`));
    fireEvent.click(await screen.findByTestId('block-menu-ai-writing'));
    await waitFor(() => expect(useAppStore.getState().writingDialog?.open).toBe(true));
    return useAppStore.getState().writingDialog!;
  }

  for (const which of ['replace', 'insert-below'] as const) {
    const failingType = which === 'replace' ? 'updateBlock' : 'insertBlockAfter';

    it(`a failed AI writing "${which}" shows a danger toast and keeps the generated text`, async () => {
      failing.add(failingType);
      const writeText = vi.fn(async () => {});
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: { writeText },
      });
      renderOutliner([makeBlock('b1', 'Źródło — żółw')]);
      const dialog = await openAiWriting('b1');
      act(() => {
        if (which === 'replace') dialog.onApplyReplace!(GENERATED);
        else dialog.onApplyInsertBelow!(GENERATED);
        // The dialog closes right after handing the text over (WritingDialog).
        useAppStore.getState().closeWritingDialog();
      });
      await settle();
      expect(commands.some((c) => c.type === failingType)).toBe(true);
      expectDangerToast();
      expect(unhandled).toEqual([]);

      // The generated text is not lost: the toast stays until dismissed and copies it.
      const toast = dangerToasts().at(-1)!;
      expect(toast.durationMs).toBe(0);
      expect(toast.onAction).toBeTypeOf('function');
      await act(async () => {
        toast.onAction!();
        await Promise.resolve();
      });
      expect(writeText).toHaveBeenCalledWith(GENERATED);
    });

    it(`a successful AI writing "${which}" applies the text without an error toast`, async () => {
      const { getBlocks } = renderOutliner([makeBlock('b1', 'Źródło — żółw')]);
      const dialog = await openAiWriting('b1');
      act(() => {
        if (which === 'replace') dialog.onApplyReplace!(GENERATED);
        else dialog.onApplyInsertBelow!(GENERATED);
        useAppStore.getState().closeWritingDialog();
      });
      await settle();
      expect(useAppStore.getState().writingDialog).toBeNull();
      expect(dangerToasts()).toEqual([]);
      expect(unhandled).toEqual([]);
      const texts = getBlocks().map((b) => b.text);
      expect(texts).toEqual(
        which === 'replace' ? [GENERATED] : ['Źródło — żółw', GENERATED],
      );
    });
  }
});
