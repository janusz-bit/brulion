import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

async function openNocny2Page() {
  setDesktopViewport();
  const client = new BrulionClient(createMockTransport());
  render(<App client={client} />);
  await screen.findByTestId('journal-view');

  const tabStrip = screen.getByTestId('tab-strip');
  fireEvent.click(within(tabStrip).getByRole('button', { name: 'Nocny 2 — założenia' }));
  const pageView = await screen.findByTestId('page-view');
  return { client, pageView };
}

function getBlockRow(container: HTMLElement, blockId: string): HTMLElement {
  const row = container.querySelector<HTMLElement>(`[data-block-id="${blockId}"]`);
  if (!row) throw new Error(`Block row not found: ${blockId}`);
  return row;
}

function focusBlock(container: HTMLElement, blockId: string): HTMLTextAreaElement {
  const row = getBlockRow(container, blockId);
  const content = row.querySelector<HTMLElement>('.block-content')!;
  fireEvent.click(content);
  const input = row.querySelector<HTMLTextAreaElement>(`textarea[data-block-input="${blockId}"]`);
  if (!input) throw new Error(`Block input not found after focus: ${blockId}`);
  return input;
}

describe('Outliner keyboard UX, zoom breadcrumbs, and PageView header actions', () => {
  it('switches between rendered InlineMarkdown and raw text edit on click/blur', async () => {
    const { pageView } = await openNocny2Page();
    const input = focusBlock(pageView, 'p-n2-3');

    fireEvent.change(input, { target: { value: 'Wpis z **pogrubieniem** i *kursywą*' } });
    fireEvent.blur(input);

    await waitFor(() => {
      expect(pageView.querySelector('strong.inline-bold')?.textContent).toBe('pogrubieniem');
      expect(pageView.querySelector('em.inline-italic')?.textContent).toBe('kursywą');
    });
  });

  it('indents with Tab and outdents with Shift+Tab', async () => {
    const { pageView } = await openNocny2Page();

    // p-n2-5 starts at indent 0; previous block p-n2-4 is indent 0
    expect(getBlockRow(pageView, 'p-n2-5')).toHaveAttribute('data-indent', '0');

    const input = focusBlock(pageView, 'p-n2-5');
    fireEvent.keyDown(input, { key: 'Tab' });

    await waitFor(() => {
      expect(getBlockRow(pageView, 'p-n2-5')).toHaveAttribute('data-indent', '1');
    });

    const indentedInput = pageView.querySelector<HTMLTextAreaElement>(
      'textarea[data-block-input="p-n2-5"]',
    )!;
    fireEvent.keyDown(indentedInput, { key: 'Tab', shiftKey: true });

    await waitFor(() => {
      expect(getBlockRow(pageView, 'p-n2-5')).toHaveAttribute('data-indent', '0');
    });
  });

  it('splits a block on Enter at cursor offset and focuses the newly created block', async () => {
    const { pageView } = await openNocny2Page();
    const input = focusBlock(pageView, 'p-n2-3');

    fireEvent.change(input, { target: { value: 'PierwszaDruga' } });
    input.setSelectionRange(8, 8);
    fireEvent.keyDown(input, { key: 'Enter' });

    await waitFor(() => {
      const activeInput = pageView.querySelector<HTMLTextAreaElement>('textarea.block-input');
      expect(activeInput).not.toBeNull();
      expect(activeInput?.value).toBe('Druga');
      expect(activeInput?.dataset.blockInput).not.toBe('p-n2-3');
    });
    expect(within(pageView).getByText('Pierwsza')).toBeInTheDocument();
  });

  it('merges a block with the previous block on Backspace at offset 0', async () => {
    const { pageView } = await openNocny2Page();
    const input = focusBlock(pageView, 'p-n2-5');

    fireEvent.change(input, { target: { value: ' — dopisek' } });
    input.setSelectionRange(0, 0);
    fireEvent.keyDown(input, { key: 'Backspace' });

    await waitFor(() => {
      expect(pageView.querySelector('[data-block-id="p-n2-5"]')).toBeNull();
      const prevInput = pageView.querySelector<HTMLTextAreaElement>(
        'textarea[data-block-input="p-n2-4"]',
      );
      expect(prevInput).not.toBeNull();
      expect(prevInput?.value).toContain('Powiązane dokumenty — dopisek');
    });
  });

  it('reorders blocks with Alt+ArrowUp and Alt+ArrowDown', async () => {
    const { pageView } = await openNocny2Page();

    const getOrder = () =>
      Array.from(pageView.querySelectorAll<HTMLElement>('.block-row')).map(
        (el) => el.dataset.blockId,
      );

    expect(getOrder()).toEqual(['p-n2-1', 'p-n2-2', 'p-n2-3', 'p-n2-4', 'p-n2-5']);

    const input = focusBlock(pageView, 'p-n2-5');
    fireEvent.keyDown(input, { key: 'ArrowUp', altKey: true });

    await waitFor(() => {
      expect(getOrder()).toEqual(['p-n2-1', 'p-n2-2', 'p-n2-3', 'p-n2-5', 'p-n2-4']);
    });

    const movedInput = pageView.querySelector<HTMLTextAreaElement>(
      'textarea[data-block-input="p-n2-5"]',
    )!;
    fireEvent.keyDown(movedInput, { key: 'ArrowDown', altKey: true });

    await waitFor(() => {
      expect(getOrder()).toEqual(['p-n2-1', 'p-n2-2', 'p-n2-3', 'p-n2-4', 'p-n2-5']);
    });
  });

  it('navigates focus smoothly between adjacent visible blocks with ArrowUp and ArrowDown', async () => {
    const { pageView } = await openNocny2Page();
    const input = focusBlock(pageView, 'p-n2-2');

    fireEvent.keyDown(input, { key: 'ArrowDown' });
    await waitFor(() => {
      expect(
        pageView.querySelector('textarea[data-block-input="p-n2-3"]'),
      ).toBeInTheDocument();
    });

    const nextInput = pageView.querySelector<HTMLTextAreaElement>(
      'textarea[data-block-input="p-n2-3"]',
    )!;
    fireEvent.keyDown(nextInput, { key: 'ArrowUp' });
    await waitFor(() => {
      expect(
        pageView.querySelector('textarea[data-block-input="p-n2-2"]'),
      ).toBeInTheDocument();
    });
  });

  it('toggles block task checkbox on Ctrl+Enter and toggles fold on Ctrl+.', async () => {
    const { pageView } = await openNocny2Page();
    const input = focusBlock(pageView, 'p-n2-2');

    // Ctrl+Enter converts block into an open task
    fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });
    await waitFor(() => {
      const row = getBlockRow(pageView, 'p-n2-2');
      expect(within(row).getByRole('checkbox')).toHaveAttribute('aria-checked', 'false');
    });

    // Second Ctrl+Enter marks task done
    const taskInput = pageView.querySelector<HTMLTextAreaElement>(
      'textarea[data-block-input="p-n2-2"]',
    )!;
    fireEvent.keyDown(taskInput, { key: 'Enter', ctrlKey: true });
    await waitFor(() => {
      const row = getBlockRow(pageView, 'p-n2-2');
      expect(within(row).getByRole('checkbox')).toHaveAttribute('aria-checked', 'true');
    });

    // Ctrl+. folds p-n2-2 and hides its child p-n2-3
    fireEvent.keyDown(taskInput, { key: '.', ctrlKey: true });
    await waitFor(() => {
      expect(pageView.querySelector('[data-block-id="p-n2-3"]')).toBeNull();
    });

    // Ctrl+. again expands child p-n2-3 back
    fireEvent.keyDown(taskInput, { key: '.', ctrlKey: true });
    await waitFor(() => {
      expect(pageView.querySelector('[data-block-id="p-n2-3"]')).not.toBeNull();
    });
  });

  it('supports Ctrl+Z undo and Ctrl+Shift+Z redo in the block editor', async () => {
    const { pageView } = await openNocny2Page();
    const input = focusBlock(pageView, 'p-n2-5');

    fireEvent.keyDown(input, { key: 'Tab' });
    await waitFor(() => {
      expect(getBlockRow(pageView, 'p-n2-5')).toHaveAttribute('data-indent', '1');
    });

    const indentedInput = pageView.querySelector<HTMLTextAreaElement>(
      'textarea[data-block-input="p-n2-5"]',
    )!;
    fireEvent.keyDown(indentedInput, { key: 'z', ctrlKey: true });
    await waitFor(() => {
      expect(getBlockRow(pageView, 'p-n2-5')).toHaveAttribute('data-indent', '0');
    });

    fireEvent.keyDown(indentedInput, { key: 'z', ctrlKey: true, shiftKey: true });
    await waitFor(() => {
      expect(getBlockRow(pageView, 'p-n2-5')).toHaveAttribute('data-indent', '1');
    });
  });

  it('zooms into a block subtree on bullet click and navigates out via breadcrumbs', async () => {
    const { pageView } = await openNocny2Page();

    // Click bullet on p-n2-2 (which has child p-n2-3)
    const row = getBlockRow(pageView, 'p-n2-2');
    fireEvent.click(within(row).getByRole('button', { name: 'Powiększ ten blok' }));

    const breadcrumbs = await within(pageView).findByTestId('zoom-breadcrumbs');
    expect(within(breadcrumbs).getByRole('button', { name: 'Nocny 2 — założenia' })).toBeInTheDocument();

    // Only p-n2-2 and its child p-n2-3 remain visible
    expect(pageView.querySelector('[data-block-id="p-n2-2"]')).not.toBeNull();
    expect(pageView.querySelector('[data-block-id="p-n2-3"]')).not.toBeNull();
    expect(pageView.querySelector('[data-block-id="p-n2-1"]')).toBeNull();
    expect(pageView.querySelector('[data-block-id="p-n2-5"]')).toBeNull();

    // Zoom deeper into child p-n2-3 -> breadcrumb shows Page > Parent > Child
    const childRow = getBlockRow(pageView, 'p-n2-3');
    fireEvent.click(within(childRow).getByRole('button', { name: 'Powiększ ten blok' }));

    await waitFor(() => {
      expect(pageView.querySelector('[data-block-id="p-n2-2"]')).toBeNull();
      expect(pageView.querySelector('[data-block-id="p-n2-3"]')).not.toBeNull();
    });

    // Click page root breadcrumb to return to full page
    fireEvent.click(within(breadcrumbs).getByRole('button', { name: 'Nocny 2 — założenia' }));
    await waitFor(() => {
      expect(within(pageView).queryByTestId('zoom-breadcrumbs')).toBeNull();
      expect(pageView.querySelector('[data-block-id="p-n2-1"]')).not.toBeNull();
      expect(pageView.querySelector('[data-block-id="p-n2-5"]')).not.toBeNull();
    });
  });

  it('supports favorite toggle, inline property add/edit/delete, and undo/redo buttons in PageView', async () => {
    const { pageView } = await openNocny2Page();

    // Nocny 2 starts favorited -> toggle off, then back on
    const unfavBtn = within(pageView).getByRole('button', { name: 'Usuń z ulubionych' });
    expect(unfavBtn).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(unfavBtn);
    await within(pageView).findByRole('button', { name: 'Dodaj do ulubionych' });

    // Add a new property
    fireEvent.click(within(pageView).getByRole('button', { name: 'Właściwość' }));
    const addForm = within(pageView).getByTestId('property-add-form');
    fireEvent.change(within(addForm).getByLabelText('Klucz'), { target: { value: 'wersja' } });
    fireEvent.change(within(addForm).getByLabelText('Wartość'), { target: { value: '2.0' } });
    fireEvent.submit(addForm);

    await within(pageView).findByRole('button', { name: 'Edytuj właściwość wersja' });
    expect(within(pageView).getByText('2.0')).toBeInTheDocument();

    // Edit existing property inline
    fireEvent.click(within(pageView).getByRole('button', { name: 'Edytuj właściwość wersja' }));
    const valueInput = within(pageView).getByLabelText('Wartość');
    fireEvent.change(valueInput, { target: { value: '2.1' } });
    fireEvent.submit(valueInput.closest('form')!);
    await within(pageView).findByText('2.1');

    // Delete property
    fireEvent.click(within(pageView).getByRole('button', { name: 'Usuń właściwość wersja' }));
    await waitFor(() => {
      expect(
        within(pageView).queryByRole('button', { name: 'Edytuj właściwość wersja' }),
      ).toBeNull();
    });

    // Toolbar undo/redo buttons dispatch editor commands cleanly
    const input = focusBlock(pageView, 'p-n2-5');
    fireEvent.keyDown(input, { key: 'Tab' });
    await waitFor(() => {
      expect(getBlockRow(pageView, 'p-n2-5')).toHaveAttribute('data-indent', '1');
    });
    fireEvent.click(within(pageView).getByRole('button', { name: 'Cofnij' }));
    await waitFor(() => {
      expect(getBlockRow(pageView, 'p-n2-5')).toHaveAttribute('data-indent', '0');
    });
    fireEvent.click(within(pageView).getByRole('button', { name: 'Ponów' }));
    await waitFor(() => {
      expect(getBlockRow(pageView, 'p-n2-5')).toHaveAttribute('data-indent', '1');
    });
  });

  it('supports inline block editing and task toggling directly inside JournalView', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    const journal = await screen.findByTestId('journal-view');

    const input = focusBlock(journal, 'j-today-4');
    fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });

    await waitFor(() => {
      const row = getBlockRow(journal, 'j-today-4');
      expect(within(row).getByRole('checkbox')).toBeInTheDocument();
    });
  });
});
