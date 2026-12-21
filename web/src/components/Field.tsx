import { CircleAlert } from 'lucide-react';
import { useId, type ReactElement, type ReactNode } from 'react';

/** What a `Field` hands its control: spread it on the `input`, `textarea` or `select`. */
export interface FieldControlProps {
  id: string;
  'aria-describedby'?: string;
  'aria-invalid'?: true;
  'aria-required'?: true;
  className: 'b-field';
}

export interface FieldProps {
  label: ReactNode;
  hint?: ReactNode;
  /** A message under the field (Crimson text with an icon); sets `aria-invalid` on the control. */
  error?: ReactNode;
  required?: boolean;
  /** The label stays for screen readers but is not drawn (a search field with its own icon). */
  labelHidden?: boolean;
  /** Announce the error when it appears (after a submit), not on every keystroke. */
  announceError?: boolean;
  className?: string;
  testId?: string;
  children: (control: FieldControlProps) => ReactElement;
}

/**
 * A labelled field: the label (`label[for]`), the control (yours, a real `input`, `textarea` or
 * `select` with the `.b-field` look), a hint and an error under it, the ids wired for screen
 * readers (`aria-describedby` = hint then error, `aria-invalid` only with an error).
 */
export function Field({
  label,
  hint,
  error,
  required = false,
  labelHidden = false,
  announceError = false,
  className = '',
  testId,
  children,
}: FieldProps) {
  const id = useId();
  const hintId = `${id}-hint`;
  const errorId = `${id}-error`;
  const hasError = error !== undefined && error !== null && error !== false && error !== '';
  const describedBy = [hint ? hintId : null, hasError ? errorId : null].filter(Boolean).join(' ');
  const control = children({
    id,
    'aria-describedby': describedBy || undefined,
    'aria-invalid': hasError ? true : undefined,
    'aria-required': required ? true : undefined,
    className: 'b-field',
  });
  return (
    <div
      className={`b-field-group ${hasError ? 'b-field-group--error' : ''} ${className}`
        .replace(/\s+/g, ' ')
        .trim()}
      data-testid={testId}
    >
      <label
        htmlFor={id}
        className={labelHidden ? 'b-field-group__label sr-only' : 'b-field-group__label'}
      >
        {label}
        {required ? (
          <span className="b-field-group__required" aria-hidden="true">
            {' *'}
          </span>
        ) : null}
      </label>
      {control}
      {hint ? (
        <p id={hintId} className="b-field-group__hint">
          {hint}
        </p>
      ) : null}
      {hasError ? (
        <p id={errorId} className="b-field-group__error" role={announceError ? 'alert' : undefined}>
          <CircleAlert size={14} aria-hidden="true" />
          <span>{error}</span>
        </p>
      ) : null}
    </div>
  );
}
