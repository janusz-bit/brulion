import { useEffect, useRef, useState } from 'react';
import { BrulionIcon } from '@/components';
import { useI18n } from '@/i18n/useI18n';

const MOBILE_MAX_WIDTH = 768;

type EditableField = HTMLTextAreaElement | HTMLInputElement;

function isNoteEditorElement(target: EventTarget | null): target is EditableField {
  if (!(target instanceof HTMLElement)) return false;
  if (target.hasAttribute('disabled') || target.hasAttribute('readonly')) return false;
  if (target.classList.contains('block-input')) return true;
  if (target.classList.contains('page-source-editor')) return true;
  return false;
}

function isAnyTextInputElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.hasAttribute('disabled') || target.hasAttribute('readonly')) return false;
  return (
    target.tagName === 'TEXTAREA' ||
    (target.tagName === 'INPUT' &&
      !['checkbox', 'radio', 'button', 'submit', 'range', 'color', 'file'].includes(
        (target as HTMLInputElement).type,
      ))
  );
}

function getIsMobileViewport(): boolean {
  if (typeof window === 'undefined') return false;
  return window.innerWidth < MOBILE_MAX_WIDTH;
}

function getVisualKeyboardOffset(): number {
  if (typeof window === 'undefined' || !window.visualViewport) return 0;
  const vv = window.visualViewport;
  const raw = window.innerHeight - vv.height - vv.offsetTop;
  return Number.isFinite(raw) && raw > 0 ? Math.round(raw) : 0;
}

function setNativeFieldValue(field: EditableField, nextValue: string): void {
  const proto =
    field instanceof HTMLTextAreaElement
      ? HTMLTextAreaElement.prototype
      : HTMLInputElement.prototype;
  const descriptor = Object.getOwnPropertyDescriptor(proto, 'value');
  if (descriptor?.set) {
    descriptor.set.call(field, nextValue);
  } else {
    field.value = nextValue;
  }
  field.dispatchEvent(new Event('input', { bubbles: true }));
}

function insertAtCaret(field: EditableField, snippet: string): void {
  const start = field.selectionStart ?? field.value.length;
  const end = field.selectionEnd ?? start;
  const nextValue = `${field.value.slice(0, start)}${snippet}${field.value.slice(end)}`;
  const nextCaret = start + snippet.length;
  setNativeFieldValue(field, nextValue);
  try {
    field.focus();
    field.setSelectionRange(nextCaret, nextCaret);
  } catch {
    // Ignore environments where selectionRange is unsupported.
  }
}

