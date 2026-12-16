import { useEffect, useMemo, useSyncExternalStore } from 'react';
import { useAppStore } from '@/store/appStore';
import {
  dictionariesRevision,
  isLanguageLoaded,
  loadLanguage,
  subscribeDictionaries,
  translate,
  translatePlural,
  type PluralKey,
  type TranslationKey,
} from './index';

/** Re-renders when a dictionary arrives; returns the current dictionaries' revision. */
export function useDictionariesRevision(): number {
  return useSyncExternalStore(subscribeDictionaries, dictionariesRevision, dictionariesRevision);
}

export function useI18n() {
  const language = useAppStore((s) => s.language);
  const revision = useDictionariesRevision();
  useEffect(() => {
    if (!isLanguageLoaded(language)) {
      void loadLanguage(language).catch(() => {});
    }
  }, [language]);
  const t = useMemo(() => {
    // A newly loaded dictionary (a new `revision`) changes what `t` returns.
    void revision;
    return (key: TranslationKey, params?: Record<string, string | number>) =>
      translate(language, key, params);
  }, [language, revision]);
  const tp = useMemo(() => {
    void revision;
    return (key: PluralKey, count: number, params?: Record<string, string | number>) =>
      translatePlural(language, key, count, params);
  }, [language, revision]);
  return { language, t, tp };
}
