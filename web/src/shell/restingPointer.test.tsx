import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { CommandPalette } from './CommandPalette';
import { EditorAutocomplete, type AutocompleteOption } from './EditorAutocomplete';
import { LazyModalFallback } from './LazyModalFallback';
import { QuickSwitcher } from './QuickSwitcher';
import { SlashMenu } from './SlashMenu';
import { TaskDependencyDialog } from './TaskDependencyDialog';

/**
 * A list that takes its keys in a text field keeps its first row selected until the pointer moves.
 * A browser tells the row that appears under a resting pointer that the pointer entered it, and
 * Enter then ran that row: the palette opened Flashcards for "Otwórz dziennik zdarzeń".
 */

const PRISTINE = useAppStore.getState();
const noop = () => {};

beforeEach(() => {
  // The place known before the list opens is an old one: the pointer went over another window
  // since, or something else pressed elsewhere. Then the key that opens the list.
  fireEvent.mouseMove(document.body, { screenX: 10, screenY: 10 });
  fireEvent.keyDown(document.body, { key: 'k', ctrlKey: true });
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
});

const OPTIONS: AutocompleteOption[] = ['Zażółć', 'Gęślą', 'Jaźń'].map((label, index) => ({
  id: `opt-${index}`,
  label,
  kind: 'wikilink',
  insertText: `[[${label}]]`,
}));

/** What a browser sends to a row that comes under a pointer resting at (`screenX`, 300). */
function appearUnderRestingPointer(row: HTMLElement, screenX = 400) {
  fireEvent.mouseEnter(row, { screenX, screenY: 300 });
  fireEvent.mouseMove(row, { screenX, screenY: 300 });
}

function openPalette() {
  useAppStore.setState({
    language: 'pl',
    paletteOpen: true,
    commands: ['Przejdź do Dziennika', 'Przejdź do Zadań', 'Otwórz Fiszki'].map((title, index) => ({
      id: `cmd-${index}`,
      title,
      group: 'goTo' as const,
    })),
    recentCommandIds: [],
  });
  render(<CommandPalette />);
}

function openSwitcher() {
  useAppStore.setState({
    language: 'pl',
    switcherOpen: true,
    tree: {
      favorites: [],
      recent: [],
      openTasks: 0,
      overdueTasks: 0,
      totalPages: 3,
      folders: [
        {
          id: 'notes',
          name: 'Notatki',
          pageCount: 3,
          pages: ['Żółw', 'Łódź', 'Ćma'].map((title) => ({
            id: `${title}.md`,
            title,
            folderId: 'notes',
            folderName: 'Notatki',
            openTasks: 0,
            overdueTasks: 0,
            updatedAt: '2026-12-22T10:00:00Z',
          })),
        },
      ],
    },
  });
  render(<QuickSwitcher />);
}

function openDependencies() {
  render(
    <TaskDependencyDialog
      open
      subjectTitle="Zażółcić gęślą jaźń"
      subjectBlockId="b0"
      currentBlockerIds={[]}
      candidates={['Kupić żółty ser', 'Napisać list', 'Umyć okna'].map((title, index) => ({
        blockId: `b${index + 1}`,
        taskId: `t${index + 1}`,
        title,
        pageTitle: 'Dom',
        status: 'todo' as const,
        dependsOn: [],
      }))}
      onAddBlocker={noop}
      onRemoveBlocker={noop}
      onClose={noop}
    />,
  );
}

