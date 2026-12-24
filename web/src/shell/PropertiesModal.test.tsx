import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  RpcCallError,
  type BrulionClient,
  type PageDetail,
  type VaultPropertySummaryDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { PropertiesModal } from './PropertiesModal';

function makeClient(handlers: {
  list?: () => Promise<{ properties: VaultPropertySummaryDto[] }>;
  manage?: (params: Record<string, unknown>) => Promise<{ properties: VaultPropertySummaryDto[] }>;
}) {
  const call = vi.fn(async (method: string, params: Record<string, unknown>) => {
    if (method === 'properties.list') {
      return handlers.list ? handlers.list() : { properties: [] };
    }
    if (method === 'properties.manage') {
      return handlers.manage ? handlers.manage(params) : { properties: [] };
    }
    return {};
  });
  return { client: { call } as unknown as BrulionClient, call };
}

const SAMPLE_PROPERTIES: VaultPropertySummaryDto[] = [
  { key: 'kategoria-żółć', valueType: 'text', count: 3, pageIds: ['Notatki/Żółć.md'] },
  { key: 'priorytet-łąka', valueType: 'number', count: 2, pageIds: ['Projekty/Łąka.md'] },
];

describe('PropertiesModal', () => {
  const originalState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState({
      language: 'pl',
      activePage: null,
      tags: [],
      tree: {
        folders: [
          {
            path: 'Notatki',
            pages: [{ id: 'Notatki/Żółć.md', title: 'Żółć', path: 'Notatki/Żółć.md' }],
          },
        ],
      } as never,
      toasts: [],
    });
  });

  afterEach(() => {
    useAppStore.setState({
      client: originalState.client,
      language: originalState.language,
      activePage: originalState.activePage,
      tags: originalState.tags,
      tree: originalState.tree,
      openPage: originalState.openPage,
      refreshCoreData: originalState.refreshCoreData,
      savePageContent: originalState.savePageContent,
      setPageProperty: originalState.setPageProperty,
      deletePageProperty: originalState.deletePageProperty,
      pushToast: originalState.pushToast,
      vaultPath: originalState.vaultPath,
      toasts: [],
    });
    vi.restoreAllMocks();
  });

  it('does not render when closed and lists/filters Polish properties when open', async () => {
    const { client, call } = makeClient({
      list: async () => ({ properties: SAMPLE_PROPERTIES }),
    });
    const onClose = vi.fn();
    useAppStore.setState({ client });

    const { rerender } = render(<PropertiesModal open={false} onClose={onClose} />);
    expect(screen.queryByTestId('properties-modal')).not.toBeInTheDocument();
    expect(call).not.toHaveBeenCalled();

    rerender(<PropertiesModal open onClose={onClose} />);
    const modal = await screen.findByTestId('properties-modal');
    expect(await within(modal).findByText('kategoria-żółć')).toBeInTheDocument();
    expect(within(modal).getByText('priorytet-łąka')).toBeInTheDocument();

    // Filter case-insensitively with Polish characters.
    const searchInput = within(modal).getByRole('searchbox');
    fireEvent.change(searchInput, { target: { value: 'ŻÓŁĆ' } });
    expect(within(modal).getByText('kategoria-żółć')).toBeInTheDocument();
    expect(within(modal).queryByText('priorytet-łąka')).not.toBeInTheDocument();

    // Escape closes the modal.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('supports changing type, inline renaming with Polish diacritics, cancelling rename, deleting, and opening linked page', async () => {
    let current = [...SAMPLE_PROPERTIES];
    const { client, call } = makeClient({
      list: async () => ({ properties: current }),
      manage: async (params) => {
        if (params.action === 'setType') {
          current = current.map((p) =>
            p.key === params.key ? { ...p, valueType: String(params.valueType) } : p,
          );
        } else if (params.action === 'rename') {
          current = current.map((p) =>
            p.key === params.key ? { ...p, key: String(params.newKey) } : p,
          );
        } else if (params.action === 'delete') {
          current = current.filter((p) => p.key !== params.key);
        }
        return { properties: current };
      },
    });
    const openPage = vi.fn(async () => undefined);
    const refreshCoreData = vi.fn(async () => undefined);
    const onClose = vi.fn();
    useAppStore.setState({ client, openPage, refreshCoreData });

    render(<PropertiesModal open onClose={onClose} />);
    const modal = await screen.findByTestId('properties-modal');
    await within(modal).findByText('kategoria-żółć');

    // Change property type.
    const typeSelect = within(modal).getByRole('combobox', { name: /kategoria-żółć/ });
    fireEvent.change(typeSelect, { target: { value: 'tags' } });
    await waitFor(() => {
      expect(call).toHaveBeenCalledWith('properties.manage', {
        action: 'setType',
        key: 'kategoria-żółć',
        valueType: 'tags',
      });
    });

    // Open rename input, press Escape to cancel without RPC call.
    const renameButtons = within(modal).getAllByRole('button', { name: 'Zmień nazwę' });
    fireEvent.click(renameButtons[0]!);
    const renameInput = within(modal).getByDisplayValue('kategoria-żółć');
    fireEvent.keyDown(renameInput, { key: 'Escape' });
    expect(within(modal).queryByDisplayValue('kategoria-żółć')).not.toBeInTheDocument();

    // Rename to a new Polish key and confirm with Enter.
    fireEvent.click(within(modal).getAllByRole('button', { name: 'Zmień nazwę' })[0]!);
    const renameInput2 = within(modal).getByDisplayValue('kategoria-żółć');
    fireEvent.change(renameInput2, { target: { value: '  etykieta-gęślą  ' } });
    fireEvent.keyDown(renameInput2, { key: 'Enter' });
    await waitFor(() => {
      expect(call).toHaveBeenCalledWith('properties.manage', {
        action: 'rename',
        key: 'kategoria-żółć',
        newKey: 'etykieta-gęślą',
      });
    });
    expect(refreshCoreData).toHaveBeenCalled();
    expect(await within(modal).findByText('etykieta-gęślą')).toBeInTheDocument();

    // Delete second property.
    const deleteButtons = within(modal).getAllByRole('button', { name: 'Usuń' });
    fireEvent.click(deleteButtons[1]!);
    await waitFor(() => {
      expect(call).toHaveBeenCalledWith('properties.manage', {
        action: 'delete',
        key: 'priorytet-łąka',
      });
    });
    expect(within(modal).queryByText('priorytet-łąka')).not.toBeInTheDocument();

    // Clicking the linked page id opens it and closes the modal.
    fireEvent.click(within(modal).getByRole('button', { name: 'Notatki/Żółć.md' }));
    expect(openPage).toHaveBeenCalledWith('Notatki/Żółć.md');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('pushes danger toasts on RPC failures and renders active page frontmatter toggle', async () => {
    const pushToast = vi.fn();
    const savePageContent = vi.fn(async () => undefined);
    const { client } = makeClient({
      list: async () => {
        throw new Error('Błąd odczytu właściwości — żółć');
      },
    });
    const activePage: PageDetail = {
      id: 'Notatki/Żółć.md',
      title: 'Żółć',
      path: 'Notatki/Żółć.md',
      content: '---\nautor: Jan\n---\nTreść',
      properties: [{ key: 'autor', value: 'Jan', kind: 'text' }],
      backlinks: [],
      tags: [],
      isJournal: false,
      wordCount: 1,
      charCount: 5,
    } as unknown as PageDetail;

    useAppStore.setState({
      client,
      activePage,
      pushToast,
      savePageContent,
    });

    render(<PropertiesModal open onClose={vi.fn()} />);
    await waitFor(() => {
      expect(pushToast).toHaveBeenCalledWith(
        expect.objectContaining({
          message: 'Błąd odczytu właściwości — żółć',
          tone: 'danger',
        }),
      );
    });

    // Switch active page section to frontmatter view.
    const frontmatterBtn = screen.getByTestId('properties-view-tab-frontmatter');
    fireEvent.click(frontmatterBtn);
    expect(screen.getByDisplayValue(/autor: Jan/)).toBeInTheDocument();
  });

  it('writes the front matter into the notebook it was read in, also after a conflict', async () => {
    const { client } = makeClient({});
    const content = '---\nautor: Jan\n---\nTreść';
    const theirs = '---\nautor: Jan\n---\nTreść z dysku — źdźbło';
    const savePageContent = vi
      .fn()
      .mockRejectedValueOnce(new RpcCallError('changed', 'conflict', { pageId: 'Notatki/Żółć.md', currentContent: theirs }))
      .mockResolvedValue(undefined);
    useAppStore.setState({
      client,
      savePageContent,
      vaultPath: '/inny/zeszyt',
      activePage: {
        id: 'Notatki/Żółć.md',
        title: 'Żółć',
        content,
        properties: [{ key: 'autor', value: 'Jan' }],
        tags: [],
        vaultPath: '/pierwszy/zeszyt',
      } as unknown as PageDetail,
    });
    render(<PropertiesModal open onClose={vi.fn()} />);
    fireEvent.click(await screen.findByTestId('properties-view-tab-frontmatter'));
    const editor = screen.getByDisplayValue(/autor: Jan/);
    fireEvent.change(editor, { target: { value: 'autor: Józef' } });
    fireEvent.keyDown(editor, { key: 'Enter', ctrlKey: true });
    await waitFor(() => expect(savePageContent).toHaveBeenCalledTimes(2));
    const vaultPath = '/pierwszy/zeszyt';
    expect(savePageContent.mock.calls.map((call) => call.slice(1))).toEqual([
      ['---\nautor: Józef\n---\nTreść', undefined, { baseContent: content, vaultPath }],
      [
        '---\nautor: Józef\n---\nTreść z dysku — źdźbło',
        undefined,
        { baseContent: theirs, vaultPath },
      ],
    ]);
  });
});
