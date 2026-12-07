import type { UiLanguage } from '@/rpc';
import { de } from './de';
import { en } from './en';
import { pl, type TranslationDict, type TranslationKey } from './pl';

export type { TranslationDict, TranslationKey };

const DICTIONARIES: Record<UiLanguage, TranslationDict> = {
  pl,
  en,
  de,
};

export const SUPPORTED_LANGUAGES: Array<{ code: UiLanguage; label: string; nativeLabel: string }> = [
  { code: 'pl', label: 'Polish', nativeLabel: 'Polski' },
  { code: 'en', label: 'English', nativeLabel: 'English' },
  { code: 'de', label: 'German', nativeLabel: 'Deutsch' },
];

export function translate(
  language: UiLanguage,
  key: TranslationKey,
  params?: Record<string, string | number>,
): string {
  const dict = DICTIONARIES[language] ?? pl;
  let text = dict[key] ?? pl[key];
  if (params) {
    for (const [paramKey, value] of Object.entries(params)) {
      text = text.replaceAll(`{${paramKey}}`, String(value));
    }
  }
  return text;
}
