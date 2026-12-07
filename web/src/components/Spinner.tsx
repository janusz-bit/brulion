import type { CSSProperties } from 'react';

export interface SpinnerProps {
  size?: number;
  label?: string;
  className?: string;
}

export function Spinner({ size = 14, label, className = '' }: SpinnerProps) {
  const style: CSSProperties = { width: size, height: size };
  return (
    <span
      className={`b-spinner ${className}`.trim()}
      style={style}
      role={label ? 'status' : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    />
  );
}
