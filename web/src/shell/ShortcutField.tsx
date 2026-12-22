import { useState, type KeyboardEvent } from 'react';
import { Kbd } from '@/components';

export interface ShortcutFieldProps {
  value: string;
  onChange: (next: string) => void;
  ariaLabel: string;
  recordingLabel: string;
  emptyLabel: string;
  testId?: string;
  disabled?: boolean;
}

const MODIFIER_KEYS = new Set(['Control', 'Shift', 'Alt', 'Meta', 'AltGraph']);

function isMacHost(): boolean {
  return typeof navigator !== 'undefined' && /mac/i.test(navigator.platform || navigator.userAgent);
}

/**
 * The keys of a stored accelerator (`CommandOrControl+Shift+Space`) as the platform writes them:
 * `Ctrl`, `Shift`, `Space`; on macOS `⌘`, `⇧`, `Space`. `mac` defaults to the host.
 */
export function formatShortcutCaps(shortcut: string, mac: boolean = isMacHost()): string[] {
  const trimmed = shortcut.trim();
  if (!trimmed) return [];
  return trimmed
    .split('+')
    .map((part) => part.trim())
    .filter(Boolean)
    .map((part) => {
      const lower = part.toLowerCase();
      if (lower === 'commandorcontrol' || lower === 'cmdorctrl' || lower === 'super') {
        return mac ? '⌘' : 'Ctrl';
      }
      if (lower === 'control' || lower === 'ctrl') return mac ? '⌃' : 'Ctrl';
      if (lower === 'alt' || lower === 'option') return mac ? '⌥' : 'Alt';
      if (lower === 'shift') return mac ? '⇧' : 'Shift';
      if (lower === 'space' || part === ' ') return 'Space';
      return part.length === 1 ? part.toUpperCase() : part;
    });
}

/** One line of text for a stored accelerator: `Ctrl+Shift+Space`, on macOS `⌘⇧Space`. */
export function formatShortcut(shortcut: string, mac: boolean = isMacHost()): string {
  return formatShortcutCaps(shortcut, mac).join(mac ? '' : '+');
}

function normalizeRecordedKey(key: string): string | null {
  if (MODIFIER_KEYS.has(key)) return null;
  if (key === ' ') return 'Space';
  if (key.length === 1) {
    if (/[a-zA-Z0-9]/.test(key)) return key.toUpperCase();
    return null;
  }
  if (/^F([1-9]|1[0-2])$/i.test(key)) return key.toUpperCase();
  const allowed = new Set([
    'Enter',
    'Tab',
    'Home',
    'End',
    'PageUp',
    'PageDown',
    'ArrowUp',
    'ArrowDown',
    'ArrowLeft',
    'ArrowRight',
    'Insert',
    'Delete',
  ]);
  return allowed.has(key) ? key : null;
}

export function ShortcutField({
  value,
  onChange,
  ariaLabel,
  recordingLabel,
  emptyLabel,
  testId,
  disabled = false,
}: ShortcutFieldProps) {
  const [recording, setRecording] = useState(false);

  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (disabled) return;
    if (!recording) {
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        setRecording(true);
      }
      return;
    }

    event.preventDefault();
    event.stopPropagation();

    if (event.key === 'Escape') {
      setRecording(false);
      return;
    }
    if (event.key === 'Backspace') {
      onChange('');
      setRecording(false);
      return;
    }

    const mainKey = normalizeRecordedKey(event.key);
    if (!mainKey) return;

    const hasMod = event.ctrlKey || event.metaKey || event.altKey || event.shiftKey;
    if (!hasMod) return;

    const parts: string[] = [];
    if (event.ctrlKey || event.metaKey) parts.push('CommandOrControl');
    if (event.altKey) parts.push('Alt');
    if (event.shiftKey) parts.push('Shift');
    parts.push(mainKey);

    onChange(parts.join('+'));
    setRecording(false);
  };

  const caps = formatShortcutCaps(value);

  return (
    <button
      type="button"
      disabled={disabled}
      data-testid={testId}
      data-recording={recording ? 'true' : 'false'}
      aria-label={ariaLabel}
      aria-live={recording ? 'polite' : undefined}
      className={`shortcut-field ${recording ? 'shortcut-field--recording' : ''} ${!recording && caps.length === 0 ? 'shortcut-field--empty' : ''}`.trim()}
      onClick={() => {
        if (!disabled) setRecording((r) => !r);
      }}
      onBlur={() => setRecording(false)}
      onKeyDown={handleKeyDown}
    >
      {recording ? (
        <span>{recordingLabel}</span>
      ) : caps.length > 0 ? (
        caps.map((cap, idx) => <Kbd key={`${cap}-${idx}`}>{cap}</Kbd>)
      ) : (
        <span>{emptyLabel}</span>
      )}
    </button>
  );
}
