import { useEffect } from 'react';
import { useAppStore } from '@/store/appStore';
import {
  acceptedSuggestedShortcuts,
  chordOfEvent,
  extensionShortcutCommands,
  isFreeForCommands,
  resolveExtensionPaletteId,
} from './extensionShortcuts';

/**
 * Runs the extensions' commands by the keys they suggest and the window took
 * (`acceptedSuggestedShortcuts`). A shortcut given in Settings is AppShell's, as every other.
 */
export function useExtensionShortcuts(): void {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.repeat) return;
      const state = useAppStore.getState();
      if (state.lockStatus.locked || state.introOpen || state.startScreenOpen) return;
      const target = event.target instanceof HTMLElement ? event.target : null;
      // The terminal owns every key chord.
      if (target?.closest('.cide-term__screen, [data-keys-owner="terminal"]')) return;
      const chord = chordOfEvent(event);
      if (!chord || !isFreeForCommands(chord)) return;
      const accepted = acceptedSuggestedShortcuts({
        appCommands: state.commands,
        hotkeys: state.hotkeys,
        extensionCommands: extensionShortcutCommands({
          overlay: state.extensionOverlay,
          extensions: state.extensions,
          restrictedMode: state.restrictedMode,
        }),
      });
      for (const [id, keys] of accepted) {
        if (keys !== chord) continue;
        const resolved = resolveExtensionPaletteId(id, {
          overlay: state.extensionOverlay,
          extensions: state.extensions,
          restrictedMode: state.restrictedMode,
        });
        if (resolved?.kind !== 'command') return;
        event.preventDefault();
        void state.runExtensionCommand(resolved.extensionId, resolved.commandId);
        return;
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);
}
