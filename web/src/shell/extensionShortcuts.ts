import type {
  CommandEntry,
  ExtensionAppOverlayDto,
  ExtensionSummary,
  HotkeyBindingDto,
} from '@/rpc';
import { getExtensionCommands, getPluginDestinations } from '@/shell/destinations';

/**
 * Keyboard shortcuts of the extensions' commands (docs/EXTENSIONS.md "Commands"): every command
 * the palette offers is listed in Settings → Keyboard shortcuts as `ext.<extension>.<command>`,
 * and the key a command suggests (`brulion.command(…, { key = "Ctrl+Alt+W" })`) is taken only
 * while it is free: no command of the app has it by default, no shortcut given in the settings
 * has it, it types no text, the editor does not use it, and no command of an extension listed
 * before took it.
 */

/** What Settings → Keyboard shortcuts keeps for a command without a shortcut (`hotkeys.set`). */
export const UNSET_HOTKEY = '__unset__';

/** A command of an extension the palette offers, with the shortcut it suggests. */
export interface ExtensionShortcutCommand {
  /** The palette's and the remote control's id: `ext.<extension>.<command>`. */
  id: string;
  extensionId: string;
  commandId: string;
  /** As Settings lists it: "<extension>: <label>". */
  title: string;
  /** The key the command suggests, as written; '' none. */
  suggested: string;
}

const MODIFIER_ORDER = ['Ctrl', 'Alt', 'Shift'] as const;

/**
 * One key chord in one spelling (`Ctrl+Alt+Shift+W`): Meta, Cmd and Mod are Ctrl (as AppShell
 * reads the keyboard), a letter is upper case. `null`: not one chord.
 */
export function normalizeChord(raw: string): string | null {
  const parts = raw
    .split('+')
    .map((part) => part.trim())
    .filter(Boolean);
  if (parts.length === 0) return null;
  const mods = new Set<string>();
  let main: string | null = null;
  for (const part of parts) {
    const lower = part.toLowerCase();
    if (['ctrl', 'control', 'meta', 'cmd', 'command', 'mod', 'super'].includes(lower)) {
      mods.add('Ctrl');
    } else if (lower === 'alt' || lower === 'option') {
      mods.add('Alt');
    } else if (lower === 'shift') {
      mods.add('Shift');
    } else {
      if (main !== null) return null;
      main = part.length === 1 ? part.toUpperCase() : canonicalKeyName(part);
    }
  }
  if (main === null) return null;
  return [...MODIFIER_ORDER.filter((m) => mods.has(m)), main].join('+');
}

function canonicalKeyName(key: string): string {
  const lower = key.toLowerCase();
  const named: Record<string, string> = {
    esc: 'Escape',
    escape: 'Escape',
    space: 'Space',
    spacebar: 'Space',
    enter: 'Enter',
    return: 'Enter',
    tab: 'Tab',
    backspace: 'Backspace',
    delete: 'Delete',
    del: 'Delete',
    up: 'ArrowUp',
    down: 'ArrowDown',
    left: 'ArrowLeft',
    right: 'ArrowRight',
    arrowup: 'ArrowUp',
    arrowdown: 'ArrowDown',
    arrowleft: 'ArrowLeft',
    arrowright: 'ArrowRight',
    pgup: 'PageUp',
    pageup: 'PageUp',
    pgdown: 'PageDown',
    pagedown: 'PageDown',
    home: 'Home',
    end: 'End',
  };
  if (named[lower]) return named[lower];
  if (/^f([1-9]|1[0-9]|2[0-4])$/.test(lower)) return lower.toUpperCase();
  return key.charAt(0).toUpperCase() + key.slice(1);
}

/** The chord a key press is, in `normalizeChord`'s spelling. */
export function chordOfEvent(event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>): string | null {
  if (['Control', 'Shift', 'Alt', 'Meta', 'AltGraph'].includes(event.key)) return null;
  const parts: string[] = [];
  if (event.ctrlKey || event.metaKey) parts.push('Ctrl');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');
  parts.push(event.key === ' ' ? 'Space' : event.key);
  return normalizeChord(parts.join('+'));
}

