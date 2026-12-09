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
  'data-testid'?: string;
}

export function Chip({
  kind = 'neutral',
  active = false,
  icon,
  children,
  onClick,
  title,
  className = '',
  ariaPressed,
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
        aria-pressed={ariaPressed ?? active}
        data-testid={testId}
      >
        {icon}
        <span>{children}</span>
      </button>
    );
  }

  return (
    <span className={classes} title={title} data-testid={testId}>
      {icon}
      <span>{children}</span>
    </span>
  );
}
