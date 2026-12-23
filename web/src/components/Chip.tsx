import type { ReactNode } from 'react';

export type ChipKind =
  | 'neutral'
  | 'due'
  | 'reminder'
  | 'overdue'
  | 'scheduled'
  | 'recurrence'
  | 'done'
  | 'tag'
  | 'agent'
  | 'accent';

export interface ChipProps {
  kind?: ChipKind;
  active?: boolean;
  icon?: ReactNode;
  children: ReactNode;
  onClick?: () => void;
  title?: string;
  className?: string;
  ariaPressed?: boolean;
  /** What a screen reader says instead of the visible words (and of `title`, which it may skip). */
  ariaLabel?: string;
  'data-testid'?: string;
}

export function Chip({
  kind = 'neutral',
  active,
  icon,
  children,
  onClick,
  title,
  className = '',
  ariaPressed,
  ariaLabel,
  'data-testid': testId,
}: ChipProps) {
  const classes = [
    'b-chip',
    `b-chip--${kind}`,
    onClick ? 'b-chip--interactive' : '',
    active ? 'b-chip--active' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  if (onClick) {
    return (
      <button
        type="button"
        className={classes}
        onClick={onClick}
        title={title}
        // Only a toggle (one given `active` or `ariaPressed`) is announced as pressed or not.
        aria-pressed={ariaPressed ?? active}
        aria-label={ariaLabel}
        data-testid={testId}
      >
        {icon}
        <span>{children}</span>
      </button>
    );
  }

  return (
    <span
      className={classes}
      title={title}
      data-testid={testId}
      // A plain span's `aria-label` is not read: as an image of its words it is.
      role={ariaLabel ? 'img' : undefined}
      aria-label={ariaLabel}
    >
      {icon}
      <span>{children}</span>
    </span>
  );
}
