import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { translate } from '@/i18n';
import { BrulionClient, createMockTransport, type UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { SearchView } from './SearchView';

async function bootSearchView(language: UiLanguage) {
  const client = new BrulionClient(createMockTransport({ language }));
  await act(async () => {
    await useAppStore.getState().bootstrap(client);
  });
  return client;
}

describe('SearchView — broken regular expression shows an error, never "No results"', () => {
  beforeEach(() => {
    window.localStorage.clear();
    Object.defineProperty(window, 'innerWidth', { value: 1280, configurable: true });
    Object.defineProperty(window, 'innerHeight', { value: 900, configurable: true });
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    cleanup();
  });

  it.each<[UiLanguage, string]>([
    ['en', 'Invalid regular expression:'],
    ['pl', 'Niepoprawne wyrażenie regularne:'],
    ['de', 'Ungültiger regulärer Ausdruck:'],
  ])(
    'shows the localized regex error with details in %s instead of "No results"',
    async (language, expectedPrefix) => {
      await bootSearchView(language);
      render(<SearchView />);

      const input = screen.getByPlaceholderText(translate(language, 'searchPlaceholder'));
      fireEvent.click(
        screen.getByRole('button', { name: new RegExp(translate(language, 'searchRegex')) }),
      );
      fireEvent.change(input, { target: { value: '[unclosed' } });

      const alert = await screen.findByTestId('search-error');
      expect(alert).toHaveAttribute('role', 'alert');
      expect(alert.textContent).toContain(expectedPrefix);
      expect(alert.textContent!.length).toBeGreaterThan(expectedPrefix.length + 2);
      expect(
        screen.queryByText(translate(language, 'searchNoResults', { query: '[unclosed' })),
      ).toBeNull();
      expect(screen.queryByTestId('search-results-count')).toBeNull();
    },
  );

  it('catches inline /regex/ errors and clears the error once the pattern is valid or cleared', async () => {
    const client = await bootSearchView('pl');
    const created = await client.call('page.create', { title: 'Żółw na łące' });
    await client.call('page.write', {
      pageId: created.id,
      content: '# Żółw na łące\n\n- Zażółć gęślą jaźń\n',
    });

    render(<SearchView />);
    const input = screen.getByPlaceholderText(translate('pl', 'searchPlaceholder'));

    fireEvent.change(input, { target: { value: '/(unclosed/' } });
    const alert = await screen.findByTestId('search-error');
    expect(alert).toHaveTextContent('Niepoprawne wyrażenie regularne:');
    expect(
      screen.queryByText(translate('pl', 'searchNoResults', { query: '/(unclosed/' })),
    ).toBeNull();

    // Fixing the pattern clears the error and shows the real match.
    fireEvent.change(input, { target: { value: '/Żółw/' } });
    await waitFor(() => {
      expect(screen.queryByTestId('search-error')).toBeNull();
      expect(screen.getByTestId(`search-result-${created.id}`)).toBeInTheDocument();
    });

    // Clearing a broken pattern clears the error too.
    fireEvent.change(input, { target: { value: '/[broken/' } });
    await screen.findByTestId('search-error');
    fireEvent.change(input, { target: { value: '' } });
    await waitFor(() => {
      expect(screen.queryByTestId('search-error')).toBeNull();
    });
  });
});
