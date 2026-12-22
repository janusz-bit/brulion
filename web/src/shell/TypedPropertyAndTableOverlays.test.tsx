import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Modal } from '@/components';
import { BrulionClient, createMockTransport, type PageProperty, type RichTableBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { parseStylesheet } from '@/test/cssRules';
import { readRawStylesheet, readStylesheet } from '@/test/stylesheets';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { resetOverlayStackForTests } from './overlayStack';
import { getQaCoverageSnapshot, resetQaCoverage } from './qaCoverage';
import { TypedPropertyRow } from './TypedPropertyRow';

function setViewport(width: number, height = 800) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: height });
  if (width < 720) {
    document.documentElement.dataset.mobileShell = 'true';
  } else {
    delete document.documentElement.dataset.mobileShell;
  }
  fireEvent(window, new Event('resize'));
}

const POLISH_PROPERTY: PageProperty = {
  key: 'źródło',
  value: 'Zażółć gęślą jaźń — Łódź',
  valueType: 'text',
};

const POLISH_TABLE: RichTableBlock = {
  index: 0,
  startLine: 0,
  headers: ['Źródło żółci', 'Kwota łącznie'],
  alignments: ['left', 'right'],
  rows: [
    ['Łódź', '250'],
    ['Ćma', '45'],
  ],
  evaluatedCells: [
    [
      { value: 'Łódź', isFormula: false },
      { value: '250', isFormula: false },
    ],
    [
      { value: 'Ćma', isFormula: false },
      { value: '45', isFormula: false },
    ],
  ],
  hasFormulas: false,
};

