import { AlarmClock, CheckSquare, Hash, IndentDecrease, IndentIncrease, Link2 } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useI18n } from '@/i18n/useI18n';

const MOBILE_MAX_WIDTH = 768;

type EditableField = HTMLTextAreaElement | HTMLInputElement;

function isNoteEditorElement(target: EventTarget | null): target is EditableField {
  if (!(target instanceof HTMLElement)) return false;
  if (target.hasAttribute('disabled') || target.hasAttribute('readonly')) return false;
  if (target.classList.contains('block-input')) return true;
  return target.tagName === 'TEXTAREA';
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
  const [keyboardOffset, setKeyboardOffset] = useState<number>(getVisualKeyboardOffset);

  const barRef = useRef<HTMLDivElement | null>(null);
  const activeEditorRef = useRef<EditableField | null>(null);

  useEffect(() => {
    const syncViewport = () => {
      const mobile = getIsMobileViewport();
      setIsMobile(mobile);
      setKeyboardOffset(getVisualKeyboardOffset());
      if (!mobile) {
        setVisible(false);
      } else if (isNoteEditorElement(document.activeElement)) {
        activeEditorRef.current = document.activeElement;
        setVisible(true);
      }
    };

    const onFocusIn = (event: FocusEvent) => {
      const mobile = getIsMobileViewport();
      setIsMobile(mobile);
      if (!mobile) {
        setVisible(false);
        return;
      }
      if (isNoteEditorElement(event.target)) {
        activeEditorRef.current = event.target;
        setKeyboardOffset(getVisualKeyboardOffset());
        setVisible(true);
      } else if (!barRef.current?.contains(event.target as Node | null)) {
        activeEditorRef.current = null;
        setVisible(false);
      }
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
    };

    syncViewport();
    window.addEventListener('resize', syncViewport);
    document.addEventListener('focusin', onFocusIn);
    document.addEventListener('focusout', onFocusOut);

    const vv = window.visualViewport;
    vv?.addEventListener('resize', syncViewport);
    vv?.addEventListener('scroll', syncViewport);

    return () => {
      window.removeEventListener('resize', syncViewport);
      document.removeEventListener('focusin', onFocusIn);
      document.removeEventListener('focusout', onFocusOut);
      vv?.removeEventListener('resize', syncViewport);
      vv?.removeEventListener('scroll', syncViewport);
    };
  }, []);

  const isShown = isMobile && visible;

  // Enforce the "One Bar at the Bottom" rule: hide .mobile-pill-wrap while keyboard bar is open
  useEffect(() => {
    const root = document.documentElement;
    if (isShown) {
      root.classList.add('mobile-keyboard-open');
    } else {
      root.classList.remove('mobile-keyboard-open');
    }
    return () => {
      root.classList.remove('mobile-keyboard-open');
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

  const handleToggleTask = () => {
    const field = getActiveField();
    if (!field) return;
    if (field.hasAttribute('data-block-input')) {
      field.dispatchEvent(
        new KeyboardEvent('keydown', {
          key: 'Enter',
          ctrlKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
      return;
    }
    insertAtCaret(field, '- [ ] ');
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
    if (field.hasAttribute('data-block-input')) {
      field.dispatchEvent(
        new KeyboardEvent('keydown', {
          key: 'Tab',
          shiftKey: outdent,
          bubbles: true,
          cancelable: true,
        }),
      );
      return;
    }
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

  const handleDone = () => {
    const field = getActiveField();
    field?.blur();
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
    activeEditorRef.current = null;
    setVisible(false);
  };

  const keepFocus = (event: React.MouseEvent<HTMLButtonElement>) => {
    event.preventDefault();
  };

  return (
    <div
      ref={barRef}
      className="mobile-keyboard-bar"
      role="toolbar"
      aria-label={t('mobileKbToolbarAria')}
      data-testid="mobile-keyboard-bar"
      style={keyboardOffset > 0 ? { bottom: `${keyboardOffset}px` } : undefined}
    >
      <div className="mobile-keyboard-bar__tools">
        <button
          type="button"
          className="mobile-keyboard-bar__btn"
          data-testid="mkb-task"
          onMouseDown={keepFocus}
          onClick={handleToggleTask}
        >
          <CheckSquare size={14} aria-hidden="true" />
          <span>{t('mobileKbTask')}</span>
        </button>

        <button
          type="button"
          className="mobile-keyboard-bar__btn mobile-keyboard-bar__btn--reminder"
          data-testid="mkb-reminder"
          onMouseDown={keepFocus}
          onClick={handleInsertReminder}
        >
          <AlarmClock size={14} aria-hidden="true" />
          <span>{t('mobileKbReminder')}</span>
        </button>

        <button
          type="button"
          className="mobile-keyboard-bar__btn"
          data-testid="mkb-slash"
          onMouseDown={keepFocus}
          onClick={() => handleInsertSnippet('/')}
        >
          <span>{t('mobileKbSlash')}</span>
        </button>

        <button
          type="button"
          className="mobile-keyboard-bar__btn"
          data-testid="mkb-link"
          onMouseDown={keepFocus}
          onClick={() => handleInsertSnippet('[[')}
        >
          <Link2 size={14} aria-hidden="true" />
          <span>{t('mobileKbLink')}</span>
        </button>

        <button
          type="button"
          className="mobile-keyboard-bar__btn"
          data-testid="mkb-tag"
          onMouseDown={keepFocus}
          onClick={() => handleInsertSnippet('#')}
        >
          <Hash size={14} aria-hidden="true" />
          <span>{t('mobileKbTag')}</span>
        </button>

        <button
          type="button"
          className="mobile-keyboard-bar__btn"
          data-testid="mkb-indent"
          aria-label={t('mobileKbIndent')}
          onMouseDown={keepFocus}
          onClick={() => handleIndent(false)}
        >
          <IndentIncrease size={14} aria-hidden="true" />
          <span>{t('mobileKbIndent')}</span>
        </button>

        <button
          type="button"
          className="mobile-keyboard-bar__btn"
          data-testid="mkb-outdent"
          aria-label={t('mobileKbOutdent')}
          onMouseDown={keepFocus}
          onClick={() => handleIndent(true)}
        >
          <IndentDecrease size={14} aria-hidden="true" />
          <span>{t('mobileKbOutdent')}</span>
        </button>
      </div>

      <button
        type="button"
        className="mobile-keyboard-bar__done"
        data-testid="mkb-done"
        onClick={handleDone}
      >
        {t('mobileKbDone')}
      </button>
    </div>
  );
}
