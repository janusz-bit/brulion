import { act, cleanup, fireEvent, render } from '@testing-library/react';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type EditorBlock,
  type EditorCommand,
  type RpcMethodName,
  type RpcTransport,
} from '@/rpc';
import { BlockOutliner } from '@/shell/BlockOutliner';
import { useAppStore } from '@/store/appStore';

/**
 * A note in the outliner over a shell whose answers the test lets through: a command is carried out
 * when it comes, and its answer waits (a long note, a busy machine). Keys are pressed as a browser
 * presses them: the field that has the keyboard then gets them, or nobody.
 */

export const PAGE = 'page-nocny2';
/** Another page of the notebook. */
export const NEXT_PAGE = 'page-tauri';
const state = useAppStore.getState;

interface Waiting {
  command: EditorCommand;
  answer: () => void;
}

export class OutlinerShell {
  readonly base = createMockTransport({ language: 'en' });
  /** The commands carried out or refused, in the order they came. */
  readonly commands: EditorCommand[] = [];
  /** Those whose answer waits. */
  waiting: Waiting[] = [];
  /** Whether a command waits for `answer`; it is answered at once otherwise. */
  holds: (command: EditorCommand) => boolean = () => true;
  /** Whether a command is refused, the note left as it is. */
  refuses: (command: EditorCommand) => boolean = () => false;
  /** An encrypted note whose time is over: a command is carried out, its answer has no text. */
  locks: (command: EditorCommand) => boolean = () => false;
  /**
   * As the shell does and the mock does not: a task's mark typed before a block's text is the
   * block's own, which reads without it, and a task that is ticked gets its date.
   */
  readsMarks = false;

  transport(): RpcTransport {
    return {
      ...this.base,
      call: (async (method: RpcMethodName, params: { pageId: string; command?: EditorCommand }) => {
        const { command, pageId } = params;
        if (method === 'page.read') {
          return this.idsOf(pageId).answer(await this.base.call(method, params));
        }
        if (method !== 'editor.command' || !command) return this.base.call(method, params as never);
        this.commands.push(command);
        const outcome = (
          this.refuses(command)
            ? Promise.reject(new Error('dysk pełny'))
            : this.carryOut(pageId, this.idsOf(pageId).ask(command))
        ).then(
          (value) => ({ value }),
          (error: unknown) => ({ error }),
        );
        if (this.holds(command)) {
          await new Promise<void>((resolve) => this.waiting.push({ command, answer: resolve }));
        }
        const done = await outcome;
        if ('error' in done) throw done.error;
        const answer = this.idsOf(pageId).answer(done.value);
        return this.locks(command) ? { ...answer, blocks: [], source: '', locked: true } : answer;
      }) as RpcTransport['call'],
    };
  }

  private readonly ids = new Map<string, BlockIds>();

  private idsOf(pageId: string): BlockIds {
    if (!this.ids.has(pageId)) this.ids.set(pageId, new BlockIds());
    return this.ids.get(pageId)!;
  }

  private async carryOut(pageId: string, command: EditorCommand) {
    // (The mock carries out nothing then, and says nothing.)
    const { blocks: before } = await this.base.call('page.read', { pageId });
    const target = 'blockId' in command ? command.blockId : null;
    if (target !== null && !before.some((b) => b.id === target)) {
      throw new RpcCallError(`Block not found: ${target}`, 'not_found');
    }
    const read = (text: string) => text.replace(/^(?:TODO|\[ \]) /, '');
    if (this.readsMarks && command.type === 'updateBlock') {
      const { text, baseText } = command;
      command = { ...command, text: read(text), baseText: baseText && read(baseText) };
    }
    if (this.readsMarks && command.type === 'toggleBlockTask') {
      const { blockId } = command;
      const { blocks } = await this.base.call('editor.command', { pageId, command });
      const text = `${blocks.find((b) => b.id === blockId)?.text} ✅ 2026-12-24`;
      command = { type: 'updateBlock', blockId, text };
    }
    return this.base.call('editor.command', { pageId, command });
  }

  /** Lets the answer at `at` through (the oldest one). */
  async answer(at = 0) {
    await act(async () => {
      this.waiting.splice(at, 1)[0]?.answer();
      await pause();
    });
  }

  /** Lets every answer through, those of what is sent after them too. */
  async settle() {
    await act(async () => {
      await pause();
    });
    while (this.waiting.length > 0) await this.answer();
  }

  /** The note as an outline: two blanks for each level. */
  async note(pageId = PAGE): Promise<string[]> {
    const { blocks } = await this.base.call('page.read', { pageId });
    return blocks.map((b) => `${'  '.repeat(b.indent)}${b.text}`);
  }
}

/**
 * The ids of a page's blocks as a page of its own has them, `blk-0`, `blk-1`… So the blocks of two
 * pages have the same ones. (The shell's are unique while it runs; nothing here may lean on it.)
 */
