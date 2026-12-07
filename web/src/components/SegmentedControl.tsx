import type { KeyboardEvent, ReactNode } from 'react';

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
  icon?: ReactNode;
}

export interface SegmentedControlProps<T extends string> {
  options: Array<SegmentedOption<T>>;
  value: T;
  onChange: (value: T) => void;
  ariaLabel: string;
  block?: boolean;
  className?: string;
}

export function SegmentedControl<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
  block = false,
  className = '',
}: SegmentedControlProps<T>) {
  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      const next = options[(index + 1) % options.length];
      if (next) onChange(next.value);
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      const prev = options[(index - 1 + options.length) % options.length];
      if (prev) onChange(prev.value);
    }
  };

  return (
    <div
      role="tablist"
      aria-label={ariaLabel}
      className={`b-segmented ${block ? 'b-segmented--block' : ''} ${className}`.trim()}
    >
      {options.map((opt, index) => {
        const selected = opt.value === value;
        return (
          <button
            key={opt.value}
            type="button"
            role="tab"
            aria-selected={selected}
            tabIndex={selected ? 0 : -1}
            className="b-segmented__item"
            onClick={() => onChange(opt.value)}
            onKeyDown={(e) => handleKeyDown(e, index)}
          >
            {opt.icon}
            <span>{opt.label}</span>
          </button>
        );
      })}
    </div>
  );
}
