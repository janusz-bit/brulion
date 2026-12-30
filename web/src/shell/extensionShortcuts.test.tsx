import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type CommandEntry,
  type ExtensionAppOverlayDto,
  type ExtensionSummary,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { SettingsShortcutsSection } from '@/views/SettingsShortcutsSection';
import {
  acceptedSuggestedShortcuts,
  chordOfEvent,
  extensionShortcutCommands,
  isFreeForCommands,
  normalizeChord,
  resolveExtensionPaletteId,
  type ExtensionShortcutCommand,
} from './extensionShortcuts';
import { useExtensionShortcuts } from './useExtensionShortcuts';

const EXT = 'page:Extensions/Word count.md';

function overlay(commands: { id: string; label: string; key?: string }[]): ExtensionAppOverlayDto {
  return {
    revision: 1,
    contributions: [],
    themeVars: {},
    inputRules: [],
    tagStyles: [],
    viewReplacements: [],
    destinations: [{ extension: EXT, extensionTitle: 'Word count', viewId: 'week', label: 'Week', icon: 'calendar' }],
    commands: commands.map((c) => ({
      extension: EXT,
      extensionTitle: 'Word count',
      commandId: c.id,
      label: c.label,
      ...(c.key ? { key: c.key } : {}),
    })),
    replaced: [],
    running: [EXT],
    live: [],
  } as unknown as ExtensionAppOverlayDto;
}

const extension: ExtensionSummary = {
  id: EXT,
  name: 'Word count',
  description: '',
  enabled: true,
  builtIn: false,
  trusted: true,
  commands: [],
};

function command(id: string, suggested: string): ExtensionShortcutCommand {
  return { id: `ext.${EXT}.${id}`, extensionId: EXT, commandId: id, title: `Word count: ${id}`, suggested };
}

