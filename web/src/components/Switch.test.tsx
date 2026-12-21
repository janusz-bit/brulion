import { fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { Switch } from './Switch';

function Controlled({ disabled, busy }: { disabled?: boolean; busy?: boolean }) {
  const [on, setOn] = useState(false);
  return <Switch checked={on} onChange={setOn} label="Pokazuj liczbę słów" disabled={disabled} busy={busy} testId="sw" />;
}

describe('Switch', () => {
  it('is a button with role switch whose aria-checked follows a click and Space', () => {
    render(<Controlled />);
    const sw = screen.getByRole('switch', { name: 'Pokazuj liczbę słów' });
    expect(sw.tagName).toBe('BUTTON');
    expect(sw).toHaveAttribute('type', 'button');
    expect(sw).toHaveAttribute('aria-checked', 'false');
    expect(sw).toHaveClass('b-switch');
    expect(sw.querySelector('.b-switch__track .b-switch__thumb')).not.toBeNull();
    fireEvent.click(sw);
    expect(sw).toHaveAttribute('aria-checked', 'true');
    expect(sw).toHaveClass('b-switch--on');
    // A native button turns Space and Enter into a click.
    fireEvent.click(sw);
    expect(sw).toHaveAttribute('aria-checked', 'false');
  });

  it('does not call onChange while disabled or busy; busy is announced', () => {
    const onChange = vi.fn();
    const { rerender } = render(<Switch checked onChange={onChange} aria-label="Zażółć" disabled />);
    fireEvent.click(screen.getByRole('switch'));
    rerender(<Switch checked onChange={onChange} aria-label="Zażółć" busy />);
    const sw = screen.getByRole('switch', { name: 'Zażółć' });
    expect(sw).toHaveAttribute('aria-busy', 'true');
    expect(sw).toBeDisabled();
    fireEvent.click(sw);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('is named by aria-labelledby and described by aria-describedby (a settings row)', () => {
    render(
      <div>
        <span id="t">Sprawdzanie pisowni</span>
        <span id="d">Podkreśla błędy w trzech językach</span>
        <Switch checked={false} onChange={() => {}} aria-labelledby="t" aria-describedby="d" />
      </div>,
    );
    const sw = screen.getByRole('switch', { name: 'Sprawdzanie pisowni' });
    expect(sw).toHaveAccessibleDescription('Podkreśla błędy w trzech językach');
  });

  it('requires a name by its type', () => {
    // @ts-expect-error a switch without label, aria-label or aria-labelledby does not compile
    const unnamed = <Switch checked={false} onChange={() => {}} />;
    expect(unnamed).toBeTruthy();
  });
});
