import type { ReactNode } from 'react';

export interface EmptyStateProps {
  message: string;
  action?: ReactNode;
  className?: string;
}

/**
 * Per DESIGN.md: one concise line of what is missing and at most one action —
 * no paragraphs and no illustration tiles.
 */
export function EmptyState({ message, action, className = '' }: EmptyStateProps) {
  return (
    <div className={`b-empty ${className}`.trim()}>
      <p className="b-empty__text">{message}</p>
      {action}
    </div>
  );
}
