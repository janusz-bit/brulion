import { useState } from 'react';
import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { SegmentedControl, type SegmentedOption } from './SegmentedControl';

type TabKey = 'konspekt' | 'linki' | 'dzien' | 'graf' | 'zolc';

const OPTIONS: Array<SegmentedOption<TabKey>> = [
  { value: 'konspekt', label: 'Konspekt' },
  { value: 'linki', label: 'Linki' },
  { value: 'dzien', label: 'Dzień' },
  { value: 'graf', label: 'Graf' },
];

function StatefulSegmented({
  options = OPTIONS,
  initial = 'konspekt',
  role = 'tablist',
}: {
  options?: Array<SegmentedOption<TabKey>>;
  initial?: TabKey;
  role?: 'tablist' | 'radiogroup';
}) {
  const [value, setValue] = useState<TabKey>(initial);
  return (
    <SegmentedControl
      options={options}
      value={value}
      onChange={setValue}
      ariaLabel="Sekcje inspektora"
      role={role}
      testIdPrefix="seg"
    />
  );
}

describe('SegmentedControl keyboard navigation and roving focus', () => {
  it('moves the choice and the focus two options on two consecutive arrow presses', () => {
    render(<StatefulSegmented />);
    const first = screen.getByTestId('seg-konspekt');
    const second = screen.getByTestId('seg-linki');
    const third = screen.getByTestId('seg-dzien');

    first.focus();
    expect(document.activeElement).toBe(first);

    fireEvent.keyDown(document.activeElement!, { key: 'ArrowRight' });
    expect(document.activeElement).toBe(second);
    expect(second).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(document.activeElement!, { key: 'ArrowRight' });
    expect(document.activeElement).toBe(third);
    expect(third).toHaveAttribute('aria-selected', 'true');
    expect(third).toHaveAttribute('tabindex', '0');
    expect(first).toHaveAttribute('tabindex', '-1');
    expect(second).toHaveAttribute('tabindex', '-1');
  });

  it('skips a disabled option in both directions and wraps at the ends', () => {
    const withDisabled: Array<SegmentedOption<TabKey>> = [
      { value: 'konspekt', label: 'Konspekt' },
      { value: 'linki', label: 'Linki', disabled: true },
      { value: 'dzien', label: 'Dzień' },
      { value: 'zolc', label: 'Żółć' },
    ];
    render(<StatefulSegmented options={withDisabled} initial="konspekt" />);

    const konspekt = screen.getByTestId('seg-konspekt');
    const dzien = screen.getByTestId('seg-dzien');
    const zolc = screen.getByTestId('seg-zolc');

    konspekt.focus();
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowRight' });
    expect(document.activeElement).toBe(dzien);
    expect(dzien).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(document.activeElement!, { key: 'ArrowLeft' });
    expect(document.activeElement).toBe(konspekt);
    expect(konspekt).toHaveAttribute('aria-selected', 'true');

    // Wrap backward from first to last
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowLeft' });
    expect(document.activeElement).toBe(zolc);
    expect(zolc).toHaveAttribute('aria-selected', 'true');

    // Wrap forward from last to first
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowRight' });
    expect(document.activeElement).toBe(konspekt);
    expect(konspekt).toHaveAttribute('aria-selected', 'true');
  });

  it('goes to the first and the last enabled option with Home and End', () => {
    const withDisabledEnds: Array<SegmentedOption<TabKey>> = [
      { value: 'konspekt', label: 'Konspekt', disabled: true },
      { value: 'linki', label: 'Linki' },
      { value: 'dzien', label: 'Dzień' },
      { value: 'graf', label: 'Graf' },
      { value: 'zolc', label: 'Żółć', disabled: true },
    ];
    render(<StatefulSegmented options={withDisabledEnds} initial="dzien" />);

    const linki = screen.getByTestId('seg-linki');
    const dzien = screen.getByTestId('seg-dzien');
    const graf = screen.getByTestId('seg-graf');

    dzien.focus();
    fireEvent.keyDown(document.activeElement!, { key: 'End' });
    expect(document.activeElement).toBe(graf);
    expect(graf).toHaveAttribute('aria-selected', 'true');

    fireEvent.keyDown(document.activeElement!, { key: 'Home' });
    expect(document.activeElement).toBe(linki);
    expect(linki).toHaveAttribute('aria-selected', 'true');
  });

  it('moves the focus even when the parent keeps the old value', () => {
    const onChange = vi.fn();
    render(
      <SegmentedControl
        options={OPTIONS}
        value="konspekt"
        onChange={onChange}
        ariaLabel="Tryb"
        testIdPrefix="seg"
      />,
    );

    const first = screen.getByTestId('seg-konspekt');
    const second = screen.getByTestId('seg-linki');
    first.focus();
    fireEvent.keyDown(first, { key: 'ArrowRight' });

    expect(document.activeElement).toBe(second);
    expect(onChange).toHaveBeenCalledWith('linki');
  });

  it('behaves the same as a radiogroup', () => {
    render(<StatefulSegmented role="radiogroup" initial="konspekt" />);
    const radios = screen.getAllByRole('radio');
    expect(radios).toHaveLength(4);
    expect(radios[0]).toHaveAttribute('aria-checked', 'true');
    expect(radios[0]).not.toHaveAttribute('aria-selected');

    radios[0]!.focus();
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowRight' });
    expect(document.activeElement).toBe(radios[1]);
    expect(radios[1]).toHaveAttribute('aria-checked', 'true');
    expect(radios[0]).toHaveAttribute('aria-checked', 'false');

    fireEvent.keyDown(document.activeElement!, { key: 'End' });
    expect(document.activeElement).toBe(radios[3]);
    expect(radios[3]).toHaveAttribute('aria-checked', 'true');
  });

  it('leaves Alt, Ctrl and Meta arrows to the shell', () => {
    const onChange = vi.fn();
    render(
      <SegmentedControl
        options={OPTIONS}
        value="konspekt"
        onChange={onChange}
        ariaLabel="Sekcje"
        testIdPrefix="seg"
      />,
    );
    const first = screen.getByTestId('seg-konspekt');
    first.focus();

    for (const modifier of [{ altKey: true }, { ctrlKey: true }, { metaKey: true }]) {
      const ev = new KeyboardEvent('keydown', {
        key: 'ArrowRight',
        bubbles: true,
        cancelable: true,
        ...modifier,
      });
      first.dispatchEvent(ev);
      expect(ev.defaultPrevented).toBe(false);
    }
    expect(onChange).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(first);
  });

  it('keeps one Tab stop when the value matches no enabled option', () => {
    const options: Array<SegmentedOption<TabKey>> = [
      { value: 'konspekt', label: 'Konspekt', disabled: true },
      { value: 'linki', label: 'Linki' },
      { value: 'dzien', label: 'Dzień' },
    ];
    render(
      <SegmentedControl
        options={options}
        value={'nieznany' as TabKey}
        onChange={vi.fn()}
        ariaLabel="Sekcje"
        testIdPrefix="seg"
      />,
    );

    expect(screen.getByTestId('seg-konspekt')).toHaveAttribute('tabindex', '-1');
    expect(screen.getByTestId('seg-linki')).toHaveAttribute('tabindex', '0');
    expect(screen.getByTestId('seg-dzien')).toHaveAttribute('tabindex', '-1');
  });

  it('stays put with a single enabled option and does not call onChange', () => {
    const onChange = vi.fn();
    const options: Array<SegmentedOption<TabKey>> = [
      { value: 'konspekt', label: 'Konspekt', disabled: true },
      { value: 'dzien', label: 'Dzień' },
    ];
    render(
      <SegmentedControl
        options={options}
        value="dzien"
        onChange={onChange}
        ariaLabel="Sekcje"
        testIdPrefix="seg"
      />,
    );

    const only = screen.getByTestId('seg-dzien');
    only.focus();
    fireEvent.keyDown(only, { key: 'ArrowRight' });
    fireEvent.keyDown(only, { key: 'Home' });
    expect(document.activeElement).toBe(only);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('ignores other keys and an empty list of options', () => {
    const onChange = vi.fn();
    const { rerender } = render(
      <SegmentedControl
        options={OPTIONS}
        value="konspekt"
        onChange={onChange}
        ariaLabel="Sekcje"
        testIdPrefix="seg"
      />,
    );
    const first = screen.getByTestId('seg-konspekt');
    first.focus();
    fireEvent.keyDown(first, { key: 'ArrowDown' });
    fireEvent.keyDown(first, { key: 'Enter' });
    expect(onChange).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(first);

    expect(() =>
      rerender(
        <SegmentedControl
          options={[]}
          value="konspekt"
          onChange={onChange}
          ariaLabel="Puste"
        />,
      ),
    ).not.toThrow();
  });
});