describe('a list that appears under a resting pointer', () => {
  const isSelected = (row: HTMLElement) => row.getAttribute('aria-selected') === 'true';
  const isActive = (row: HTMLElement) => row.classList.contains('task-deps__row--active');

  it.each<[string, () => void, (row: HTMLElement) => boolean]>([
    ['the command palette', openPalette, isSelected],
    ['the quick switcher', openSwitcher, isSelected],
    ['the dependencies dialog', openDependencies, isActive],
  ])('keeps its first row in %s until the pointer moves', async (_, open, selected) => {
    open();
    const rows = await screen.findAllByRole('option');
    await waitFor(() => expect(selected(rows[0]!)).toBe(true));

    appearUnderRestingPointer(rows[2]!);
    expect(rows.map(selected).indexOf(true)).toBe(0);

    fireEvent.mouseMove(rows[2]!, { screenX: 401, screenY: 300 });
    expect(rows.map(selected).indexOf(true)).toBe(2);
    // The pointer rests again and another row comes under it.
    appearUnderRestingPointer(rows[1]!, 401);
    expect(rows.map(selected).indexOf(true)).toBe(2);
  });

  it.each<[string, () => void]>([
    ['a click', () => fireEvent.click(document.body)],
    ['text written without a key', () => fireEvent.input(screen.getByRole('textbox'), { target: { value: 'ot' } })],
    ['leaving the window', () => fireEvent.blur(window)],
    ['coming back to the window', () => fireEvent.focus(window)],
  ])('keeps its first row after %s too, wherever the pointer was before', async (_, change) => {
    openPalette();
    fireEvent.mouseMove(document.body, { screenX: 10, screenY: 10 });
    fireEvent.mouseMove(document.body, { screenX: 11, screenY: 10 });
    change();
    const rows = await screen.findAllByRole('option');
    appearUnderRestingPointer(rows[2]!);
    expect(rows.map(isSelected).indexOf(true)).toBe(0);
  });

  it('follows a pointer that moves while a key is held (Ctrl for a new tab)', async () => {
    openSwitcher();
    const rows = await screen.findAllByRole('option');
    fireEvent.mouseMove(rows[1]!, { screenX: 400, screenY: 300 });
    fireEvent.keyDown(rows[1]!, { key: 'Control', ctrlKey: true, repeat: true });
    fireEvent.mouseMove(rows[1]!, { screenX: 401, screenY: 300 });
    expect(rows.map(isSelected).indexOf(true)).toBe(1);
  });

  it.each(['the [[ list', 'the slash menu'])('keeps its first row in %s until the pointer moves', (name) => {
    const onHighlight = vi.fn();
    render(
      name === 'the [[ list' ? (
        <EditorAutocomplete
          trigger={{ kind: 'wikilink', start: 0, end: 2, query: '' }}
          options={OPTIONS}
          selectedIndex={0}
          onHighlight={onHighlight}
          onSelect={noop}
        />
      ) : (
        <SlashMenu
          trigger={{ kind: 'slash', start: 0, end: 1, query: '' }}
          options={OPTIONS}
          selectedIndex={0}
          datePickerOpen={false}
          onHighlight={onHighlight}
          onSelect={noop}
          onOpenDatePicker={noop}
          onCloseDatePicker={noop}
          onInsertDateToken={noop}
        />
      ),
    );
    const rows = screen.getAllByRole('option');
    appearUnderRestingPointer(rows[2]!);
    expect(onHighlight).not.toHaveBeenCalled();

    fireEvent.mouseMove(rows[2]!, { screenX: 400, screenY: 304 });
    expect(onHighlight).toHaveBeenCalledExactlyOnceWith(2);
  });
});

describe('a dialog whose chunk is still loading', () => {
  function renderOverNote(props: { holdKeys?: boolean; onClose?: () => void }) {
    const onKeyDown = vi.fn();
    const view = (loading: boolean) => (
      <>
        <textarea aria-label="Blok" onKeyDown={onKeyDown} />
        {loading ? <LazyModalFallback {...props} /> : null}
      </>
    );
    const { rerender } = render(view(true));
    const block = screen.getByRole('textbox', { name: 'Blok' });
    act(() => block.focus());
    return { block, onKeyDown, loaded: () => rerender(view(false)) };
  }

  it('keeps the keys pressed meanwhile out of the note behind it', () => {
    const { block, onKeyDown, loaded } = renderOverNote({ onClose: noop });
    // `fireEvent` answers false when the key's default action (the text) was prevented.
    for (const key of ['ż', 'Enter', 'Backspace']) expect(fireEvent.keyDown(block, { key })).toBe(false);
    expect(onKeyDown).not.toHaveBeenCalled();
    // Text that comes without a key: an input method, an emoji picker.
    const written = () =>
      new InputEvent('beforeinput', { bubbles: true, cancelable: true, inputType: 'insertText', data: '🙂' });
    expect(block.dispatchEvent(written())).toBe(false);

    loaded();
    expect(block.dispatchEvent(written())).toBe(true);
    expect(fireEvent.keyDown(block, { key: 'ż' })).toBe(true);
    expect(onKeyDown).toHaveBeenCalledTimes(1);
  });

  it('is given up with Escape', () => {
    const onClose = vi.fn();
    const { block } = renderOverNote({ onClose });
    fireEvent.keyDown(block, { key: 'a' });
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.keyDown(block, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('leaves the keys to the note when it is a pane beside it', () => {
    const { block, onKeyDown } = renderOverNote({ holdKeys: false });
    expect(fireEvent.keyDown(block, { key: 'ż' })).toBe(true);
    expect(onKeyDown).toHaveBeenCalledTimes(1);
  });
});