describe('TypedPropertyRow type menu & InteractiveTableBlock overlays and toolbar', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    resetOverlayStackForTests();
    resetQaCoverage();
    setViewport(1200, 800);
    await act(async () => {
      await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'pl' })));
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
    cleanup();
    resetOverlayStackForTests();
    delete document.documentElement.dataset.mobileShell;
    useAppStore.getState().dispose();
  });

  it('portals TypedPropertyRow type menu, supports Arrow/Home/End roving focus, closes on Escape, and returns focus to trigger', () => {
    const onSave = vi.fn();
    const { container } = render(
      <TypedPropertyRow pageId="Żółw.md" property={POLISH_PROPERTY} onSave={onSave} onDelete={vi.fn()} />,
    );

    const trigger = screen.getByTestId('typed-prop-type-źródło');
    // Click without prior .focus() (as WebKitGTK does on pointer click) to verify explicit returnFocusTo
    fireEvent.click(trigger);

    const menu = screen.getByTestId('typed-prop-type-menu');
    expect(menu).toHaveAttribute('role', 'menu');
    expect(container.contains(menu)).toBe(false);
    expect(menu.parentElement).toBe(document.body);
    expect(getQaCoverageSnapshot().menus).toContain('typed-property-type-menu');

    // Checked radio item starts with roving focus
    const textOpt = screen.getByTestId('typed-prop-type-option-text');
    const numberOpt = screen.getByTestId('typed-prop-type-option-number');
    const aliasesOpt = screen.getByTestId('typed-prop-type-option-aliases');
    expect(textOpt).toHaveFocus();
    expect(textOpt).toHaveAttribute('aria-checked', 'true');

    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(numberOpt).toHaveFocus();

    fireEvent.keyDown(menu, { key: 'End' });
    expect(aliasesOpt).toHaveFocus();

    fireEvent.keyDown(menu, { key: 'Home' });
    expect(textOpt).toHaveFocus();

    fireEvent.keyDown(menu, { key: 'ArrowUp' });
    expect(aliasesOpt).toHaveFocus();

    // Escape closes without saving and restores focus to trigger button
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('typed-prop-type-menu')).toBeNull();
    expect(onSave).not.toHaveBeenCalled();
    expect(trigger).toHaveFocus();
  });

  it('saves Polish property value with newly chosen type and restores focus to trigger on selection', () => {
    const onSave = vi.fn();
    render(<TypedPropertyRow pageId="Żółw.md" property={POLISH_PROPERTY} onSave={onSave} onDelete={vi.fn()} />);

    const trigger = screen.getByTestId('typed-prop-type-źródło');
    fireEvent.click(trigger);

    fireEvent.click(screen.getByTestId('typed-prop-type-option-tags'));
    expect(onSave).toHaveBeenCalledWith(
      'źródło',
      'Zażółć gęślą jaźń — Łódź',
      'tags',
      'Zażółć gęślą jaźń — Łódź',
    );
    expect(screen.queryByTestId('typed-prop-type-menu')).toBeNull();
    expect(trigger).toHaveFocus();
  });

  it('renders TypedPropertyRow type menu as a full-width mobile bottom sheet with scrim at 412×915', () => {
    setViewport(412, 915);
    render(<TypedPropertyRow pageId="Żółw.md" property={POLISH_PROPERTY} onSave={vi.fn()} onDelete={vi.fn()} />);

    const trigger = screen.getByTestId('typed-prop-type-źródło');
    fireEvent.click(trigger);

    const sheet = screen.getByTestId('typed-prop-type-menu');
    expect(sheet).toHaveAttribute('data-placement', 'sheet');
    expect(sheet).toHaveClass('eo-sheet', 'b-popover-sheet');
    expect(sheet).not.toHaveClass('eo-popover');

    const backdrop = sheet.parentElement;
    expect(backdrop).not.toBeNull();
    expect(backdrop).toHaveClass('eo-sheet-backdrop', 'b-popover-backdrop');

    // Clicking the backdrop scrim closes the sheet and returns focus to trigger
    fireEvent.click(backdrop!);
    expect(screen.queryByTestId('typed-prop-type-menu')).toBeNull();
    expect(trigger).toHaveFocus();
  });

  it('closes InteractiveTableBlock column popover as topmost overlay without closing an underlying Modal, and restores focus on Escape and sort actions', () => {
    const onModalClose = vi.fn();
    render(
      <Modal open onClose={onModalClose} ariaLabel="Okno właściwości źdźbła">
        <InteractiveTableBlock table={POLISH_TABLE} pageId="Notatki/Żółć.md" />
      </Modal>,
    );

    const colTrigger = screen.getByTestId('itable-col-menu-0');
    fireEvent.click(colTrigger);

    const modal = screen.getByRole('dialog', { name: 'Okno właściwości źdźbła' });
    const popover = screen.getByTestId('itable-sort-filter-popover');
    // Popover must portal inside the enclosing Modal (via `portalTarget`), not outside to `document.body`,
    // so screen readers see it inside `aria-modal="true"` and Modal's Tab focus trap does not steal focus.
    expect(modal.contains(popover)).toBe(true);
    expect(popover.contains(document.activeElement)).toBe(true);
    fireEvent.keyDown(document.activeElement!, { key: 'Tab' });
    expect(screen.getByTestId('itable-sort-filter-popover')).toBeInTheDocument();
    expect(popover.contains(document.activeElement)).toBe(true);

    // Escape closes only the column popover, leaving the underlying Modal open, and returns focus
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();
    expect(onModalClose).not.toHaveBeenCalled();
    expect(colTrigger).toHaveFocus();

    // Reopen and choose Sort A->Z: must close popover, sort rows, and return focus to colTrigger (no focus-lost)
    fireEvent.click(colTrigger);
    const reopened = screen.getByTestId('itable-sort-filter-popover');
    fireEvent.click(within(reopened).getByTestId('itable-sort-asc'));
    expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();
    expect(colTrigger).toHaveFocus();
    const rows = screen.getAllByRole('row');
    expect(rows[1]).toHaveTextContent('Ćma');
    expect(rows[2]).toHaveTextContent('Łódź');
  });

  it('renders InteractiveTableBlock column popover as a full-width mobile bottom sheet with scrim at 412×915', () => {
    setViewport(412, 915);
    render(<InteractiveTableBlock table={POLISH_TABLE} pageId="Notatki/Żółć.md" />);

    const colTrigger = screen.getByTestId('itable-col-menu-0');
    fireEvent.click(colTrigger);

    const sheet = screen.getByTestId('itable-sort-filter-popover');
    expect(sheet).toHaveAttribute('data-placement', 'sheet');
    expect(sheet).toHaveClass('eo-sheet', 'b-popover-sheet');
    expect(sheet).not.toHaveClass('eo-popover');

    const backdrop = sheet.parentElement;
    expect(backdrop).not.toBeNull();
    expect(backdrop).toHaveClass('eo-sheet-backdrop', 'b-popover-backdrop');

    // Backdrop scrim click dismisses sheet and restores focus to column trigger
    fireEvent.click(backdrop!);
    expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();
    expect(colTrigger).toHaveFocus();
  });

  it('wraps InteractiveTableBlock toolbar instead of clipping "Eksportuj CSV" behind a hidden horizontal scrollbar, and removes raw .tp-type-menu positioning', () => {
    render(<InteractiveTableBlock table={POLISH_TABLE} pageId="Notatki/Żółć.md" />);
    const toolbar = screen.getByTestId('itable-toolbar-0');
    const csvBtn = screen.getByTestId('itable-export-csv');
    expect(csvBtn).toHaveTextContent('Eksportuj CSV');

    const rawCss = readRawStylesheet('rich-blocks-views.css');
    const parsed = parseStylesheet(rawCss);
    expect(parsed.rules.some((r) => r.selector.includes('.tp-type-menu'))).toBe(false);

    const style = document.createElement('style');
    style.textContent = ['app.css', 'editor-outliner.css', 'rich-blocks-views.css', 'components.css']
      .map(readStylesheet)
      .join('\n');
    document.head.appendChild(style);
    try {
      const toolbarCss = getComputedStyle(toolbar);
      expect(toolbarCss.flexWrap).toBe('wrap');
      expect(toolbarCss.overflowX).not.toMatch(/auto|scroll|hidden/);

      const csvCss = getComputedStyle(csvBtn);
      expect(csvCss.flexShrink).toBe('0');
      expect(csvCss.whiteSpace).toBe('nowrap');

      // Mobile sheet rule for .eo-sheet.itb__col-popover must span 100% width with max-width: none
      const sheetRule = parsed.rules.find((r) => r.selector === '.eo-sheet.itb__col-popover');
      expect(sheetRule).toBeDefined();
      expect(sheetRule?.declarations).toEqual(
        expect.arrayContaining([
          expect.objectContaining({ property: 'width', value: '100%' }),
          expect.objectContaining({ property: 'max-width', value: 'none' }),
        ]),
      );
    } finally {
      style.remove();
    }
  });
});
