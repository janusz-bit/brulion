import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AgentProposedChange } from '@/rpc';
import { BrulionClient } from '@/rpc';
import { createCaseTwinTransport } from '@/rpc/testCaseTwins';
import { useAppStore } from './appStore';

const OLD_TEXT = '---\ntags:\n  - ręczne\n---\n# żółć\r\n\r\n- źdźbło, gęślą jaźń\n';

function createProposal(title: string): AgentProposedChange {
  return {
    id: 'chg-create',
    pageId: `${title}.md`,
    title,
    action: 'create',
    before: '',
    after: '# Od AI\n\n- zażółć\n',
    addedLines: 3,
    removedLines: 0,
    summary: 'Nowa notatka',
    status: 'pending',
  };
}

async function allPages(client: BrulionClient) {
  return (await client.call('tree.list', {})).folders.flatMap((f) => f.pages);
}

describe('browser AI: a "create" proposal never writes over a note already there', () => {
  let client: BrulionClient;

  beforeEach(async () => {
    client = new BrulionClient(createCaseTwinTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ aiChangeConflicts: {}, activeAiStream: null });
  });

  it('refuses "Żółć" while "żółć" exists, as a conflict, without page.write', async () => {
    const made = await client.call('page.create', { title: 'żółć' });
    await client.call('page.write', { pageId: made.id, content: OLD_TEXT });
    const before = await client.call('page.read', { pageId: made.id });
    const count = (await allPages(client)).length;
    const change = createProposal('Żółć');
    const call = vi.spyOn(client, 'call');

    expect(await useAppStore.getState().applyAiProposedChange('t1', 'm1', change)).toBe(false);
    expect(useAppStore.getState().aiChangeConflicts[change.id]).toBe(OLD_TEXT);

    // Asked again over the text the conflict shows: still only an edit proposal may change it.
    expect(
      await useAppStore
        .getState()
        .applyAiProposedChange('t1', 'm1', change, { baseContent: OLD_TEXT }),
    ).toBe(false);

    const methods = call.mock.calls.map(([method]) => method);
    expect(methods).toContain('page.create');
    expect(methods).not.toContain('page.write');
    expect(methods).not.toContain('agents.recordTurn');
    expect(await client.call('page.read', { pageId: made.id })).toEqual(before);
    expect(await allPages(client)).toHaveLength(count);
  });

  it('creates and fills the note when no note has the name', async () => {
    const change = createProposal('Żółć');

    expect(await useAppStore.getState().applyAiProposedChange('t1', 'm1', change)).toBe(true);

    const made = (await allPages(client)).find((p) => p.title === 'Żółć');
    expect((await client.call('page.read', { pageId: made!.id })).content).toBe(change.after);
    expect(useAppStore.getState().aiChangeConflicts[change.id]).toBeUndefined();
  });
});
