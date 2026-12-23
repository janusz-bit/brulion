import { BookPlus, EyeOff, MoreHorizontal } from 'lucide-react';
import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Popover } from '@/components';
import { useI18n } from '@/i18n/useI18n';

export interface SpellPopoverProps {
  open: boolean;
  anchor: { x: number; y: number } | null;
  word: string;
  /**
   * The corrections of `word` (`spell.suggest`): asked for when the popover opens or its word
   * changes, while its actions are already there. A rejection shows that they could not be loaded.
   */
  loadSuggestions: (word: string) => Promise<string[]>;
  onApplySuggestion: (replacement: string) => void;
  onAddToDictionary: (word: string) => void;
  onIgnore: (word: string) => void;
  onMoreBlockActions: () => void;
  onClose: () => void;
}

interface SuggestionsState {
  /** The word these are for: an answer for another word is not shown. */
  word: string;
  status: 'loading' | 'ready' | 'failed';
  suggestions: string[];
}

const NOT_ASKED: SuggestionsState = { word: '', status: 'loading', suggestions: [] };

export function SpellPopover({
  open,
  anchor,
  word,
  loadSuggestions,
  onApplySuggestion,
  onAddToDictionary,
  onIgnore,
  onMoreBlockActions,
  onClose,
}: SpellPopoverProps) {
  const { t } = useI18n();
  const itemRefs = useRef<Array<HTMLButtonElement | null>>([]);
  // The item the keyboard is on, by what it is rather than where: suggestions arriving above the
  // actions must not move it (`null`: the menu itself, as it opens).
  const [activeKey, setActiveKey] = useState<string | null>(null);
  const [loaded, setLoaded] = useState<SuggestionsState>(NOT_ASKED);

  // A state for another word (an answer that came back after the popover moved on) is never shown.
  const current: SuggestionsState =
    loaded.word === word ? loaded : { word, status: 'loading', suggestions: [] };
  const visibleSuggestions = current.suggestions.slice(0, 5);
  const keys = [...visibleSuggestions.map((_, idx) => `suggestion-${idx}`), 'add', 'ignore', 'more'];
  const activeIndex = activeKey === null ? -1 : keys.indexOf(activeKey);

  useEffect(() => {
    if (open) setActiveKey(null);
  }, [open, word]);

  useEffect(() => {
    if (!open || !word) return;
    let stale = false;
    loadSuggestions(word).then(
      (found) => {
        if (!stale) setLoaded({ word, status: 'ready', suggestions: found });
      },
      () => {
        if (!stale) setLoaded({ word, status: 'failed', suggestions: [] });
      },
    );
    return () => {
      stale = true;
      // Opened again on the same word it asks again: the languages may be others by then, or the
      // failure over.
      setLoaded(NOT_ASKED);
    };
  }, [open, word, loadSuggestions]);

  const moveTo = (index: number) => {
    const key = keys[index];
    if (key === undefined) return;
    setActiveKey(key);
    itemRefs.current[index]?.focus();
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      moveTo((activeIndex + 1) % keys.length);
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      moveTo(activeIndex < 0 ? keys.length - 1 : (activeIndex - 1 + keys.length) % keys.length);
      return;
    }
    if (/^[1-5]$/.test(event.key) && !event.ctrlKey && !event.metaKey && !event.altKey) {
      const idx = Number(event.key) - 1;
      const candidate = visibleSuggestions[idx];
      if (candidate) {
        event.preventDefault();
        onApplySuggestion(candidate);
        onClose();
      }
    }
  };

  const addIdx = visibleSuggestions.length;
  const ignoreIdx = visibleSuggestions.length + 1;
  const moreIdx = visibleSuggestions.length + 2;

  return (
    <Popover
      open={open}
      onClose={onClose}
      anchor={anchor}
      role="menu"
      aria-label={t('spellPopoverAria', { word })}
      // The menu takes the focus, not its first item: until the suggestions are there that would
      // be "Add to notebook dictionary", one Enter away from keeping a typo.
      initialFocus="surface"
      className="spell-popover"
      testId="spell-popover"
      qaName="spell-popover"
      estimatedSize={{ width: 262, height: 300 }}
      onKeyDown={handleKeyDown}
    >
      <div className="spell-popover__word" data-testid="spell-word">
        {word}
      </div>

      {current.status === 'loading' ? (
        <div className="spell-popover__empty" role="status" data-testid="spell-suggestions-loading">
          {t('spellSuggestionsLoading')}
        </div>
      ) : current.status === 'failed' ? (
        <div className="spell-popover__empty" role="status" data-testid="spell-suggestions-failed">
          {t('spellSuggestionsFailed')}
        </div>
      ) : visibleSuggestions.length > 0 ? (
        <div className="eo-menu__group" role="group">
          {visibleSuggestions.map((sug, idx) => (
            <button
              key={sug}
              ref={(el) => {
                itemRefs.current[idx] = el;
              }}
              type="button"
              role="menuitem"
              tabIndex={activeIndex === idx ? 0 : -1}
              data-testid={`spell-suggestion-${idx}`}
              className={`eo-menu__item spell-popover__suggestion${activeIndex === idx ? ' eo-menu__item--active' : ''}`}
              onMouseEnter={() => setActiveKey(keys[idx] ?? null)}
              onClick={() => {
                onApplySuggestion(sug);
                onClose();
              }}
            >
              <span className="eo-menu__text">{sug}</span>
              <span className="eo-menu__hint">{idx + 1}</span>
            </button>
          ))}
        </div>
      ) : (
        <div className="spell-popover__empty" role="status" data-testid="spell-no-suggestions">
          {t('spellNoSuggestions')}
        </div>
      )}

      <div className="eo-menu__sep" aria-hidden="true" />

      <div className="eo-menu__group" role="group">
        <button
          ref={(el) => {
            itemRefs.current[addIdx] = el;
          }}
          type="button"
          role="menuitem"
          tabIndex={activeIndex === addIdx ? 0 : -1}
          data-testid="spell-add-dictionary"
          className={`eo-menu__item${activeIndex === addIdx ? ' eo-menu__item--active' : ''}`}
          onMouseEnter={() => setActiveKey('add')}
          onClick={() => {
            onAddToDictionary(word);
            onClose();
          }}
        >
          <span className="eo-menu__icon" aria-hidden="true">
            <BookPlus size={16} />
          </span>
          <span className="eo-menu__text">{t('spellAddToDictionary')}</span>
        </button>

        <button
          ref={(el) => {
            itemRefs.current[ignoreIdx] = el;
          }}
          type="button"
          role="menuitem"
          tabIndex={activeIndex === ignoreIdx ? 0 : -1}
          data-testid="spell-ignore"
          className={`eo-menu__item${activeIndex === ignoreIdx ? ' eo-menu__item--active' : ''}`}
          onMouseEnter={() => setActiveKey('ignore')}
          onClick={() => {
            onIgnore(word);
            onClose();
          }}
        >
          <span className="eo-menu__icon" aria-hidden="true">
            <EyeOff size={16} />
          </span>
          <span className="eo-menu__text">{t('spellIgnore')}</span>
        </button>
      </div>

      <div className="eo-menu__sep" aria-hidden="true" />

      <div className="eo-menu__group" role="group">
        <button
          ref={(el) => {
            itemRefs.current[moreIdx] = el;
          }}
          type="button"
          role="menuitem"
          tabIndex={activeIndex === moreIdx ? 0 : -1}
          data-testid="spell-more-actions"
          className={`eo-menu__item${activeIndex === moreIdx ? ' eo-menu__item--active' : ''}`}
          onMouseEnter={() => setActiveKey('more')}
          onClick={() => {
            onClose();
            onMoreBlockActions();
          }}
        >
          <span className="eo-menu__icon" aria-hidden="true">
            <MoreHorizontal size={16} />
          </span>
          <span className="eo-menu__text">{t('spellMoreBlockActions')}</span>
        </button>
      </div>
    </Popover>
  );
}
