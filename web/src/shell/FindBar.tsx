import { ArrowDown, ArrowUp, ChevronDown, ChevronRight, Search, X } from 'lucide-react';
import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useViewport } from './useViewport';

// An IME composition owns its keys: Enter confirms the composed text and Escape cancels it
// (Chromium: `isComposing`; WebKit fires the confirming Enter with `keyCode` 229 after
// `compositionend`).
function isImeComposing(event: KeyboardEvent<HTMLElement>): boolean {
  return event.nativeEvent.isComposing || event.keyCode === 229;
}

export interface FindBarProps {
  query: string;
  replaceText: string;
  caseSensitive: boolean;
  useRegex: boolean;
  wholeWord: boolean;
  matchCount: number;
  activeMatchIndex: number;
  onChangeQuery: (value: string) => void;
  onChangeReplace: (value: string) => void;
  onToggleCase: () => void;
  onToggleRegex: () => void;
  onToggleWholeWord: () => void;
  onPrev: () => void;
  onNext: () => void;
  onReplaceOne: () => void;
  onReplaceAll: () => void;
  onClose: () => void;
  /** Increment to refocus and select the find input (e.g. pressing Ctrl/Cmd+F while open). */
  focusSignal?: number;
}

export function FindBar({
  query,
  replaceText,
  caseSensitive,
  useRegex,
  wholeWord,
  matchCount,
  activeMatchIndex,
  onChangeQuery,
  onChangeReplace,
  onToggleCase,
  onToggleRegex,
  onToggleWholeWord,
  onPrev,
  onNext,
  onReplaceOne,
  onReplaceAll,
  onClose,
  focusSignal = 0,
}: FindBarProps) {
  const { t } = useI18n();
  const viewport = useViewport();
  const isMobile = viewport.mode === 'phone';
  const [replaceOpen, setReplaceOpen] = useState(!isMobile);
  const [wrappedFlash, setWrappedFlash] = useState(false);
  const findInputRef = useRef<HTMLInputElement | null>(null);
  const wrapTimerRef = useRef<number | null>(null);

  useEffect(() => {
    setReplaceOpen(!isMobile);
  }, [isMobile]);

  useEffect(() => {
    const input = findInputRef.current;
    if (!input) return;
    input.focus();
    input.select();
  }, [focusSignal]);

  useEffect(() => {
    return () => {
      if (wrapTimerRef.current !== null) {
        window.clearTimeout(wrapTimerRef.current);
      }
    };
  }, []);

  const triggerWrapFlash = () => {
    setWrappedFlash(true);
    if (wrapTimerRef.current !== null) {
      window.clearTimeout(wrapTimerRef.current);
    }
    wrapTimerRef.current = window.setTimeout(() => {
      setWrappedFlash(false);
    }, 1000);
  };

  const handleStep = (direction: 'prev' | 'next') => {
    if (matchCount <= 0) return;
    if (direction === 'next') {
      if (activeMatchIndex + 1 >= matchCount) {
        triggerWrapFlash();
      }
      onNext();
    } else {
      if (activeMatchIndex <= 0) {
        triggerWrapFlash();
      }
      onPrev();
    }
  };

  const handleContainerKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // Escape inside an IME composition cancels the composition, not the bar.
    if (isImeComposing(event)) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
      return;
    }
    if (event.altKey && !event.ctrlKey && !event.metaKey) {
      const k = event.key.toLowerCase();
      if (k === 'c') {
        event.preventDefault();
        onToggleCase();
      } else if (k === 'r') {
        event.preventDefault();
        onToggleRegex();
      } else if (k === 'w') {
        event.preventDefault();
        onToggleWholeWord();
      }
    }
  };

  const hasQuery = query.length > 0;
  const zeroMatches = hasQuery && matchCount === 0;

  let countLabel = '0 / 0';
  if (wrappedFlash && matchCount > 0) {
    countLabel = t('findWrapped');
  } else if (zeroMatches) {
    countLabel = t('findNoMatches');
  } else if (matchCount > 0) {
    countLabel = `${Math.min(activeMatchIndex + 1, matchCount)} / ${matchCount}`;
  }

  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
    <div
      className="in-file-find-bar"
      role="search"
      aria-label={t('findInFileTitle')}
      data-testid="in-file-find-bar"
      onKeyDown={handleContainerKeyDown}
    >
      <div className="in-file-find-bar__row">
        {isMobile ? (
          <Button
            variant="ghost"
            size="sm"
            aria-expanded={replaceOpen}
            aria-label={t('findToggleReplace')}
            title={t('findToggleReplace')}
            data-testid="find-toggle-replace"
            onClick={() => setReplaceOpen((prev) => !prev)}
          >
            {replaceOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
          </Button>
        ) : null}

        <div className="in-file-find-bar__field-wrap">
          <Search size={14} className="in-file-find-bar__search-icon" aria-hidden="true" />
          <input
            ref={findInputRef}
            type="text"
            className="b-field in-file-find-bar__input"
            value={query}
            placeholder={t('findPlaceholder')}
            aria-label={t('findPlaceholder')}
            aria-invalid={zeroMatches || undefined}
            data-testid="in-file-find-input"
            onChange={(e) => onChangeQuery(e.target.value)}
            onKeyDown={(e) => {
              if (isImeComposing(e)) return;
              if (e.key === 'Enter') {
                e.preventDefault();
                handleStep(e.shiftKey ? 'prev' : 'next');
              }
            }}
          />
        </div>

        <span
          className={`in-file-find-bar__count${zeroMatches ? ' in-file-find-bar__count--empty' : ''}`}
          aria-live="polite"
          data-testid="in-file-find-count"
        >
          {countLabel}
        </span>

        <Button
          variant="ghost"
          size="sm"
          disabled={matchCount === 0}
          aria-label={t('findPrevious')}
          title={t('findPrevious')}
          data-testid="find-prev-btn"
          onClick={() => handleStep('prev')}
        >
          <ArrowUp size={14} />
        </Button>

        <Button
          variant="ghost"
          size="sm"
          disabled={matchCount === 0}
          aria-label={t('findNext')}
          title={t('findNext')}
          data-testid="find-next-btn"
          onClick={() => handleStep('next')}
        >
          <ArrowDown size={14} />
        </Button>

        <Button
          variant="ghost"
          size="sm"
          aria-label={t('close')}
          title={t('close')}
          data-testid="find-close-btn"
          onClick={onClose}
        >
          <X size={14} />
        </Button>
      </div>

      {replaceOpen ? (
        <div className="in-file-find-bar__row">
          <input
            type="text"
            className="b-field"
            style={{ flex: 1 }}
            value={replaceText}
            placeholder={t('replacePlaceholder')}
            aria-label={t('replacePlaceholder')}
            data-testid="in-file-replace-input"
            onChange={(e) => onChangeReplace(e.target.value)}
            onKeyDown={(e) => {
              if (isImeComposing(e)) return;
              if (e.key === 'Enter') {
                e.preventDefault();
                if (e.ctrlKey || e.metaKey) {
                  onReplaceAll();
                } else {
                  onReplaceOne();
                }
              }
            }}
          />
          <Button
            variant="secondary"
            size="sm"
            disabled={matchCount === 0}
            data-testid="find-replace-one-btn"
            onClick={onReplaceOne}
          >
            {t('replaceOneBtn')}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            disabled={matchCount === 0}
            data-testid="find-replace-all-btn"
            onClick={onReplaceAll}
          >
            {t('replaceAllBtn')}
          </Button>
        </div>
      ) : null}

      <div className="in-file-find-bar__options">
        <button
          type="button"
          className="in-file-find-bar__chip"
          aria-pressed={caseSensitive}
          title={t('findOptCaseHint')}
          data-testid="find-opt-case"
          onClick={onToggleCase}
        >
          <span className="in-file-find-bar__chip-code">Aa</span>
          <span>{t('findOptCase')}</span>
        </button>

        <button
          type="button"
          className="in-file-find-bar__chip"
          aria-pressed={useRegex}
          title={t('findOptRegexHint')}
          data-testid="find-opt-regex"
          onClick={onToggleRegex}
        >
          <span className="in-file-find-bar__chip-code">.*</span>
          <span>{t('findOptRegex')}</span>
        </button>

        <button
          type="button"
          className="in-file-find-bar__chip"
          aria-pressed={wholeWord}
          title={t('findOptWholeWordHint')}
          data-testid="find-opt-word"
          onClick={onToggleWholeWord}
        >
          <span>{t('findOptWholeWord')}</span>
        </button>
      </div>
    </div>
  );
}
