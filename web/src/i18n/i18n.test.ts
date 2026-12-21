import { act, render, screen, waitFor } from '@testing-library/react';
import { createElement } from 'react';
import { describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport, type UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { de } from './de';
import { en } from './en';
import { SUPPORTED_LANGUAGES, translate, type TranslationKey } from './index';
import { pl } from './pl';
import { useI18n } from './useI18n';

interface LeafEntry {
  path: string;
  value: unknown;
}

/**
 * Recursively flattens a dictionary tree into sorted dot-delimited leaf paths so
 * parity checks guard both flat dictionaries and any nested sub-objects added later.
 */
function collectLeafEntries(node: unknown, prefix = ''): LeafEntry[] {
  if (node !== null && typeof node === 'object' && !Array.isArray(node)) {
    const entries: LeafEntry[] = [];
    for (const key of Object.keys(node as Record<string, unknown>).sort()) {
      const nextPath = prefix ? `${prefix}.${key}` : key;
      entries.push(...collectLeafEntries((node as Record<string, unknown>)[key], nextPath));
    }
    return entries;
  }
  return [{ path: prefix, value: node }];
}

function extractPlaceholders(template: string): string[] {
  const names = new Set<string>();
  const pattern = /\{([a-zA-Z0-9_]+)\}/g;
  for (const match of template.matchAll(pattern)) {
    if (match[1]) {
      names.add(match[1]);
    }
  }
  return [...names].sort();
}

function hasBalancedBraces(template: string): boolean {
  let depth = 0;
  for (const ch of template) {
    if (ch === '{') {
      depth += 1;
      if (depth > 1) return false;
    } else if (ch === '}') {
      depth -= 1;
      if (depth < 0) return false;
    }
  }
  return depth === 0;
}

function I18nProbe() {
  const { language, t, tp } = useI18n();
  return createElement(
    'div',
    { 'data-testid': 'i18n-probe', 'data-language': language },
    createElement('span', { 'data-testid': 'probe-journal' }, t('navJournal')),
    createElement('span', { 'data-testid': 'probe-settings' }, t('navSettings')),
    createElement(
      'span',
      { 'data-testid': 'probe-summary' },
      t('replaceAppliedToast', {
        occurrences: tp('replaceOccurrencesCount', 4),
        pages: tp('replacePagesCount', 2),
      }),
    ),
    createElement(
      'span',
      { 'data-testid': 'probe-habit' },
      t('habitsToggleDayAria', {
        name: 'Gym',
        date: '2026-12-07',
        status: t('habitsStatusDone'),
      }),
    ),
  );
}

describe('i18n dictionary parity (pl / en / de) & useI18n', () => {
  const dictionaries: Record<UiLanguage, Record<string, unknown>> = {
    pl,
    en,
    de,
  };

  it('keeps 100% identical recursive key trees across pl, en, and de with zero missing or extra keys', () => {
    const plEntries = collectLeafEntries(dictionaries.pl);
    const enEntries = collectLeafEntries(dictionaries.en);
    const deEntries = collectLeafEntries(dictionaries.de);

    const plPaths = plEntries.map((entry) => entry.path);
    const enPaths = enEntries.map((entry) => entry.path);
    const dePaths = deEntries.map((entry) => entry.path);

    expect(plPaths.length).toBeGreaterThanOrEqual(400);
    expect(enPaths).toEqual(plPaths);
    expect(dePaths).toEqual(plPaths);
  });

  it('contains zero empty or whitespace-only translation strings across all three dictionaries', () => {
    for (const [lang, dict] of Object.entries(dictionaries)) {
      const leaves = collectLeafEntries(dict);
      const invalid: string[] = [];

      for (const leaf of leaves) {
        if (typeof leaf.value !== 'string' || leaf.value.trim().length === 0) {
          invalid.push(`${lang}.${leaf.path}`);
        }
      }

      expect(invalid).toEqual([]);
    }
  });

  it('maintains identical interpolation placeholders and balanced braces across pl, en, and de', () => {
    const plLeaves = new Map(collectLeafEntries(pl).map((e) => [e.path, String(e.value)]));
    const enLeaves = new Map(collectLeafEntries(en).map((e) => [e.path, String(e.value)]));
    const deLeaves = new Map(collectLeafEntries(de).map((e) => [e.path, String(e.value)]));

    const mismatches: string[] = [];
    const malformedBraces: string[] = [];
    let placeholderKeyCount = 0;

    for (const [key, plVal] of plLeaves) {
      const enVal = enLeaves.get(key) ?? '';
      const deVal = deLeaves.get(key) ?? '';

      if (!hasBalancedBraces(plVal)) malformedBraces.push(`pl.${key}`);
      if (!hasBalancedBraces(enVal)) malformedBraces.push(`en.${key}`);
      if (!hasBalancedBraces(deVal)) malformedBraces.push(`de.${key}`);

      const plPlaceholders = extractPlaceholders(plVal);
      const enPlaceholders = extractPlaceholders(enVal);
      const dePlaceholders = extractPlaceholders(deVal);

      if (plPlaceholders.length > 0) {
        placeholderKeyCount += 1;
      }

      if (
        plPlaceholders.join(',') !== enPlaceholders.join(',') ||
        plPlaceholders.join(',') !== dePlaceholders.join(',')
      ) {
        mismatches.push(
          `${key}: pl=[${plPlaceholders.join(',')}] en=[${enPlaceholders.join(',')}] de=[${dePlaceholders.join(',')}]`,
        );
      }
    }

    expect(placeholderKeyCount).toBeGreaterThanOrEqual(25);
    expect(malformedBraces).toEqual([]);
    expect(mismatches).toEqual([]);
  });

  it('interpolates every parameterized key cleanly in pl, en, and de with zero leftover tokens', () => {
    const languages: UiLanguage[] = ['pl', 'en', 'de'];

    for (const key of Object.keys(pl) as TranslationKey[]) {
      const placeholders = extractPlaceholders(pl[key]);
      if (placeholders.length === 0) continue;

      const params: Record<string, string | number> = {};
      for (const name of placeholders) {
        params[name] = name === 'count' || name === 'done' || name === 'total' ? 7 : `val_${name}`;
      }

      for (const lang of languages) {
        const rendered = translate(lang, key, params);
        expect(rendered).not.toMatch(/\{[a-zA-Z0-9_]+\}/);
        for (const value of Object.values(params)) {
          expect(rendered).toContain(String(value));
        }
      }
    }
  });

  it('calls the German flashcards "Lernkarten" everywhere, never "Karteikarten"', () => {
    // One name on every screen: the sidebar (navFlashcards) says "Lernkarten", so the settings,
    // the empty states and the buttons do too.
    expect(de.navFlashcards).toBe('Lernkarten');
    const other = collectLeafEntries(de)
      .filter((entry) => typeof entry.value === 'string' && /karteikarte/i.test(entry.value))
      .map((entry) => `${entry.path}: ${String(entry.value)}`);
    expect(other).toEqual([]);
    expect(de.flashcardsNoCardsTitle).toBe('Noch keine Lernkarten');
    expect(de.flashcardsSettingsTitle).toBe('Lernkarten-Einstellungen');
    expect(de.fcSetTitle).toBe('Lernkarten & FSRS');
  });

  it('uses German "Tagebuch" in de.captureDestJournal with {date} placeholder', () => {
    expect(de.captureDestJournal).toContain('Tagebuch');
    expect(de.captureDestJournal).toContain('{date}');
    expect(de.captureDestJournal).toBe('→ Tagebuch · {date}');
    expect(translate('de', 'captureDestJournal', { date: '2026-12-17' })).toBe(
      '→ Tagebuch · 2026-12-17',
    );
  });

  it('declares SUPPORTED_LANGUAGES matching pl/en/de and safely falls back on unknown runtime language', () => {
    expect(SUPPORTED_LANGUAGES.map((entry) => entry.code)).toEqual(['pl', 'en', 'de']);
    for (const entry of SUPPORTED_LANGUAGES) {
      expect(entry.label.trim().length).toBeGreaterThan(0);
      expect(entry.nativeLabel.trim().length).toBeGreaterThan(0);
    }

    const fallback = translate('fr' as UiLanguage, 'navJournal');
    expect(fallback).toBe(pl.navJournal);
  });

  it('switches useI18n reactively across pl, en, and de and synchronizes document.documentElement.lang', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    render(createElement(I18nProbe));

    expect(screen.getByTestId('i18n-probe')).toHaveAttribute('data-language', 'pl');
    expect(screen.getByTestId('probe-journal')).toHaveTextContent('Dziennik');
    expect(screen.getByTestId('probe-settings')).toHaveTextContent('Ustawienia');
    expect(screen.getByTestId('probe-summary')).toHaveTextContent('Zamieniono 4 wystąpienia na 2 stronach');
    expect(screen.getByTestId('probe-habit')).toHaveTextContent('Gym — 2026-12-07: ukończono');
    expect(document.documentElement.lang).toBe('pl');

    await act(async () => {
      await useAppStore.getState().updateSettings({ language: 'en' });
    });

    await waitFor(() => {
      expect(screen.getByTestId('i18n-probe')).toHaveAttribute('data-language', 'en');
    });
    expect(screen.getByTestId('probe-journal')).toHaveTextContent('Journal');
    expect(screen.getByTestId('probe-settings')).toHaveTextContent('Settings');
    expect(screen.getByTestId('probe-summary')).toHaveTextContent('Replaced 4 occurrences across 2 pages');
    expect(screen.getByTestId('probe-habit')).toHaveTextContent('Gym — 2026-12-07: completed');
    expect(document.documentElement.lang).toBe('en');

    await act(async () => {
      await useAppStore.getState().updateSettings({ language: 'de' });
    });

    await waitFor(() => {
      expect(screen.getByTestId('i18n-probe')).toHaveAttribute('data-language', 'de');
    });
    expect(screen.getByTestId('probe-journal')).toHaveTextContent('Tagebuch');
    expect(screen.getByTestId('probe-settings')).toHaveTextContent('Einstellungen');
    expect(screen.getByTestId('probe-summary')).toHaveTextContent('4 Treffer auf 2 Seiten ersetzt');
    expect(screen.getByTestId('probe-habit')).toHaveTextContent('Gym — 2026-12-07: erledigt');
    expect(document.documentElement.lang).toBe('de');
  });
});
