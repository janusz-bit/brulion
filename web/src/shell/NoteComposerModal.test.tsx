import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BrulionClient } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { NoteComposerModal } from './NoteComposerModal';

describe('NoteComposerModal', () => {
  const originalState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState({
      language: 'pl',
      tree: {
        folders: [
          {
            path: 'Notatki',
            pages: [
              { id: 'Notatki/Źródło.md', title: 'Źródło', path: 'Notatki/Źródło.md' },
              { id: 'Notatki/Żółć.md', title: 'Żółć i gęśla jaźń', path: 'Notatki/Żółć.md' },
              { id: 'Notatki/Łąka.md', title: 'Łąka pod lasem', path: 'Notatki/Łąka.md' },
            ],
          },
        ],
      } as never,
    });
  });

  afterEach(() => {
    useAppStore.setState({
      client: originalState.client,
      language: originalState.language,
      tree: originalState.tree,
      openPage: originalState.openPage,
      refreshCoreData: originalState.refreshCoreData,
    });
    vi.restoreAllMocks();
  });

  it('merges into another Polish page, excludes sourcePageId from options, and closes on Escape', async () => {
    const call = vi.fn(async () => ({ targetPage: { id: 'Notatki/Żółć.md' } }));
    const openPage = vi.fn(async () => undefined);
    const refreshCoreData = vi.fn(async () => undefined);
    const onClose = vi.fn();
    useAppStore.setState({
      client: { call } as unknown as BrulionClient,
      openPage,
      refreshCoreData,
    });

    render(<NoteComposerModal open onClose={onClose} sourcePageId="Notatki/Źródło.md" />);
    const modal = screen.getByTestId('note-composer-modal');

    const select = within(modal).getByRole('combobox');
    const optionValues = within(select)
      .getAllByRole('option')
      .map((opt) => (opt as HTMLOptionElement).value);
    expect(optionValues).toEqual(['', 'Notatki/Żółć.md', 'Notatki/Łąka.md']);
    expect(optionValues).not.toContain('Notatki/Źródło.md');

    // Submit button is disabled until a target page is selected.
    const mergeBtn = within(modal).getByRole('button', { name: 'Połącz notatkę z…' });
    expect(mergeBtn).toBeDisabled();

    fireEvent.change(select, { target: { value: 'Notatki/Żółć.md' } });
    expect(mergeBtn).toBeEnabled();

    // Uncheck "delete source" checkbox.
    const deleteCheckbox = within(modal).getByRole('checkbox');
    expect(deleteCheckbox).toBeChecked();
    fireEvent.click(deleteCheckbox);
    expect(deleteCheckbox).not.toBeChecked();

    fireEvent.click(mergeBtn);
    await waitFor(() => {
      expect(call).toHaveBeenCalledWith('page.merge', {
        sourcePageId: 'Notatki/Źródło.md',
        targetPageId: 'Notatki/Żółć.md',
        deleteSource: false,
      });
    });
    expect(refreshCoreData).toHaveBeenCalledTimes(1);
    expect(openPage).toHaveBeenCalledWith('Notatki/Żółć.md');
    expect(onClose).toHaveBeenCalledTimes(1);

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it('starts in extract mode when initialSelection is given, validates inputs, and extracts with embed link', async () => {
    const call = vi.fn(async () => ({ createdPage: { id: 'Notatki/Nowa żółć.md' } }));
    const openPage = vi.fn(async () => undefined);
    const refreshCoreData = vi.fn(async () => undefined);
    const onClose = vi.fn();
    useAppStore.setState({
      client: { call } as unknown as BrulionClient,
      openPage,
      refreshCoreData,
    });

    render(
      <NoteComposerModal
        open
        onClose={onClose}
        sourcePageId="Notatki/Źródło.md"
        initialSelection="Zaznaczony akapit: ąćęłńóśźż"
      />,
    );
    const modal = screen.getByTestId('note-composer-modal');

    const titleInput = within(modal).getByPlaceholderText('Nowa strona');
    const extractBtn = within(modal).getByRole('button', {
      name: 'Wydziel zaznaczenie do nowej notatki',
    });
    expect(extractBtn).toBeDisabled();

    // Whitespace-only title stays disabled.
    fireEvent.change(titleInput, { target: { value: '   ' } });
    expect(extractBtn).toBeDisabled();

    fireEvent.change(titleInput, { target: { value: '  Nowa żółć  ' } });
    expect(within(modal).getByText(/!\[\[.*Nowa żółć.*\]\]/)).toBeInTheDocument();
    expect(extractBtn).toBeEnabled();

    const embedCheckbox = within(modal).getByRole('checkbox');
    fireEvent.click(embedCheckbox);
    expect(embedCheckbox).toBeChecked();

    fireEvent.click(extractBtn);
    await waitFor(() => {
      expect(call).toHaveBeenCalledWith('page.extract', {
        sourcePageId: 'Notatki/Źródło.md',
        title: 'Nowa żółć',
        selection: 'Zaznaczony akapit: ąćęłńóśźż',
        embed: true,
      });
    });
    expect(refreshCoreData).toHaveBeenCalledTimes(1);
    expect(openPage).toHaveBeenCalledWith('Notatki/Nowa żółć.md');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('displays RPC errors without closing and resets fields when reopened', async () => {
    const call = vi.fn(async () => {
      throw new Error('Nie można połączyć notatek — konflikt łąki');
    });
    const onClose = vi.fn();
    useAppStore.setState({
      client: { call } as unknown as BrulionClient,
      openPage: vi.fn(),
      refreshCoreData: vi.fn(),
    });

    const { rerender } = render(
      <NoteComposerModal open onClose={onClose} sourcePageId="Notatki/Źródło.md" />,
    );
    const modal = screen.getByTestId('note-composer-modal');
    fireEvent.change(within(modal).getByRole('combobox'), {
      target: { value: 'Notatki/Łąka.md' },
    });
    fireEvent.click(within(modal).getByRole('button', { name: 'Połącz notatkę z…' }));

    expect(
      await within(modal).findByText('Nie można połączyć notatek — konflikt łąki'),
    ).toBeInTheDocument();
    expect(onClose).not.toHaveBeenCalled();

    // Close and reopen: stale error and target selection are cleared.
    rerender(<NoteComposerModal open={false} onClose={onClose} sourcePageId="Notatki/Źródło.md" />);
    rerender(<NoteComposerModal open onClose={onClose} sourcePageId="Notatki/Źródło.md" />);
    const reopened = screen.getByTestId('note-composer-modal');
    expect(
      within(reopened).queryByText('Nie można połączyć notatek — konflikt łąki'),
    ).not.toBeInTheDocument();
    expect((within(reopened).getByRole('combobox') as HTMLSelectElement).value).toBe('');
  });
});
