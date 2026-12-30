import { CircleAlert, Info, RotateCcw, Search, TriangleAlert } from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { Button, Chip, EmptyState, Kbd } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { CommandEntry } from '@/rpc';
import { acceptedSuggestedShortcuts, extensionShortcutCommands } from '@/shell/extensionShortcuts';
import { foldText } from '@/shell/fuzzy';
import { useAppStore } from '@/store/appStore';
import { InlineConfirm } from './SettingsM7Primitives';

const UNSET_SENTINEL = '__unset__';

const RESERVED_SHORTCUTS = new Set([
  'Ctrl+Q',
  'Meta+Q',
  'Alt+F4',
  'Ctrl+W',
  'Meta+W',
  'Ctrl+Alt+Delete',
  'Meta+Tab',
  'Alt+Tab',
]);

function formatCapturedCombo(event: KeyboardEvent<HTMLButtonElement>): string | null {
  const key = event.key;
  if (key === 'Control' || key === 'Shift' || key === 'Alt' || key === 'Meta') {
    return null;
  }
  const parts: string[] = [];
  if (event.ctrlKey) parts.push('Ctrl');
  if (event.metaKey) parts.push('Meta');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');

  let main = key;
  if (main === ' ') main = 'Space';
  else if (main.length === 1) main = main.toUpperCase();
  parts.push(main);
  return parts.join('+');
}

/**
 * A row of the list: a command of the app, or one of an extension (`ext.<extension>.<command>`,
 * as "<extension>: <label>", its default the key it suggests when the window took it).
 */
type ShortcutRow = Omit<CommandEntry, 'group'> & { group: CommandEntry['group'] | 'extensions' };

function splitKeyCaps(combo: string): string[] {
  return combo
    .split('+')
    .map((s) => s.trim())
    .filter(Boolean);
}

