import { act, render, screen, waitFor } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

/*
 * The dictionaries load one at a time. `src/test/setup.ts` registers all three on the shared
 * module for the other tests, so these tests import fresh copies of the i18n module (and of the
 * store and hook that use it) after `vi.resetModules()`, which start with nothing loaded.
 */

const evaluated: string[] = [];

function trackDictionary(code: 'pl' | 'en' | 'de') {
  return async (importOriginal: () => Promise<Record<string, unknown>>) => {
    evaluated.push(code);
    return importOriginal();
  };
}

beforeEach(() => {
  evaluated.length = 0;
  vi.resetModules();
  vi.doMock('@/i18n/pl', trackDictionary('pl'));
  vi.doMock('@/i18n/en', trackDictionary('en'));
  vi.doMock('@/i18n/de', trackDictionary('de'));
  window.localStorage.clear();
});

afterEach(() => {
  vi.doUnmock('@/i18n/pl');
  vi.doUnmock('@/i18n/en');
  vi.doUnmock('@/i18n/de');
  window.localStorage.clear();
});

describe('lazy locale dictionaries', () => {
  it('evaluates no dictionary until one is asked for, then only that one', async () => {
    const i18n = await import('@/i18n');
    expect(evaluated).toEqual([]);
    expect(i18n.isAnyLanguageLoaded()).toBe(false);

    const dict = await i18n.loadLanguage('en');
    expect(dict.navJournal).toBe('Journal');
    expect(evaluated).toEqual(['en']);
    expect(i18n.isLanguageLoaded('en')).toBe(true);
    expect(i18n.isLanguageLoaded('pl')).toBe(false);
    expect(i18n.isLanguageLoaded('de')).toBe(false);
    expect(i18n.translate('en', 'navJournal')).toBe('Journal');
  });

  it('shares one load between concurrent callers and notifies subscribers once', async () => {
    const i18n = await import('@/i18n');
    const listener = vi.fn();
    const unsubscribe = i18n.subscribeDictionaries(listener);
    const before = i18n.dictionariesRevision();
    const [a, b] = await Promise.all([i18n.loadLanguage('de'), i18n.loadLanguage('de')]);
    expect(a).toBe(b);
    expect(evaluated).toEqual(['de']);
    expect(listener).toHaveBeenCalledTimes(1);
    expect(i18n.dictionariesRevision()).toBe(before + 1);
    unsubscribe();
  });

  it('answers from a loaded dictionary while the requested one is still loading', async () => {
    const i18n = await import('@/i18n');
    await i18n.loadLanguage('pl');
    // German is not loaded yet: Polish stands in rather than a raw key.
    expect(i18n.translate('de', 'navSettings')).toBe('Ustawienia');
    expect(i18n.translate('fr' as never, 'navJournal')).toBe('Dziennik');
    await i18n.loadLanguage('de');
    expect(i18n.translate('de', 'navSettings')).toBe('Einstellungen');
  });

  it('preloads the language of the last run, else the browser language', async () => {
    const i18n = await import('@/i18n');
    const languageSpy = vi.spyOn(window.navigator, 'language', 'get').mockReturnValue('de-DE');
    expect(i18n.detectInitialLanguage()).toBe('de');
    i18n.rememberLanguage('en');
    expect(i18n.detectInitialLanguage()).toBe('en');
    window.localStorage.setItem('brulion.uiLanguage', 'xx');
    languageSpy.mockReturnValue('fr-FR');
    expect(i18n.detectInitialLanguage()).toBe('pl');
    languageSpy.mockRestore();
  });

  it('re-renders useI18n in the new language once its dictionary arrives', async () => {
    const i18n = await import('@/i18n');
    const { useI18n } = await import('@/i18n/useI18n');
    const { useAppStore } = await import('@/store/appStore');
    await i18n.loadLanguage('pl');

    function Probe() {
      const { t } = useI18n();
      return createElement('span', { 'data-testid': 'probe' }, t('navJournal'));
    }
    render(createElement(Probe));
    expect(screen.getByTestId('probe')).toHaveTextContent('Dziennik');

    act(() => {
      useAppStore.setState({ language: 'en' });
    });
    await waitFor(() => expect(screen.getByTestId('probe')).toHaveTextContent('Journal'));
    expect(evaluated).toEqual(['pl', 'en']);
    expect(i18n.isLanguageLoaded('de')).toBe(false);
  });
});
