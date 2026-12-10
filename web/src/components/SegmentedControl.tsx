import type { KeyboardEvent, ReactNode } from 'react';

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
  icon?: ReactNode;
  disabled?: boolean;
  title?: string;
}

export interface SegmentedControlProps<T extends string> {
  options: Array<SegmentedOption<T>>;
  value: T;
  onChange: (value: T) => void;
  ariaLabel: string;
  block?: boolean;
  className?: string;
  role?: 'tablist' | 'radiogroup';
  testIdPrefix?: string;
  'data-testid'?: string;
}

export function SegmentedControl<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
  block = false,
  className = '',
  role = 'tablist',
  testIdPrefix,
  'data-testid': dataTestId,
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

  const isRadio = role === 'radiogroup';

  return (
    <div
      role={role}
      aria-label={ariaLabel}
      data-testid={dataTestId}
      className={`b-segmented ${block ? 'b-segmented--block' : ''} ${className}`.trim()}
    >
      {options.map((opt, index) => {
        const selected = opt.value === value;
        return (
          <button
            key={opt.value}
            type="button"
            role={isRadio ? 'radio' : 'tab'}
            aria-selected={isRadio ? undefined : selected}
            aria-checked={isRadio ? selected : undefined}
            disabled={opt.disabled}
            title={opt.title}
            tabIndex={selected ? 0 : -1}
            data-testid={testIdPrefix ? `${testIdPrefix}-${opt.value}` : undefined}
            data-active={selected ? 'true' : 'false'}
            className={`b-segmented__item${selected ? ' b-segmented__item--active' : ''}`}
            onClick={() => {
              if (!opt.disabled) onChange(opt.value);
            }}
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
