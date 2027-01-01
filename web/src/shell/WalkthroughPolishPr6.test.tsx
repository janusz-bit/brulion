import { fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { SegmentedControl } from '@/components';
import { de } from '@/i18n/de';
import { en } from '@/i18n/en';
import { pl } from '@/i18n/pl';
import { BrulionClient, createMockTransport, type PlatformKind, type UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { consoleSnippets } from '@/views/ExtensionsView';
import { humanizeLayoutId } from '@/views/SettingsLayoutSection';
import {
  WEB_VAULT_BASE_PATH,
  buildSuggestedVaultPath,
  deriveVaultParentDir,
} from './VaultSwitcherModal';

const MORE_IDS = [
  'favorite',
  'rename',
  'move',
  'history',
  'find',
  'replace',
  'newTab',
  'newWindow',
  'splitView',
  'sidePanel',
  'otherApp',
  'reveal',
  'qrCode',
];

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

async function renderApp(opts: { language: UiLanguage; platform?: PlatformKind; width?: number }) {
  setViewportWidth(opts.width ?? 1280);
  const client = new BrulionClient(
    createMockTransport({ language: opts.language, platform: opts.platform ?? 'web' }),
  );
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  return client;
}

beforeEach(() => {
  window.localStorage.clear();
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
});

describe('v0.44 walkthrough polish (PR 6)', () => {
  describe('m11: Search operator chips and Search & replace on the phone', () => {
    it('renders the operators as separate chips that add the operator to the query', async () => {
      await renderApp({ language: 'en' });
      fireEvent.click(
        within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Search' }),
      );
      const view = await screen.findByTestId('search-view');
      const group = within(view).getByTestId('search-operator-chips');
      expect(group).toHaveAttribute('role', 'group');
      expect(group).toHaveAccessibleName('Search operators');
      const chips = within(group).getAllByTestId('search-op-chip');
      expect(chips.map((c) => c.textContent)).toEqual([
        'path:',
        'file:',
        'tag:#',
        'line:()',
        'task-todo:',
        'task-done:',
        '[status:]',
        'in:pdf',
        'in:attachments',
        'OR',
      ]);

      fireEvent.click(chips[2]!);
      expect(within(view).getByRole('searchbox')).toHaveValue('tag:#');
    });

    it('keeps Search & replace on the phone (390×844)', async () => {
      await renderApp({ language: 'en', width: 390 });
      fireEvent.click(
        within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Search' }),
      );
      const view = await screen.findByTestId('search-view');
      const btn = within(view).getByTestId('search-open-replace-btn');
      expect(btn).toHaveTextContent(en.replaceOpenFromSearch);
      fireEvent.click(btn);
      await screen.findByTestId('global-replace-modal');
    });
  });

  describe('m12: segmented controls and Go to date modal', () => {
    it('marks the selected segment for tabs and for radios', () => {
      const options = [
        { value: 'system', label: 'System' },
        { value: 'light', label: 'Light' },
        { value: 'dark', label: 'Dark' },
      ];
      const { unmount } = render(
        <SegmentedControl ariaLabel="Theme" value="light" onChange={() => {}} options={options} />,
      );
      const tab = screen.getByRole('tab', { name: 'Light' });
      expect(tab).toHaveAttribute('aria-selected', 'true');
      expect(tab).toHaveAttribute('data-active', 'true');
      expect(screen.getByRole('tab', { name: 'Dark' })).toHaveAttribute('aria-selected', 'false');
      unmount();

      render(
        <SegmentedControl
          ariaLabel="Unit"
          role="radiogroup"
          value="lb"
          onChange={() => {}}
          options={[
            { value: 'kg', label: 'kg' },
            { value: 'lb', label: 'lb' },
          ]}
        />,
      );
      const radio = screen.getByRole('radio', { name: 'lb' });
      expect(radio).toHaveAttribute('aria-checked', 'true');
      expect(radio).not.toHaveAttribute('aria-selected');
      expect(screen.getByRole('radio', { name: 'kg' })).toHaveAttribute('aria-checked', 'false');
    });

    it('renders Go to date with accessible inputs and presets', async () => {
      await renderApp({ language: 'en' });
      fireEvent.click(screen.getAllByTestId('journal-jump-btn')[0]!);
      const dialog = await screen.findByTestId('journal-jump-dialog');
      expect(within(dialog).getByRole('heading', { name: 'Go to date' })).toBeInTheDocument();
      expect(within(dialog).getByTestId('journal-jump-date-input')).toBeInTheDocument();
      expect(within(dialog).getByTestId('journal-jump-text-input')).toBeInTheDocument();
      const presets = within(dialog).getByTestId('journal-jump-presets');
      expect(within(presets).getAllByRole('button')).toHaveLength(6);
    });
  });

  describe('m3: no raw identifiers or Polish in English and German', () => {
    it.each([
      ['en', en],
      ['pl', pl],
      ['de', de],
    ] as const)('labels every More menu entry in Settings → Layout (%s)', async (language, dict) => {
      await renderApp({ language, platform: 'linux' });
      fireEvent.click(
        within(screen.getByTestId('desktop-rail')).getByRole('button', { name: dict.navSettings }),
      );
      const settings = await screen.findByTestId('settings-view');
      fireEvent.click(within(settings).getByTestId('settings-nav-layout'));
      const first = await within(settings).findByTestId('settings-layout-more-item-favorite');
      expect(first).toHaveTextContent(dict.layoutSetMoreFavorite);
      for (const id of MORE_IDS) {
        const row = within(settings).getByTestId(`settings-layout-more-item-${id}`);
        const text = row.textContent ?? '';
        expect(text.trim().length).toBeGreaterThan(0);
        expect(text).not.toMatch(/[a-z][A-Z]/);
        expect(text.trim()).not.toBe(id);
      }
      expect(
        within(settings).getByTestId('settings-layout-more-item-newTab'),
      ).toHaveTextContent(dict.layoutSetMoreNewTab);
      expect(
        within(settings).getByTestId('settings-layout-more-item-qrCode'),
      ).toHaveTextContent(dict.layoutSetMoreQrCode);
    });

    it('turns an unknown layout id into words', () => {
      expect(humanizeLayoutId('someNewEntry')).toBe('Some new entry');
      expect(humanizeLayoutId('qrCode')).toBe('Qr code');
      expect(humanizeLayoutId('trash')).toBe('Trash');
      expect(humanizeLayoutId('')).toBe('');
    });

    it('names the workout-plan tag of the interface language', () => {
      expect(en.gymPlanNone).toBe('No pages tagged #workout-plan.');
      expect(de.gymPlanNone).toBe('Keine Seiten mit dem Tag #trainingsplan.');
      expect(pl.gymPlanNone).toBe('Brak stron z tagiem #plan-treningowy.');
    });

    it('localizes the Luau console search snippet', () => {
      const last = (language: string) => consoleSnippets(language).at(-1)!;
      expect(last('en')).toEqual({
        label: 'brulion.search("workout")',
        code: 'return brulion.search("workout", 5)',
      });
      expect(last('pl')).toEqual({
        label: 'brulion.search("trening")',
        code: 'return brulion.search("trening", 5)',
      });
      expect(last('de')).toEqual({
        label: 'brulion.search("training")',
        code: 'return brulion.search("training", 5)',
      });
      expect(last('xx').label).toBe('brulion.search("workout")');
      expect(consoleSnippets('en')).toHaveLength(4);
    });

    it.each([
      ['en', 'Extensions', 'Plugin console', 'brulion.search("workout")'],
      ['de', 'Erweiterungen', 'Plugin-Konsole', 'brulion.search("training")'],
      ['pl', 'Rozszerzenia', 'Konsola wtyczek', 'brulion.search("trening")'],
    ] as const)(
      'shows browser wording and the localized snippet in Extensions (%s)',
      async (language, nav, tab, snippet) => {
        await renderApp({ language, platform: 'web' });
        fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: nav }));
        const view = await screen.findByTestId('extensions-view');
        const card = within(view).getByTestId('extensions-gym-quick-card');
        expect(card.textContent).not.toContain('silownia.luau');

        fireEvent.click(within(view).getByRole('tab', { name: tab }));
        const panel = await within(view).findByTestId('luau-console-panel');
        expect(within(panel).getByText(snippet)).toBeInTheDocument();
        if (language !== 'pl') {
          expect(panel.textContent).not.toContain('trening');
        }
      },
    );

    it('keeps the Gym wording free of the Luau file name in every language', () => {
      for (const dict of [en, pl, de]) {
        for (const key of [
          'gymQuickSubtitle',
          'gymQuickSubtitleLive',
          'gymQuickMissing',
          'gymQuickPaletteDesc',
          'gymQuickSubtitleWeb',
          'gymQuickSubtitleLiveWeb',
          'gymQuickMissingWeb',
        ] as const) {
          expect(dict[key]).not.toContain('.luau');
          expect(dict[key].length).toBeGreaterThan(10);
        }
      }
    });
  });

  describe('m13: Inspector tabs', () => {
    it('renders all six German tabs in the compact tab bar', async () => {
      await renderApp({ language: 'de', width: 1440 });
      const inspector = await screen.findByTestId('inspector');
      const tabs = within(inspector).getByTestId('inspector-tabs');
      expect(within(tabs).getAllByRole('tab').map((t) => t.textContent)).toEqual([
        'Gliederung',
        'Links',
        'Notizen',
        'Tag',
        'Graph',
        'Stapel',
      ]);
    });
  });

  describe('m14-UI: browser build', () => {
    it('suggests browser paths for a new notebook', () => {
      expect(WEB_VAULT_BASE_PATH).toBe('/brulion-notebooks');
      expect(deriveVaultParentDir('', false, true)).toBe('/brulion-notebooks');
      expect(deriveVaultParentDir('demo', false, true)).toBe('/brulion-notebooks');
      expect(deriveVaultParentDir('/brulion-notebooks/demo', false, true)).toBe('/brulion-notebooks');
      expect(buildSuggestedVaultPath('', 'zażółć', false, true)).toBe('/brulion-notebooks/zażółć');
      expect(deriveVaultParentDir('')).toBe('~/Brulion');
      expect(buildSuggestedVaultPath('', 'projekty')).toBe('~/Brulion/projekty');
    });

    it.each([
      ['en', '/brulion-notebooks/projects'],
      ['pl', '/brulion-notebooks/projekty'],
      ['de', '/brulion-notebooks/projekte'],
    ] as const)('shows a browser path placeholder in the vault switcher (%s)', async (language, placeholder) => {
      await renderApp({ language, platform: 'web' });
      fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
      const modal = await screen.findByTestId('vault-switcher-modal');
      const pathInput = modal.querySelector<HTMLInputElement>('#vault-create-path-input')!;
      expect(pathInput).toHaveAttribute('placeholder', placeholder);
      expect(pathInput.placeholder).not.toContain('~');

      const nameInput = modal.querySelector<HTMLInputElement>('input:not(#vault-create-path-input)')!;
      fireEvent.change(nameInput, { target: { value: 'Zażółć gęślą' } });
      expect(pathInput.value.startsWith('/')).toBe(true);
      expect(pathInput.value).not.toContain('~/Brulion');
    });

    it('keeps the desktop path placeholder on the desktop', async () => {
      await renderApp({ language: 'en', platform: 'linux' });
      fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
      const modal = await screen.findByTestId('vault-switcher-modal');
      expect(modal.querySelector('#vault-create-path-input')).toHaveAttribute(
        'placeholder',
        '~/Brulion/Projects',
      );
    });
  });
});
