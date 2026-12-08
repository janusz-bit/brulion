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

export function pluralizePolish(count: number, one: string, few: string, many: string): string {
  const abs = Math.abs(Math.trunc(count));
  if (abs === 1) return one;
  const mod10 = abs % 10;
  const mod100 = abs % 100;
  if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) {
    return few;
  }
  return many;
}

function pluralizeSimple(count: number, one: string, other: string): string {
  return Math.abs(Math.trunc(count)) === 1 ? one : other;
}

export function translate(
  language: UiLanguage,
  key: TranslationKey,
  params?: Record<string, string | number>,
): string {
  if (params) {
    if (key === 'pageBacklinksCount' && typeof params.count === 'number') {
      const n = params.count;
      if (language === 'pl') {
        return `${n} ${pluralizePolish(n, 'link zwrotny', 'linki zwrotne', 'linków zwrotnych')}`;
      }
      if (language === 'de') {
        return `${n} ${pluralizeSimple(n, 'Backlink', 'Backlinks')}`;
      }
      return `${n} ${pluralizeSimple(n, 'backlink', 'backlinks')}`;
    }
    if (
      key === 'graphNodesCount' &&
      typeof params.nodes === 'number' &&
      typeof params.edges === 'number'
    ) {
      const n = params.nodes;
      const e = params.edges;
      if (language === 'pl') {
        return `${n} ${pluralizePolish(n, 'węzeł', 'węzły', 'węzłów')} · ${e} ${pluralizePolish(e, 'połączenie', 'połączenia', 'połączeń')}`;
      }
      if (language === 'de') {
        return `${n} Knoten · ${e} ${pluralizeSimple(e, 'Link', 'Links')}`;
      }
      return `${n} ${pluralizeSimple(n, 'node', 'nodes')} · ${e} ${pluralizeSimple(e, 'link', 'links')}`;
    }
    if (
      key === 'lifecycleStatsPagePill' &&
      typeof params.words === 'number' &&
      typeof params.chars === 'number' &&
      params.minutes !== undefined
    ) {
      const w = params.words;
      const c = params.chars;
      const m = params.minutes;
      if (language === 'pl') {
        return `${w} ${pluralizePolish(w, 'słowo', 'słowa', 'słów')} · ${c} ${pluralizePolish(c, 'znak', 'znaki', 'znaków')} · ~${m} min`;
      }
      if (language === 'de') {
        return `${w} ${pluralizeSimple(w, 'Wort', 'Wörter')} · ${c} Zeichen · ~${m} Min.`;
      }
      return `${w} ${pluralizeSimple(w, 'word', 'words')} · ${c} ${pluralizeSimple(c, 'char', 'chars')} · ~${m} min`;
    }
  }

  const dict = DICTIONARIES[language] ?? pl;
  let text = dict[key] ?? pl[key];
  if (params) {
    for (const [paramKey, value] of Object.entries(params)) {
      text = text.replaceAll(`{${paramKey}}`, String(value));
    }
  }
  return text;
}
