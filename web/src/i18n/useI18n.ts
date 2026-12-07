import { useCallback } from 'react';
import { useAppStore } from '@/store/appStore';
import { translate, type TranslationKey } from './index';

export function useI18n() {
  const language = useAppStore((s) => s.language);
  const t = useCallback(
    (key: TranslationKey, params?: Record<string, string | number>) =>
      translate(language, key, params),
    [language],
  );
  return { language, t };
}
