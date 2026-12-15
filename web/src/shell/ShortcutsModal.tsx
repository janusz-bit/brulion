import { Keyboard, Search, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Kbd, Modal } from '@/components';
import type { TranslationKey } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { foldText } from './fuzzy';

interface ShortcutItem {
  id: string;
  commandId?: string;
  legacyCommandIds?: string[];
  keys: string[];
  labelKey: TranslationKey;
}

interface ShortcutCategory {
  id: string;
  titleKey: TranslationKey;
  items: ShortcutItem[];
}

const SHORTCUT_CATEGORIES: ShortcutCategory[] = [
  {
    id: 'navigation',
    titleKey: 'shortcutsCatNavigation',
    items: [
      { id: 'palette', commandId: 'open-palette', legacyCommandIds: ['shell.palette'], keys: ['Ctrl', 'K'], labelKey: 'shortcutPalette' },
      { id: 'switcher', commandId: 'open-switcher', legacyCommandIds: ['shell.switcher'], keys: ['Ctrl', 'O'], labelKey: 'shortcutSwitcher' },
      { id: 'global-replace', commandId: 'global-replace', legacyCommandIds: ['search.globalReplace'], keys: ['Ctrl', 'Shift', 'H'], labelKey: 'shortcutGlobalReplace' },
      { id: 'inspector', commandId: 'toggle-inspector', legacyCommandIds: ['shell.toggleInspector'], keys: ['Ctrl', '\\'], labelKey: 'shortcutInspector' },
      { id: 'focus', commandId: 'toggle-focus', legacyCommandIds: ['shell.focusMode'], keys: ['F8'], labelKey: 'shortcutFocus' },
      { id: 'new-page', commandId: 'new-page', legacyCommandIds: ['page.new'], keys: ['Ctrl', 'N'], labelKey: 'shortcutNewPage' },
      { id: 'new-tab', commandId: 'new-tab', keys: ['Ctrl', 'T'], labelKey: 'shortcutNewTab' },
      { id: 'journal', commandId: 'go-journal', legacyCommandIds: ['nav.journal'], keys: ['Ctrl', 'J'], labelKey: 'shortcutJournal' },
      { id: 'weekly-note', commandId: 'open-weekly', keys: ['Ctrl', 'Alt', 'W'], labelKey: 'lifecyclePeriodicThisWeek' },
      { id: 'monthly-note', commandId: 'open-monthly', keys: ['Ctrl', 'Alt', 'M'], labelKey: 'lifecyclePeriodicThisMonth' },
      { id: 'settings', commandId: 'go-settings', keys: ['Ctrl', ','], labelKey: 'navSettings' },
      { id: 'source-mode', keys: ['Ctrl', 'E'], labelKey: 'editorSetSourceMode' },
      { id: 'reading-mode', keys: ['Ctrl', 'Shift', 'E'], labelKey: 'modeReading' },
      { id: 'docs', commandId: 'open-docs', legacyCommandIds: ['toggle-docs', 'vault.toggleDocs'], keys: ['Ctrl', 'Shift', 'B'], labelKey: 'shortcutDocs' },
      { id: 'help', commandId: 'show-shortcuts', legacyCommandIds: ['shell.shortcuts'], keys: ['Ctrl', '/'], labelKey: 'shortcutHelp' },
      { id: 'help-question', commandId: 'show-shortcuts', legacyCommandIds: ['shell.shortcuts'], keys: ['?'], labelKey: 'shortcutHelp' },
    ],
  },
  {
    id: 'outliner',
    titleKey: 'shortcutsCatOutliner',
    items: [
      { id: 'indent', keys: ['Tab'], labelKey: 'shortcutIndent' },
      { id: 'outdent', keys: ['Shift', 'Tab'], labelKey: 'shortcutOutdent' },
      { id: 'split', keys: ['Enter'], labelKey: 'shortcutSplitBlock' },
      { id: 'move', keys: ['Alt', '↑ / ↓'], labelKey: 'shortcutMoveBlock' },
      { id: 'task', keys: ['Ctrl', 'Enter'], labelKey: 'shortcutToggleTask' },
      { id: 'fold', keys: ['Ctrl', '.'], labelKey: 'shortcutToggleFold' },
      { id: 'undo', keys: ['Ctrl', 'Z'], labelKey: 'shortcutUndoRedo' },
    ],
  },
  {
    // The Bases table as a keyboard grid: the keys `BasesView.tsx` answers while a cell has the
    // focus (`handleGridKeyDown`, the cell editor, the clipboard events). Ctrl is Cmd on macOS.
    id: 'bases-table',
    titleKey: 'shortcutsCatBasesTable',
    items: [
      { id: 'bases-move', keys: ['↑ ↓ ← →'], labelKey: 'shortcutBasesMove' },
      { id: 'bases-tab', keys: ['Tab'], labelKey: 'shortcutBasesTab' },
      { id: 'bases-row-ends', keys: ['Home / End'], labelKey: 'shortcutBasesRowEnds' },
      { id: 'bases-table-ends', keys: ['Ctrl', 'Home / End'], labelKey: 'shortcutBasesTableEnds' },
      { id: 'bases-select-range', keys: ['Shift', '↑ ↓ ← →'], labelKey: 'shortcutBasesSelectRange' },
      { id: 'bases-select-all', keys: ['Ctrl', 'A'], labelKey: 'shortcutBasesSelectAll' },
      { id: 'bases-edit', keys: ['Enter / F2'], labelKey: 'shortcutBasesEdit' },
      { id: 'bases-toggle', keys: ['Space'], labelKey: 'shortcutBasesToggle' },
      { id: 'bases-escape', keys: ['Esc'], labelKey: 'shortcutBasesEscape' },
      { id: 'bases-clear', keys: ['Delete / Backspace'], labelKey: 'shortcutBasesClear' },
      { id: 'bases-copy', keys: ['Ctrl', 'C'], labelKey: 'shortcutBasesCopy' },
      { id: 'bases-cut', keys: ['Ctrl', 'X'], labelKey: 'shortcutBasesCut' },
      { id: 'bases-paste', keys: ['Ctrl', 'V'], labelKey: 'shortcutBasesPaste' },
      { id: 'bases-undo', keys: ['Ctrl', 'Z'], labelKey: 'shortcutBasesUndo' },
      { id: 'bases-redo', keys: ['Ctrl', 'Y'], labelKey: 'shortcutBasesRedo' },
    ],
  },
  {
    id: 'flashcards',
    titleKey: 'shortcutsCatFlashcards',
    items: [
      { id: 'flip', keys: ['Space', 'Enter'], labelKey: 'shortcutFlipCard' },
      { id: 'rate', keys: ['1 – 4'], labelKey: 'shortcutRateCard' },
    ],
  },
];

