import { BookPlus, EyeOff, MoreHorizontal } from 'lucide-react';
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react';
import { useI18n } from '@/i18n/useI18n';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { recordQaMenu } from './qaCoverage';
import { useViewport } from './useViewport';

export interface SpellPopoverProps {
  open: boolean;
  anchor: { x: number; y: number } | null;
  word: string;
  suggestions: string[];
  onApplySuggestion: (replacement: string) => void;
  onAddToDictionary: (word: string) => void;
  onIgnore: (word: string) => void;
  onMoreBlockActions: () => void;
  onClose: () => void;
}

export function SpellPopover({
  open,
  anchor,
  word,
  suggestions,
  onApplySuggestion,
  onAddToDictionary,
  onIgnore,
  onMoreBlockActions,
  onClose,
}: SpellPopoverProps) {
  const { t } = useI18n();
  const viewport = useViewport();
  const isMobile = viewport.mode === 'phone';
  const menuRef = useRef<HTMLDivElement | null>(null);
  const itemRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const [activeIndex, setActiveIndex] = useState(0);

  const visibleSuggestions = suggestions.slice(0, 5);
  const totalItems = visibleSuggestions.length + 3;

  useAndroidBackHandler(open && isMobile, BACK_PRIORITY.MODAL, onClose);

  useEffect(() => {
    if (!open) return;
    recordQaMenu('spell-popover');
    setActiveIndex(0);
    window.requestAnimationFrame(() => {
      itemRefs.current[0]?.focus();
    });
  }, [open, word, visibleSuggestions.length]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (menuRef.current && !menuRef.current.contains(event.target as Node)) {
        onClose();
      }
    };
    const onScroll = (event: Event) => {
      if (menuRef.current && menuRef.current.contains(event.target as Node)) return;
      onClose();
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [open, onClose]);

  if (!open) return null;

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const next = (activeIndex + 1) % totalItems;
      setActiveIndex(next);
      itemRefs.current[next]?.focus();
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      const prev = (activeIndex - 1 + totalItems) % totalItems;
      setActiveIndex(prev);
      itemRefs.current[prev]?.focus();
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

  const style: CSSProperties | undefined =
    !isMobile && anchor
      ? {
          left: Math.max(8, Math.min(anchor.x, (typeof window !== 'undefined' ? window.innerWidth : 1200) - 270)),
          top: Math.max(8, Math.min(anchor.y, (typeof window !== 'undefined' ? window.innerHeight : 800) - 300)),
        }
      : undefined;

  const addIdx = visibleSuggestions.length;
  const ignoreIdx = visibleSuggestions.length + 1;
  const moreIdx = visibleSuggestions.length + 2;

  const content = (
    <div
      tabIndex={-1}
      ref={menuRef}
      className={isMobile ? 'eo-sheet spell-popover' : 'eo-popover spell-popover'}
      role="menu"
      aria-label={t('spellPopoverAria', { word })}
      data-testid="spell-popover"
      style={style}
      onKeyDown={handleKeyDown}
    >
      {isMobile ? <div className="eo-sheet__grabber" aria-hidden="true" /> : null}

      <div className="spell-popover__word" data-testid="spell-word">
        {word}
      </div>

      {visibleSuggestions.length > 0 ? (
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
              onMouseEnter={() => setActiveIndex(idx)}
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
        <div className="spell-popover__empty">{t('spellNoSuggestions')}</div>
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
          onMouseEnter={() => setActiveIndex(addIdx)}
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
          onMouseEnter={() => setActiveIndex(ignoreIdx)}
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
          onMouseEnter={() => setActiveIndex(moreIdx)}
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
    </div>
  );

  if (isMobile) {
    return (
      <div
        role="presentation"
        className="eo-sheet-backdrop"
        onClick={(e) => {
          if (e.target === e.currentTarget) onClose();
        }}
      >
        {content}
      </div>
    );
  }

  return content;
}