export function SettingsShortcutsSection() {
  const { t } = useI18n();
  const appCommands = useAppStore((s) => s.commands);
  const hotkeys = useAppStore((s) => s.hotkeys);
  const extensions = useAppStore((s) => s.extensions);
  const extensionOverlay = useAppStore((s) => s.extensionOverlay);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const settings = useAppStore((s) => s.settings);
  const loadHotkeys = useAppStore((s) => s.loadHotkeys);
  const setHotkey = useAppStore((s) => s.setHotkey);
  const resetAllHotkeys = useAppStore((s) => s.resetAllHotkeys);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const pushToast = useAppStore((s) => s.pushToast);

  const [query, setQuery] = useState('');
  const [recordingId, setRecordingId] = useState<string | null>(null);
  const [heldMods, setHeldMods] = useState<string[]>([]);
  const [reservedErr, setReservedErr] = useState<{ commandId: string; keys: string } | null>(null);
  const [conflict, setConflict] = useState<{
    targetId: string;
    targetTitle: string;
    existingId: string;
    existingTitle: string;
    keys: string;
  } | null>(null);
  const [confirmRestoreAll, setConfirmRestoreAll] = useState(false);
  const [assertiveMsg, setAssertiveMsg] = useState('');
  const [politeMsg, setPoliteMsg] = useState('');
  const recordBtnRefs = useRef<Map<string, HTMLButtonElement | null>>(new Map());
  const assignBtnRef = useRef<HTMLButtonElement | null>(null);
  const rowRefs = useRef<Map<string, HTMLLIElement | null>>(new Map());

  useEffect(() => {
    void loadHotkeys();
  }, [loadHotkeys]);

  useEffect(() => {
    if (conflict) {
      requestAnimationFrame(() => assignBtnRef.current?.focus());
    }
  }, [conflict]);

  const vimMode = settings?.vimMode ?? false;

  // Every command of the palette is listed, the extensions' ones too, once they have loaded.
  const commands = useMemo<ShortcutRow[]>(() => {
    const extensionCommands = extensionShortcutCommands({
      overlay: extensionOverlay,
      extensions,
      restrictedMode,
    });
    const suggested = acceptedSuggestedShortcuts({ appCommands, hotkeys, extensionCommands });
    return [
      ...appCommands,
      ...extensionCommands.map((cmd) => ({
        id: cmd.id,
        title: cmd.title,
        group: 'extensions' as const,
        ...(suggested.has(cmd.id) ? { shortcut: suggested.get(cmd.id) } : {}),
      })),
    ];
  }, [appCommands, hotkeys, extensionOverlay, extensions, restrictedMode]);

  const customMap = useMemo(
    () => new Map(hotkeys.map((b) => [b.commandId, b.keys])),
    [hotkeys],
  );

  const effectiveShortcutFor = (cmd: ShortcutRow): string => {
    if (customMap.has(cmd.id)) {
      const custom = customMap.get(cmd.id) ?? '';
      return custom === UNSET_SENTINEL ? '' : custom;
    }
    return cmd.shortcut ?? '';
  };

  const isChanged = (cmd: ShortcutRow): boolean => customMap.has(cmd.id);

  const changedCount = useMemo(
    () => commands.filter((c) => customMap.has(c.id)).length,
    [commands, customMap],
  );

  const groupLabels: Record<ShortcutRow['group'], string> = {
    goTo: t('shortcutsCatNavigation'),
    create: t('create'),
    appearance: t('settingsSectionAppearance'),
    actions: t('moreActions'),
    recent: t('recent'),
    extensions: t('navExtensions'),
  };

  const groupedCommands = useMemo(() => {
    const folded = foldText(query.trim());
    const groups = new Map<ShortcutRow['group'], ShortcutRow[]>();
    for (const cmd of commands) {
      const eff = effectiveShortcutFor(cmd);
      const groupName = groupLabels[cmd.group] ?? cmd.group;
      if (folded) {
        const hay = foldText(`${cmd.title} ${groupName} ${eff}`);
        if (!hay.includes(folded)) continue;
      }
      const list = groups.get(cmd.group) ?? [];
      list.push(cmd);
      groups.set(cmd.group, list);
    }
    return Array.from(groups.entries());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [commands, query, customMap, t]);

  const startRecording = (cmd: ShortcutRow) => {
    setConflict(null);
    setReservedErr(null);
    setHeldMods([]);
    setRecordingId(cmd.id);
    setAssertiveMsg(t('keysRecordingAnnounce', { command: cmd.title }));
  };

  const stopRecording = (cmdId?: string) => {
    setRecordingId(null);
    setHeldMods([]);
    setReservedErr(null);
    if (cmdId) {
      requestAnimationFrame(() => recordBtnRefs.current.get(cmdId)?.focus());
    }
  };

  const commitBinding = async (cmd: ShortcutRow, nextKeys: string) => {
    // If matches default, remove override cleanly.
    const defaultKeys = cmd.shortcut ?? '';
    await setHotkey(cmd.id, nextKeys === defaultKeys ? null : nextKeys);
    setPoliteMsg(t('keysSavedAnnounce', { command: cmd.title, keys: nextKeys }));
    stopRecording(cmd.id);
  };

  const clearBinding = async (cmd: ShortcutRow) => {
    const defaultKeys = cmd.shortcut ?? '';
    await setHotkey(cmd.id, defaultKeys ? UNSET_SENTINEL : null);
    setPoliteMsg(t('keysClearedAnnounce', { command: cmd.title }));
    stopRecording(cmd.id);
  };

  const handleRecordKeyDown = (event: KeyboardEvent<HTMLButtonElement>, cmd: ShortcutRow) => {
    if (recordingId !== cmd.id) {
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        startRecording(cmd);
      }
      return;
    }

    // Bare Tab exits recording and allows natural Tab navigation (no keyboard trap!).
    if (event.key === 'Tab' && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey) {
      setRecordingId(null);
      setHeldMods([]);
      setReservedErr(null);
      return;
    }

    event.preventDefault();
    event.stopPropagation();

    if (event.key === 'Escape') {
      stopRecording(cmd.id);
      return;
    }

    if ((event.key === 'Backspace' || event.key === 'Delete') && !event.ctrlKey && !event.metaKey && !event.altKey) {
      void clearBinding(cmd);
      return;
    }

    const mods: string[] = [];
    if (event.ctrlKey) mods.push('Ctrl');
    if (event.metaKey) mods.push('Meta');
    if (event.altKey) mods.push('Alt');
    if (event.shiftKey) mods.push('Shift');
    setHeldMods(mods);

    const combo = formatCapturedCombo(event);
    if (!combo) {
      return;
    }

    if (RESERVED_SHORTCUTS.has(combo)) {
      setReservedErr({ commandId: cmd.id, keys: combo });
      return;
    }

    setReservedErr(null);

    const colliding = commands.find(
      (other) => other.id !== cmd.id && effectiveShortcutFor(other).toLowerCase() === combo.toLowerCase(),
    );
    if (colliding) {
      setRecordingId(null);
      setHeldMods([]);
      setConflict({
        targetId: cmd.id,
        targetTitle: cmd.title,
        existingId: colliding.id,
        existingTitle: colliding.title,
        keys: combo,
      });
      return;
    }

    void commitBinding(cmd, combo);
  };

  const handleAssignHere = async () => {
    if (!conflict) return;
    const { targetId, targetTitle, existingId, existingTitle, keys } = conflict;
    const existingCmd = commands.find((c) => c.id === existingId);
    const prevTargetOverride = customMap.get(targetId) ?? null;
    const prevExistingOverride = customMap.get(existingId) ?? null;

    await setHotkey(existingId, existingCmd?.shortcut ? UNSET_SENTINEL : null);
    await setHotkey(targetId, keys);
    setConflict(null);
    setPoliteMsg(t('keysSavedAnnounce', { command: targetTitle, keys }));
    requestAnimationFrame(() => recordBtnRefs.current.get(targetId)?.focus());

    pushToast({
      id: `hk-reassign-${Date.now()}`,
      message: t('keysReassigned', { keys, from: existingTitle, to: targetTitle }),
      tone: 'neutral',
      actionLabel: t('commonUndo'),
      onAction: () => {
        void (async () => {
          await setHotkey(existingId, prevExistingOverride);
          await setHotkey(targetId, prevTargetOverride);
        })();
      },
    });
  };

  return (
    <div className="sheet-list" data-testid="settings-section-shortcuts">
      <div className="sp-section-head">
        <h1 className="view-title settings-section-title">{t('settingsSectionShortcuts')}</h1>
        {changedCount > 0 ? (
          <span className="sp-count" data-testid="settings-shortcuts-changed-count">
            {t('keysChangedCount', { count: changedCount })}
          </span>
        ) : (
          <span className="sp-count" data-testid="settings-shortcuts-changed-count" />
        )}
      </div>

      {/* Sticky top bar */}
      <div className="sp-keys-bar">
        <div className="settings-search-wrap">
          <Search size={14} className="settings-search-wrap__icon" aria-hidden="true" />
          <input
            type="search"
            className="b-field b-field--page settings-search-input"
            placeholder={t('keysSearch')}
            aria-label={t('keysSearch')}
            data-testid="settings-shortcuts-search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape' && query) {
                e.preventDefault();
                setQuery('');
              }
            }}
          />
        </div>

        <label className="sp-keys-vim">
          <span>{t('keysVim')}</span>
          <button
            type="button"
            role="switch"
            aria-checked={vimMode}
            aria-label={t('keysVim')}
            data-testid="settings-shortcuts-vim-toggle"
            className={`b-switch ${vimMode ? 'b-switch--on' : ''}`.trim()}
            onClick={() => void updateSettings({ vimMode: !vimMode })}
          >
            <span className="b-switch__track" aria-hidden="true">
              <span className="b-switch__thumb" />
            </span>
          </button>
        </label>

        {confirmRestoreAll ? (
          <InlineConfirm
            prompt={t('keysRestoreAllConfirm')}
            confirmLabel={t('settingsConfirmReset')}
            testId="settings-shortcuts-restore-all-confirm"
            onConfirm={() => {
              setConfirmRestoreAll(false);
              void resetAllHotkeys().then(() => {
                pushToast({
                  id: `hk-reset-all-${Date.now()}`,
                  message: t('keysRestoredAll'),
                  tone: 'neutral',
                });
              });
            }}
            onCancel={() => setConfirmRestoreAll(false)}
          />
        ) : (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={changedCount === 0}
            data-testid="settings-shortcuts-restore-all"
            onClick={() => setConfirmRestoreAll(true)}
          >
            {t('keysRestoreAll')}
          </Button>
        )}
      </div>

      {vimMode ? (
        <div className="sp-note">
          <Info size={16} aria-hidden="true" />
          <span>{t('keysVimNote')}</span>
        </div>
      ) : null}

      {groupedCommands.length === 0 ? (
        <div data-testid="settings-shortcuts-empty">
          <EmptyState message={t('keysEmpty', { query: query.trim() })} />
        </div>
      ) : (
        groupedCommands.map(([groupKey, items]) => (
          <section key={groupKey} className="sp-keys-group">
            <h2 className="sp-card__title">{groupLabels[groupKey] ?? groupKey}</h2>
            <ul className="sp-keys-list">
              {items.map((cmd) => {
                const eff = effectiveShortcutFor(cmd);
                const changed = isChanged(cmd);
                const recording = recordingId === cmd.id;
                const rowConflict = conflict?.targetId === cmd.id ? conflict : null;
                const rowReserved = reservedErr?.commandId === cmd.id ? reservedErr : null;

                return (
                  <li
                    key={cmd.id}
                    ref={(el) => {
                      if (el) rowRefs.current.set(cmd.id, el);
                      else rowRefs.current.delete(cmd.id);
                    }}
                    className="sp-key-row"
                    data-testid={`settings-shortcut-row-${cmd.id}`}
                  >
                    <span className="sp-key-row__title">
                      <span>{cmd.title}</span>
                      {changed ? <Chip kind="neutral">{t('keysChanged')}</Chip> : null}
                    </span>

                    <button
                      ref={(el) => {
                        if (el) recordBtnRefs.current.set(cmd.id, el);
                        else recordBtnRefs.current.delete(cmd.id);
                      }}
                      type="button"
                      className={`sp-key-record ${recording ? 'sp-key-record--recording' : ''}`.trim()}
                      aria-label={
                        eff
                          ? t('keysRecordAria', { command: cmd.title, keys: eff })
                          : t('keysRecordAriaUnset', { command: cmd.title })
                      }
                      data-testid={`settings-shortcut-record-${cmd.id}`}
                      onClick={() => {
                        if (recording) stopRecording(cmd.id);
                        else startRecording(cmd);
                      }}
                      onKeyDown={(e) => handleRecordKeyDown(e, cmd)}
                      onBlur={() => {
                        if (recording) {
                          setRecordingId(null);
                          setHeldMods([]);
                          setReservedErr(null);
                        }
                      }}
                    >
                      {recording ? (
                        <>
                          {heldMods.map((m) => (
                            <Kbd key={m}>{m}</Kbd>
                          ))}
                          <span>{t('keysRecording')}</span>
                        </>
                      ) : eff ? (
                        splitKeyCaps(eff).map((cap) => <Kbd key={cap}>{cap}</Kbd>)
                      ) : (
                        <span className="sp-key-record__unset">{t('keysNotSet')}</span>
                      )}
                    </button>

                    <Button
                      type="button"
                      variant="icon"
                      size="sm"
                      disabled={!changed}
                      icon={<RotateCcw size={14} />}
                      aria-label={t('keysResetAria', {
                        command: cmd.title,
                        keys: cmd.shortcut || t('keysNotSet'),
                      })}
                      data-testid={`settings-shortcut-reset-${cmd.id}`}
                      onClick={() => {
                        void setHotkey(cmd.id, null).then(() => {
                          setPoliteMsg(
                            t('keysSavedAnnounce', {
                              command: cmd.title,
                              keys: cmd.shortcut || t('keysNotSet'),
                            }),
                          );
                        });
                      }}
                    />

                    {rowReserved ? (
                      <div className="sp-inline-error" role="alert" style={{ gridColumn: '1 / -1' }}>
                        <CircleAlert size={13} aria-hidden="true" />
                        <span>{t('keysReserved', { keys: rowReserved.keys })}</span>
                      </div>
                    ) : null}

                    {rowConflict ? (
                      // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
                      <div
                        className="sp-conflict"
                        role="alert"
                        data-testid="settings-shortcut-conflict"
                        onKeyDown={(e) => {
                          if (e.key === 'Escape') {
                            e.preventDefault();
                            setConflict(null);
                            recordBtnRefs.current.get(cmd.id)?.focus();
                          }
                        }}
                      >
                        <TriangleAlert size={16} aria-hidden="true" />
                        <span className="sp-conflict__text">
                          {t('keysConflict', {
                            keys: rowConflict.keys,
                            command: rowConflict.existingTitle,
                          })}{' '}
                          <button
                            type="button"
                            className="sp-conflict__jump"
                            onClick={() => {
                              const el = rowRefs.current.get(rowConflict.existingId);
                              el?.scrollIntoView?.({ block: 'center' });
                              recordBtnRefs.current.get(rowConflict.existingId)?.focus();
                            }}
                          >
                            {rowConflict.existingTitle}
                          </button>
                        </span>
                        <div className="sp-conflict__actions">
                          <Button
                            ref={assignBtnRef}
                            type="button"
                            variant="secondary"
                            size="sm"
                            data-testid="settings-shortcut-assign-here"
                            onClick={() => void handleAssignHere()}
                          >
                            {t('keysAssignHere')}
                          </Button>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            data-testid="settings-shortcut-cancel"
                            onClick={() => {
                              setConflict(null);
                              recordBtnRefs.current.get(cmd.id)?.focus();
                            }}
                          >
                            {t('cancel')}
                          </Button>
                        </div>
                      </div>
                    ) : null}
                  </li>
                );
              })}
            </ul>
          </section>
        ))
      )}

      <div className="sp-sr" aria-live="assertive" aria-atomic="true">
        {assertiveMsg}
      </div>
      <div className="sp-sr" aria-live="polite" aria-atomic="true">
        {politeMsg}
      </div>
    </div>
  );
}
