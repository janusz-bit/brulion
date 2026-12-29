import {
  Highlighter,
  Image as ImageIcon,
  List,
  ListChecks,
  Mic,
  PenTool,
  Sparkles,
  Square,
  Table2,
} from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { BrulionIcon } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import {
  insertionSnippet,
  requestMobileBlockTarget,
  type MobileBlockTarget,
} from './mobileBlockTarget';
import { cycleSourceLine } from './mobileListStyle';
import { editedBlockContext, ShellContributionItems } from './ShellContributionItems';
import { readCurrentViewport } from './useViewport';

const MOBILE_MAX_WIDTH = 768;

type EditableField = HTMLTextAreaElement | HTMLInputElement;

export interface AndroidInsetsState {
  safeTop: number;
  safeBottom: number;
  safeLeft?: number;
  safeRight?: number;
  imeBottom: number;
  imeVisible: boolean;
  imeAnimating: boolean;
  fontScale?: number;
  windowWidth?: number;
  windowHeight?: number;
}

declare global {
  interface Window {
    __BRULION_ANDROID_INSETS__?: AndroidInsetsState;
  }
}

function readAndroidInsets(): AndroidInsetsState | null {
  if (typeof window === 'undefined') return null;
  const raw = window.__BRULION_ANDROID_INSETS__;
  if (!raw || typeof raw !== 'object') return null;
  return {
    safeTop: Number.isFinite(raw.safeTop) ? Math.max(0, Math.round(raw.safeTop)) : 0,
    safeBottom: Number.isFinite(raw.safeBottom) ? Math.max(0, Math.round(raw.safeBottom)) : 0,
    safeLeft:
      typeof raw.safeLeft === 'number' && Number.isFinite(raw.safeLeft)
        ? Math.max(0, Math.round(raw.safeLeft))
        : 0,
    safeRight:
      typeof raw.safeRight === 'number' && Number.isFinite(raw.safeRight)
        ? Math.max(0, Math.round(raw.safeRight))
        : 0,
    imeBottom: Number.isFinite(raw.imeBottom) ? Math.max(0, Math.round(raw.imeBottom)) : 0,
    imeVisible: Boolean(raw.imeVisible),
    imeAnimating: Boolean(raw.imeAnimating),
    fontScale:
      typeof raw.fontScale === 'number' && Number.isFinite(raw.fontScale) ? raw.fontScale : 1,
    windowWidth:
      typeof raw.windowWidth === 'number' && Number.isFinite(raw.windowWidth)
        ? Math.max(0, Math.round(raw.windowWidth))
        : 0,
    windowHeight:
      typeof raw.windowHeight === 'number' && Number.isFinite(raw.windowHeight)
        ? Math.max(0, Math.round(raw.windowHeight))
        : 0,
  };
}

function isNoteEditorElement(target: EventTarget | null): target is EditableField {
  if (!(target instanceof HTMLElement)) return false;
  if (target.hasAttribute('disabled') || target.hasAttribute('readonly')) return false;
  if (target.classList.contains('block-input')) return true;
  if (target.classList.contains('page-source-editor')) return true;
  if (target.classList.contains('itb__cell-input') || target.classList.contains('itb__formula-input')) {
    return true;
  }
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
  const viewport = readCurrentViewport();
  return viewport.usesPill || window.innerWidth < MOBILE_MAX_WIDTH;
}

function getVisualKeyboardOffset(): number {
  if (typeof window === 'undefined' || !window.visualViewport) return 0;
  const vv = window.visualViewport;
  const raw = window.innerHeight - vv.height - vv.offsetTop;
  return Number.isFinite(raw) && raw > 0 ? Math.round(raw) : 0;
}

function assignNativeFieldValue(field: EditableField, nextValue: string): void {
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
}

function setNativeFieldValue(field: EditableField, nextValue: string): void {
  assignNativeFieldValue(field, nextValue);
  field.dispatchEvent(new Event('input', { bubbles: true }));
}

