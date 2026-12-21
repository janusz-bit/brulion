import type { MouseEvent } from 'react';
import { BrulionIcon } from '@/components';
import { useI18n } from '@/i18n/useI18n';

export type SelectionFormatAction =
  | 'bold'
  | 'italic'
  | 'code'
  | 'link'
  | 'highlight'
  | 'hltr-yellow'
  | 'hltr-green'
  | 'hltr-blue'
  | 'hltr-pink'
  | 'hltr-purple'
  | 'hltr-orange';

export interface WrappedSelectionResult {
  nextText: string;
  nextStart: number;
  nextEnd: number;
}

const FORMAT_WRAPPERS: Record<SelectionFormatAction, readonly [string, string]> = {
  bold: ['**', '**'],
  italic: ['*', '*'],
  code: ['`', '`'],
  link: ['[[', ']]'],
  highlight: ['==', '=='],
  'hltr-yellow': ['<mark class="hltr-yellow">', '</mark>'],
  'hltr-green': ['<mark class="hltr-green">', '</mark>'],
  'hltr-blue': ['<mark class="hltr-blue">', '</mark>'],
  'hltr-pink': ['<mark class="hltr-pink">', '</mark>'],
  'hltr-purple': ['<mark class="hltr-purple">', '</mark>'],
  'hltr-orange': ['<mark class="hltr-orange">', '</mark>'],
};

const HIGHLIGHT_SWATCHES: Array<{ action: SelectionFormatAction; tone: string; label: string }> = [
  { action: 'hltr-yellow', tone: 'yellow', label: 'Yellow highlight' },
  { action: 'hltr-green', tone: 'green', label: 'Green highlight' },
  { action: 'hltr-blue', tone: 'blue', label: 'Blue highlight' },
  { action: 'hltr-pink', tone: 'pink', label: 'Pink highlight' },
  { action: 'hltr-purple', tone: 'purple', label: 'Purple highlight' },
  { action: 'hltr-orange', tone: 'orange', label: 'Orange highlight' },
];

/**
 * Pure helper that wraps `[start, end]` inside `text` with `prefix` and `suffix`,
 * returning the updated string and inner selection offsets.
 */
export function wrapSelectedText(
  text: string,
  start: number,
  end: number,
  prefix: string,
  suffix: string = prefix,
): WrappedSelectionResult {
  const safeStart = Math.max(0, Math.min(text.length, start));
  const safeEnd = Math.max(safeStart, Math.min(text.length, end));
  const before = text.slice(0, safeStart);
  const selected = text.slice(safeStart, safeEnd);
  const after = text.slice(safeEnd);
  return {
    nextText: `${before}${prefix}${selected}${suffix}${after}`,
    nextStart: safeStart + prefix.length,
    nextEnd: safeEnd + prefix.length,
  };
}

export function applySelectionFormat(
  text: string,
  start: number,
  end: number,
  action: SelectionFormatAction,
): WrappedSelectionResult {
  const [prefix, suffix] = FORMAT_WRAPPERS[action];
  return wrapSelectedText(text, start, end, prefix, suffix);
}

export interface SelectionToolbarProps {
  selectedText: string;
  canFormat?: boolean;
  variant?: 'editor' | 'reading';
  onFormat?: (action: SelectionFormatAction) => void;
  onEncryptInline?: (selectedText: string) => void;
  onComment?: (selectedText: string) => void;
  onAskAi?: (selectedText: string) => void;
}

function keepSelectionOnMouseDown(event: MouseEvent<HTMLButtonElement>): void {
  // Prevent button mousedown from blurring the active textarea and clearing selection.
  event.preventDefault();
}

/**
 * Floating contextual toolbar shown above non-empty text selections in block/source editors
 * and reading blocks. Provides Markdown formatting, inline Meld encryption, quoting into
 * Comments, and sending the selected passage to AI Agents.
 */
