import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AgentProposedChange, ApplyProposedChangeArgs } from '@/rpc';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ChatChanges } from './ChatRichCards';

// The desktop path of "Apply" goes through the native `ai_apply_proposed_change` command.
const native = {
  apply: vi.fn<(args: ApplyProposedChangeArgs) => Promise<unknown>>(),
};

function pretendDesktop() {
  window.__TAURI_INTERNALS__ = {
    invoke: async (cmd: string, args?: { args?: ApplyProposedChangeArgs }) =>
      cmd === 'ai_apply_proposed_change' && args?.args ? native.apply(args.args) : undefined,
    transformCallback: () => 0,
    unregisterCallback: () => {},
  } as unknown as typeof window.__TAURI_INTERNALS__;
}

const PAGE = 'page-nocny2';

async function proposalFromNow(after: (before: string) => string): Promise<AgentProposedChange> {
  const client = useAppStore.getState().client!;
  const page = await client.call('page.read', { pageId: PAGE });
  return {
    id: 'chg-conflict',
    pageId: PAGE,
    title: page.title,
    action: 'edit',
    before: page.content,
    after: after(page.content),
    addedLines: 1,
    removedLines: 0,
    summary: 'Dopisz podsumowanie',
    status: 'pending',
  };
}

async function typeIntoNote(extra: string): Promise<string> {
  const client = useAppStore.getState().client!;
  const page = await client.call('page.read', { pageId: PAGE });
  const typed = `${page.content.trimEnd()}\n${extra}\n`;
  await client.call('page.write', { pageId: PAGE, content: typed });
  return typed;
}

async function noteText(): Promise<string> {
  return (await useAppStore.getState().client!.call('page.read', { pageId: PAGE })).content;
}

describe('AI proposals: Apply never writes over a note changed since the proposal', () => {
  afterEach(() => {
    delete window.__TAURI_INTERNALS__;
  });

  beforeEach(async () => {
    native.apply.mockReset();
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ aiChangeConflicts: {}, activeAiStream: null });
  });

  it('browser: refuses with the current text and keeps the newer edits', async () => {
    const change = await proposalFromNow((b) => `${b.trimEnd()}\n- Podsumowanie od AI\n`);
    const typed = await typeIntoNote('- Dopisane ręcznie: żółć');

    const ok = await useAppStore.getState().applyAiProposedChange('t1', 'm1', change);
    expect(ok).toBe(false);
    expect(useAppStore.getState().aiChangeConflicts[change.id]).toBe(typed);
    expect(await noteText()).toBe(typed);

    // Applied explicitly over the note as it is now, it is written and the conflict clears.
    const ok2 = await useAppStore
      .getState()
      .applyAiProposedChange('t1', 'm1', change, { baseContent: typed });
    expect(ok2).toBe(true);
    expect(await noteText()).toBe(change.after);
    expect(useAppStore.getState().aiChangeConflicts[change.id]).toBeUndefined();
  });

  it('browser: an unchanged note is written as before', async () => {
    const change = await proposalFromNow((b) => `${b.trimEnd()}\n- Podsumowanie\n`);
    expect(await useAppStore.getState().applyAiProposedChange('t1', 'm1', change)).toBe(true);
    expect(await noteText()).toBe(change.after);
  });

  it('desktop: sends `before` as the base and records the conflict the backend reports', async () => {
    const change = await proposalFromNow((b) => `${b}\nX\n`);
    pretendDesktop();
    native.apply.mockResolvedValue({
      ok: false,
      pageId: PAGE,
      title: 'Nocny 2',
      conflict: true,
      currentContent: 'Notatka teraz: ąćęłńóśźż\n',
    });

    expect(await useAppStore.getState().applyAiProposedChange('t1', 'm1', change)).toBe(false);
    expect(native.apply).toHaveBeenCalledWith(
      expect.objectContaining({ pageId: PAGE, content: change.after, baseContent: change.before }),
    );
    expect(useAppStore.getState().aiChangeConflicts[change.id]).toBe('Notatka teraz: ąćęłńóśźż\n');
  });

  it('desktop: a new note is created without a base', async () => {
    const change: AgentProposedChange = {
      ...(await proposalFromNow((b) => b)),
      action: 'create',
      before: '',
    };
    pretendDesktop();
    native.apply.mockResolvedValue({ ok: true, pageId: 'Nowa.md', title: 'Nowa' });
    await useAppStore.getState().applyAiProposedChange('t1', 'm1', change);
    expect(native.apply).toHaveBeenCalledTimes(1);
    expect(native.apply.mock.calls[0]![0].baseContent).toBeUndefined();
  });

  it('the card shows the conflict, diffs again against the note now and applies only on request', async () => {
    const change = await proposalFromNow((b) => `${b.trimEnd()}\n- Podsumowanie od AI\n`);
    await typeIntoNote('- Dopisane ręcznie: źdźbło');
    const onApply = vi.fn(
      (c: AgentProposedChange, o?: { baseContent?: string }) =>
        useAppStore.getState().applyAiProposedChange('t1', 'm1', c, o),
    );

    render(
      <ChatChanges
        changes={[change]}
        onOpenPage={() => {}}
        onApply={onApply}
        onReject={(id) => useAppStore.getState().rejectAiProposedChange('t1', 'm1', id)}
      />,
    );
    const card = screen.getByTestId('chat-change-0');
    // Before the conflict the diff only adds the AI's line.
    expect(within(card).queryByText('- Dopisane ręcznie: źdźbło')).toBeNull();

    fireEvent.click(screen.getByTestId('chat-change-0-apply'));
    await waitFor(() => expect(card).toHaveAttribute('data-state', 'conflict'));
    expect(screen.getByTestId('chat-change-0-conflict')).toHaveTextContent(
      'Notatka zmieniła się od czasu tej propozycji. Niczego nie zapisano.',
    );
    // The diff is now against the note as it is: the newer edit shows as what applying removes.
    const removed = within(card)
      .getByText('- Dopisane ręcznie: źdźbło')
      .closest('.chat-diff__line');
    expect(removed).toHaveAttribute('data-kind', 'del');
    // The plain Apply is gone; only the explicit "Apply to current note" writes.
    expect(screen.queryByTestId('chat-change-0-apply')).toBeNull();
    expect(await noteText()).toContain('Dopisane ręcznie: źdźbło');

    // Typed again: Refresh reads the note anew and the diff follows.
    await typeIntoNote('- Jeszcze jedna zmiana');
    await act(async () => {
      fireEvent.click(screen.getByTestId('chat-change-0-refresh'));
    });
    await waitFor(() => expect(within(card).getByText('- Jeszcze jedna zmiana')).toBeInTheDocument());

    fireEvent.click(screen.getByTestId('chat-change-0-apply-current'));
    await waitFor(() => expect(onApply).toHaveBeenCalledTimes(2));
    expect(onApply.mock.calls[1]![1]).toEqual({
      baseContent: expect.stringContaining('- Jeszcze jedna zmiana'),
    });
    await waitFor(async () => expect(await noteText()).toBe(change.after));
  });

  it('Reject dismisses a conflicting proposal without writing', async () => {
    const change = await proposalFromNow((b) => `${b}\nAI\n`);
    const typed = await typeIntoNote('- ręcznie');
    await useAppStore.getState().applyAiProposedChange('t1', 'm1', change);
    expect(useAppStore.getState().aiChangeConflicts[change.id]).toBe(typed);
    await useAppStore.getState().rejectAiProposedChange('t1', 'm1', change.id);
    expect(useAppStore.getState().aiChangeConflicts[change.id]).toBeUndefined();
    expect(await noteText()).toBe(typed);
  });
});