function insertAtCaret(field: EditableField, snippet: string): void {
  const start = field.selectionStart ?? field.value.length;
  const end = field.selectionEnd ?? start;
  const nextValue = `${field.value.slice(0, start)}${snippet}${field.value.slice(end)}`;
  const nextCaret = start + snippet.length;
  assignNativeFieldValue(field, nextValue);
  try {
    field.focus();
    field.setSelectionRange(nextCaret, nextCaret);
  } catch {
    // Ignore environments where selectionRange is unsupported.
  }
  field.dispatchEvent(new Event('input', { bubbles: true }));
  try {
    field.setSelectionRange(nextCaret, nextCaret);
  } catch {
    // Ignore environments where selectionRange is unsupported.
  }
}

/**
 * A single space when the caret follows a non-whitespace character, else nothing. A `/` or `#`
 * only opens the editor's menus at the start of a line or after whitespace
 * (`detectAutocompleteTrigger`), so a tap right after a word or a `)` needs the space first.
 */
function spaceBeforeCaret(field: EditableField): string {
  const start = field.selectionStart ?? field.value.length;
  const prevChar = start > 0 ? field.value[start - 1] : '';
  return prevChar && !/\s/.test(prevChar) ? ' ' : '';
}

/** Inserts a menu trigger (`/`, `#`) the editor's autocomplete will recognise. */
function insertTrigger(field: EditableField, trigger: '/' | '#'): void {
  insertAtCaret(field, `${spaceBeforeCaret(field)}${trigger}`);
}

/** The next 09:00 on the wall clock, as a reminder writes it: today's while it is still ahead. */
function nextReminderStamp(now: Date): string {
  const daysAhead = now.getHours() < 9 ? 0 : 1;
  const day = new Date(now.getFullYear(), now.getMonth(), now.getDate() + daysAhead);
  return `${isoDay(day)} 09:00`;
}

function isoDay(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
}

/** The picked file's content in base64, and a name that says it is a picture. */
async function readPicture(file: File): Promise<{ filename: string; base64Data: string }> {
  const url = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error(`Cannot read ${file.name}`));
    reader.readAsDataURL(file);
  });
  let filename = file.name.replace(/[/\\]/g, '_') || 'image';
  // Android's content pickers may name a picture without its extension.
  const subtype = /^image\/([a-z0-9]+)/.exec(file.type)?.[1];
  if (subtype && !/\.[a-z0-9]{2,5}$/i.test(filename)) {
    filename += `.${subtype === 'jpeg' ? 'jpg' : subtype}`;
  }
  return { filename, base64Data: url.slice(url.indexOf(',') + 1) };
}

/** Where the picture being picked goes: the field and caret at the time of the tap. */
interface PictureTarget {
  field: EditableField;
  block: MobileBlockTarget | null;
  release: () => void;
  draft: string;
  start: number;
  vaultPath: string | null;
}

/** How long the bar waits for the focus to come back to a block that was drawn anew. */
const FOCUS_RETURN_MS = 100;