export function SelectionToolbar({
  selectedText,
  canFormat = true,
  variant = 'editor',
  onFormat,
  onEncryptInline,
  onComment,
  onAskAi,
}: SelectionToolbarProps) {
  const { t } = useI18n();
  const trimmed = selectedText.trim();
  if (!trimmed) {
    return null;
  }

  return (
    <div
      role="toolbar"
      aria-label={t('selectionToolbarAria')}
      data-testid="selection-toolbar"
      className={`selection-toolbar ${variant === 'reading' ? 'selection-toolbar--reading' : ''}`.trim()}
    >
      {canFormat && onFormat ? (
        <>
          <button
            type="button"
            className="selection-toolbar__btn"
            data-testid="selection-toolbar-bold"
            aria-label={t('selectionActionBold')}
            title={t('selectionActionBold')}
            onMouseDown={keepSelectionOnMouseDown}
            onClick={() => onFormat('bold')}
          >
            <span className="selection-toolbar__glyph selection-toolbar__glyph--bold">B</span>
          </button>

          <button
            type="button"
            className="selection-toolbar__btn"
            data-testid="selection-toolbar-italic"
            aria-label={t('selectionActionItalic')}
            title={t('selectionActionItalic')}
            onMouseDown={keepSelectionOnMouseDown}
            onClick={() => onFormat('italic')}
          >
            <span className="selection-toolbar__glyph selection-toolbar__glyph--italic">I</span>
          </button>

          <button
            type="button"
            className="selection-toolbar__btn"
            data-testid="selection-toolbar-code"
            aria-label={t('selectionActionCode')}
            title={t('selectionActionCode')}
            onMouseDown={keepSelectionOnMouseDown}
            onClick={() => onFormat('code')}
          >
            <BrulionIcon name="code" size={14} />
          </button>

          <button
            type="button"
            className="selection-toolbar__btn"
            data-testid="selection-toolbar-link"
            aria-label={t('selectionActionLink')}
            title={t('selectionActionLink')}
            onMouseDown={keepSelectionOnMouseDown}
            onClick={() => onFormat('link')}
          >
            <span className="selection-toolbar__glyph">[[</span>
            <span>{t('selectionActionLinkShort')}</span>
            <span className="selection-toolbar__glyph">]]</span>
          </button>

          <button
            type="button"
            className="selection-toolbar__btn"
            data-testid="selection-toolbar-highlight"
            aria-label={t('selectionToolbarHighlight')}
            title={t('selectionToolbarHighlight')}
            onMouseDown={keepSelectionOnMouseDown}
            onClick={() => onFormat('highlight')}
          >
            <span className="selection-toolbar__glyph">==</span>
          </button>

          <span className="selection-toolbar__swatches" role="group" aria-label={t('a11yHighlightColors')}>
            {HIGHLIGHT_SWATCHES.map((swatch) => (
              <button
                key={swatch.action}
                type="button"
                className={`selection-toolbar__swatch selection-toolbar__swatch--${swatch.tone}`}
                data-testid={`selection-toolbar-${swatch.action}`}
                aria-label={swatch.label}
                title={swatch.label}
                onMouseDown={keepSelectionOnMouseDown}
                onClick={() => onFormat(swatch.action)}
              />
            ))}
          </span>

          <span className="selection-toolbar__sep" aria-hidden="true" />
        </>
      ) : null}

      {onEncryptInline ? (
        <button
          type="button"
          className="selection-toolbar__btn selection-toolbar__btn--accent"
          data-testid="selection-toolbar-encrypt"
          aria-label={t('selectionActionEncrypt')}
          title={t('selectionActionEncrypt')}
          onMouseDown={keepSelectionOnMouseDown}
          onClick={() => onEncryptInline(trimmed)}
        >
          <BrulionIcon name="lock" size={14} />
          <span>{t('selectionActionEncryptShort')}</span>
        </button>
      ) : null}

      {onComment ? (
        <button
          type="button"
          className="selection-toolbar__btn"
          data-testid="selection-toolbar-comment"
          aria-label={t('selectionActionComment')}
          title={t('selectionActionComment')}
          onMouseDown={keepSelectionOnMouseDown}
          onClick={() => onComment(trimmed)}
        >
          <BrulionIcon name="message-square" size={14} />
          <span>{t('selectionActionCommentShort')}</span>
        </button>
      ) : null}

      {onAskAi ? (
        <button
          type="button"
          className="selection-toolbar__btn selection-toolbar__btn--agent"
          data-testid="selection-toolbar-ask-ai"
          aria-label={t('selectionActionAskAi')}
          title={t('selectionActionAskAi')}
          onMouseDown={keepSelectionOnMouseDown}
          onClick={() => onAskAi(trimmed)}
        >
          <BrulionIcon name="sparkles" size={14} />
          <span>{t('selectionActionAskAiShort')}</span>
        </button>
      ) : null}
    </div>
  );
}