export function ShortcutsModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.shortcutsOpen);
  const setOpen = useAppStore((s) => s.setShortcutsOpen);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const hotkeys = useAppStore((s) => s.hotkeys);
  const [query, setQuery] = useState('');
  const filterInputRef = useRef<HTMLInputElement>(null);

  const overrideMap = useMemo(() => {
    const map = new Map<string, string[]>();
    for (const h of hotkeys) {
      if (h.keys === '__unset__') {
        map.set(h.commandId, []);
      } else if (h.keys) {
        map.set(h.commandId, h.keys.split('+').map((k) => k.trim()).filter(Boolean));
      }
    }
    return map;
  }, [hotkeys]);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    const rafId = requestAnimationFrame(() => filterInputRef.current?.focus());
    return () => cancelAnimationFrame(rafId);
  }, [open]);

  const resolvedCategories = useMemo(
    () =>
      SHORTCUT_CATEGORIES.map((cat) => ({
        ...cat,
        items: cat.items.map((item) => {
          const ids = [
            ...(item.commandId ? [item.commandId] : []),
            ...(item.legacyCommandIds ?? []),
          ];
          const override = ids.map((id) => overrideMap.get(id)).find((v) => v !== undefined);
          return override !== undefined ? { ...item, keys: override } : item;
        }),
      })),
    [overrideMap],
  );

  const filteredCategories = useMemo(() => {
    const folded = foldText(query.trim());
    if (!folded) return resolvedCategories;
    return resolvedCategories.map((category) => ({
      ...category,
      items: category.items.filter((item) => {
        const hay = foldText(`${t(item.labelKey)} ${item.keys.join(' ')} ${t(category.titleKey)}`);
        return hay.includes(folded);
      }),
    })).filter((category) => category.items.length > 0);
  }, [query, t, resolvedCategories]);

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('shortcutsTitle')}
      className="b-modal--shortcuts"
    >
      <div className="shortcuts-modal" data-testid="shortcuts-modal">
        <header className="modal-header">
          <div className="modal-header__title-group">
            <Keyboard size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">{t('shortcutsTitle')}</h2>
            <Kbd>?</Kbd>
          </div>
          <div className="modal-header__actions">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="shortcuts-modal-customize"
              onClick={() => {
                setOpen(false);
                openSettingsSection('shortcuts');
              }}
            >
              {t('keysCustomize')}
            </Button>
            <Button
              variant="icon"
              aria-label={t('close')}
              icon={<X size={16} />}
              onClick={() => setOpen(false)}
            />
          </div>
        </header>

        <div className="palette-input-row">
          <Search size={16} className="shortcuts-search-icon" aria-hidden="true" />
          <input
            ref={filterInputRef}
            type="text"
            className="palette-input"
            placeholder={t('shortcutsFilterPlaceholder')}
            aria-label={t('shortcutsFilterPlaceholder')}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          <Kbd>Esc</Kbd>
        </div>

        <div className="shortcuts-body">
          {filteredCategories.length === 0 ? (
            <div className="shortcuts-empty">{t('shortcutsEmpty')}</div>
          ) : (
            filteredCategories.map((category) => (
              <section key={category.id} className="shortcuts-category">
                <h3 className="shortcuts-category__title">{t(category.titleKey)}</h3>
                <div className="shortcuts-list">
                  {category.items.map((item) => (
                    <div key={item.id} className="shortcuts-row">
                      <span className="shortcuts-row__label">{t(item.labelKey)}</span>
                      <span className="shortcuts-row__keys">
                        {item.keys.length === 0 ? (
                          <span className="voice-meta">—</span>
                        ) : (
                          item.keys.map((keyCap) => (
                            <Kbd key={keyCap}>{keyCap}</Kbd>
                          ))
                        )}
                      </span>
                    </div>
                  ))}
                </div>
              </section>
            ))
          )}
        </div>
      </div>
    </Modal>
  );
}
