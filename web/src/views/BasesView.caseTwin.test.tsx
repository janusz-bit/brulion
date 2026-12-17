import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, type PageDetail, type RichBaseBlock } from '@/rpc';
import { createCaseTwinTransport } from '@/rpc/testCaseTwins';
import { useAppStore } from '@/store/appStore';
import { BaseBlockRenderer, BasesView } from './BasesView';

const FILTER = 'filters:\n  and:\n    - file.hasTag("zadanie")\n';
const TABLE_YAML = `${FILTER}views:\n  - type: table\n    name: Tabela\n`;
const BOARD_YAML = `${FILTER}views:\n  - type: kanban\n    name: Tablica\n    groupBy: status\n`;
const OLD_TEXT = '---\nstatus: gotowe\ntags:\n  - ręczne\n---\n# żółć\n\n- źdźbło\n';

describe('Bases: a new row or card never changes a note already there', () => {
  let client: BrulionClient;

  beforeEach(async () => {
    window.localStorage.clear();
    client = new BrulionClient(createCaseTwinTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ activeBasePath: null, toasts: [] });
  });

  async function pageTitled(title: string): Promise<PageDetail | null> {
    const tree = await client.call('tree.list', {});
    const found = tree.folders.flatMap((f) => f.pages).find((p) => p.title === title);
    return found ? client.call('page.read', { pageId: found.id }) : null;
  }

  async function makeTwin(): Promise<PageDetail> {
    const made = await client.call('page.create', { title: 'żółć' });
    await client.call('page.write', { pageId: made.id, content: OLD_TEXT });
    await client.call('page.setProperty', { pageId: made.id, key: 'status', value: 'gotowe' });
    await client.call('page.setProperty', { pageId: made.id, key: 'tags', value: 'ręczne' });
    return client.call('page.read', { pageId: made.id });
  }

  /** A base shown inside a note: it has no `onCreateRow` / `onCreateCard` of its own. */
  async function embeddedBlock(yaml: string): Promise<RichBaseBlock> {
    return (await client.call('bases.evaluate', { yaml })).result;
  }

  async function openBase(yaml: string) {
    await client.call('bases.save', { path: 'Projekty.base', yaml });
    render(<BasesView />);
  }

  async function addRow() {
    fireEvent.click(await screen.findByTestId('base-new-row-btn'));
    fireEvent.change(screen.getByTestId('base-new-row-input'), { target: { value: 'Żółć' } });
    fireEvent.submit(screen.getByTestId('base-new-row-form'));
    await waitFor(() => expect(screen.queryByTestId('base-new-row-form')).toBeNull());
  }

  async function addCard() {
    await screen.findByTestId('base-board-view');
    fireEvent.click(screen.getAllByTestId(/^base-board-add-/)[0]!);
    fireEvent.change(screen.getByTestId('base-board-add-input'), { target: { value: 'Żółć' } });
    fireEvent.click(screen.getByTestId('base-board-add-confirm'));
  }

  const ways = [
    {
      way: 'a table row in the Bases view',
      add: async () => {
        await openBase(TABLE_YAML);
        await addRow();
      },
      property: { key: 'tags', value: 'zadanie' },
    },
    {
      way: 'a board card in the Bases view',
      add: async () => {
        await openBase(BOARD_YAML);
        await addCard();
      },
      property: { key: 'status', value: 'active' },
    },
    {
      way: 'a table row of a base inside a note',
      add: async () => {
        const block = await embeddedBlock(TABLE_YAML);
        render(<BaseBlockRenderer block={block} querySource={TABLE_YAML} />);
        await addRow();
      },
      property: { key: 'tags', value: 'zadanie' },
    },
    {
      way: 'a board card of a base inside a note',
      add: async () => {
        const block = await embeddedBlock(BOARD_YAML);
        render(<BaseBlockRenderer block={block} querySource={BOARD_YAML} />);
        await addCard();
      },
      property: { key: 'status', value: 'active' },
    },
  ];

  it.each(ways)('$way: keeps "żółć" and makes "Żółć 2"', async ({ add, property }) => {
    const twin = await makeTwin();
    const call = vi.spyOn(client, 'call');

    await add();

    // The last write of the new row or card: whichever note got it, the twin is looked at next.
    await waitFor(() =>
      expect(call).toHaveBeenCalledWith('page.setProperty', expect.objectContaining(property)),
    );
    expect(await client.call('page.read', { pageId: twin.id })).toEqual(twin);
    expect((await pageTitled('Żółć 2'))?.properties).toContainEqual(property);
  });

  it.each(ways)('$way: keeps the plain name when no note has it', async ({ add, property }) => {
    await add();
    await waitFor(async () =>
      expect((await pageTitled('Żółć'))?.properties).toContainEqual(property),
    );
    expect(await pageTitled('Żółć 2')).toBeNull();
  });

  it('a board card of a base inside a note opens the new note', async () => {
    await makeTwin();
    const block = await embeddedBlock(BOARD_YAML);
    render(<BaseBlockRenderer block={block} querySource={BOARD_YAML} />);
    await addCard();
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('page'));
    await waitFor(() => expect(useAppStore.getState().activePage?.title).toBe('Żółć 2'), {
      timeout: 1000,
    });
  });
});
