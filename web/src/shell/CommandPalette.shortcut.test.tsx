import { cleanup, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { DesktopSettingsDto } from '@/rpc/nativeBridge';
import { useAppStore } from '@/store/appStore';
import { CommandPalette } from './CommandPalette';

/**
 * The palette row for the global quick capture shows the shortcut as the platform writes it, not
 * as the accelerator it is stored in.
 */

const PRISTINE = useAppStore.getState();

function settings(globalCaptureShortcut: string): DesktopSettingsDto {
  return {
    globalCaptureShortcut,
    shortcutRegistered: true,
  } as unknown as DesktopSettingsDto;
}

function captureRow() {
  const input = screen.getByRole('textbox', { name: /command or page name/i });
  expect(input).toBeTruthy();
  const row = within(screen.getByRole('listbox'))
    .getAllByRole('option')
    .find((o) => o.textContent?.includes('Quick capture'));
  expect(row, 'the quick capture row').toBeTruthy();
  return row as HTMLElement;
}

function open(globalCaptureShortcut: string) {
  useAppStore.setState({
    language: 'en',
    paletteOpen: true,
    commands: [],
    recentCommandIds: [],
    tabs: [],
    desktopSettings: settings(globalCaptureShortcut),
  } as Partial<ReturnType<typeof useAppStore.getState>>);
  render(<CommandPalette />);
}

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
  vi.restoreAllMocks();
});

describe('Command palette: quick capture shortcut', () => {
  it('writes the accelerator as Ctrl+Shift+Space off macOS', () => {
    vi.spyOn(window.navigator, 'platform', 'get').mockReturnValue('Linux x86_64');
    open('CommandOrControl+Shift+Space');
    const row = captureRow();
    expect(row).toHaveTextContent('Ctrl+Shift+Space');
    expect(row).not.toHaveTextContent('CommandOrControl');
    // What is stored (and sent to the shell) stays the accelerator.
    expect(useAppStore.getState().desktopSettings?.globalCaptureShortcut).toBe(
      'CommandOrControl+Shift+Space',
    );
  });

  it('writes it as ⌘⇧Space on macOS', () => {
    vi.spyOn(window.navigator, 'platform', 'get').mockReturnValue('MacIntel');
    open('CommandOrControl+Shift+Space');
    expect(captureRow()).toHaveTextContent('⌘⇧Space');
  });
});
