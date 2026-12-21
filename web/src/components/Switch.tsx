import type { ReactNode } from 'react';

interface SwitchBaseProps {
  checked: boolean;
  onChange: (next: boolean) => void;
  'aria-describedby'?: string;
  disabled?: boolean;
  /** Saving: announced as busy and not pressable until the save settles. */
  busy?: boolean;
  testId?: string;
  className?: string;
}

/** A visible label drawn beside the track. */
interface LabelledSwitchProps extends SwitchBaseProps {
  label: ReactNode;
  'aria-label'?: never;
  'aria-labelledby'?: never;
}

/** Named by an accessible name: `aria-label`, or the id of the visible text that names it. */
type NamedSwitchProps = SwitchBaseProps & { label?: never } & (
    | { 'aria-label': string; 'aria-labelledby'?: string }
    | { 'aria-labelledby': string; 'aria-label'?: string }
  );

/** A switch must be named: by `label`, `aria-label` or `aria-labelledby` (a type error otherwise). */
export type SwitchProps = LabelledSwitchProps | NamedSwitchProps;

/**
 * An on/off setting that takes effect at once: `button[role=switch][aria-checked]` drawn as the
 * Nocny 2 track and thumb (`.b-switch`). Space and Enter toggle it as a button; `disabled` and
 * `busy` leave it unpressable (`busy` also sets `aria-busy`).
 */
export function Switch(props: SwitchProps) {
  const {
    checked,
    onChange,
    disabled = false,
    busy = false,
    testId,
    className = '',
  } = props;
  const inert = disabled || busy;
  const classes = [
    'b-switch',
    checked ? 'b-switch--on' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={props['aria-label']}
      aria-labelledby={props['aria-labelledby']}
      aria-describedby={props['aria-describedby']}
      aria-busy={busy || undefined}
      disabled={inert}
      data-testid={testId}
      className={classes}
      onClick={() => {
        if (!inert) onChange(!checked);
      }}
    >
      <span className="b-switch__track" aria-hidden="true">
        <span className="b-switch__thumb" />
      </span>
      {props.label !== undefined ? <span className="b-switch__label">{props.label}</span> : null}
    </button>
  );
}