export function MobileKeyboardBar() {
  const { t } = useI18n();
  const [isMobile, setIsMobile] = useState<boolean>(getIsMobileViewport);
  const [visible, setVisible] = useState<boolean>(false);
  const [hidePillForInput, setHidePillForInput] = useState<boolean>(false);
  const [keyboardOffset, setKeyboardOffset] = useState<number>(getVisualKeyboardOffset);
  const [canScrollRight, setCanScrollRight] = useState<boolean>(false);

  const barRef = useRef<HTMLDivElement | null>(null);
  const toolsRef = useRef<HTMLDivElement | null>(null);
  const activeEditorRef = useRef<EditableField | null>(null);

  useEffect(() => {
    const evaluateActiveElement = (candidate: EventTarget | null) => {
      const mobile = getIsMobileViewport();
      setIsMobile(mobile);
      setKeyboardOffset(getVisualKeyboardOffset());
      if (!mobile) {
        setVisible(false);
        setHidePillForInput(false);
        return;
      }
      if (isNoteEditorElement(candidate)) {
        activeEditorRef.current = candidate;
        setVisible(true);
        setHidePillForInput(true);
      } else if (barRef.current?.contains(candidate as Node | null)) {
        // Keep visible while interacting with the toolbar itself
      } else {
        activeEditorRef.current = null;
        setVisible(false);
        // Also hide the bottom pill while typing in non-note textareas (e.g. Agents composer)
        setHidePillForInput(
          candidate instanceof HTMLTextAreaElement && isAnyTextInputElement(candidate),
        );
      }
    };

    const syncViewport = () => {
      evaluateActiveElement(document.activeElement);
    };

    const onFocusIn = (event: FocusEvent) => {
      evaluateActiveElement(event.target);
    };

    const onFocusOut = (event: FocusEvent) => {
      const related = event.relatedTarget as Node | null;
      if (related && barRef.current?.contains(related)) {
        return;
      }
      if (related && isNoteEditorElement(related)) {
        activeEditorRef.current = related;
        return;
      }
      const currentActive = document.activeElement;
      if (
        currentActive &&
        (barRef.current?.contains(currentActive) || isNoteEditorElement(currentActive))
      ) {
        return;
      }
      activeEditorRef.current = null;
      setVisible(false);
      setHidePillForInput(
        Boolean(
          currentActive instanceof HTMLTextAreaElement && isAnyTextInputElement(currentActive),
        ),
      );
    };

    syncViewport();
    window.addEventListener('resize', syncViewport);
    document.addEventListener('focusin', onFocusIn);
    document.addEventListener('focus', onFocusIn, true);
    document.addEventListener('focusout', onFocusOut);

    const vv = window.visualViewport;
    vv?.addEventListener('resize', syncViewport);
    vv?.addEventListener('scroll', syncViewport);

    return () => {
      window.removeEventListener('resize', syncViewport);
      document.removeEventListener('focusin', onFocusIn);
      document.removeEventListener('focus', onFocusIn, true);
      document.removeEventListener('focusout', onFocusOut);
      vv?.removeEventListener('resize', syncViewport);
      vv?.removeEventListener('scroll', syncViewport);
    };
  }, []);

  const isShown = isMobile && visible;
  const shouldHidePill = isMobile && (visible || hidePillForInput);

  // Enforce the "One Bar at the Bottom" rule: hide .mobile-pill-wrap while keyboard bar or composer is active.
  useEffect(() => {
    const root = document.documentElement;
    if (shouldHidePill) {
      root.classList.add('mobile-keyboard-open');
    } else {
      root.classList.remove('mobile-keyboard-open');
    }
    return () => {
      root.classList.remove('mobile-keyboard-open');
    };
  }, [shouldHidePill]);

  useEffect(() => {
    if (!isShown) return;
    const el = toolsRef.current;
    if (!el) return;
    const updateScrollIndicator = () => {
      setCanScrollRight(el.scrollLeft + el.clientWidth < el.scrollWidth - 4);
    };
    updateScrollIndicator();
    el.addEventListener('scroll', updateScrollIndicator, { passive: true });
    window.addEventListener('resize', updateScrollIndicator);
    return () => {
      el.removeEventListener('scroll', updateScrollIndicator);
      window.removeEventListener('resize', updateScrollIndicator);
    };
  }, [isShown]);

  if (!isShown) {
    return null;
  }

  const getActiveField = (): EditableField | null => {
    if (isNoteEditorElement(document.activeElement)) {
      activeEditorRef.current = document.activeElement;
      return document.activeElement;
    }
    return activeEditorRef.current;
  };

  const dispatchBlockKey = (init: KeyboardEventInit): boolean => {
    const field = getActiveField();
    if (!field || !field.hasAttribute('data-block-input')) return false;
    field.dispatchEvent(
      new KeyboardEvent('keydown', {
        bubbles: true,
        cancelable: true,
        ...init,
      }),
    );
    return true;
  };

  const handleToggleTask = () => {
    const field = getActiveField();
    if (!field) return;
    if (dispatchBlockKey({ key: 'Enter', ctrlKey: true })) return;
    insertAtCaret(field, '- [ ] ');
  };

  const handleInsertDate = () => {
    const field = getActiveField();
    if (!field) return;
    const now = new Date();
    const iso = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
    const start = field.selectionStart ?? field.value.length;
    const prevChar = start > 0 ? field.value[start - 1] : '';
    const prefix = prevChar && !/\s/.test(prevChar) ? ' ' : '';
    insertAtCaret(field, `${prefix}📅 ${iso} `);
  };

  const handleInsertReminder = () => {
    const field = getActiveField();
    if (!field) return;
    const start = field.selectionStart ?? field.value.length;
    const prevChar = start > 0 ? field.value[start - 1] : '';
    const prefix = prevChar && !/\s/.test(prevChar) ? ' ' : '';
    insertAtCaret(field, `${prefix}⏰ 09:00 `);
  };

  const handleInsertSnippet = (snippet: string) => {
    const field = getActiveField();
    if (!field) return;
    insertAtCaret(field, snippet);
  };

  const handleIndent = (outdent: boolean) => {
    const field = getActiveField();
    if (!field) return;
    if (dispatchBlockKey({ key: 'Tab', shiftKey: outdent })) return;
    if (!outdent) {
      insertAtCaret(field, '  ');
    } else {
      const start = field.selectionStart ?? field.value.length;
      const lineStart = field.value.lastIndexOf('\n', Math.max(0, start - 1)) + 1;
      const linePrefix = field.value.slice(lineStart, lineStart + 2);
      const removeLen = linePrefix === '  ' ? 2 : linePrefix.startsWith(' ') ? 1 : 0;
      if (removeLen > 0) {
        const nextVal =
          field.value.slice(0, lineStart) + field.value.slice(lineStart + removeLen);
        setNativeFieldValue(field, nextVal);
        const nextPos = Math.max(lineStart, start - removeLen);
        try {
          field.focus();
          field.setSelectionRange(nextPos, nextPos);
        } catch {
          // Ignore environments where selectionRange is unsupported.
        }
      }
    }
  };

  const handleMoveBlock = (direction: 'up' | 'down') => {
    dispatchBlockKey({
      key: direction === 'up' ? 'ArrowUp' : 'ArrowDown',
      altKey: true,
    });
  };

  const handleUndo = () => {
    dispatchBlockKey({ key: 'z', ctrlKey: true });
  };

  const handleRedo = () => {
    dispatchBlockKey({ key: 'z', ctrlKey: true, shiftKey: true });
  };

  const handleDone = () => {
    const field = getActiveField();
    field?.blur();
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
    activeEditorRef.current = null;
    setVisible(false);
    setHidePillForInput(false);
  };

  const scrollMoreRight = () => {
    const el = toolsRef.current;
    if (!el) return;
    el.scrollTo({ left: el.scrollWidth, behavior: 'smooth' });
  };

  const keepFocus = (event: React.MouseEvent<HTMLButtonElement>) => {
    event.preventDefault();
  };

  // Matches v0.38.3 MobileEditToolbar.qml: sleek monochrome icon strip docked above keyboard.
  return (
    <div
      ref={barRef}
      className="mobile-keyboard-bar"
      role="toolbar"
      aria-label={t('mobileKbToolbarAria')}
      data-testid="mobile-keyboard-bar"
      style={keyboardOffset > 0 ? { bottom: `${keyboardOffset}px` } : undefined}
    >
      <div className="mobile-keyboard-bar__scroll-wrap">
        <div ref={toolsRef} className="mobile-keyboard-bar__tools">
          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-outdent"
            aria-label={t('mobileKbOutdent')}
            title={t('mobileKbOutdent')}
            onMouseDown={keepFocus}
            onClick={() => handleIndent(true)}
          >
            <BrulionIcon name="list-indent-decrease" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-indent"
            aria-label={t('mobileKbIndent')}
            title={t('mobileKbIndent')}
            onMouseDown={keepFocus}
            onClick={() => handleIndent(false)}
          >
            <BrulionIcon name="list-indent-increase" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-move-up"
            aria-label={t('mobileKbMoveUp')}
            title={t('mobileKbMoveUp')}
            onMouseDown={keepFocus}
            onClick={() => handleMoveBlock('up')}
          >
            <BrulionIcon name="arrow-up" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-move-down"
            aria-label={t('mobileKbMoveDown')}
            title={t('mobileKbMoveDown')}
            onMouseDown={keepFocus}
            onClick={() => handleMoveBlock('down')}
          >
            <BrulionIcon name="arrow-down" size={18} />
          </button>

          <span className="mobile-keyboard-bar__sep" aria-hidden="true" />

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-task"
            aria-label={t('mobileKbTask')}
            title={t('mobileKbTask')}
            onMouseDown={keepFocus}
            onClick={handleToggleTask}
          >
            <BrulionIcon name="square-check-big" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-link"
            aria-label={t('mobileKbLink')}
            title={t('mobileKbLink')}
            onMouseDown={keepFocus}
            onClick={() => handleInsertSnippet('[[')}
          >
            <BrulionIcon name="link" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-tag"
            aria-label={t('mobileKbTag')}
            title={t('mobileKbTag')}
            onMouseDown={keepFocus}
            onClick={() => handleInsertSnippet('#')}
          >
            <BrulionIcon name="hash" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-slash"
            aria-label={t('mobileKbSlash')}
            title={t('mobileKbSlash')}
            onMouseDown={keepFocus}
            onClick={() => handleInsertSnippet('/')}
          >
            <BrulionIcon name="slash" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-date"
            aria-label={t('mobileKbDate')}
            title={t('mobileKbDate')}
            onMouseDown={keepFocus}
            onClick={handleInsertDate}
          >
            <BrulionIcon name="calendar" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn mobile-keyboard-bar__icon-btn--reminder"
            data-testid="mkb-reminder"
            aria-label={t('mobileKbReminder')}
            title={t('mobileKbReminder')}
            onMouseDown={keepFocus}
            onClick={handleInsertReminder}
          >
            <BrulionIcon name="alarm-clock" size={18} />
          </button>

          <span className="mobile-keyboard-bar__sep" aria-hidden="true" />

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-undo"
            aria-label={t('mobileKbUndo')}
            title={t('mobileKbUndo')}
            onMouseDown={keepFocus}
            onClick={handleUndo}
          >
            <BrulionIcon name="undo-2" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-redo"
            aria-label={t('mobileKbRedo')}
            title={t('mobileKbRedo')}
            onMouseDown={keepFocus}
            onClick={handleRedo}
          >
            <BrulionIcon name="redo-2" size={18} />
          </button>
        </div>

        {canScrollRight ? (
          <button
            type="button"
            className="mobile-keyboard-bar__edge-more"
            aria-label={t('mobileKbMoreTools')}
            onMouseDown={keepFocus}
            onClick={scrollMoreRight}
          >
            <BrulionIcon name="chevron-right" size={15} />
          </button>
        ) : null}
      </div>

      <span className="mobile-keyboard-bar__sep" aria-hidden="true" />

      <button
        type="button"
        className="mobile-keyboard-bar__icon-btn mobile-keyboard-bar__done"
        data-testid="mkb-done"
        aria-label={t('mobileKbHideKeyboard')}
        title={t('mobileKbDone')}
        onClick={handleDone}
      >
        <BrulionIcon name="keyboard-off" size={18} />
      </button>
    </div>
  );
}
