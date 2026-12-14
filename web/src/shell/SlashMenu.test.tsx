import { createEvent, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { AutocompleteOption, AutocompleteTrigger } from './EditorAutocomplete';
import { SlashMenu, type SlashMenuProps } from './SlashMenu';

const trigger: AutocompleteTrigger = { kind: 'slash', query: '', start: 0, end: 1 };

const options: AutocompleteOption[] = [
  { id: 'slash-todo', label: 'Zadanie — żółć', kind: 'slash', action: 'todo' },
  { id: 'slash-heading', label: 'Nagłówek ąęśńź', kind: 'slash', action: 'heading' },
];

function renderMenu(overrides: Partial<SlashMenuProps> = {}) {
  const props: SlashMenuProps = {
    trigger,
    options,
    selectedIndex: 0,
    datePickerOpen: false,
    onHighlight: vi.fn(),
    onSelect: vi.fn(),
    onOpenDatePicker: vi.fn(),
    onCloseDatePicker: vi.fn(),
    onInsertDateToken: vi.fn(),
    ...overrides,
  };
  render(<SlashMenu {...props} />);
  return props;
}

const option = (name: string) => screen.getByRole('option', { name: new RegExp(name) });

/** The whole pointer press a browser dispatches: mousedown, mouseup, then click (detail 1). */
function pointerPress(el: HTMLElement) {
  fireEvent.mouseDown(el, { button: 0, detail: 1 });
  fireEvent.mouseUp(el, { button: 0, detail: 1 });
  fireEvent.click(el, { button: 0, detail: 1 });
}

/** Lets the timer that forgets a press without its own click run. */
const nextTask = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

describe('SlashMenu option activation', () => {
  it('selects once on a pointer press (mousedown → mouseup → click) and keeps the editor focused', () => {
    const { onSelect } = renderMenu();
    const el = option('Zadanie — żółć');

    const down = createEvent.mouseDown(el, { button: 0 });
    fireEvent(el, down);
    expect(down.defaultPrevented).toBe(true);
    fireEvent.mouseUp(el, { button: 0 });
    fireEvent.click(el, { button: 0 });

    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onSelect).toHaveBeenCalledWith(options[0]);
  });

  it('selects on mousedown, before the click arrives', () => {
    const { onSelect } = renderMenu();
    fireEvent.mouseDown(option('Nagłówek ąęśńź'));
    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onSelect).toHaveBeenCalledWith(options[1]);
  });

  it('selects once on a bare click (keyboard Enter/Space, assistive technology, element.click())', () => {
    const { onSelect } = renderMenu();
    fireEvent.click(option('Nagłówek ąęśńź'));
    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(onSelect).toHaveBeenCalledWith(options[1]);

    option('Zadanie — żółć').click();
    expect(onSelect).toHaveBeenCalledTimes(2);
    expect(onSelect).toHaveBeenLastCalledWith(options[0]);
  });

  it('runs each of two consecutive pointer presses once', () => {
    const { onSelect } = renderMenu();
    pointerPress(option('Zadanie — żółć'));
    pointerPress(option('Zadanie — żółć'));
    expect(onSelect).toHaveBeenCalledTimes(2);
  });

  it('does not let a press on one option swallow a click on another', () => {
    const { onSelect } = renderMenu();
    fireEvent.mouseDown(option('Zadanie — żółć'));
    fireEvent.click(option('Nagłówek ąęśńź'));
    expect(onSelect).toHaveBeenCalledTimes(2);
    expect(onSelect).toHaveBeenNthCalledWith(1, options[0]);
    expect(onSelect).toHaveBeenNthCalledWith(2, options[1]);
  });

  it('answers a later click after a press that was released elsewhere (no click of its own)', async () => {
    const { onSelect } = renderMenu();
    const el = option('Zadanie — żółć');
    fireEvent.mouseDown(el);
    fireEvent.mouseUp(document.body);
    await nextTask();

    fireEvent.click(el);
    expect(onSelect).toHaveBeenCalledTimes(2);
  });
});

describe('SlashMenu date-picker shortcut activation', () => {
  it('opens the date picker once on a pointer press and keeps the editor focused', () => {
    const { onOpenDatePicker } = renderMenu();
    const btn = screen.getByTestId('slash-menu-open-date-picker');

    const down = createEvent.mouseDown(btn, { button: 0 });
    fireEvent(btn, down);
    expect(down.defaultPrevented).toBe(true);
    fireEvent.mouseUp(btn, { button: 0 });
    fireEvent.click(btn, { button: 0 });

    expect(onOpenDatePicker).toHaveBeenCalledTimes(1);
  });

  it('opens the date picker once on a bare click (keyboard or assistive technology)', () => {
    const { onOpenDatePicker, onSelect } = renderMenu();
    fireEvent.click(screen.getByTestId('slash-menu-open-date-picker'));
    expect(onOpenDatePicker).toHaveBeenCalledTimes(1);
    expect(onSelect).not.toHaveBeenCalled();
  });

  it('keeps the shortcut and the options apart', () => {
    const { onOpenDatePicker, onSelect } = renderMenu();
    fireEvent.mouseDown(screen.getByTestId('slash-menu-open-date-picker'));
    fireEvent.click(option('Zadanie — żółć'));
    expect(onOpenDatePicker).toHaveBeenCalledTimes(1);
    expect(onSelect).toHaveBeenCalledTimes(1);
  });
});
