import { fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { unsavedDrafts } from './sessionDrafts';
import { TableEditorModal } from './TableEditorModal';

describe('TableEditorModal', () => {
  const originalLanguage = useAppStore.getState().language;

  beforeEach(() => {
    useAppStore.setState({ language: 'pl' });
  });

  afterEach(() => {
    useAppStore.setState({ language: originalLanguage });
    vi.restoreAllMocks();
  });

  it('uses localized default column headers for pl, en, and de', () => {
    const { rerender } = render(
      <TableEditorModal open onInsert={vi.fn()} onClose={vi.fn()} />,
    );
    expect(screen.getByDisplayValue('Kolumna 1')).toBeInTheDocument();
    expect(screen.getByDisplayValue('Kolumna 3')).toBeInTheDocument();

    useAppStore.setState({ language: 'en' });
    rerender(<TableEditorModal open={false} onInsert={vi.fn()} onClose={vi.fn()} />);
    rerender(<TableEditorModal open onInsert={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByDisplayValue('Column 1')).toBeInTheDocument();

    useAppStore.setState({ language: 'de' });
    rerender(<TableEditorModal open={false} onInsert={vi.fn()} onClose={vi.fn()} />);
    rerender(<TableEditorModal open onInsert={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByDisplayValue('Spalte 1')).toBeInTheDocument();
  });

  it('adds/removes columns and rows, escapes pipes, preserves Polish diacritics, and inserts Markdown', () => {
    const onInsert = vi.fn();
    const onClose = vi.fn();
    render(<TableEditorModal open onInsert={onInsert} onClose={onClose} />);
    const modal = screen.getByTestId('table-editor-modal');

    // Add 1 column (total 4) and 1 row (total 3), then remove two columns and two rows.
    fireEvent.click(within(modal).getByRole('button', { name: 'Dodaj kolumnę' }));
    expect(within(modal).getByDisplayValue('Kolumna 4')).toBeInTheDocument();

    fireEvent.click(within(modal).getByRole('button', { name: 'Dodaj wiersz' }));
    const tbody = modal.querySelector('tbody')!;
    expect(tbody.querySelectorAll('tr')).toHaveLength(3);

    // Delete 3rd and 4th columns so 2 columns remain.
    const thead = modal.querySelector('thead')!;
    fireEvent.click(within(thead).getAllByRole('button', { name: 'Usuń' })[3]!);
    fireEvent.click(within(thead).getAllByRole('button', { name: 'Usuń' })[2]!);
    expect(within(thead).getAllByRole('textbox')).toHaveLength(2);

    // Delete two rows so 1 row remains — its delete button must then disappear (cannot delete last row).
    fireEvent.click(within(tbody).getAllByRole('button', { name: 'Usuń' })[2]!);
    fireEvent.click(within(tbody).getAllByRole('button', { name: 'Usuń' })[1]!);
    expect(tbody.querySelectorAll('tr')).toHaveLength(1);
    expect(within(tbody).queryByRole('button', { name: 'Usuń' })).not.toBeInTheDocument();

    // Edit headers & cells with Polish diacritics, surrounding whitespace, and pipes.
    const headerInputs = within(thead).getAllByRole('textbox');
    fireEvent.change(headerInputs[0]!, { target: { value: '  Żółć | Gęślą  ' } });
    fireEvent.change(headerInputs[1]!, { target: { value: 'Ćwiczenie' } });

    const cellInputs = within(tbody).getAllByRole('textbox');
    fireEvent.change(cellInputs[0]!, { target: { value: 'ąćęłńóśźż' } });
    fireEvent.change(cellInputs[1]!, { target: { value: 'a | b | c' } });

    fireEvent.click(within(modal).getByRole('button', { name: 'Wstaw tabelę' }));
    expect(onInsert).toHaveBeenCalledWith(
      ['| Żółć \\| Gęślą | Ćwiczenie |', '| --- | --- |', '| ąćęłńóśźż | a \\| b \\| c |'].join(
        '\n',
      ),
    );
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('prevents deleting the last column, resets on reopen, and closes on Escape', () => {
    const onClose = vi.fn();
    const { rerender } = render(
      <TableEditorModal open onInsert={vi.fn()} onClose={onClose} />,
    );
    const modal = screen.getByTestId('table-editor-modal');
    const thead = modal.querySelector('thead')!;

    // Remove columns down to 1 -> column delete button disappears.
    fireEvent.click(within(thead).getAllByRole('button', { name: 'Usuń' })[0]!);
    fireEvent.click(within(thead).getAllByRole('button', { name: 'Usuń' })[0]!);
    expect(within(thead).getAllByRole('textbox')).toHaveLength(1);
    expect(within(thead).queryByRole('button', { name: 'Usuń' })).not.toBeInTheDocument();

    // Escape closes the modal.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);

    // Reopening restores the default 3-column grid.
    rerender(<TableEditorModal open={false} onInsert={vi.fn()} onClose={onClose} />);
    rerender(<TableEditorModal open onInsert={vi.fn()} onClose={onClose} />);
    expect(
      within(screen.getByTestId('table-editor-modal').querySelector('thead')!).getAllByRole(
        'textbox',
      ),
    ).toHaveLength(3);
  });

  it('keeps a draft of what is typed only: a table emptied again is none', () => {
    const page = { id: 'Zakupy żółwia.md' };
    const props = { open: true, page, onInsert: vi.fn(), onClose: vi.fn() };
    const { unmount } = render(<TableEditorModal {...props} />);
    const type = (label: string, value: string) =>
      fireEvent.change(screen.getByLabelText(label), { target: { value } });
    const drafts = () => unsavedDrafts().map(({ kind, pageId }) => [kind, pageId]);
    const kept = [['table', page.id]];

    fireEvent.click(screen.getByRole('button', { name: 'Dodaj kolumnę' }));
    fireEvent.click(screen.getByRole('button', { name: 'Dodaj wiersz' }));
    expect(drafts()).toEqual([]);
    type('Wiersz 1, kolumna 2', 'źdźbło');
    expect(drafts()).toEqual(kept);
    type('Wiersz 1, kolumna 2', ' ');
    expect(drafts()).toEqual([]);
    // (A header the user wrote is work, also one that only starts as the default does.)
    type('Kolumna 1', 'Kolumna 1a');
    expect(drafts()).toEqual(kept);
    type('Kolumna 1', '');
    expect(drafts()).toEqual([]);
    unmount();
  });
});
