import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { useI18n } from '@/i18n/useI18n';

export type VimBarMode = 'normal' | 'insert' | 'visual' | 'vline' | 'command';

export interface VimStatusBarProps {
  mode: string;
  pendingKeys?: string;
  promptKind?: 'ex' | 'search' | null;
  promptInitialValue?: string;
  message?: string;
  messageError?: boolean;
  line: number;
  column: number;
  searchMatchIndex?: number;
  searchMatchCount?: number;
  onPromptChange?: (kind: 'ex' | 'search', value: string) => void;
  onSubmitEx?: (command: string) => void;
  onSubmitSearch?: (pattern: string) => void;
  onCancelPrompt?: () => void;
}

const EX_COMMANDS = ['w', 'write', 'q', 'wq', 's/', '%s/', 'noh', 'nohlsearch', 'set'];

function normalizeVimMode(raw: string, promptKind?: 'ex' | 'search' | null): VimBarMode {
  if (promptKind === 'ex') return 'command';
  const lower = raw.trim().toLowerCase();
  if (lower.includes('insert')) return 'insert';
  if (lower.includes('vline') || lower.includes('visual-line') || lower === 'visualline') {
    return 'vline';
  }
  if (lower.includes('visual')) return 'visual';
  if (lower.includes('command')) return 'command';
  return 'normal';
}

function modeBadgeText(mode: VimBarMode): string {
  switch (mode) {
    case 'insert':
      return 'INSERT';
    case 'visual':
      return 'VISUAL';
    case 'vline':
      return 'V-LINE';
    case 'command':
      return 'COMMAND';
    default:
      return 'NORMAL';
  }
}

export function VimStatusBar({
  mode,
  pendingKeys = '',
  promptKind = null,
  promptInitialValue = '',
  message = '',
  messageError = false,
  line,
  column,
  searchMatchIndex = 0,
  searchMatchCount = 0,
  onPromptChange,
  onSubmitEx,
  onSubmitSearch,
  onCancelPrompt,
}: VimStatusBarProps) {
  const { t } = useI18n();
  const [promptValue, setPromptValue] = useState(promptInitialValue);
  const [history, setHistory] = useState<string[]>([]);
  const [historyCursor, setHistoryCursor] = useState<number>(-1);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const normalizedMode = normalizeVimMode(mode, promptKind);

  useEffect(() => {
    if (promptKind) {
      setPromptValue(promptInitialValue);
      setHistoryCursor(-1);
      window.requestAnimationFrame(() => {
        inputRef.current?.focus();
      });
    }
  }, [promptKind, promptInitialValue]);

  const ghostCompletion = useMemo(() => {
    if (promptKind !== 'ex' || !promptValue) return '';
    const found = EX_COMMANDS.find(
      (cmd) => cmd.startsWith(promptValue) && cmd.length > promptValue.length,
    );
    return found ?? '';
  }, [promptKind, promptValue]);

  const handlePromptKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (!promptKind) return;

    if (event.key === 'Escape' || (event.ctrlKey && event.key === '[')) {
      event.preventDefault();
      event.stopPropagation();
      onCancelPrompt?.();
      return;
    }

    if (event.key === 'Backspace' && promptValue.length === 0) {
      event.preventDefault();
      event.stopPropagation();
      onCancelPrompt?.();
      return;
    }

    if (event.key === 'Tab' && promptKind === 'ex' && ghostCompletion) {
      event.preventDefault();
      setPromptValue(ghostCompletion);
      onPromptChange?.('ex', ghostCompletion);
      return;
    }

    if (event.key === 'ArrowUp' && history.length > 0) {
      event.preventDefault();
      const nextIdx = historyCursor < 0 ? history.length - 1 : Math.max(0, historyCursor - 1);
      const item = history[nextIdx] ?? '';
      setHistoryCursor(nextIdx);
      setPromptValue(item);
      onPromptChange?.(promptKind, item);
      return;
    }

    if (event.key === 'ArrowDown' && history.length > 0) {
      event.preventDefault();
      if (historyCursor < 0) return;
      const nextIdx = historyCursor + 1;
      if (nextIdx >= history.length) {
        setHistoryCursor(-1);
        setPromptValue('');
        onPromptChange?.(promptKind, '');
      } else {
        const item = history[nextIdx] ?? '';
        setHistoryCursor(nextIdx);
        setPromptValue(item);
        onPromptChange?.(promptKind, item);
      }
      return;
    }

    if (event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      const trimmed = promptValue.trim();
      if (trimmed) {
        setHistory((prev) => [...prev.filter((entry) => entry !== trimmed).slice(-24), trimmed]);
      }
      if (promptKind === 'ex') {
        onSubmitEx?.(trimmed);
      } else {
        onSubmitSearch?.(promptValue);
      }
    }
  };

  return (
    <div
      className="vim-bar"
      role="status"
      aria-label={t('vimBarAria')}
      data-testid="vim-status-bar"
      data-mode={normalizedMode}
    >
      <span
        className={`vim-bar__mode vim-bar__mode--${normalizedMode}`}
        data-testid="vim-mode-badge"
      >
        {modeBadgeText(normalizedMode)}
      </span>

      {pendingKeys ? (
        <span className="vim-bar__pending" aria-live="off" data-testid="vim-pending">
          {pendingKeys}
        </span>
      ) : null}

      {promptKind ? (
        <div className="vim-bar__prompt">
          <span className="vim-bar__prefix" aria-hidden="true">
            {promptKind === 'ex' ? ':' : '/'}
          </span>
          <div className="vim-bar__input-wrap">
            {ghostCompletion ? (
              <span className="vim-bar__ghost" aria-hidden="true">
                {ghostCompletion}
              </span>
            ) : null}
            <input
              ref={inputRef}
              type="text"
              className="vim-bar__input"
              value={promptValue}
              data-testid="vim-ex-input"
              data-prompt={promptKind}
              aria-label={promptKind === 'ex' ? t('vimExInputAria') : t('vimSearchInputAria')}
              onChange={(e) => {
                setPromptValue(e.target.value);
                onPromptChange?.(promptKind, e.target.value);
              }}
              onKeyDown={handlePromptKeyDown}
            />
          </div>
        </div>
      ) : message ? (
        <span
          className={`vim-bar__msg${messageError ? ' vim-bar__msg--error' : ''}`}
          role={messageError ? 'alert' : undefined}
          data-testid="vim-message"
        >
          {message}
        </span>
      ) : null}

      <div className="vim-bar__right">
        {searchMatchCount > 0 ? (
          <span className="vim-bar__search-count" data-testid="vim-search-count">
            {Math.min(searchMatchIndex + 1, searchMatchCount)}/{searchMatchCount}
          </span>
        ) : null}
        <span className="vim-bar__pos" data-testid="vim-position">
          {line + 1}:{column + 1}
        </span>
      </div>
    </div>
  );
}