/**
 * Chords the app keeps whatever its commands' defaults say: the editor's and the outliner's keys,
 * moving between tabs, the palette, the shell's own (AppShell), the system's.
 */
const RESERVED_CHORDS = new Set(
  [
    // Text and blocks: the editor, the outliner, the clipboard, undo.
    'Ctrl+A',
    'Ctrl+B',
    'Ctrl+C',
    'Ctrl+I',
    'Ctrl+U',
    'Ctrl+V',
    'Ctrl+X',
    'Ctrl+Y',
    'Ctrl+Z',
    'Ctrl+Shift+Z',
    'Ctrl+Shift+V',
    'Ctrl+Shift+C',
    'Ctrl+E',
    'Ctrl+Shift+E',
    'Ctrl+F',
    'Ctrl+H',
    'Ctrl+K',
    'Ctrl+L',
    'Ctrl+.',
    'Ctrl+Enter',
    'Ctrl+Shift+Enter',
    'Ctrl+Home',
    'Ctrl+End',
    'Ctrl+Backspace',
    'Ctrl+Delete',
    'Ctrl+ArrowLeft',
    'Ctrl+ArrowRight',
    'Ctrl+ArrowUp',
    'Ctrl+ArrowDown',
    'Alt+ArrowUp',
    'Alt+ArrowDown',
    'Alt+ArrowLeft',
    'Alt+ArrowRight',
    'Alt+Shift+ArrowUp',
    'Alt+Shift+ArrowDown',
    // Tabs and windows.
    'Ctrl+W',
    'Ctrl+T',
    'Ctrl+Tab',
    'Ctrl+Shift+Tab',
    'Ctrl+PageUp',
    'Ctrl+PageDown',
    'Ctrl+1',
    'Ctrl+2',
    'Ctrl+3',
    'Ctrl+4',
    'Ctrl+5',
    'Ctrl+6',
    'Ctrl+7',
    'Ctrl+8',
    'Ctrl+9',
    'Ctrl+Q',
    'Ctrl+R',
    'Ctrl+Shift+R',
    'Ctrl+P',
    'Ctrl+S',
    'Ctrl+=',
    'Ctrl+-',
    'Ctrl+0',
    'Alt+F4',
    'Alt+Tab',
    'Ctrl+Alt+Delete',
    'F1',
    'F2',
    'F5',
    'F11',
    'F12',
    // The shell's own (AppShell, ShortcutsModal).
    'Ctrl+O',
    'Ctrl+N',
    'Ctrl+J',
    'Ctrl+,',
    'Ctrl+/',
    'Ctrl+\\',
    'Ctrl+Shift+F',
    'Ctrl+Shift+L',
    'Ctrl+Shift+H',
    'Ctrl+Shift+B',
    'Ctrl+Shift+D',
    'Ctrl+Alt+C',
    'Ctrl+Alt+W',
    'Ctrl+Alt+M',
    'F8',
    // The chat's conversations (ShortcutMap, area "chat").
    'Alt+1',
    'Alt+2',
    'Alt+3',
    'Alt+4',
    'Alt+5',
    'Alt+6',
    'Alt+7',
    'Alt+8',
    'Alt+9',
  ].map((chord) => normalizeChord(chord) ?? chord),
);

/** Ctrl+Alt with a letter Windows' AltGr types in Polish (ą ć ę ł ń ó ś ź ż). */
const ALTGR_POLISH_LETTERS = new Set(['A', 'C', 'E', 'L', 'N', 'O', 'S', 'X', 'Z']);

/**
 * Whether a chord may be given to a command at all: it types no text (Ctrl or Alt, or a function
 * key), and it is none the app keeps. `chord` is in `normalizeChord`'s spelling.
 */
