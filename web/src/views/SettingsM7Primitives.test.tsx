import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { ReorderList, SettingsSwitchRow } from './SettingsM7Primitives';

function Harness({ onChange }: { onChange: (next: boolean) => void }) {
  const [checked, setChecked] = useState(false);
  return (
    <SettingsSwitchRow
      title="Zażółć gęślą jaźń"
      description="Opis przełącznika"
      checked={checked}
      testId="toggle"
      onChange={(next) => {
        onChange(next);
        setChecked(next);
      }}
    />
  );
}

describe('SettingsSwitchRow', () => {
  it('renders the thumb inside a track', () => {
    render(<SettingsSwitchRow title="Tytuł" checked={false} onChange={() => {}} testId="toggle" />);
    const button = screen.getByTestId('toggle');
    const track = button.querySelector('.b-switch__track');
    expect(track).not.toBeNull();
    expect(track?.getAttribute('aria-hidden')).toBe('true');
    expect(track?.querySelector('.b-switch__thumb')).not.toBeNull();
    // The thumb never sits directly in the button: without a track it floats alone.
    expect(button.querySelector(':scope > .b-switch__thumb')).toBeNull();
  });

  it('is a labelled switch that toggles b-switch--on and aria-checked', () => {
    const onChange = vi.fn();
    render(<Harness onChange={onChange} />);
    const button = screen.getByRole('switch', { name: 'Zażółć gęślą jaźń' });
    expect(button.tagName).toBe('BUTTON');
    expect(button.getAttribute('type')).toBe('button');
    expect(button.getAttribute('aria-checked')).toBe('false');
    expect(button.classList.contains('b-switch')).toBe(true);
    expect(button.classList.contains('b-switch--on')).toBe(false);
    const describedBy = button.getAttribute('aria-describedby');
    expect(describedBy && document.getElementById(describedBy)?.textContent).toBe(
      'Opis przełącznika',
    );

    fireEvent.click(button);
    expect(onChange).toHaveBeenLastCalledWith(true);
    expect(button.getAttribute('aria-checked')).toBe('true');
    expect(button.classList.contains('b-switch--on')).toBe(true);

    fireEvent.click(button);
    expect(onChange).toHaveBeenLastCalledWith(false);
    expect(button.getAttribute('aria-checked')).toBe('false');
    expect(button.classList.contains('b-switch--on')).toBe(false);
  });

  it('does not toggle while disabled', () => {
    const onChange = vi.fn();
    render(
      <SettingsSwitchRow title="Tytuł" checked onChange={onChange} disabled testId="toggle" />,
    );
    const button = screen.getByTestId('toggle');
    expect(button.hasAttribute('disabled')).toBe(true);
    expect(button.classList.contains('b-switch--on')).toBe(true);
    fireEvent.click(button);
    expect(onChange).not.toHaveBeenCalled();
  });
});

describe('ReorderList', () => {
  it('renders each visibility switch with a track and reports toggles', () => {
    const onToggle = vi.fn();
    render(
      <ReorderList
        ariaLabel="Kolejność"
        testIdPrefix="reorder"
        items={[
          { id: 'a', label: 'Dziennik', visible: true },
          { id: 'b', label: 'Zadania', visible: false },
          { id: 'c', label: 'Stałe', visible: true, locked: true },
        ]}
        onMove={() => {}}
        onToggle={onToggle}
      />,
    );
    const on = screen.getByTestId('reorder-a-toggle');
    const off = screen.getByTestId('reorder-b-toggle');
    for (const button of [on, off]) {
      expect(button.getAttribute('role')).toBe('switch');
      expect(button.getAttribute('aria-label')).toBeTruthy();
      expect(button.querySelector('.b-switch__track > .b-switch__thumb')).not.toBeNull();
    }
    expect(on.getAttribute('aria-checked')).toBe('true');
    expect(on.classList.contains('b-switch--on')).toBe(true);
    expect(off.getAttribute('aria-checked')).toBe('false');
    expect(off.classList.contains('b-switch--on')).toBe(false);
    expect(screen.queryByTestId('reorder-c-toggle')).toBeNull();

    fireEvent.click(off);
    expect(onToggle).toHaveBeenCalledWith('b', true);
    fireEvent.click(on);
    expect(onToggle).toHaveBeenCalledWith('a', false);
  });
});
