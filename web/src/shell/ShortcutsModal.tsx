import { Keyboard, Search, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Kbd, Modal } from '@/components';
import type { TranslationKey } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { foldText } from './fuzzy';

interface ShortcutItem {
  id: string;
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
      { id: 'palette', keys: ['Ctrl', 'K'], labelKey: 'shortcutPalette' },
      { id: 'switcher', keys: ['Ctrl', 'O'], labelKey: 'shortcutSwitcher' },
      { id: 'global-replace', keys: ['Ctrl', 'Shift', 'H'], labelKey: 'shortcutGlobalReplace' },
      { id: 'inspector', keys: ['Ctrl', '\\'], labelKey: 'shortcutInspector' },
      { id: 'focus', keys: ['F8'], labelKey: 'shortcutFocus' },
      { id: 'new-page', keys: ['Ctrl', 'N'], labelKey: 'shortcutNewPage' },
      { id: 'journal', keys: ['Ctrl', 'J'], labelKey: 'shortcutJournal' },
      { id: 'docs', keys: ['Ctrl', 'Shift', 'B'], labelKey: 'shortcutDocs' },
      { id: 'help', keys: ['?'], labelKey: 'shortcutHelp' },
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
  const [query, setQuery] = useState('');
  const filterInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    const rafId = requestAnimationFrame(() => filterInputRef.current?.focus());
    return () => cancelAnimationFrame(rafId);
  }, [open]);

  const filteredCategories = useMemo(() => {
    const folded = foldText(query.trim());
    if (!folded) return SHORTCUT_CATEGORIES;
    return SHORTCUT_CATEGORIES.map((category) => ({
      ...category,
      items: category.items.filter((item) => {
        const hay = foldText(`${t(item.labelKey)} ${item.keys.join(' ')} ${t(category.titleKey)}`);
        return hay.includes(folded);
      }),
    })).filter((category) => category.items.length > 0);
  }, [query, t]);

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
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={() => setOpen(false)}
          />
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
                        {item.keys.map((keyCap) => (
                          <Kbd key={keyCap}>{keyCap}</Kbd>
                        ))}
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
