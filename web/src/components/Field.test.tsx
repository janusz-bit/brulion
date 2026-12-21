import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { Field } from './Field';

describe('Field', () => {
  it('labels the control (label[for]) and gives it the .b-field look', () => {
    render(<Field label="Tytuł strony">{(control) => <input {...control} />}</Field>);
    const input = screen.getByRole('textbox', { name: 'Tytuł strony' });
    expect(input).toHaveClass('b-field');
    expect(input).not.toHaveAttribute('aria-invalid');
    expect(input).not.toHaveAttribute('aria-describedby');
  });

  it('describes the control by its hint then its error and marks it invalid only with an error', () => {
    const { rerender } = render(
      <Field label="Zażółć gęślą jaźń" hint="Widoczny w drzewie stron">
        {(control) => <input {...control} />}
      </Field>,
    );
    const input = screen.getByRole('textbox', { name: 'Zażółć gęślą jaźń' });
    expect(input).toHaveAccessibleDescription('Widoczny w drzewie stron');
    expect(input).not.toHaveAttribute('aria-invalid');

    rerender(
      <Field label="Zażółć gęślą jaźń" hint="Widoczny w drzewie stron" error="Wpisz tytuł" required>
        {(control) => <input {...control} />}
      </Field>,
    );
    expect(input).toHaveAttribute('aria-invalid', 'true');
    expect(input).toHaveAttribute('aria-required', 'true');
    expect(input).toHaveAccessibleDescription('Widoczny w drzewie stron Wpisz tytuł');
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('announces an error as an alert only when asked (after a submit)', () => {
    render(
      <Field label="Nazwa" error="Nie udało się zapisać" announceError>
        {(control) => <select {...control} />}
      </Field>,
    );
    expect(screen.getByRole('alert')).toHaveTextContent('Nie udało się zapisać');
    expect(screen.getByRole('combobox', { name: 'Nazwa' })).toHaveAttribute('aria-invalid', 'true');
  });

  it('keeps a hidden label for screen readers', () => {
    render(
      <Field label="Szukaj" labelHidden>
        {(control) => <input {...control} />}
      </Field>,
    );
    expect(screen.getByRole('textbox', { name: 'Szukaj' })).toBeInTheDocument();
    expect(screen.getByText('Szukaj')).toHaveClass('sr-only');
  });
});
