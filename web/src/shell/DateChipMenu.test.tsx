import { act, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { parseStylesheet } from '@/test/cssRules';
import { readRawStylesheet } from '@/test/stylesheets';
import { DateChipMenu, type DateChipKind, type DateChipMenuValue } from './DateChipMenu';

function setViewport(width: number, height = 800) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: height });
  fireEvent(window, new Event('resize'));
}

interface HarnessProps {
  kind?: DateChipKind;
  initialValue?: DateChipMenuValue;
  onChange?: (next: DateChipMenuValue) => void;
  onRemove?: () => void;
  unmountChipOnRemove?: boolean;
}

function DateChipHarness({
  kind = 'due',
  initialValue = { date: '2026-12-21', time: '', alarm: false, recurrence: '' },
  onChange,
  onRemove,
  unmountChipOnRemove = false,
}: HarnessProps) {
  const [open, setOpen] = useState(false);
  const [chipPresent, setChipPresent] = useState(true);
  const [value, setValue] = useState<DateChipMenuValue>(initialValue);

  return (
    <div className="block-row" data-block-id="b-zażółć">
      <button type="button" className="task-check-btn" data-testid="block-fallback-check">
        Zażółć gęślą jaźń
      </button>
      {chipPresent ? (
        <button
          type="button"
          className="b-chip b-chip--due b-chip--interactive block-chip"
          data-testid={`date-chip-${kind}-b-zażółć`}
          onClick={() => setOpen(true)}
        >
          {value.date}
        </button>
      ) : null}
      <button type="button" data-testid="outside-btn">
        Poza oknem
      </button>
      <DateChipMenu
        open={open}
        anchor={{ x: 120, y: 160 }}
        kind={kind}
        todayIso="2026-12-21"
        value={value}
        onChange={(next) => {
          setValue(next);
          onChange?.(next);
        }}
        onRemove={() => {
          if (unmountChipOnRemove) {
            setChipPresent(false);
          }
          onRemove?.();
        }}
        onClose={() => setOpen(false)}
      />
    </div>
  );
}

function resolveZIndex(rawValue: string, zTokens: Map<string, number>): number {
  const varMatch = /^var\(\s*(--brulion-z-[a-z0-9-]+)\s*\)$/.exec(rawValue.trim());
  expect(
    varMatch,
    `expected z-index "${rawValue}" to use a var(--brulion-z-*) design token`,
  ).not.toBeNull();
  const tokenName = varMatch![1]!;
  const resolved = zTokens.get(tokenName);
  expect(resolved, `expected ${tokenName} to be defined in tokens.css`).toBeDefined();
  return resolved!;
}

