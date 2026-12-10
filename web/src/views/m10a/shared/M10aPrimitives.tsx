import { CaseSensitive, ChevronDown, ChevronUp, Regex, Search, X } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { Button, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';

export interface M10aFindBarProps {
  query: string;
  onQueryChange: (q: string) => void;
  current: number;
  total: number;
  searching?: boolean;
  onPrev: () => void;
  onNext: () => void;
  onClose: () => void;
  placeholder: string;
  ariaLabel: string;
  caseSensitive?: boolean;
  onToggleCase?: () => void;
  regex?: boolean;
  onToggleRegex?: () => void;
  variant: 'floating' | 'sticky';
  testIdPrefix: string;
}

export function M10aFindBar({
  query,
  onQueryChange,
  current,
  total,
  searching = false,
  onPrev,
  onNext,
  onClose,
  placeholder,
  ariaLabel,
  caseSensitive = false,
  onToggleCase,
  regex = false,
  onToggleRegex,
  variant,
  testIdPrefix,
}: M10aFindBarProps) {
  const { t } = useI18n();
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  const hasQuery = query.trim().length > 0;
  const noMatches = hasQuery && !searching && total === 0;

  return (
    <div
      className={`m10a-findbar m10a-findbar--${variant}`}
      role="search"
      aria-label={ariaLabel}
      data-testid={`${testIdPrefix}-bar`}
    >
      <Search size={14} className="m10a-findbar__icon" aria-hidden="true" />
      <input
        ref={inputRef}
        type="search"
        className="m10a-findbar__input"
        value={query}
        placeholder={placeholder}
        aria-label={ariaLabel}
        data-testid={`${testIdPrefix}-input`}
        onChange={(e) => onQueryChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            e.preventDefault();
            e.stopPropagation();
            onClose();
          } else if (e.key === 'Enter') {
            e.preventDefault();
            if (e.shiftKey) onPrev();
            else onNext();
          }
        }}
      />
      <span
        className={`m10a-findbar__count ${noMatches ? 'm10a-findbar__count--empty' : ''}`.trim()}
        aria-live="polite"
        data-testid={`${testIdPrefix}-count`}
      >
        {searching ? (
          <Spinner size={12} />
        ) : hasQuery ? (
          total === 0 ? (
            t('findBarNoMatches')
          ) : (
            t('findBarCount', { current: Math.min(current + 1, total), total })
          )
        ) : null}
      </span>
      {onToggleCase ? (
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('searchCaseSensitive')}
          aria-pressed={caseSensitive}
          title={t('searchCaseSensitive')}
          data-testid={`${testIdPrefix}-case`}
          onClick={onToggleCase}
        >
          <CaseSensitive size={15} aria-hidden="true" />
        </button>
      ) : null}
      {onToggleRegex ? (
        <button
          type="button"
          className="m10a-iconbtn"
          aria-label={t('searchRegex')}
          aria-pressed={regex}
          title={t('searchRegex')}
          data-testid={`${testIdPrefix}-regex`}
          onClick={onToggleRegex}
        >
          <Regex size={15} aria-hidden="true" />
        </button>
      ) : null}
      <button
        type="button"
        className="m10a-iconbtn"
        aria-label={t('findBarPrev')}
        title={t('findBarPrev')}
        disabled={total === 0}
        data-testid={`${testIdPrefix}-prev`}
        onClick={onPrev}
      >
        <ChevronUp size={15} aria-hidden="true" />
      </button>
      <button
        type="button"
        className="m10a-iconbtn"
        aria-label={t('findBarNext')}
        title={t('findBarNext')}
        disabled={total === 0}
        data-testid={`${testIdPrefix}-next`}
        onClick={onNext}
      >
        <ChevronDown size={15} aria-hidden="true" />
      </button>
      <button
        type="button"
        className="m10a-iconbtn"
        aria-label={t('close')}
        title={t('close')}
        data-testid={`${testIdPrefix}-close`}
        onClick={onClose}
      >
        <X size={15} aria-hidden="true" />
      </button>
    </div>
  );
}

export interface M10aInlineConfirmProps {
  message: string;
  confirmLabel: string;
  cancelLabel: string;
  danger?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
  testId?: string;
}

export function M10aInlineConfirm({
  message,
  confirmLabel,
  cancelLabel,
  danger = true,
  onConfirm,
  onCancel,
  testId,
}: M10aInlineConfirmProps) {
  return (
    <div className="m10a-inline-confirm" role="alert" data-testid={testId}>
      <span className="m10a-inline-confirm__msg">{message}</span>
      <div className="m10a-inline-confirm__actions">
        <Button variant="ghost" size="sm" onClick={onCancel}>
          {cancelLabel}
        </Button>
        <Button variant={danger ? 'danger' : 'primary'} size="sm" onClick={onConfirm}>
          {confirmLabel}
        </Button>
      </div>
    </div>
  );
}
