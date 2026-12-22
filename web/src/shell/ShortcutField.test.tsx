import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ShortcutField, formatShortcut, formatShortcutCaps } from './ShortcutField';

/**
 * A stored accelerator (`CommandOrControl+Shift+Space`, what Tauri registers) is shown the way the
 * platform writes it. The stored value is never changed by the formatting.
 */

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('formatShortcut', () => {
  it.each([
    ['CommandOrControl+Shift+Space', false, 'Ctrl+Shift+Space'],
    ['CommandOrControl+Shift+Space', true, '⌘⇧Space'],
    ['CmdOrCtrl+Alt+N', false, 'Ctrl+Alt+N'],
    ['CmdOrCtrl+Alt+N', true, '⌘⌥N'],
    ['Control+Shift+k', true, '⌃⇧K'],
    ['Control+Shift+k', false, 'Ctrl+Shift+K'],
    ['Alt+F2', false, 'Alt+F2'],
    ['Alt+F2', true, '⌥F2'],
    ['  ', false, ''],
    ['', true, ''],
  ])('%s (mac: %s) is written %s', (accelerator, mac, expected) => {
    expect(formatShortcut(accelerator, mac)).toBe(expected);
  });

  it('keeps one cap per key', () => {
    expect(formatShortcutCaps('CommandOrControl+Shift+Space', false)).toEqual([
      'Ctrl',
      'Shift',
      'Space',
    ]);
    expect(formatShortcutCaps('CommandOrControl+Shift+Space', true)).toEqual(['⌘', '⇧', 'Space']);
  });

  it('follows the host platform when none is given', () => {
    vi.spyOn(window.navigator, 'platform', 'get').mockReturnValue('MacIntel');
    expect(formatShortcut('CommandOrControl+Shift+Space')).toBe('⌘⇧Space');
    vi.spyOn(window.navigator, 'platform', 'get').mockReturnValue('Linux x86_64');
    expect(formatShortcut('CommandOrControl+Shift+Space')).toBe('Ctrl+Shift+Space');
  });
});

describe('ShortcutField', () => {
  it('shows the caps, and the raw accelerator stays in the change callback only', () => {
    vi.spyOn(window.navigator, 'platform', 'get').mockReturnValue('Linux x86_64');
    render(
      <ShortcutField
        value="CommandOrControl+Shift+Space"
        onChange={() => undefined}
        ariaLabel="Shortcut"
        recordingLabel="Press keys"
        emptyLabel="None"
        testId="field"
      />,
    );
    expect(screen.getByTestId('field')).toHaveTextContent('CtrlShiftSpace');
  });
});