describe('the extensions’ keyboard shortcuts', () => {
  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('spells a chord one way', () => {
    expect(normalizeChord('ctrl+alt+w')).toBe('Ctrl+Alt+W');
    expect(normalizeChord('Shift + Meta + k')).toBe('Ctrl+Shift+K');
    expect(normalizeChord('Cmd+Option+Up')).toBe('Ctrl+Alt+ArrowUp');
    expect(normalizeChord('f6')).toBe('F6');
    expect(normalizeChord('Ctrl+A+B')).toBeNull();
    expect(normalizeChord('Ctrl+')).toBeNull();
    expect(normalizeChord('')).toBeNull();
    expect(
      chordOfEvent({ key: 'k', ctrlKey: false, metaKey: true, altKey: true, shiftKey: false }),
    ).toBe('Ctrl+Alt+K');
    expect(
      chordOfEvent({ key: 'Control', ctrlKey: true, metaKey: false, altKey: false, shiftKey: false }),
    ).toBeNull();
  });

  it('takes only a chord that types nothing and that the app does not keep', () => {
    expect(isFreeForCommands('Ctrl+Alt+Shift+K')).toBe(true);
    expect(isFreeForCommands('Alt+Shift+Q')).toBe(true);
    expect(isFreeForCommands('F6')).toBe(true);
    // Types text, moves in text, or is the editor's / the shell's.
    expect(isFreeForCommands('K')).toBe(false);
    expect(isFreeForCommands('Shift+K')).toBe(false);
    expect(isFreeForCommands('Ctrl+B')).toBe(false);
    expect(isFreeForCommands('Ctrl+K')).toBe(false);
    expect(isFreeForCommands('Ctrl+1')).toBe(false);
    expect(isFreeForCommands('Ctrl+Alt+W')).toBe(false);
    // AltGr letters of Polish.
    expect(isFreeForCommands('Ctrl+Alt+L')).toBe(false);
    expect(isFreeForCommands('Ctrl+Alt+Shift+L')).toBe(true);
  });

  it('never takes a key in use: by an app command, by Settings, or by an extension listed before', () => {
    const appCommands = [
      { id: 'go-tasks', title: 'Tasks', group: 'goTo', shortcut: 'Ctrl+Shift+Y' },
    ] as CommandEntry[];
    const accepted = acceptedSuggestedShortcuts({
      appCommands,
      hotkeys: [
        { commandId: 'sync-now', keys: 'Ctrl+Alt+Shift+S' },
        { commandId: 'go-calendar', keys: '__unset__' },
        { commandId: `ext.${EXT}.own`, keys: 'Ctrl+Alt+Shift+O' },
      ],
      extensionCommands: [
        command('free', 'Ctrl+Alt+Shift+K'),
        command('same', 'ctrl+alt+shift+k'),
        command('app', 'Ctrl+Shift+Y'),
        command('settings', 'Ctrl+Alt+Shift+S'),
        command('typing', 'Q'),
        command('editor', 'Ctrl+B'),
        command('own', 'Ctrl+Alt+Shift+P'),
        command('none', ''),
        command('fkey', 'F6'),
      ],
    });
    expect(Object.fromEntries(accepted)).toEqual({
      [`ext.${EXT}.free`]: 'Ctrl+Alt+Shift+K',
      [`ext.${EXT}.fkey`]: 'F6',
    });
  });

  it('lists the palette’s commands of extensions with the key each suggests', () => {
    const listed = extensionShortcutCommands({
      overlay: overlay([{ id: 'count', label: 'Count words', key: 'Ctrl+Alt+Shift+K' }]),
      extensions: [extension],
      restrictedMode: false,
    });
    expect(listed).toEqual([
      {
        id: `ext.${EXT}.count`,
        extensionId: EXT,
        commandId: 'count',
        title: 'Word count: Count words',
        suggested: 'Ctrl+Alt+Shift+K',
      },
    ]);
    expect(
      extensionShortcutCommands({
        overlay: overlay([{ id: 'count', label: 'Count words' }]),
        extensions: [extension],
        restrictedMode: true,
      }),
    ).toEqual([]);
  });

  it('resolves a palette id whose extension has dots in it', () => {
    const options = { overlay: overlay([{ id: 'count', label: 'Count' }]), extensions: [extension], restrictedMode: false };
    expect(resolveExtensionPaletteId(`ext.${EXT}.count`, options)).toEqual({
      kind: 'command',
      extensionId: EXT,
      commandId: 'count',
    });
    expect(resolveExtensionPaletteId(`extview.${EXT}.week`, options)).toEqual({
      kind: 'view',
      extensionId: EXT,
      viewId: 'week',
    });
    expect(resolveExtensionPaletteId(`ext.${EXT}.gone`, options)).toBeNull();
    expect(resolveExtensionPaletteId('go-tasks', options)).toBeNull();
  });

  async function boot(key: string) {
    await act(async () => {
      await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'en' })));
    });
    act(() =>
      useAppStore.setState({
        restrictedMode: false,
        extensions: [...useAppStore.getState().extensions, extension],
        extensionOverlay: overlay([{ id: 'count', label: 'Count words', key }]),
      }),
    );
  }

  function Keys() {
    useExtensionShortcuts();
    return null;
  }

  it('runs the command by the key it suggests', async () => {
    await boot('Ctrl+Alt+Shift+K');
    const run = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({ runExtensionCommand: run });
    render(<Keys />);
    const event = new KeyboardEvent('keydown', {
      key: 'K',
      ctrlKey: true,
      altKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });
    act(() => {
      window.dispatchEvent(event);
    });
    expect(run).toHaveBeenCalledWith(EXT, 'count');
    expect(event.defaultPrevented).toBe(true);

    run.mockClear();
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'b', ctrlKey: true, bubbles: true }));
    });
    expect(run).not.toHaveBeenCalled();
  });

  it('does not run it by a key another command has', async () => {
    await boot('Ctrl+Alt+W');
    const run = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({ runExtensionCommand: run });
    render(<Keys />);
    act(() => {
      window.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'w', ctrlKey: true, altKey: true, bubbles: true }),
      );
    });
    expect(run).not.toHaveBeenCalled();
  });

  it('lists the command in Settings → Keyboard shortcuts with the key it suggests', async () => {
    await boot('Ctrl+Alt+Shift+K');
    render(<SettingsShortcutsSection />);
    const row = await screen.findByTestId(`settings-shortcut-row-ext.${EXT}.count`);
    expect(row).toHaveTextContent('Word count: Count words');
    const keys = within(screen.getByTestId(`settings-shortcut-record-ext.${EXT}.count`));
    expect(keys.getByText('Ctrl')).toBeInTheDocument();
    expect(keys.getByText('K')).toBeInTheDocument();

    // Settings may give it another one.
    fireEvent.click(screen.getByTestId(`settings-shortcut-record-ext.${EXT}.count`));
    fireEvent.keyDown(screen.getByTestId(`settings-shortcut-record-ext.${EXT}.count`), {
      key: 'j',
      altKey: true,
      shiftKey: true,
    });
    await vi.waitFor(() =>
      expect(useAppStore.getState().hotkeys).toContainEqual({
        commandId: `ext.${EXT}.count`,
        keys: 'Alt+Shift+J',
      }),
    );
  });

  it('runs a command or opens a view of an extension by its palette id', async () => {
    await boot('');
    const run = vi.fn().mockResolvedValue(undefined);
    const navigate = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({ runExtensionCommand: run, navigate });
    await act(async () => {
      await useAppStore.getState().runCommand(`ext.${EXT}.count`);
      await useAppStore.getState().runCommand(`extview.${EXT}.week`);
    });
    expect(run).toHaveBeenCalledWith(EXT, 'count');
    expect(navigate).toHaveBeenCalledWith({ destination: 'extension', extensionId: EXT, viewId: 'week' });
  });
});
