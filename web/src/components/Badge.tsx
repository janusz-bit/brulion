import type { ReactNode } from 'react';

export type BadgeKind = 'neutral' | 'danger' | 'agent' | 'accent' | 'success';

export interface BadgeProps {
  kind?: BadgeKind;
  children: ReactNode;
  title?: string;
  className?: string;
}

export function Badge({ kind = 'neutral', children, title, className = '' }: BadgeProps) {
  return (
    <span className={`b-badge b-badge--${kind} ${className}`.trim()} title={title}>
      {children}
    </span>
  );
}