describe('DateChipMenu overlay, focus return, and mobile layout', () => {
  beforeEach(() => {
    resetOverlayStackForTests();
    setViewport(1200, 800);
  });

  afterEach(() => {
    resetOverlayStackForTests();
    document.documentElement.removeAttribute('data-mobile-shell');
    document.documentElement.removeAttribute('data-landscape-phone');
  });

  it('moves focus inside on open, closes immediately on Escape without clicking inside, and restores focus to the opener chip', () => {
    render(<DateChipHarness />);
    const opener = screen.getByTestId('date-chip-due-b-zażółć');
    opener.focus();
    expect(opener).toHaveFocus();

    fireEvent.click(opener);
    const dialog = screen.getByTestId('date-chip-menu');
    expect(dialog.contains(document.activeElement)).toBe(true);

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('date-chip-menu')).toBeNull();
    expect(opener).toHaveFocus();
  });

  it('commits drafts (including Polish recurrence rules with diacritics) on Done and restores focus to the opener chip', () => {
    const onChange = vi.fn();
    render(
      <DateChipHarness
        kind="reminder"
        initialValue={{ date: '2026-12-21', time: '09:00', alarm: false, recurrence: '' }}
        onChange={onChange}
      />,
    );
    const opener = screen.getByTestId('date-chip-reminder-b-zażółć');
    opener.focus();
    fireEvent.click(opener);

    fireEvent.change(screen.getByTestId('date-chip-date'), {
      target: { value: '2026-12-30' },
    });
    fireEvent.change(screen.getByTestId('date-chip-time'), {
      target: { value: '18:15' },
    });
    const recurInput = screen.getByTestId('date-chip-recur-input');
    recurInput.focus();
    fireEvent.change(recurInput, {
      target: { value: 'co 2 tygodnie w środę' },
    });

    const doneBtn = screen.getByTestId('date-chip-done');
    act(() => {
      doneBtn.focus();
    });
    fireEvent.click(doneBtn);
    expect(screen.queryByTestId('date-chip-menu')).toBeNull();
    expect(onChange).toHaveBeenCalledWith({
      date: '2026-12-30',
      time: '18:15',
      alarm: false,
      recurrence: 'co 2 tygodnie w środę',
    });
    expect(opener).toHaveFocus();
  });

  it('restores focus on Remove (to opener when kept, or to the block row control when the chip unmounts) and on mobile backdrop click', () => {
    setViewport(412, 915);
    const onChange = vi.fn();
    const onRemove = vi.fn();
    const { unmount } = render(<DateChipHarness onChange={onChange} onRemove={onRemove} />);
    const opener = screen.getByTestId('date-chip-due-b-zażółć');
    opener.focus();
    fireEvent.click(opener);

    const sheet = screen.getByTestId('date-chip-menu');
    expect(sheet).toHaveClass('eo-sheet', 'date-chip-menu');
    fireEvent.change(screen.getByTestId('date-chip-recur-input'), {
      target: { value: 'w każdy piątek po wykonaniu' },
    });

    const backdrop = sheet.parentElement!;
    expect(backdrop).toHaveClass('eo-sheet-backdrop');
    fireEvent.click(backdrop);
    expect(screen.queryByTestId('date-chip-menu')).toBeNull();
    expect(onChange).toHaveBeenCalledWith(
      expect.objectContaining({ recurrence: 'w każdy piątek po wykonaniu' }),
    );
    expect(opener).toHaveFocus();

    unmount();

    render(<DateChipHarness onRemove={onRemove} unmountChipOnRemove />);
    const removableOpener = screen.getByTestId('date-chip-due-b-zażółć');
    removableOpener.focus();
    fireEvent.click(removableOpener);
    fireEvent.click(screen.getByTestId('date-chip-remove'));
    expect(onRemove).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId('date-chip-menu')).toBeNull();
    expect(screen.getByTestId('block-fallback-check')).toHaveFocus();
  });

  it('sizes .eo-sheet.date-chip-menu to width: 100% on mobile and stacks .eo-sheet-backdrop above .mobile-keyboard-bar using --brulion-z-* tokens', () => {
    const tokensParsed = parseStylesheet(readRawStylesheet('tokens.css'));
    const rootRule = tokensParsed.rules.find(
      (r) => r.atRules.length === 0 && r.selector === ":root, :root[data-theme='dark']",
    );
    expect(rootRule).toBeDefined();
    const zTokens = new Map<string, number>();
    for (const decl of rootRule!.declarations) {
      if (decl.property.startsWith('--brulion-z-')) {
        zTokens.set(decl.property, Number(decl.value));
      }
    }

    const eoParsed = parseStylesheet(readRawStylesheet('editor-outliner.css'));
    const polishParsed = parseStylesheet(readRawStylesheet('views-polish.css'));

    const popoverWidthIndex = eoParsed.rules.findIndex(
      (r) => r.selector === '.date-chip-menu' && r.declarations.some((d) => d.property === 'width'),
    );
    const sheetWidthRuleIndex = eoParsed.rules.findIndex(
      (r) =>
        r.selector === '.eo-sheet.date-chip-menu' &&
        r.declarations.some((d) => d.property === 'width' && d.value.trim() === '100%'),
    );
    expect(popoverWidthIndex).toBeGreaterThanOrEqual(0);
    expect(
      eoParsed.rules[popoverWidthIndex]!.declarations.find((d) => d.property === 'width')?.value,
    ).toBe('280px');
    expect(
      sheetWidthRuleIndex,
      'expected .eo-sheet.date-chip-menu { width: 100% } after .date-chip-menu',
    ).toBeGreaterThan(popoverWidthIndex);

    const sheetBackdropRule = eoParsed.rules.find((r) => r.selector === '.eo-sheet-backdrop');
    expect(sheetBackdropRule).toBeDefined();
    const sheetBackdropZ = sheetBackdropRule!.declarations.find((d) => d.property === 'z-index');
    expect(sheetBackdropZ).toBeDefined();

    const keyboardBarRule = polishParsed.rules.find((r) => r.selector === '.mobile-keyboard-bar');
    expect(keyboardBarRule).toBeDefined();
    const keyboardBarZ = keyboardBarRule!.declarations.find((d) => d.property === 'z-index');
    expect(keyboardBarZ).toBeDefined();

    const backdropLevel = resolveZIndex(sheetBackdropZ!.value, zTokens);
    const keyboardBarLevel = resolveZIndex(keyboardBarZ!.value, zTokens);
    expect(backdropLevel).toBeGreaterThan(keyboardBarLevel);
  });
});