class BlockIds {
  private readonly shown = new Map<string, string>();
  private readonly real = new Map<string, string>();

  show = (id: string): string => {
    if (!this.shown.has(id)) {
      const shown = `blk-${this.shown.size}`;
      this.shown.set(id, shown);
      this.real.set(shown, id);
    }
    return this.shown.get(id)!;
  };

  /** `command` with the notebook's ids. */
  ask(command: EditorCommand): EditorCommand {
    const ids = /^(blockId|afterBlockId|beforeBlockId|firstBlockId|lastBlockId)$/;
    return JSON.parse(JSON.stringify(command), (key, value: unknown) =>
      ids.test(key) ? (this.real.get(value as string) ?? value) : value,
    ) as EditorCommand;
  }

  /** An answer with the ids the window sees. */
  answer<T>(answer: T): T {
    const { blocks, focus, draftKeptAs } = answer as {
      blocks?: EditorBlock[];
      focus?: { blockId: string };
      draftKeptAs?: string;
    };
    return {
      ...answer,
      ...(blocks ? { blocks: blocks.map((b) => ({ ...b, id: this.show(b.id) })) } : {}),
      ...(focus ? { focus: { ...focus, blockId: this.show(focus.blockId) } } : {}),
      ...(draftKeptAs ? { draftKeptAs: this.show(draftKeptAs) } : {}),
    };
  }
}

/** A turn of the event loop: what an answer starts is sent by then. */
const pause = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

function Note() {
  const page = useAppStore((s) => s.activePage);
  return page ? <BlockOutliner pageId={page.id} pageTitle={page.title} blocks={page.blocks} /> : null;
}

/** The outliner of a note with `lines`; `nextLines` are those of another page (`showPage`). */
export async function openOutliner(lines: string[], nextLines: string[] = []) {
  const shell = new OutlinerShell();
  shell.holds = () => false;
  await act(() => state().bootstrap(new BrulionClient(shell.transport())));
  for (const [pageId, of] of [[PAGE, lines], [NEXT_PAGE, nextLines]] as const) {
    const content = of.map((line) => `${line.replace(/^( *)/, '$1- ')}\n`).join('');
    await shell.base.call('page.write', { pageId, content });
  }
  await act(() => state().openPage(PAGE));
  const view = render(<Note />);
  shell.commands.length = 0;
  shell.holds = () => true;
  return { shell, ...view };
}

/** Shows a page in the same view, as a tab or a link does: no field is left with a blur. */
export const showPage = (pageId: string) => act(() => state().openPage(pageId));

export function closeOutliner() {
  cleanup();
  state().dispose();
}

/** Opens the block at `row` with the caret at `at` (its end). */
export function openBlock(row: number, at?: number): HTMLTextAreaElement {
  const blocks = document.querySelectorAll<HTMLElement>('[data-block-id]');
  if (activeField()) fireEvent.blur(activeField()!);
  fireEvent.click(blocks[row]!.querySelector('.block-content')!);
  const field = activeField()!;
  const caret = at ?? field.value.length;
  field.setSelectionRange(caret, caret);
  return field;
}

export function activeField(): HTMLTextAreaElement | null {
  const el = document.activeElement;
  return el instanceof HTMLTextAreaElement ? el : null;
}

/** The field with the keyboard, its caret drawn as `|`; `null` when there is none. */
export function shown(): string | null {
  const field = activeField();
  if (!field) return null;
  const { value, selectionStart: at } = field;
  return `${value.slice(0, at)}|${value.slice(at)}`;
}

/** Presses a key as a browser does: `keydown`, and what the field does with it unless prevented. */
export function press(key: string, mods: KeyboardEventInit = {}) {
  const target = document.activeElement ?? document.body;
  if (!fireEvent.keyDown(target, { key, ...mods })) return;
  const field = activeField();
  if (!field || mods.ctrlKey || mods.altKey) return;
  const { value, selectionStart: from, selectionEnd: to } = field;
  const caret = (at: number) => field.setSelectionRange(at, at);
  const write = (start: number, end: number, text: string) =>
    fireEvent.change(field, {
      target: {
        value: `${value.slice(0, start)}${text}${value.slice(end)}`,
        selectionStart: start + text.length,
        selectionEnd: start + text.length,
      },
    });
  if (Array.from(key).length === 1) write(from, to, key);
  else if (key === 'Backspace' && (from !== to || from > 0)) write(from === to ? from - 1 : from, to, '');
  else if (key === 'Delete' && (from !== to || to < value.length)) write(from, from === to ? to + 1 : to, '');
  else if (key === 'Home') caret(0);
  else if (key === 'End') caret(value.length);
  else if (key === 'ArrowLeft') caret(from === to ? Math.max(0, from - 1) : from);
  else if (key === 'ArrowRight') caret(from === to ? Math.min(value.length, to + 1) : to);
}

export function type(text: string) {
  for (const letter of text) press(letter);
}