export function isFreeForCommands(chord: string): boolean {
  const parts = chord.split('+');
  const main = parts[parts.length - 1] ?? '';
  const hasCtrl = parts.includes('Ctrl');
  const hasAlt = parts.includes('Alt');
  const isFunctionKey = /^F([1-9]|1[0-9]|2[0-4])$/.test(main);
  if (!hasCtrl && !hasAlt && !isFunctionKey) return false;
  if (RESERVED_CHORDS.has(chord)) return false;
  if (hasCtrl && hasAlt && !parts.includes('Shift') && ALTGR_POLISH_LETTERS.has(main)) {
    return false;
  }
  return true;
}

/** The commands of extensions the palette offers now, each with the key it suggests. */
export function extensionShortcutCommands(options: {
  overlay: ExtensionAppOverlayDto | null;
  extensions: readonly ExtensionSummary[];
  restrictedMode: boolean;
}): ExtensionShortcutCommand[] {
  const { extensions } = options;
  const seen = new Set<string>();
  const out: ExtensionShortcutCommand[] = [];
  for (const cmd of getExtensionCommands(options)) {
    const id = `ext.${cmd.extension}.${cmd.commandId}`;
    if (seen.has(id)) continue;
    seen.add(id);
    const suggested =
      cmd.key ??
      extensions
        .find((ext) => ext.id === cmd.extension)
        ?.commands.find((c) => c.id === cmd.commandId)?.key ??
      '';
    out.push({
      id,
      extensionId: cmd.extension,
      commandId: cmd.commandId,
      title: `${cmd.extensionTitle}: ${cmd.label}`,
      suggested,
    });
  }
  return out;
}

/**
 * The suggested keys the window takes, by command id: each only while it is free (see the
 * module's comment) and while Settings gives that command no shortcut of its own.
 */
export function acceptedSuggestedShortcuts(options: {
  appCommands: readonly CommandEntry[];
  hotkeys: readonly HotkeyBindingDto[];
  extensionCommands: readonly ExtensionShortcutCommand[];
}): Map<string, string> {
  const { appCommands, hotkeys, extensionCommands } = options;
  const custom = new Map(hotkeys.map((binding) => [binding.commandId, binding.keys]));
  const taken = new Set<string>();
  for (const cmd of appCommands) {
    const chord = cmd.shortcut ? normalizeChord(cmd.shortcut) : null;
    if (chord) taken.add(chord);
  }
  for (const binding of hotkeys) {
    if (binding.keys === UNSET_HOTKEY) continue;
    const chord = normalizeChord(binding.keys);
    if (chord) taken.add(chord);
  }
  const accepted = new Map<string, string>();
  for (const cmd of extensionCommands) {
    if (!cmd.suggested || custom.has(cmd.id)) continue;
    const chord = normalizeChord(cmd.suggested);
    if (!chord || !isFreeForCommands(chord) || taken.has(chord)) continue;
    taken.add(chord);
    accepted.set(cmd.id, chord);
  }
  return accepted;
}

/** What a palette id `ext.<extension>.<command>` or `extview.<extension>.<view>` names now. */
export type ExtensionPaletteTarget =
  | { kind: 'command'; extensionId: string; commandId: string }
  | { kind: 'view'; extensionId: string; viewId: string };

/**
 * Resolves an extension's palette id against what is offered now (an extension's id may hold
 * dots: `ext.page:Extensions/Word count.md.count`). `null`: no extension offers it.
 */
export function resolveExtensionPaletteId(
  id: string,
  options: {
    overlay: ExtensionAppOverlayDto | null;
    extensions: readonly ExtensionSummary[];
    restrictedMode: boolean;
  },
): ExtensionPaletteTarget | null {
  if (id.startsWith('ext.')) {
    const cmd = getExtensionCommands(options).find(
      (c) => `ext.${c.extension}.${c.commandId}` === id,
    );
    return cmd ? { kind: 'command', extensionId: cmd.extension, commandId: cmd.commandId } : null;
  }
  if (id.startsWith('extview.')) {
    const dest = getPluginDestinations(options).find(
      (d) => `extview.${d.extension}.${d.viewId}` === id,
    );
    return dest ? { kind: 'view', extensionId: dest.extension, viewId: dest.viewId } : null;
  }
  return null;
}
