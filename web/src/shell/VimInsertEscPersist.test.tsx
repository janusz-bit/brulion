import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import type { RpcTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

const POLISH = 'ŻÓŁW ąćęłńóśźż';

/**
 * The mock transport, with every `editor.command` it receives written down. A block typed as
 * "TODO …" reads without the marker afterwards, as in the real shell.
 */
function recordingTransport() {
  const inner = createMockTransport();
  const commands: Array<Record<string, unknown>> = [];
  const transport: RpcTransport = {
    kind: inner.kind,
    subscribe: (listener) => inner.subscribe(listener),
    dispose: () => inner.dispose?.(),
    call: ((method: string, params: unknown) => {
      if (method === 'editor.command') {
        const cmd = (params as { command?: Record<string, unknown> }).command;
        if (cmd) commands.push(cmd);
        if (cmd?.type === 'updateBlock' && String(cmd.text).startsWith('TODO ')) {
          const command = { ...cmd, text: String(cmd.text).slice('TODO '.length) };
          return (inner.call as (m: string, p: unknown) => Promise<unknown>)(method, {
            ...(params as object),
            command,
          });
        }
      }
      return (inner.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as RpcTransport['call'],
  };
  return { transport, commands };
}

async function openPageWithVim() {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
  const { transport, commands } = recordingTransport();
  render(<App client={new BrulionClient(transport)} />);
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('tab-strip')).getByRole('button', { name: 'Nocny 2 — założenia' }),
  );
  const pageView = await screen.findByTestId('page-view');
  const vimBtn = screen.getByTestId('statusbar-vim-btn');
  // The store outlives a test: toggle Vim on only when an earlier test left it off.
  if (vimBtn.getAttribute('aria-pressed') !== 'true') fireEvent.click(vimBtn);
  await waitFor(() => expect(vimBtn).toHaveAttribute('aria-pressed', 'true'));
  const row = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-3"]')!;
  fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
  // The field is looked up on every use: focusing the block may swap the element.
  const field = () => row.querySelector<HTMLTextAreaElement>('textarea[data-block-input="p-n2-3"]')!;
  await waitFor(() => expect(document.activeElement).toBe(field()));
  return { field, commands };
}

describe('Vim insert mode keeps what was typed on Esc', () => {
  for (const enter of ['i', 'a'] as const) {
    it(`persists Polish text typed after \`${enter}\` when Esc returns to normal mode`, async () => {
      const { field, commands } = await openPageWithVim();
      await waitFor(() => expect(useAppStore.getState().vimMode).toBe('normal'));
      const before = field().value;

      fireEvent.keyDown(field(), { key: enter });
      await waitFor(() => expect(useAppStore.getState().vimMode).toBe('insert'));

      const typed = `${before}${POLISH}`;
      fireEvent.change(field(), { target: { value: typed, selectionStart: typed.length } });
      expect(field().value).toBe(typed);
      commands.length = 0;

      fireEvent.keyDown(field(), { key: 'Escape' });
      await waitFor(() => expect(useAppStore.getState().vimMode).toBe('normal'));

      // The block was saved with the typed text, and the field still shows it.
      await waitFor(() => {
        expect(
          commands.some(
            (c) => c.type === 'updateBlock' && c.blockId === 'p-n2-3' && c.text === typed,
          ),
        ).toBe(true);
      });
      await waitFor(() => expect(field().value).toBe(typed));
    });
  }

  it('shows a task typed with its marker as the note reads it, and types on in it', async () => {
    const { field, commands } = await openPageWithVim();
    const isWritten = async (text: string, baseText: string) => {
      await waitFor(() =>
        expect(commands.filter((c) => c.type === 'updateBlock')).toEqual([
          { type: 'updateBlock', blockId: 'p-n2-3', text, baseText },
        ]),
      );
      commands.length = 0;
    };
    const before = field().value;
    fireEvent.keyDown(field(), { key: 'i' });
    await waitFor(() => expect(useAppStore.getState().vimMode).toBe('insert'));
    commands.length = 0;
    fireEvent.change(field(), { target: { value: `TODO ${POLISH}` } });
    field().setSelectionRange(9, 9);
    fireEvent.keyDown(field(), { key: 'Escape' });
    // The marker is the block's now, and the caret stays at its letter: Esc goes one back.
    await waitFor(() => expect(field().value).toBe(POLISH));
    await waitFor(() => expect(field().selectionStart).toBe(3));
    await isWritten(`TODO ${POLISH}`, before);

    fireEvent.keyDown(field(), { key: 'i' });
    await waitFor(() => expect(useAppStore.getState().vimMode).toBe('insert'));
    fireEvent.change(field(), { target: { value: `${POLISH} i ryba` } });
    fireEvent.keyDown(field(), { key: 'Escape' });
    await isWritten(`${POLISH} i ryba`, POLISH);
    fireEvent.keyDown(field(), { key: 'j' });
    await waitFor(() => expect(document.activeElement).not.toBe(field()));
    expect(commands.filter((c) => c.type === 'updateBlock')).toEqual([]);
  });

  it('does not write anything when nothing was typed in insert mode', async () => {
    const { field, commands } = await openPageWithVim();
    fireEvent.keyDown(field(), { key: 'i' });
    await waitFor(() => expect(useAppStore.getState().vimMode).toBe('insert'));
    const before = field().value;
    commands.length = 0;
    fireEvent.keyDown(field(), { key: 'Escape' });
    await waitFor(() => expect(useAppStore.getState().vimMode).toBe('normal'));
    expect(commands.filter((c) => c.type === 'updateBlock')).toEqual([]);
    expect(field().value).toBe(before);
  });
});
