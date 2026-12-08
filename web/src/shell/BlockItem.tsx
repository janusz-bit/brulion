import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
} from 'react';
import { BrulionIcon, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type {
  EditorBlock,
  ExtensionSummary,
  MarginTick,
  TagEntry,
  TreePageRef,
  VimFeedParams,
  VimFeedResult,
} from '@/rpc';
import {
  buildAutocompleteOptions,
  detectAutocompleteTrigger,
  EditorAutocomplete,
  type AutocompleteOption,
} from './EditorAutocomplete';
import { InlineMarkdown } from './InlineMarkdown';
import {
  applySelectionFormat,
  SelectionToolbar,
  type SelectionFormatAction,
} from './SelectionToolbar';
import { SlashMenu } from './SlashMenu';
import {
  mapKeyboardEventToVimKey,
  offsetToVimPosition,
  vimPositionToOffset,
} from './vimHelpers';

export interface BlockItemProps {
  block: EditorBlock;
  displayIndent?: number;
  isFocused?: boolean;
  pendingCaretOffset?: number | null;
  onConsumePendingCaret?: () => void;
  editable?: boolean;
  pages?: TreePageRef[];
  tags?: TagEntry[];
  extensions?: ExtensionSummary[];
  todayDate?: string;
  onFocusBlock?: (blockId: string) => void;
  onBlurBlock?: (blockId: string) => void;
  onCommitText?: (blockId: string, text: string) => void | Promise<void>;
  onSplitBlock?: (blockId: string, offset: number, currentText: string) => void | Promise<void>;
  onMergePrevious?: (blockId: string, currentText: string) => void | Promise<void>;
  onIndentBlock?: (blockId: string, currentText: string) => void | Promise<void>;
  onOutdentBlock?: (blockId: string, currentText: string) => void | Promise<void>;
  onMoveBlock?: (
    blockId: string,
    direction: 'up' | 'down',
    currentText: string,
  ) => void | Promise<void>;
  onNavigateVertical?: (
    blockId: string,
    direction: 'up' | 'down',
    currentText: string,
  ) => void | Promise<void>;
  onToggleTask?: (blockId: string, currentText?: string) => void | Promise<void>;
  onToggleFold?: (blockId: string, currentText?: string) => void | Promise<void>;
  onUndo?: (blockId: string, currentText: string) => void | Promise<void>;
  onRedo?: (blockId: string) => void | Promise<void>;
  onZoomBlock?: (blockId: string) => void;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  onClickTick?: (tick: MarginTick) => void;
  onRunExtensionCommand?: (extensionId: string, commandId: string) => void | Promise<void>;
  vimModeEnabled?: boolean;
  vimMode?: string;
  onVimFeed?: (params: VimFeedParams) => Promise<VimFeedResult | null>;
  onOpenDrawingBoard?: () => void;
  onEncryptSelection?: (text: string) => void;
  onCommentSelection?: (text: string) => void;
  onAskAiSelection?: (text: string) => void;
}

export function BlockItem({
  block,
  displayIndent,
  isFocused = false,
  pendingCaretOffset = null,
  onConsumePendingCaret,
  editable = false,
  pages = [],
  tags = [],
  extensions = [],
  todayDate = '2026-12-07',
  onFocusBlock,
  onBlurBlock,
  onCommitText,
  onSplitBlock,
  onMergePrevious,
  onIndentBlock,
  onOutdentBlock,
  onMoveBlock,
  onNavigateVertical,
  onToggleTask,
  onToggleFold,
  onUndo,
  onRedo,
  onZoomBlock,
  onOpenLink,
  onClickTag,
  onClickTick,
  onRunExtensionCommand,
  vimModeEnabled = false,
  vimMode = 'normal',
  onVimFeed,
  onOpenDrawingBoard,
  onEncryptSelection,
  onCommentSelection,
  onAskAiSelection,
}: BlockItemProps) {
  const { t } = useI18n();
  const [draft, setDraft] = useState(block.text);
  const [caret, setCaret] = useState(block.text.length);
  const [selectionRange, setSelectionRange] = useState<{ start: number; end: number } | null>(null);
  const [acIndex, setAcIndex] = useState(0);
  const [dismissedTriggerKey, setDismissedTriggerKey] = useState<string | null>(null);
  const [datePickerOpen, setDatePickerOpen] = useState(false);
  const editorWrapRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const skipBlurCommitRef = useRef(false);

  useEffect(() => {
    setDraft(block.text);
  }, [block.text]);

  useEffect(() => {
    if (!isFocused) {
      setDismissedTriggerKey(null);
      setDatePickerOpen(false);
      setSelectionRange(null);
      return;
    }
    const el = textareaRef.current;
    if (!el) return;
    if (document.activeElement !== el) {
      el.focus();
    }
    if (pendingCaretOffset !== null && pendingCaretOffset !== undefined) {
      const clamped = Math.max(0, Math.min(el.value.length, pendingCaretOffset));
      el.setSelectionRange(clamped, clamped);
      setCaret(clamped);
      onConsumePendingCaret?.();
    } else {
      const pos = el.selectionStart ?? el.value.length;
      setCaret(pos);
    }
  }, [isFocused, pendingCaretOffset, onConsumePendingCaret]);

  const rawTrigger = useMemo(
    () => (isFocused ? detectAutocompleteTrigger(draft, caret) : null),
    [isFocused, draft, caret],
  );

  const triggerKey = rawTrigger
    ? `${rawTrigger.kind}:${rawTrigger.start}:${rawTrigger.query}`
    : null;

  const activeTrigger =
    rawTrigger && triggerKey !== dismissedTriggerKey ? rawTrigger : null;

  const autocompleteOptions = useMemo(() => {
    if (!activeTrigger) return [];
    return buildAutocompleteOptions({
      trigger: activeTrigger,
      pages,
      tags,
      extensions,
      todayDate,
      t,
    });
  }, [activeTrigger, pages, tags, extensions, todayDate, t]);

  useEffect(() => {
    setAcIndex(0);
  }, [triggerKey]);

  const applyAutocompleteOption = (option: AutocompleteOption) => {
    if (!activeTrigger) return;
    const before = draft.slice(0, activeTrigger.start);
    let after = draft.slice(activeTrigger.end);

    if (option.kind === 'wikilink' && after.startsWith(']]')) {
      after = after.slice(2);
    }

    if (option.action === 'todo') {
      const cleaned = `${before}${after}`.replace(/^\s+/, '');
      setDraft(cleaned);
      setCaret(before.length);
      setDismissedTriggerKey(null);
      if (!block.isTask) {
        void onToggleTask?.(block.id, cleaned);
      } else {
        void onCommitText?.(block.id, cleaned);
      }
      return;
    }

    if (option.action === 'extension' && option.extensionId && option.commandId) {
      const cleaned = `${before}${after}`.trimEnd();
      setDraft(cleaned);
      setCaret(Math.min(before.length, cleaned.length));
      setDismissedTriggerKey(null);
      if (cleaned !== block.text) {
        void onCommitText?.(block.id, cleaned);
      }
      void onRunExtensionCommand?.(option.extensionId, option.commandId);
      return;
    }

    if (option.action === 'date-picker') {
      setDatePickerOpen(true);
      return;
    }

    if (option.action === 'drawing') {
      const cleaned = `${before}${after}`.trimEnd();
      setDraft(cleaned);
      setCaret(Math.min(before.length, cleaned.length));
      setDismissedTriggerKey(null);
      setDatePickerOpen(false);
      if (cleaned !== block.text) {
        void onCommitText?.(block.id, cleaned);
      }
      onOpenDrawingBoard?.();
      return;
    }

    const insert = option.insertText ?? '';
    const nextText = `${before}${insert}${after}`;
    const nextCaret =
      option.action === 'code'
        ? before.length + 4
        : option.action === 'calc'
          ? before.length + 8
          : before.length + insert.length;

    setDraft(nextText);
    setCaret(nextCaret);
    setDismissedTriggerKey(null);
    setDatePickerOpen(false);
    void onCommitText?.(block.id, nextText);

    requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (el) {
        el.focus();
        el.setSelectionRange(nextCaret, nextCaret);
      }
    });
  };

  const insertDateTokenFromSlash = (token: string) => {
    if (!activeTrigger) return;
    const before = draft.slice(0, activeTrigger.start);
    const after = draft.slice(activeTrigger.end);
    const spacer = after.startsWith(' ') || after.length === 0 ? '' : ' ';
    const nextText = `${before}${token}${spacer}${after}`;
    const nextCaret = before.length + token.length + spacer.length;
    setDraft(nextText);
    setCaret(nextCaret);
    setDatePickerOpen(false);
    setDismissedTriggerKey(null);
    void onCommitText?.(block.id, nextText);
    requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (el) {
        el.focus();
        el.setSelectionRange(nextCaret, nextCaret);
      }
    });
  };

  const syncTextareaSelection = (el: HTMLTextAreaElement) => {
    const start = el.selectionStart ?? el.value.length;
    const end = el.selectionEnd ?? start;
    setCaret(start);
    setSelectionRange(start < end ? { start, end } : null);
  };

  const selectedText =
    isFocused && editable && selectionRange && selectionRange.end > selectionRange.start
      ? draft.slice(selectionRange.start, selectionRange.end)
      : '';

  const handleFormatSelection = (action: SelectionFormatAction) => {
    const el = textareaRef.current;
    const start = selectionRange?.start ?? el?.selectionStart ?? 0;
    const end = selectionRange?.end ?? el?.selectionEnd ?? start;
    if (end <= start) return;
    const { nextText, nextStart, nextEnd } = applySelectionFormat(draft, start, end, action);
    setDraft(nextText);
    setCaret(nextEnd);
    setSelectionRange({ start: nextStart, end: nextEnd });
    void onCommitText?.(block.id, nextText);
    requestAnimationFrame(() => {
      const inputEl = textareaRef.current;
      if (inputEl) {
        inputEl.focus();
        inputEl.setSelectionRange(nextStart, nextEnd);
      }
    });
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    const mod = event.ctrlKey || event.metaKey;
    const lower = event.key.toLowerCase();

    // Autocomplete navigation takes priority while popover is open
    if (activeTrigger && !datePickerOpen) {
      if (event.key === 'ArrowDown' && autocompleteOptions.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        setAcIndex((prev) => (prev + 1) % autocompleteOptions.length);
        return;
      }
      if (event.key === 'ArrowUp' && autocompleteOptions.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        setAcIndex(
          (prev) => (prev - 1 + autocompleteOptions.length) % autocompleteOptions.length,
        );
        return;
      }
      if ((event.key === 'Enter' || event.key === 'Tab') && autocompleteOptions.length > 0) {
        event.preventDefault();
        event.stopPropagation();
        const chosen = autocompleteOptions[acIndex] ?? autocompleteOptions[0];
        if (chosen) {
          applyAutocompleteOption(chosen);
        }
        return;
      }
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        setDismissedTriggerKey(triggerKey);
        return;
      }
    }

    // Optional Vim Mode (wired through real brulion-vim::Engine via vim.feed)
    if (vimModeEnabled && onVimFeed) {
      const vimKey = mapKeyboardEventToVimKey(event, vimMode);
      if (vimKey !== null) {
        event.preventDefault();
        event.stopPropagation();
        const offset = event.currentTarget.selectionStart ?? draft.length;
        const pos = offsetToVimPosition(draft, offset);
        void onVimFeed({
          text: draft,
          line: pos.line,
          column: pos.column,
          mode: vimMode,
          key: vimKey,
          ctrl: event.ctrlKey,
          alt: event.altKey,
          shift: event.shiftKey,
        }).then((res) => {
          if (!res) return;
          const nextText = res.text;
          const nextOffset = vimPositionToOffset(nextText, {
            line: res.line,
            column: res.column,
          });
          const changed = nextText !== draft;
          setDraft(nextText);
          setCaret(nextOffset);
          if (changed) {
            void onCommitText?.(block.id, nextText);
          }
          requestAnimationFrame(() => {
            const el = textareaRef.current;
            if (el) {
              el.focus();
              el.setSelectionRange(nextOffset, nextOffset);
            }
          });
        });
        return;
      }
    }

    // Undo / Redo
    if (mod && lower === 'z' && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      skipBlurCommitRef.current = true;
      void onUndo?.(block.id, draft);
      return;
    }
    if ((mod && lower === 'z' && event.shiftKey) || (mod && lower === 'y')) {
      event.preventDefault();
      event.stopPropagation();
      skipBlurCommitRef.current = true;
      void onRedo?.(block.id);
      return;
    }

    // Toggle task (Ctrl+Enter / Cmd+Enter)
    if (mod && event.key === 'Enter') {
      event.preventDefault();
      event.stopPropagation();
      void onToggleTask?.(block.id, draft);
      return;
    }

    // Toggle fold (Ctrl+. / Cmd+.)
    if (mod && event.key === '.') {
      event.preventDefault();
      event.stopPropagation();
      void onToggleFold?.(block.id, draft);
      return;
    }

    // Move block up / down (Alt+ArrowUp / Alt+ArrowDown)
    if (event.altKey && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
      event.preventDefault();
      event.stopPropagation();
      void onMoveBlock?.(block.id, event.key === 'ArrowUp' ? 'up' : 'down', draft);
      return;
    }

    // Indent / Outdent (Tab / Shift+Tab)
    if (event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
      if (event.shiftKey) {
        void onOutdentBlock?.(block.id, draft);
      } else {
        void onIndentBlock?.(block.id, draft);
      }
      return;
    }

    // Split block (Enter without Shift)
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      const offset = event.currentTarget.selectionStart ?? draft.length;
      skipBlurCommitRef.current = true;
      void onSplitBlock?.(block.id, offset, draft);
      return;
    }

    // Merge with previous block (Backspace at start of block)
    if (event.key === 'Backspace') {
      const start = event.currentTarget.selectionStart ?? 0;
      const end = event.currentTarget.selectionEnd ?? 0;
      if (start === 0 && end === 0) {
        event.preventDefault();
        event.stopPropagation();
        skipBlurCommitRef.current = true;
        void onMergePrevious?.(block.id, draft);
        return;
      }
    }

    // Vertical focus navigation between adjacent visible blocks
    if (event.key === 'ArrowUp' && !event.altKey && !mod) {
      const pos = event.currentTarget.selectionStart ?? 0;
      const beforeCursor = draft.slice(0, pos);
      if (!beforeCursor.includes('\n')) {
        event.preventDefault();
        skipBlurCommitRef.current = true;
        void onNavigateVertical?.(block.id, 'up', draft);
        return;
      }
    }

    if (event.key === 'ArrowDown' && !event.altKey && !mod) {
      const pos = event.currentTarget.selectionEnd ?? draft.length;
      const afterCursor = draft.slice(pos);
      if (!afterCursor.includes('\n')) {
        event.preventDefault();
        skipBlurCommitRef.current = true;
        void onNavigateVertical?.(block.id, 'down', draft);
        return;
      }
    }

    if (event.key === 'Escape') {
      event.preventDefault();
      event.currentTarget.blur();
    }
  };

  const handleBlur = (event: FocusEvent<HTMLTextAreaElement>) => {
    const nextFocused = event.relatedTarget as Node | null;
    if (nextFocused && editorWrapRef.current?.contains(nextFocused)) {
      return;
    }
    if (skipBlurCommitRef.current) {
      skipBlurCommitRef.current = false;
    } else if (draft !== block.text) {
      void onCommitText?.(block.id, draft);
    }
    onBlurBlock?.(block.id);
  };

  const effectiveIndent = displayIndent ?? block.indent;
  const headingMatch = /^(#{1,3})\s+(.+)$/.exec(block.text);
  const isSeparator = block.text.trim() === '---';
  const calloutMatch = /^>\s*\[!([A-Z]+)\]\s*(.*)$/.exec(block.text);
  const indentStyle = { '--indent': effectiveIndent } as CSSProperties;

  const primaryTick: MarginTick | undefined =
    block.ticks?.[0] ??
    (isFocused
      ? { kind: 'edit', label: t('marginEditing'), description: t('marginEditing') }
      : undefined);

  const isNumericLabel = (label: string) => /^[−\-+]?\d/.test(label);
  const lineCount = Math.max(1, draft.split('\n').length);

  return (
    <div
      className="block-row"
      data-block-id={block.id}
      data-indent={block.indent}
      data-focused={isFocused ? 'true' : 'false'}
    >
      <div className="margin-gutter">
        {primaryTick ? (
          <button
            type="button"
            className="margin-tick-btn"
            title={primaryTick.description}
            aria-label={primaryTick.description}
            onClick={() => onClickTick?.(primaryTick)}
          >
            <span
              className={`margin-label ${isNumericLabel(primaryTick.label) ? 'voice-meta' : ''}`.trim()}
            >
              {primaryTick.kind === 'edit' ? t('marginEditing') : primaryTick.label}
            </span>
            {primaryTick.kind === 'edit' ? (
              <span className="margin-dot-edit" aria-hidden="true" />
            ) : (
              <span className={`margin-tick margin-tick--${primaryTick.kind}`} aria-hidden="true" />
            )}
          </button>
        ) : null}
      </div>

      <div
        className={[
          'block-body',
          effectiveIndent > 0 ? 'block-body--indented' : '',
          isFocused ? 'block-body--editing' : '',
        ]
          .filter(Boolean)
          .join(' ')}
        style={indentStyle}
      >
        {block.hasChildren ? (
          <button
            type="button"
            className="block-fold-btn"
            aria-expanded={!block.collapsed}
            aria-label={block.collapsed ? t('expandBlock') : t('collapseBlock')}
            title={`${block.collapsed ? t('expandBlock') : t('collapseBlock')} (Ctrl+.)`}
            onClick={() => void onToggleFold?.(block.id, isFocused ? draft : undefined)}
          >
            {block.collapsed ? (
              <BrulionIcon name="chevron-right-bold" size={14} />
            ) : (
              <BrulionIcon name="chevron-down" size={15} />
            )}
          </button>
        ) : null}

        {block.isTask ? (
          <button
            type="button"
            className="task-check-btn"
            role="checkbox"
            aria-checked={Boolean(block.done)}
            aria-label={block.text}
            onClick={() => void onToggleTask?.(block.id, isFocused ? draft : undefined)}
          >
            <span className={`task-box ${block.done ? 'task-box--done' : ''}`.trim()}>
              {block.done ? <BrulionIcon name="check" size={12} strokeWidth={2.5} /> : null}
            </span>
          </button>
        ) : !headingMatch || isFocused ? (
          <button
            type="button"
            className="block-bullet-btn"
            aria-label={t('zoomIntoBlock')}
            title={t('zoomIntoBlock')}
            onClick={() => onZoomBlock?.(block.id)}
          >
            <span
              className={`block-bullet ${block.hasChildren ? 'block-bullet--station' : ''}`.trim()}
              aria-hidden="true"
            />
          </button>
        ) : null}

        <div
          className={[
            'block-content',
            block.done ? 'block-content--done' : '',
            editable && !isFocused ? 'block-content--clickable' : '',
          ]
            .filter(Boolean)
            .join(' ')}
          onClick={() => {
            if (editable && !isFocused) {
              onFocusBlock?.(block.id);
            }
          }}
        >
          {isFocused && editable ? (
            <div ref={editorWrapRef} className="block-editor-wrap">
              {selectedText.trim().length > 0 && !activeTrigger ? (
                <SelectionToolbar
                  selectedText={selectedText}
                  onFormat={handleFormatSelection}
                  onEncryptInline={onEncryptSelection}
                  onComment={onCommentSelection}
                  onAskAi={onAskAiSelection}
                />
              ) : null}
              <textarea
                ref={textareaRef}
                rows={lineCount}
                className="block-input"
                aria-label={t('editBlockAria')}
                data-block-input={block.id}
                placeholder={t('emptyBlockPlaceholder')}
                value={draft}
                onChange={(e) => {
                  const val = e.target.value;
                  setDraft(val);
                  syncTextareaSelection(e.target);
                }}
                onSelect={(e) => {
                  syncTextareaSelection(e.currentTarget);
                }}
                onMouseUp={(e) => {
                  syncTextareaSelection(e.currentTarget);
                }}
                onKeyUp={(e) => {
                  syncTextareaSelection(e.currentTarget);
                }}
                onKeyDown={handleKeyDown}
                onBlur={handleBlur}
              />
              {activeTrigger ? (
                activeTrigger.kind === 'slash' ? (
                  <SlashMenu
                    trigger={activeTrigger}
                    options={autocompleteOptions}
                    selectedIndex={acIndex}
                    datePickerOpen={datePickerOpen}
                    onHighlight={setAcIndex}
                    onSelect={applyAutocompleteOption}
                    onOpenDatePicker={() => setDatePickerOpen(true)}
                    onCloseDatePicker={() => {
                      setDatePickerOpen(false);
                      requestAnimationFrame(() => textareaRef.current?.focus());
                    }}
                    onInsertDateToken={insertDateTokenFromSlash}
                  />
                ) : (
                  <EditorAutocomplete
                    trigger={activeTrigger}
                    options={autocompleteOptions}
                    selectedIndex={acIndex}
                    onHighlight={setAcIndex}
                    onSelect={applyAutocompleteOption}
                  />
                )
              ) : null}
            </div>
          ) : headingMatch ? (
            <h3 className={`block-heading block-heading--h${headingMatch[1]!.length}`}>
              <InlineMarkdown
                text={headingMatch[2] ?? ''}
                onOpenLink={onOpenLink}
                onClickTag={onClickTag}
              />
            </h3>
          ) : isSeparator ? (
            <hr className="block-separator" />
          ) : calloutMatch ? (
            <div className="block-callout">
              <span className="block-callout__kind voice-meta">{calloutMatch[1]}</span>
              <span>
                <InlineMarkdown
                  text={calloutMatch[2] ?? ''}
                  onOpenLink={onOpenLink}
                  onClickTag={onClickTag}
                />
              </span>
            </div>
          ) : (
            <>
              <span>
                {block.text.length > 0 ? (
                  <InlineMarkdown
                    text={block.text}
                    onOpenLink={onOpenLink}
                    onClickTag={onClickTag}
                  />
                ) : (
                  <span className="block-empty-hint">{t('emptyBlockPlaceholder')}</span>
                )}
              </span>
              {block.reminder ? (
                <>
                  {' '}
                  <Chip kind="reminder">{block.reminder}</Chip>
                </>
              ) : null}
              {block.overdue && block.due ? (
                <>
                  {' '}
                  <Chip kind="overdue">{block.due}</Chip>
                </>
              ) : null}
              {block.collapsed && (block.hiddenCount ?? 0) > 0 ? (
                <>
                  {' '}
                  <Chip
                    kind="neutral"
                    onClick={() => void onToggleFold?.(block.id)}
                    title={t('expandBlock')}
                  >
                    {t('hiddenBlocks', { count: block.hiddenCount ?? 0 })}
                  </Chip>
                </>
              ) : null}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
