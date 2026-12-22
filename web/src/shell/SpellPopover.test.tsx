import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { SpellPopover, type SpellPopoverProps } from './SpellPopover';

/** A promise the test settles when it wants: an answer that takes its time. */
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function props(overrides: Partial<SpellPopoverProps>): SpellPopoverProps {
  return {
    open: true,
    anchor: { x: 40, y: 60 },
    word: 'bląd',
    loadSuggestions: () => Promise.resolve([]),
    onApplySuggestion: vi.fn(),
    onAddToDictionary: vi.fn(),
    onIgnore: vi.fn(),
    onMoreBlockActions: vi.fn(),
    onClose: vi.fn(),
    ...overrides,
  };
}

describe('SpellPopover asks for the corrections of its word when it opens', () => {
  it('shows its actions at once, a loading line, then the suggestions', async () => {
    const answer = deferred<string[]>();
    const loadSuggestions = vi.fn(() => answer.promise);
    const onApplySuggestion = vi.fn();
    render(<SpellPopover {...props({ loadSuggestions, onApplySuggestion })} />);

    const pop = screen.getByTestId('spell-popover');
    expect(loadSuggestions).toHaveBeenCalledWith('bląd');
    expect(within(pop).getByTestId('spell-suggestions-loading')).toBeInTheDocument();
    expect(within(pop).getByTestId('spell-add-dictionary')).toBeInTheDocument();
    expect(within(pop).getByTestId('spell-ignore')).toBeInTheDocument();
    expect(within(pop).queryByTestId('spell-suggestion-0')).toBeNull();
    // A digit before the suggestions are there does nothing.
    fireEvent.keyDown(pop, { key: '1' });
    expect(onApplySuggestion).not.toHaveBeenCalled();

    await act(async () => answer.resolve(['błąd', 'blad']));
    expect(within(pop).queryByTestId('spell-suggestions-loading')).toBeNull();
    expect(within(pop).getByTestId('spell-suggestion-0')).toHaveTextContent('błąd');
    expect(within(pop).getByTestId('spell-suggestion-1')).toHaveTextContent('blad');
    fireEvent.keyDown(pop, { key: '1' });
    expect(onApplySuggestion).toHaveBeenCalledWith('błąd');
  });

  it('drops an answer for a word it no longer shows', async () => {
    const first = deferred<string[]>();
    const second = deferred<string[]>();
    const loadSuggestions = vi.fn((word: string) => (word === 'bląd' ? first.promise : second.promise));
    const { rerender } = render(<SpellPopover {...props({ loadSuggestions })} />);
    rerender(<SpellPopover {...props({ loadSuggestions, word: 'zażułć' })} />);
    expect(loadSuggestions).toHaveBeenLastCalledWith('zażułć');

    // The first word's answer arrives late: not shown for the second word.
    await act(async () => first.resolve(['błąd']));
    const pop = screen.getByTestId('spell-popover');
    expect(within(pop).getByTestId('spell-word')).toHaveTextContent('zażułć');
    expect(within(pop).getByTestId('spell-suggestions-loading')).toBeInTheDocument();
    expect(within(pop).queryByText('błąd')).toBeNull();

    await act(async () => second.resolve(['zażółć']));
    expect(within(pop).getByTestId('spell-suggestion-0')).toHaveTextContent('zażółć');
    expect(within(pop).queryByText('błąd')).toBeNull();
  });

  it('drops an answer that arrives after it closed', async () => {
    const late = deferred<string[]>();
    const fresh = deferred<string[]>();
    const { rerender } = render(<SpellPopover {...props({ loadSuggestions: () => late.promise })} />);
    rerender(<SpellPopover {...props({ open: false, loadSuggestions: () => late.promise })} />);
    await act(async () => late.resolve(['przestarzałe']));
    expect(screen.queryByTestId('spell-popover')).toBeNull();

    // Opened again on the same word: the late answer of the closed popover is not shown.
    rerender(<SpellPopover {...props({ loadSuggestions: () => fresh.promise })} />);
    const pop = screen.getByTestId('spell-popover');
    expect(within(pop).getByTestId('spell-suggestions-loading')).toBeInTheDocument();
    expect(within(pop).queryByText('przestarzałe')).toBeNull();
    await act(async () => fresh.resolve(['błąd']));
    expect(within(pop).getByTestId('spell-suggestion-0')).toHaveTextContent('błąd');
  });

  it('asks again when it opens again on the same word, and shows nothing of the last time', async () => {
    const onApplySuggestion = vi.fn();
    const first = vi.fn(() => Promise.reject(new Error('backend gone')));
    const { rerender } = render(<SpellPopover {...props({ loadSuggestions: first })} />);
    expect(await screen.findByTestId('spell-suggestions-failed')).toBeInTheDocument();
    rerender(<SpellPopover {...props({ open: false, loadSuggestions: first })} />);

    // The failure of the last time is not shown while the new answer is on its way.
    rerender(<SpellPopover {...props({ loadSuggestions: () => Promise.resolve(['błąd']) })} />);
    expect(screen.getByTestId('spell-suggestions-loading')).toBeInTheDocument();
    expect(await screen.findByTestId('spell-suggestion-0')).toHaveTextContent('błąd');
    rerender(<SpellPopover {...props({ open: false })} />);

    // Nor are its suggestions, which a digit would write into the note.
    const slow = deferred<string[]>();
    rerender(<SpellPopover {...props({ loadSuggestions: () => slow.promise, onApplySuggestion })} />);
    expect(screen.getByTestId('spell-suggestions-loading')).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId('spell-popover'), { key: '1' });
    expect(onApplySuggestion).not.toHaveBeenCalled();
    await act(async () => slow.resolve(['bład']));
    expect(screen.getByTestId('spell-suggestion-0')).toHaveTextContent('bład');
  });

  it('gives the focus back to where it was when it closes', async () => {
    const page = (open: boolean) => (
      <>
        <textarea data-testid="block" defaultValue="Napisałem bląd" />
        <SpellPopover {...props({ open })} />
      </>
    );
    const { rerender } = render(page(false));
    const block = screen.getByTestId('block');
    block.focus();
    rerender(page(true));
    await waitFor(() => expect(screen.getByTestId('spell-popover')).toHaveFocus());
    rerender(page(false));
    expect(block).toHaveFocus();
  });

  it('does not take the focus from an item reached before its first frame', async () => {
    render(<SpellPopover {...props({ loadSuggestions: () => Promise.resolve([]) })} />);
    const pop = screen.getByTestId('spell-popover');
    fireEvent.keyDown(pop, { key: 'ArrowDown' });
    const add = within(pop).getByTestId('spell-add-dictionary');
    expect(add).toHaveFocus();
    await act(async () => {
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    });
    expect(add).toHaveFocus();
  });

  it('says when there are no suggestions', async () => {
    render(<SpellPopover {...props({ loadSuggestions: () => Promise.resolve([]) })} />);
    const pop = screen.getByTestId('spell-popover');
    expect(await within(pop).findByTestId('spell-no-suggestions')).toBeInTheDocument();
    expect(within(pop).queryByTestId('spell-suggestions-loading')).toBeNull();
    expect(within(pop).getByTestId('spell-add-dictionary')).toBeInTheDocument();
  });

  it('says when the suggestions could not be loaded, and keeps its actions', async () => {
    const onIgnore = vi.fn();
    render(
      <SpellPopover
        {...props({
          loadSuggestions: () => Promise.reject(new Error('backend gone')),
          onIgnore,
        })}
      />,
    );
    const pop = screen.getByTestId('spell-popover');
    expect(await within(pop).findByTestId('spell-suggestions-failed')).toBeInTheDocument();
    expect(within(pop).queryByTestId('spell-no-suggestions')).toBeNull();
    fireEvent.click(within(pop).getByTestId('spell-ignore'));
    expect(onIgnore).toHaveBeenCalledWith('bląd');
  });

  it('keeps the keyboard focus where it is when the suggestions arrive', async () => {
    const answer = deferred<string[]>();
    render(<SpellPopover {...props({ loadSuggestions: () => answer.promise })} />);
    const pop = screen.getByTestId('spell-popover');
    // The menu itself takes the focus as it opens, not "Add to notebook dictionary".
    await waitFor(() => expect(pop).toHaveFocus());

    // Down to the first action while the suggestions are loading.
    fireEvent.keyDown(pop, { key: 'ArrowDown' });
    const add = within(pop).getByTestId('spell-add-dictionary');
    expect(add).toHaveFocus();

    await act(async () => answer.resolve(['błąd', 'blad', 'bład']));
    expect(within(pop).getByTestId('spell-suggestion-0')).toBeInTheDocument();
    expect(add).toHaveFocus();
    expect(add).toHaveAttribute('tabindex', '0');
    expect(add.className).toContain('eo-menu__item--active');
    expect(within(pop).getByTestId('spell-suggestion-0')).toHaveAttribute('tabindex', '-1');

    // The arrows go on from there: down to "Ignore", up past "Add" to the last suggestion.
    fireEvent.keyDown(pop, { key: 'ArrowDown' });
    expect(within(pop).getByTestId('spell-ignore')).toHaveFocus();
    fireEvent.keyDown(pop, { key: 'ArrowUp' });
    fireEvent.keyDown(pop, { key: 'ArrowUp' });
    expect(within(pop).getByTestId('spell-suggestion-2')).toHaveFocus();
  });
});
