import { useEffect, useLayoutEffect, useRef } from 'react';
import { useAppStore } from '@/store/appStore';
import { UNSAVED_TEXT_EVENT, type UnsavedTextDetail } from './draftFlush';

/**
 * For a dialog whose text is in no note before its button is pressed: `texts` names what is in it.
 * A note's window without its notebook then stays, and offers to copy it (`unsavedTexts`). `true`:
 * the dialog is out of the way meanwhile, not closed, and is back with its text once that notebook
 * is open again.
 */
export function useDialogText(texts: () => string[]): boolean {
  const latest = useRef(texts);
  useLayoutEffect(() => {
    latest.current = texts;
  });
  useEffect(() => {
    const nameTexts = (event: Event) => {
      const { detail } = event as CustomEvent<UnsavedTextDetail>;
      detail.texts.push(...latest.current().filter((text) => text.trim()));
    };
    window.addEventListener(UNSAVED_TEXT_EVENT, nameTexts);
    return () => window.removeEventListener(UNSAVED_TEXT_EVENT, nameTexts);
  }, []);
  return useAppStore((s) => s.notebookIsAway);
}