export function MobileKeyboardBar() {
  const { t } = useI18n();
  const activePage = useAppStore((s) => s.activePage);
  const extensions = useAppStore((s) => s.extensions);
  const openWritingDialog = useAppStore((s) => s.openWritingDialog);
  const openDrawingBoard = useAppStore((s) => s.openDrawingBoard);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const pushToast = useAppStore((s) => s.pushToast);
  const dictationOpen = useAppStore((s) => s.dictationOpen);
  const startDictation = useAppStore((s) => s.startDictation);
  const stopDictation = useAppStore((s) => s.stopDictation);
  const [isMobile, setIsMobile] = useState<boolean>(getIsMobileViewport);
  const [editorFocused, setEditorFocused] = useState<boolean>(false);
  const [inTableCell, setInTableCell] = useState<boolean>(false);
  const [bulletActive, setBulletActive] = useState<boolean>(false);
  const [selectActive, setSelectActive] = useState<boolean>(false);
  // No microphone permission on Android (docs/PRIVACY.md): the keyboard's own dictation stays.
  const canDictate = useAppStore((s) => s.platform !== 'android');
  const voiceRecording = dictationOpen;
  const [otherTextareaFocused, setOtherTextareaFocused] = useState<boolean>(false);
  const [focusedFieldSeq, setFocusedFieldSeq] = useState<number>(0);
  const [nativeInsets, setNativeInsets] = useState<AndroidInsetsState | null>(readAndroidInsets);
  const [visualKeyboardOffset, setVisualKeyboardOffset] = useState<number>(getVisualKeyboardOffset);
  const [canScrollRight, setCanScrollRight] = useState<boolean>(false);

  const barRef = useRef<HTMLDivElement | null>(null);
  const toolsRef = useRef<HTMLDivElement | null>(null);
  const activeEditorRef = useRef<EditableField | null>(null);
  // The field the bar and the pill's hiding stand for, while one does.
  const editedFieldRef = useRef<HTMLElement | null>(null);
  const nextCellLongPressRef = useRef<number | null>(null);
  const nextCellLongPressFiredRef = useRef<boolean>(false);
  const imageInputRef = useRef<HTMLInputElement | null>(null);
  const pictureTargetRef = useRef<PictureTarget | null>(null);

  useEffect(() => {
    // "Select blocks" is the outliner's own state: the button shows that of the edited one.
    const readSelectMode = () => {
      setSelectActive(
        Boolean(activeEditorRef.current?.closest('.block-outliner--selection-mode')),
      );
    };

    let focusCheck = 0;
    let focusReturn = 0;
    /** The bar follows `field` now: what was planned for the one before it is void. */
    const follow = (field: HTMLElement | null) => {
      editedFieldRef.current = field;
      window.cancelAnimationFrame(focusCheck);
      window.clearTimeout(focusReturn);
      focusCheck = 0;
      focusReturn = 0;
    };
    const evaluateActiveElement = (candidate: EventTarget | null) => {
      const mobile = getIsMobileViewport();
      setIsMobile(mobile);
      setVisualKeyboardOffset(getVisualKeyboardOffset());
      if (!mobile) {
        follow(null);
        setEditorFocused(false);
        setOtherTextareaFocused(false);
        return;
      }
      if (isNoteEditorElement(candidate)) {
        activeEditorRef.current = candidate;
        follow(candidate);
        readSelectMode();
        setEditorFocused(true);
        const val = candidate.value ?? '';
        const isTable =
          candidate.classList.contains('itb__cell-input') ||
          candidate.classList.contains('itb__formula-input') ||
          /^\s*\|.*\|/.test(val);
        setInTableCell(isTable);
        setOtherTextareaFocused(false);
      } else if (barRef.current?.contains(candidate as Node | null)) {
        // Keep visible while interacting with the toolbar itself
      } else {
        activeEditorRef.current = null;
        setEditorFocused(false);
        // Also hide the bottom pill while typing in non-note textareas (e.g. Agents composer)
        const textarea =
          candidate instanceof HTMLTextAreaElement && isAnyTextInputElement(candidate);
        follow(textarea ? candidate : null);
        setOtherTextareaFocused(textarea);
      }
    };

    const syncViewport = () => {
      evaluateActiveElement(document.activeElement);
    };

    const onNativeInsets = (event: Event) => {
      const detail = (event as CustomEvent<AndroidInsetsState | undefined>).detail;
      if (detail && typeof detail === 'object') {
        setNativeInsets({
          safeTop: Number.isFinite(detail.safeTop) ? Math.max(0, Math.round(detail.safeTop)) : 0,
          safeBottom: Number.isFinite(detail.safeBottom)
            ? Math.max(0, Math.round(detail.safeBottom))
            : 0,
          imeBottom: Number.isFinite(detail.imeBottom)
            ? Math.max(0, Math.round(detail.imeBottom))
            : 0,
          imeVisible: Boolean(detail.imeVisible),
          imeAnimating: Boolean(detail.imeAnimating),
          windowWidth:
            typeof detail.windowWidth === 'number' && Number.isFinite(detail.windowWidth)
              ? Math.max(0, Math.round(detail.windowWidth))
              : 0,
          windowHeight:
            typeof detail.windowHeight === 'number' && Number.isFinite(detail.windowHeight)
              ? Math.max(0, Math.round(detail.windowHeight))
              : 0,
        });
      } else {
        setNativeInsets(readAndroidInsets());
      }
      evaluateActiveElement(document.activeElement);
    };

    const onFocusIn = (event: FocusEvent) => {
      evaluateActiveElement(event.target);
      if (isAnyTextInputElement(event.target)) {
        setFocusedFieldSeq((seq) => seq + 1);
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
      evaluateActiveElement(currentActive);
    };

    // A field that leaves the page (undo, another view, a note rewritten from outside) sends no
    // `focusout` in every engine: each change of the tree is held against the focus itself.
    const lostField = () => {
      const field = editedFieldRef.current;
      if (!field) return false;
      const active = document.activeElement;
      return !(field.isConnected && (active === field || barRef.current?.contains(active)));
    };
    const followFocus = new MutationObserver(() => {
      if (!editedFieldRef.current || focusCheck || focusReturn) return;
      focusCheck = window.requestAnimationFrame(() => {
        focusCheck = 0;
        if (!lostField()) return;
        // A block drawn anew under another id takes the focus back some frames later: the bar
        // stays for it, and is not drawn anew under the finger.
        focusReturn = window.setTimeout(() => {
          focusReturn = 0;
          if (!lostField()) return;
          const active = document.activeElement;
          evaluateActiveElement(barRef.current?.contains(active) ? null : active);
        }, FOCUS_RETURN_MS);
      });
    });

    setNativeInsets(readAndroidInsets());
    syncViewport();
    window.addEventListener('resize', syncViewport);
    window.addEventListener('brulion:insets', onNativeInsets);
    document.addEventListener('focusin', onFocusIn);
    document.addEventListener('focus', onFocusIn, true);
    document.addEventListener('focusout', onFocusOut);
    window.addEventListener('brulion:mobile-select-changed', readSelectMode);
    followFocus.observe(document.body, { childList: true, subtree: true });

    const vv = window.visualViewport;
    vv?.addEventListener('resize', syncViewport);
    vv?.addEventListener('scroll', syncViewport);

    return () => {
      window.removeEventListener('resize', syncViewport);
      window.removeEventListener('brulion:insets', onNativeInsets);
      document.removeEventListener('focusin', onFocusIn);
      document.removeEventListener('focus', onFocusIn, true);
      document.removeEventListener('focusout', onFocusOut);
      window.removeEventListener('brulion:mobile-select-changed', readSelectMode);
      followFocus.disconnect();
      window.cancelAnimationFrame(focusCheck);
      window.clearTimeout(focusReturn);
      vv?.removeEventListener('resize', syncViewport);
      vv?.removeEventListener('scroll', syncViewport);
    };
  }, []);

  const hasNativeIme = nativeInsets !== null;
  const nativeImeActive = Boolean(
    nativeInsets && (nativeInsets.imeVisible || nativeInsets.imeBottom > 0),
  );

  // On native Android, dock the editing toolbar strictly to the soft keyboard lifecycle so it
  // rides above the keyboard when open and leaves with it when Back / keyboard-hide closes it.
  // On mobile web browsers (no native inset observer), show on note editor focus with visualViewport lift.
  const isShown = isMobile && editorFocused && (!hasNativeIme || nativeImeActive);
  const shouldHidePill =
    isMobile && (hasNativeIme ? nativeImeActive : editorFocused || otherTextareaFocused);
  const effectiveKeyboardOffset = hasNativeIme ? nativeInsets.imeBottom : visualKeyboardOffset;
  const isLifted = effectiveKeyboardOffset > 0 || Boolean(nativeInsets?.imeVisible);

  // On mobile web browsers (without native Android inset injection), mirror visualViewport
  // keyboard height into `--brulion-ime-bottom` so the app shell shrinks cleanly above the keyboard.
  useEffect(() => {
    if (hasNativeIme) return;
    const root = document.documentElement;
    if (isMobile && visualKeyboardOffset > 0) {
      root.style.setProperty('--brulion-ime-bottom', `${visualKeyboardOffset}px`);
    } else {
      root.style.removeProperty('--brulion-ime-bottom');
    }
    return () => {
      if (!readAndroidInsets()) {
        root.style.removeProperty('--brulion-ime-bottom');
      }
    };
  }, [hasNativeIme, isMobile, visualKeyboardOffset]);

  // Enforce the "One Bar at the Bottom" rule: hide .mobile-pill-wrap while keyboard or composer is active.
  useAndroidBackHandler(isMobile && editorFocused, BACK_PRIORITY.EDITOR_FOCUS, () => {
    const field = isNoteEditorElement(document.activeElement)
      ? document.activeElement
      : activeEditorRef.current;
    field?.blur();
    activeEditorRef.current = null;
    setEditorFocused(false);
  });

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

  // Keep any focused editable field (note blocks AND form inputs like Settings -> Sync)
  // visible above the soft keyboard once the keyboard settles or focus moves between inputs.
  useEffect(() => {
    if (!isMobile || !isLifted || nativeInsets?.imeAnimating) return;
    const rafId = window.requestAnimationFrame(() => {
      const active = document.activeElement;
      const field = isNoteEditorElement(active)
        ? active
        : isAnyTextInputElement(active)
          ? (active as HTMLElement)
          : activeEditorRef.current;
      if (!field) return;

      // Guard against document-level visualViewport panning under resizes-visual so the mobile
      // app bar stays pinned below the status bar and inner scroll containers handle scrolling.
      if (typeof window.scrollY === 'number' && window.scrollY !== 0) {
        try {
          window.scrollTo(0, 0);
        } catch {
          // Ignore environments without window.scrollTo support.
        }
      }

      const fieldRect = field.getBoundingClientRect();
      const bar = barRef.current;
      const barRect = bar?.getBoundingClientRect();
      const viewportHeight = window.visualViewport?.height ?? window.innerHeight;
      const visibleBottom =
        barRect && barRect.top > 0
          ? barRect.top - 12
          : Math.max(0, viewportHeight - effectiveKeyboardOffset - 16);
      const appbar = document.querySelector<HTMLElement>('.mobile-appbar');
      const appbarBottom = appbar ? appbar.getBoundingClientRect().bottom : 0;
      const visibleTop = Math.max(12, appbarBottom + 12);

      if (
        (visibleBottom > visibleTop && fieldRect.bottom > visibleBottom) ||
        fieldRect.top < visibleTop
      ) {
        try {
          field.scrollIntoView({
            block: isNoteEditorElement(field) ? 'nearest' : 'center',
            behavior: 'smooth',
          });
        } catch {
          // Ignore environments without smooth scrollIntoView support.
        }
      }
    });
    return () => window.cancelAnimationFrame(rafId);
  }, [
    isMobile,
    isShown,
    isLifted,
    focusedFieldSeq,
    nativeInsets?.imeAnimating,
    effectiveKeyboardOffset,
  ]);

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

  /** Ends the wait for a picture: the editor may close again. */
  const finishPicking = (target: PictureTarget) => {
    target.release();
    if (target.field.isConnected && document.activeElement !== target.field) {
      target.field.focus();
    }
  };

  const cancelPicking = () => {
    const target = pictureTargetRef.current;
    pictureTargetRef.current = null;
    if (target) finishPicking(target);
  };
  const cancelPickingRef = useRef(cancelPicking);
  cancelPickingRef.current = cancelPicking;

  useEffect(() => {
    // The file input's `cancel` event: React only listens for a dialog's.
    const input = imageInputRef.current;
    const onCancel = () => cancelPickingRef.current();
    input?.addEventListener('cancel', onCancel);
    return () => input?.removeEventListener('cancel', onCancel);
  }, []);

  const insertPicture = async (file: File, target: PictureTarget) => {
    const { client, vaultPath, runEditorCommand, activePage: page } = useAppStore.getState();
    // Never into another notebook than the one the tap was made in.
    if (!client || vaultPath !== target.vaultPath) return;
    const saved = await client.call('page.saveAttachment', await readPicture(file));
    const { field, start, draft, block } = target;
    if (field.isConnected) {
      const at = field.value === draft ? start : (field.selectionStart ?? field.value.length);
      field.focus();
      field.setSelectionRange(at, at);
      insertAtCaret(field, insertionSnippet(field.value, at, saved.embedMarkdown));
    } else if (block) {
      await block.insertDetached(saved.embedMarkdown, start, draft);
    } else if (page) {
      await runEditorCommand(page.id, { type: 'appendBlock', text: saved.embedMarkdown });
    }
  };

  const handlePictureChosen = (event: React.ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    const target = pictureTargetRef.current;
    pictureTargetRef.current = null;
    event.target.value = '';
    if (!target) return;
    if (!file) {
      finishPicking(target);
      return;
    }
    void insertPicture(file, target)
      .catch((err: unknown) => {
        pushToast({
          id: `mobile-image-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      })
      .finally(() => finishPicking(target));
  };

  // Outside the bar: the keyboard, and with it the bar, goes away while the picker is open.
  const imageInput = (
    <input
      ref={imageInputRef}
      type="file"
      accept="image/*"
      hidden
      data-testid="mkb-image-input"
      onChange={handlePictureChosen}
    />
  );

  const getActiveField = (): EditableField | null => {
    if (isNoteEditorElement(document.activeElement)) {
      activeEditorRef.current = document.activeElement;
      return document.activeElement;
    }
    // A field that has left the page takes nothing any more, also while the bar still waits for
    // the focus to come back.
    return activeEditorRef.current?.isConnected ? activeEditorRef.current : null;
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
    const iso = isoDay(new Date());
    insertAtCaret(field, `${spaceBeforeCaret(field)}📅 ${iso} `);
  };

  const handleInsertReminder = () => {
    const field = getActiveField();
    if (!field) return;
    insertAtCaret(field, `${spaceBeforeCaret(field)}⏰ ${nextReminderStamp(new Date())} `);
  };

  const handleInsertTrigger = (trigger: '/' | '#') => {
    const field = getActiveField();
    if (!field) return;
    insertTrigger(field, trigger);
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

  const handleToggleHighlight = () => {
    const field = getActiveField();
    if (!field) return;
    const start = field.selectionStart ?? field.value.length;
    const end = field.selectionEnd ?? start;
    const selected = field.value.slice(start, end);
    if (selected.startsWith('==') && selected.endsWith('==') && selected.length >= 4) {
      const unwrapped = selected.slice(2, -2);
      const next = field.value.slice(0, start) + unwrapped + field.value.slice(end);
      setNativeFieldValue(field, next);
      try {
        field.setSelectionRange(start, start + unwrapped.length);
      } catch {
        // Ignore selection limits.
      }
      return;
    }
    const wrapped = selected.length > 0 ? `==${selected}==` : '====';
    const next = field.value.slice(0, start) + wrapped + field.value.slice(end);
    setNativeFieldValue(field, next);
    const caretPos = selected.length > 0 ? start + wrapped.length : start + 2;
    try {
      field.focus();
      field.setSelectionRange(caretPos, caretPos);
    } catch {
      // Ignore selection limits.
    }
  };

  const handleToggleBullet = () => {
    const field = getActiveField();
    if (!field) return;
    if (field.classList.contains('page-source-editor')) {
      // Raw Markdown: the line the caret is on.
      const caret = field.selectionStart ?? field.value.length;
      const from = field.value.lastIndexOf('\n', caret - 1) + 1;
      const newline = field.value.indexOf('\n', from);
      const to = newline < 0 ? field.value.length : newline;
      const line = field.value.slice(from, to);
      const next = cycleSourceLine(line);
      setNativeFieldValue(field, field.value.slice(0, from) + next + field.value.slice(to));
      const nextCaret = from + Math.max(0, caret - from + next.length - line.length);
      field.setSelectionRange(nextCaret, nextCaret);
      setBulletActive(/^\s*(?:[-*+]|\d+[.)])\s/.test(next));
      return;
    }
    void requestMobileBlockTarget(field)
      ?.cycleList(field.value)
      .then(setBulletActive)
      .catch((err: unknown) => {
        pushToast({
          id: `mobile-list-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      });
  };

  const handleToggleSelectMode = () => {
    window.dispatchEvent(
      new CustomEvent('brulion:set-mobile-select', { detail: { on: !selectActive } }),
    );
  };

  const handleInsertImage = () => {
    const field = getActiveField();
    const input = imageInputRef.current;
    if (!field || !input) return;
    cancelPicking();
    const block = requestMobileBlockTarget(field);
    pictureTargetRef.current = {
      field,
      block,
      release: block?.hold(field.value) ?? (() => {}),
      draft: field.value,
      start: field.selectionStart ?? field.value.length,
      vaultPath: useAppStore.getState().vaultPath,
    };
    input.click();
  };

  const handleInsertDrawing = () => {
    openDrawingBoard({ insertIntoPageId: activePage?.id });
  };

  const handleToggleVoice = () => {
    if (dictationOpen) {
      stopDictation();
    } else {
      startDictation('editor');
    }
  };

  const handleOpenAi = () => {
    const field = getActiveField();
    if (!field) return;
    const start = field.selectionStart ?? 0;
    const end = field.selectionEnd ?? 0;
    const selected = end > start ? field.value.slice(start, end) : field.value;
    openWritingDialog({
      pageId: activePage?.id,
      sourceText: selected,
      scope: end > start ? 'selection' : 'block',
      pageContext: activePage?.title,
      onApplyReplace: (next) => {
        if (end > start) {
          setNativeFieldValue(field, field.value.slice(0, start) + next + field.value.slice(end));
        } else {
          setNativeFieldValue(field, next);
        }
      },
      onApplyInsertBelow: (next) => {
        setNativeFieldValue(field, `${field.value}\n${next}`);
      },
    });
  };

  const handleNextCell = (reverse = false) => {
    window.dispatchEvent(new CustomEvent('brulion:table-next-cell', { detail: { reverse } }));
    const field = getActiveField();
    if (field && !field.classList.contains('itb__cell-input')) {
      insertAtCaret(field, ' | ');
    }
  };

  const extensionButtons = extensions
    .filter((ext) => ext.enabled && ext.commands.length > 0)
    .slice(0, 6);

  const handleDone = () => {
    const field = getActiveField();
    field?.blur();
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
    activeEditorRef.current = null;
    setEditorFocused(false);
    setOtherTextareaFocused(false);
  };

  const scrollMoreRight = () => {
    const el = toolsRef.current;
    if (!el) return;
    el.scrollTo({ left: el.scrollWidth, behavior: 'smooth' });
  };

  const keepFocus = (event: React.MouseEvent<HTMLButtonElement>) => {
    event.preventDefault();
  };

  // Matches v0.38.3 MobileEditToolbar.qml: sleek monochrome icon strip docked flush above keyboard.
  const bar = !isShown ? null : (
    <div
      ref={barRef}
      className="mobile-keyboard-bar"
      role="toolbar"
      aria-label={t('mobileKbToolbarAria')}
      data-testid="mobile-keyboard-bar"
      data-keyboard-lifted={isLifted ? 'true' : 'false'}
      style={
        !hasNativeIme && visualKeyboardOffset > 0
          ? { bottom: `${visualKeyboardOffset}px` }
          : undefined
      }
    >
      <div className="mobile-keyboard-bar__scroll-wrap">
        <div ref={toolsRef} className="mobile-keyboard-bar__tools">
          {inTableCell ? (
            <>
              <button
                type="button"
                className="mobile-keyboard-bar__icon-btn mobile-keyboard-bar__next-cell"
                data-testid="mkb-next-cell"
                aria-label={t('mobileKbNextCell')}
                title={t('mobileKbNextCell')}
                onMouseDown={keepFocus}
                onPointerDown={() => {
                  nextCellLongPressFiredRef.current = false;
                  if (nextCellLongPressRef.current !== null) {
                    window.clearTimeout(nextCellLongPressRef.current);
                  }
                  nextCellLongPressRef.current = window.setTimeout(() => {
                    nextCellLongPressRef.current = null;
                    nextCellLongPressFiredRef.current = true;
                    handleNextCell(true);
                  }, 450);
                }}
                onPointerUp={() => {
                  if (nextCellLongPressRef.current !== null) {
                    window.clearTimeout(nextCellLongPressRef.current);
                    nextCellLongPressRef.current = null;
                  }
                }}
                onPointerCancel={() => {
                  if (nextCellLongPressRef.current !== null) {
                    window.clearTimeout(nextCellLongPressRef.current);
                    nextCellLongPressRef.current = null;
                  }
                  nextCellLongPressFiredRef.current = false;
                }}
                onClick={() => {
                  if (nextCellLongPressFiredRef.current) {
                    nextCellLongPressFiredRef.current = false;
                    return;
                  }
                  handleNextCell(false);
                }}
              >
                <Table2 size={15} aria-hidden="true" />
                <span>{t('mobileKbNextCell')}</span>
              </button>
              <span className="mobile-keyboard-bar__sep" aria-hidden="true" />
            </>
          ) : null}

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

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-bullet"
            aria-label={t('mobileKbBullet')}
            aria-pressed={bulletActive}
            title={t('mobileKbBullet')}
            onMouseDown={keepFocus}
            onClick={handleToggleBullet}
          >
            <List size={18} aria-hidden="true" />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-select"
            aria-label={selectActive ? t('mobileKbSelectDone') : t('mobileKbSelect')}
            aria-pressed={selectActive}
            title={selectActive ? t('mobileKbSelectDone') : t('mobileKbSelect')}
            onMouseDown={keepFocus}
            onClick={handleToggleSelectMode}
          >
            <ListChecks size={18} aria-hidden="true" />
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
            onClick={() => handleInsertTrigger('#')}
          >
            <BrulionIcon name="hash" size={18} />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-highlight"
            aria-label={t('mobileKbHighlight')}
            title={t('mobileKbHighlight')}
            onMouseDown={keepFocus}
            onClick={handleToggleHighlight}
          >
            <Highlighter size={18} aria-hidden="true" />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-slash"
            aria-label={t('mobileKbSlash')}
            title={t('mobileKbSlash')}
            onMouseDown={keepFocus}
            onClick={() => handleInsertTrigger('/')}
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
            data-testid="mkb-image"
            aria-label={t('mobileKbImage')}
            title={t('mobileKbImage')}
            onMouseDown={keepFocus}
            onClick={handleInsertImage}
          >
            <ImageIcon size={18} aria-hidden="true" />
          </button>

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn"
            data-testid="mkb-drawing"
            aria-label={t('mobileKbDrawing')}
            title={t('mobileKbDrawing')}
            onMouseDown={keepFocus}
            onClick={handleInsertDrawing}
          >
            <PenTool size={18} aria-hidden="true" />
          </button>

          {canDictate ? (
            <button
              type="button"
              className={`mobile-keyboard-bar__icon-btn${voiceRecording ? ' mobile-keyboard-bar__icon-btn--recording' : ''}`}
              data-testid="mkb-voice"
              aria-label={voiceRecording ? t('mobileKbVoiceStop') : t('mobileKbVoice')}
              aria-pressed={voiceRecording}
              title={voiceRecording ? t('mobileKbVoiceStop') : t('mobileKbVoice')}
              onMouseDown={keepFocus}
              onClick={handleToggleVoice}
            >
              {voiceRecording ? (
                <Square size={16} aria-hidden="true" />
              ) : (
                <Mic size={18} aria-hidden="true" />
              )}
            </button>
          ) : null}

          <span className="mobile-keyboard-bar__sep" aria-hidden="true" />

          <button
            type="button"
            className="mobile-keyboard-bar__icon-btn mobile-keyboard-bar__icon-btn--ai"
            data-testid="mkb-ai"
            aria-label={t('mobileKbAi')}
            title={t('mobileKbAi')}
            onMouseDown={keepFocus}
            onClick={handleOpenAi}
          >
            <Sparkles size={18} aria-hidden="true" />
          </button>

          {extensionButtons.length > 0 ? (
            <>
              <span className="mobile-keyboard-bar__sep" aria-hidden="true" />
              <div
                className="mobile-keyboard-bar__ext"
                role="group"
                aria-label={t('mobileKbExtensionsAria')}
                data-testid="mkb-ext-strip"
              >
                {extensionButtons.map((ext) => {
                  const firstCmd = ext.commands[0]!;
                  const abbr = ext.name.slice(0, 2).toUpperCase();
                  return (
                    <button
                      key={ext.id}
                      type="button"
                      className="mobile-keyboard-bar__icon-btn mobile-keyboard-bar__ext-btn"
                      data-testid={`mkb-ext-${ext.id}`}
                      aria-label={t('mobileKbExtensionButton', { name: ext.name })}
                      title={firstCmd.title || ext.name}
                      onMouseDown={keepFocus}
                      onClick={() => void runExtensionCommand(ext.id, firstCmd.id)}
                    >
                      <span>{abbr}</span>
                    </button>
                  );
                })}
              </div>
            </>
          ) : null}

          <ShellContributionItems
            slot="mobileBar"
            pagePath={activePage?.id}
            // The block being edited and what is selected in it (`ctx.block`, `ctx.selection`).
            getContext={() => editedBlockContext(getActiveField())}
            onInsertText={(snippet) => {
              const field = getActiveField();
              if (field) insertAtCaret(field, snippet);
            }}
          />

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

  return (
    <>
      {imageInput}
      {bar}
    </>
  );
}
