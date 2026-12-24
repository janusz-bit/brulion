import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { ToastStack } from '@/components';
import { CommandPalette } from '@/shell/CommandPalette';
import { CodeBlockView } from '@/shell/OfmBlocks';
import { QuickSwitcher } from '@/shell/QuickSwitcher';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { de } from '@/i18n/de';
import { pl } from '@/i18n/pl';
import { readStylesheet } from '@/test/stylesheets';

// Rules of DESIGN.md that a stylesheet or a component broke once, pinned where they live.

const css = (name: string) => readStylesheet(name);

/** The declarations of the first rule whose selector is exactly `selector`. */
function rule(source: string, selector: string): string {
  // Comments out first: a pattern that skips them in place backtracks for seconds on a large sheet.
  const plain = source.replace(/\/\*[\s\S]*?\*\//g, '');
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const found = new RegExp(`(?:^|\\})\\s*${escaped}\\s*\\{([^}]*)\\}`).exec(plain);
  if (!found) throw new Error(`no rule for ${selector}`);
  return found[1]!;
}

describe('the block being written', () => {
  it('has no focus rectangle, whatever key was pressed last', () => {
    const declarations = rule(
      css('editor-outliner.css'),
      ":root[data-input-modality='keyboard'] .block-input:focus-visible",
    );
    expect(declarations).toContain('outline: none');
  });

  it("draws its chips in the interface's font, a step under the note's size", () => {
    const declarations = rule(css('editor-outliner.css'), '.b-chip.block-chip');
    expect(declarations).toContain('font-family: var(--brulion-font-ui)');
    expect(declarations).toContain('font-size: 0.82em');
  });

  it('shows a calculation in ink on a well, not in coral', () => {
    const declarations = rule(css('editor-outliner.css'), '.eo-inline-calc');
    expect(declarations).not.toContain('accent');
    expect(declarations).toContain('color: var(--brulion-fg)');
  });

  it("names a task's state in the interface's font, not in mono capitals", () => {
    const declarations = rule(css('editor-outliner.css'), '.task-state-badge');
    expect(declarations).toContain('font-family: var(--brulion-font-ui)');
    expect(declarations).not.toContain('text-transform');
  });
});

describe('lists, cells and capsules', () => {
  it('draws one caret for every drop-down list and keeps room for it', () => {
    const declarations = rule(css('app.css'), 'select:not([multiple])');
    expect(declarations).toContain('appearance: none');
    expect(declarations).toMatch(/background-image:[\s\S]*!important/);
    expect(declarations).toContain('padding-right: 24px !important');
    // In the palette's colours: no literal the token test would refuse.
    expect(declarations).toContain('var(--brulion-fg-muted)');
  });

  it('shows dots, not cut titles, in month cells under 72 px', () => {
    const source = css('views-polish.css');
    expect(rule(source, '.calendar-grid')).toContain('container-type: inline-size');
    const narrow = /@container calendar-grid \(max-width: 563px\)\s*\{([\s\S]*?)\n\}/.exec(source);
    expect(narrow).not.toBeNull();
    expect(narrow![1]).toMatch(/\.calendar-pill,[\s\S]*display: none/);
    expect(narrow![1]).toMatch(/\.calendar-cell__dots\s*\{[^}]*display: inline-flex/);
    expect(rule(source, '.calendar-cell__more')).toContain('white-space: nowrap');
    expect(rule(source, '.calendar-allday__more')).toContain('white-space: nowrap');
  });

  it("lays the inspector's six tabs out in two even rows", () => {
    const declarations = rule(css('nocny2-clean.css'), '.shell-inspector__tabs.b-segmented');
    expect(declarations).toContain('grid-template-columns: repeat(3, minmax(0, 1fr))');
    expect(declarations).not.toContain('flex-wrap');
  });

  it("starts an agent's thread in the interface's voice, with no box and no icon tile", () => {
    const source = css('agents-unified.css');
    const title = rule(source, '.agents-empty-canvas__title');
    expect(title).toContain('font-family: var(--brulion-font-ui)');
    expect(title).toContain('font-size: 24px');
    expect(title).toContain('font-weight: 600');
    expect(rule(source, '.agents-empty-canvas__icon')).toContain('display: none');
    expect(rule(source, '.agents-empty-canvas__card')).not.toContain('border');
  });

  it("marks a toast's tone with an icon, never with a coloured edge", () => {
    const source = css('app.css');
    expect(source).not.toMatch(/\.b-toast--(?:success|warning|danger)\s*\{[^}]*border-left/);

    render(
      <ToastStack
        closeLabel="Zamknij"
        onDismiss={() => undefined}
        toasts={[
          { id: 'a', message: 'Zapisano', tone: 'success' },
          { id: 'b', message: 'Nie udało się', tone: 'danger' },
          { id: 'c', message: 'Zwykła wiadomość' },
        ]}
      />,
    );
    const [done, failed, plain] = screen.getAllByRole('status');
    expect(done!.querySelector('svg.b-toast__mark')).not.toBeNull();
    expect(failed!.querySelector('svg.b-toast__mark')).not.toBeNull();
    expect(plain!.querySelector('.b-toast__mark')).toBeNull();
  });

  it("wraps a toast's message, never squeezes its buttons into each other", () => {
    expect(rule(css('app.css'), '.b-toast > .b-btn')).toContain('flex-shrink: 0');
  });
});

describe('the palette and the switcher', () => {
  it("gives a view's command the icon of its place in the rail", async () => {
    window.localStorage.clear();
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    render(<CommandPalette />);
    act(() => useAppStore.getState().setPaletteOpen(true));
    const input = await screen.findByRole('textbox', { name: /polecenie|command/i });
    for (const [query, icon] of [
      ['Dziennik', 'book-open'],
      ['Zadań', 'list-todo'],
      ['Kalendarz', 'calendar'],
      ['Fiszki', 'layers'],
      ['Ustawienia', 'settings'],
    ] as const) {
      fireEvent.change(input, { target: { value: query } });
      const list = screen.getByRole('listbox');
      const row = within(list)
        .getAllByRole('option')
        .find((option) => option.querySelector(`[data-brulion-icon="${icon}"]`));
      expect(row, `${query} has no ${icon} icon`).toBeDefined();
    }
  });

  it('offers a new page in the words and quotation marks of the language', async () => {
    window.localStorage.clear();
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    render(<QuickSwitcher />);
    act(() => useAppStore.getState().setSwitcherOpen(true));
    fireEvent.change(await screen.findByRole('textbox'), {
      target: { value: 'żółw którego nie ma' },
    });
    const create = await screen.findByTestId('switcher-create-note-btn');
    expect(create).toHaveTextContent('Nowa strona „żółw którego nie ma”');
    expect(create).not.toHaveTextContent('“');
    expect(document.querySelector('.palette-footer')).toHaveTextContent('nowa karta');
  });
});

describe('words of the interface', () => {
  it("offers a code block's copy in the UI's language", () => {
    useAppStore.setState({ language: 'pl' });
    render(<CodeBlockView language="rust" code={'fn żółw() {}'} />);
    const copy = screen.getByRole('button', { name: 'Kopiuj kod' });
    expect(copy).toHaveTextContent('Kopiuj');
    expect(copy).not.toHaveTextContent('Copy');
  });
});

describe('quotation marks of the translations', () => {
  it('closes „ with ” in Polish and with “ in German', () => {
    for (const [key, text] of Object.entries(pl)) {
      if (typeof text !== 'string') continue;
      expect(text, `pl.${key}`).not.toMatch(/„[^”“"]*"/);
    }
    for (const [key, text] of Object.entries(de)) {
      if (typeof text !== 'string') continue;
      expect(text, `de.${key}`).not.toMatch(/„[^”“"]*["”]/);
    }
  });
});
