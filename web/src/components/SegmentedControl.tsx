import { useRef, type KeyboardEvent, type ReactNode } from 'react';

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
  const buttonRefs = useRef<Array<HTMLButtonElement | null>>([]);

  const enabledIndices: number[] = [];
  for (let i = 0; i < options.length; i += 1) {
    if (!options[i]?.disabled) {
      enabledIndices.push(i);
    }
  }

  const selectedEnabledIndex = options.findIndex((opt) => opt.value === value && !opt.disabled);
  const tabStopIndex = selectedEnabledIndex >= 0 ? selectedEnabledIndex : (enabledIndices[0] ?? -1);

  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    if (
      event.key !== 'ArrowRight' &&
      event.key !== 'ArrowLeft' &&
      event.key !== 'Home' &&
      event.key !== 'End'
    ) {
      return;
    }

    event.preventDefault();
    if (enabledIndices.length === 0) return;

    let targetIndex: number;
    if (event.key === 'Home') {
      targetIndex = enabledIndices[0]!;
    } else if (event.key === 'End') {
      targetIndex = enabledIndices[enabledIndices.length - 1]!;
    } else {
      const pos = enabledIndices.indexOf(index);
      if (event.key === 'ArrowRight') {
        if (pos >= 0) {
          targetIndex = enabledIndices[(pos + 1) % enabledIndices.length]!;
        } else {
          targetIndex = enabledIndices.find((i) => i > index) ?? enabledIndices[0]!;
        }
      } else if (pos >= 0) {
        targetIndex = enabledIndices[(pos - 1 + enabledIndices.length) % enabledIndices.length]!;
      } else {
        targetIndex =
          [...enabledIndices].reverse().find((i) => i < index) ??
          enabledIndices[enabledIndices.length - 1]!;
      }
    }

    buttonRefs.current[targetIndex]?.focus();
    const target = options[targetIndex];
    if (target && target.value !== value) {
      onChange(target.value);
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
            ref={(el) => {
              buttonRefs.current[index] = el;
            }}
            type="button"
            role={isRadio ? 'radio' : 'tab'}
            aria-selected={isRadio ? undefined : selected}
            aria-checked={isRadio ? selected : undefined}
            disabled={opt.disabled}
            title={opt.title}
            tabIndex={index === tabStopIndex ? 0 : -1}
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
