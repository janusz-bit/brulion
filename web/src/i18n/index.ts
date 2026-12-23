import type { UiLanguage } from '@/rpc';
import type { TranslationDict, TranslationKey } from './pl';

export type { TranslationDict, TranslationKey };

/*
 * The dictionaries are ~240 kB each, so only the one in use is loaded: each language is a chunk
 * of its own, fetched by `loadLanguage` (the boot preloads the language the app last ran in, the
 * shell loads the notebook's language before it shows the app, a switch loads the new one).
 * `translate` answers from what is loaded: the language asked for, else any loaded one.
 */
const LOADERS: Record<UiLanguage, () => Promise<TranslationDict>> = {
  pl: () => import('./pl').then((m) => m.pl),
  en: () => import('./en').then((m) => m.en),
  de: () => import('./de').then((m) => m.de),
};

const FALLBACK_ORDER: UiLanguage[] = ['pl', 'en', 'de'];
const LAST_LANGUAGE_STORAGE_KEY = 'brulion.uiLanguage';

const loaded: Partial<Record<UiLanguage, TranslationDict>> = {};
const loading: Partial<Record<UiLanguage, Promise<TranslationDict>>> = {};
const listeners = new Set<() => void>();
let revision = 0;

function isUiLanguage(value: unknown): value is UiLanguage {
  return value === 'pl' || value === 'en' || value === 'de';
}

function normalizeLanguage(language: string | null | undefined): UiLanguage {
  return isUiLanguage(language) ? language : 'pl';
}

function notify(): void {
  revision += 1;
  for (const listener of listeners) listener();
}

/** Makes `dict` the loaded dictionary of `language` (the loaders, and tests, call it). */
export function registerDictionary(language: UiLanguage, dict: TranslationDict): void {
  if (loaded[language] === dict) return;
  loaded[language] = dict;
  notify();
}

/** Whether `language`'s dictionary is loaded (an unknown language counts as Polish). */
export function isLanguageLoaded(language: string | null | undefined): boolean {
  return loaded[normalizeLanguage(language)] !== undefined;
}

/** Whether any dictionary is loaded, so `translate` has something to answer from. */
export function isAnyLanguageLoaded(): boolean {
  return FALLBACK_ORDER.some((code) => loaded[code] !== undefined);
}

/** Loads `language`'s dictionary once (later calls share the same promise). */
export function loadLanguage(language: string | null | undefined): Promise<TranslationDict> {
  const code = normalizeLanguage(language);
  const ready = loaded[code];
  if (ready) return Promise.resolve(ready);
  const inFlight = loading[code];
  if (inFlight) return inFlight;
  const promise = LOADERS[code]()
    .then((dict) => {
      registerDictionary(code, dict);
      return dict;
    })
    .finally(() => {
      delete loading[code];
    });
  loading[code] = promise;
  return promise;
}

/** Calls `listener` whenever a dictionary is loaded; returns the unsubscribe. */
export function subscribeDictionaries(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** A number that changes whenever a dictionary is loaded (for `useSyncExternalStore`). */
export function dictionariesRevision(): number {
  return revision;
}

/**
 * The language to preload before the app knows the notebook's: the one it last ran in, else the
 * browser's, else Polish (the app's default).
 */
export function detectInitialLanguage(): UiLanguage {
  try {
    const stored = globalThis.localStorage?.getItem(LAST_LANGUAGE_STORAGE_KEY);
    if (isUiLanguage(stored)) return stored;
  } catch {
    // Storage may be unavailable (private mode, sandboxed WebView).
  }
  const nav = typeof navigator !== 'undefined' ? (navigator.language || '').toLowerCase() : '';
  if (nav.startsWith('en')) return 'en';
  if (nav.startsWith('de')) return 'de';
  return 'pl';
}

/** Remembers the language the app runs in, for `detectInitialLanguage` at the next start. */
export function rememberLanguage(language: UiLanguage): void {
  try {
    globalThis.localStorage?.setItem(LAST_LANGUAGE_STORAGE_KEY, language);
  } catch {
    // Not remembered: the next start preloads by the browser's language instead.
  }
}

function dictionaryFor(language: UiLanguage): TranslationDict | undefined {
  const own = loaded[language];
  if (own) return own;
  for (const code of FALLBACK_ORDER) {
    const dict = loaded[code];
    if (dict) return dict;
  }
  return undefined;
}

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

/** Plural category used as a key suffix: Polish has one / few / many, English and German one / other. */
export type PluralForm = 'One' | 'Few' | 'Many';

/**
 * Base keys whose count string has `One`, `Few` and `Many` forms in every dictionary
 * (`syncConflictOne`, `syncConflictFew`, `syncConflictMany` → `syncConflict`).
 */
export type PluralKey = {
  [K in TranslationKey]: K extends `${infer Base}One`
    ? `${Base}Few` extends TranslationKey
      ? `${Base}Many` extends TranslationKey
        ? Base
        : never
      : never
    : never;
}[TranslationKey];

/** The plural category of `count` in `language` (non-Polish languages use only One and Many). */
export function pluralForm(language: UiLanguage, count: number): PluralForm {
  if (language === 'pl') return pluralizePolish(count, 'One', 'Few', 'Many') as PluralForm;
  return pluralizeSimple(count, 'One', 'Many') as PluralForm;
}

/**
 * Translates the count string `key` in the form `count` needs; `{count}` is filled in. A caller that
 * shows the number formatted ("12.4k") passes it as `params.count`: the form still follows `count`.
 */
export function translatePlural(
  language: UiLanguage,
  key: PluralKey,
  count: number,
  params?: Record<string, string | number>,
): string {
  const form: TranslationKey = `${key}${pluralForm(language, count)}`;
  return translate(language, form, { count, ...params });
}

function pluralizeSimple(count: number, one: string, other: string): string {
  return Math.abs(Math.trunc(count)) === 1 ? one : other;
}

/**
 * Fixes known Polish countdown grammar defects from backend or legacy caches
 * (e.g. "za 1 dni" -> "za 1 dzień").
 */
export function normalizePolishCountdown(text: string): string {
  if (!text) return text;
  return text.replace(/\bza\s+1\s+dni\b/g, 'za 1 dzień');
}

export function translate(
  language: UiLanguage,
  key: TranslationKey,
  params?: Record<string, string | number>,
): string {
  const dict = dictionaryFor(language);
  let text: string = dict?.[key] ?? dictionaryFor('pl')?.[key] ?? key;
  if (params) {
    for (const [paramKey, value] of Object.entries(params)) {
      // (A function: `$&` and `$$` in the value are the user's text, no pattern.)
      text = text.replaceAll(`{${paramKey}}`, () => String(value));
    }
  }
  return text;
}

