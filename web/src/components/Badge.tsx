import type { HTMLAttributes, ReactNode } from 'react';

export type BadgeKind = 'neutral' | 'danger' | 'agent' | 'accent' | 'success' | 'warning' | 'info';

export interface BadgeProps extends Omit<HTMLAttributes<HTMLSpanElement>, 'children'> {
  kind?: BadgeKind;
  children: ReactNode;
  title?: string;
  className?: string;
  'data-testid'?: string;
}

export function Badge({ kind = 'neutral', children, title, className = '', ...rest }: BadgeProps) {
  return (
    <span {...rest} className={`b-badge b-badge--${kind} ${className}`.trim()} title={title}>
      {children}
    </span>
  );
}
