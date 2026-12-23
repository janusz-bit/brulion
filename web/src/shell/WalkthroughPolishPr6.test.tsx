import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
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

const STYLES_DIR = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'styles');
const css = (name: string) => readFileSync(resolve(STYLES_DIR, name), 'utf8');

/** The declarations of the first rule whose selector list contains `selector`. */
function ruleBody(source: string, selector: string): string {
  const at = source.indexOf(selector);
  expect(at, `no rule for ${selector}`).toBeGreaterThanOrEqual(0);
  const open = source.indexOf('{', at);
  return source.slice(open + 1, source.indexOf('}', open));
}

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
      for (const chip of chips) {
        expect(chip).toHaveClass('search-op-chip');
      }

      fireEvent.click(chips[2]!);
      expect(within(view).getByRole('searchbox')).toHaveValue('tag:#');
    });

    it('styles the chips as spaced, bordered, monospace chips', () => {
      const polish = css('views-polish.css');
      const row = ruleBody(polish, '.search-obsidian-bar__chips {');
      expect(row).toMatch(/display:\s*flex/);
      expect(row).toMatch(/flex-wrap:\s*wrap/);
      expect(row).toMatch(/gap:\s*6px/);
      const chip = ruleBody(polish, '.search-op-chip {');
      expect(chip).toMatch(/border:\s*1px solid var\(--brulion-/);
      expect(chip).toMatch(/background:\s*var\(--brulion-/);
      expect(chip).toMatch(/font-family:\s*var\(--brulion-font-mono\)/);
      expect(chip).toMatch(/padding:/);
      expect(chip).toMatch(/border-radius:/);
      expect(polish).toContain('.search-op-chip:hover {');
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

      // The phone rule that used to hide the button is overridden by a later, more specific one.
      const parity = css('views-parity-m10a.css');
      const rule = ruleBody(
        parity,
        ":root[data-mobile-shell='true'] .search-bar .search-bar__replace-btn {",
      );
      expect(rule).toMatch(/display:\s*inline-flex/);
    });
  });

  describe('m12: segmented controls and modal fields', () => {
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
      expect(tab).toHaveClass('b-segmented__item--active');
      const other = screen.getByRole('tab', { name: 'Dark' });
      expect(other).toHaveAttribute('aria-selected', 'false');
      expect(other).not.toHaveClass('b-segmented__item--active');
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
      expect(radio).toHaveClass('b-segmented__item--active');
      expect(screen.getByRole('radio', { name: 'kg' })).toHaveAttribute('aria-checked', 'false');
    });

    it('paints every way of marking the selected segment', () => {
      const app = css('app.css');
      const start = app.indexOf(".b-segmented__item[aria-selected='true'],");
      expect(start).toBeGreaterThanOrEqual(0);
      const open = app.indexOf('{', start);
      const selectors = app.slice(start, open);
      for (const selector of [
        ".b-segmented__item[aria-selected='true']",
        ".b-segmented__item[aria-checked='true']",
        ".b-segmented__item[aria-pressed='true']",
        '.b-segmented__item.is-active',
        '.b-segmented__item--active',
        '.b-segmented__btn--active',
      ]) {
        expect(selectors).toContain(selector);
      }
      const body = app.slice(open + 1, app.indexOf('}', open));
      expect(body).toMatch(/background:\s*var\(--brulion-segmented-active-bg\)/);
      expect(body).toMatch(/border-color:\s*var\(--brulion-border-strong\)/);
      expect(body).toMatch(/color:\s*var\(--brulion-fg\)/);
      expect(body).toMatch(/box-shadow:/);
    });

    it('gives fields inside a modal a border, a sunken well and a focus state', () => {
      const app = css('app.css');
      const start = app.indexOf('.b-modal .b-field,');
      const open = app.indexOf('{', start);
      const selectors = app.slice(start, open);
      expect(selectors).toContain('.b-modal select:not([class])');
      expect(selectors).toContain('.b-modal textarea:not([class])');
      const body = app.slice(open + 1, app.indexOf('}', open));
      expect(body).toMatch(/border:\s*1px solid var\(--brulion-border-control\)/);
      expect(body).toMatch(/background:\s*var\(--brulion-bg-sunken\)/);
      expect(ruleBody(app, '.b-modal .b-field:focus,')).toMatch(
        /border-color:\s*var\(--brulion-focus\)/,
      );
      expect(ruleBody(app, '.b-modal-header {')).toMatch(/justify-content:\s*space-between/);
    });

    it('renders Go to date with classed fields and wrapping presets', async () => {
      await renderApp({ language: 'en' });
      fireEvent.click(screen.getAllByTestId('journal-jump-btn')[0]!);
      const dialog = await screen.findByTestId('journal-jump-dialog');
      expect(within(dialog).getByRole('heading', { name: 'Go to date' })).toHaveClass(
        'jv-jump__title',
      );
      expect(within(dialog).getByTestId('journal-jump-date-input')).toHaveClass('b-field');
      expect(within(dialog).getByTestId('journal-jump-text-input')).toHaveClass('b-field');
      const presets = within(dialog).getByTestId('journal-jump-presets');
      expect(presets).toHaveClass('jv-jump__presets');
      expect(within(presets).getAllByRole('button')).toHaveLength(6);
      expect(css('views-parity-m10a.css')).toContain('.b-modal .jv-jump {');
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
        // No camelCase identifier ("newTab", "qrCode") and no bare lower-case id ("rename").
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
      ['en', 'Extensions', 'Luau console', 'brulion.search("workout")'],
      ['de', 'Erweiterungen', 'Luau-Konsole', 'brulion.search("training")'],
      ['pl', 'Rozszerzenia', 'Konsola Luau', 'brulion.search("trening")'],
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

    it('keeps the browser Gym wording free of the Luau file name in every language', () => {
      for (const dict of [en, pl, de]) {
        for (const key of ['gymQuickSubtitleWeb', 'gymQuickSubtitleLiveWeb', 'gymQuickMissingWeb'] as const) {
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
      expect(tabs).toHaveClass('shell-inspector__tabs');
      expect(within(tabs).getAllByRole('tab').map((t) => t.textContent)).toEqual([
        'Gliederung',
        'Links',
        'Notizen',
        'Tag',
        'Graph',
        'Stapel',
      ]);

      const rule = ruleBody(css('app.css'), '.shell-inspector__tabs .b-segmented__item {');
      expect(rule).toMatch(/flex:\s*1 1 auto/);
      expect(rule).toMatch(/min-width:\s*0/);
      expect(rule).toMatch(/white-space:\s*nowrap/);
      expect(rule).toMatch(/padding:\s*0 5px/);
    });
  });

  describe('m14-UI: browser build', () => {
    it('suggests browser paths for a new notebook', () => {
      expect(WEB_VAULT_BASE_PATH).toBe('/brulion-notebooks');
      expect(deriveVaultParentDir('', false, true)).toBe('/brulion-notebooks');
      expect(deriveVaultParentDir('demo', false, true)).toBe('/brulion-notebooks');
      expect(deriveVaultParentDir('/brulion-notebooks/demo', false, true)).toBe('/brulion-notebooks');
      expect(buildSuggestedVaultPath('', 'zażółć', false, true)).toBe('/brulion-notebooks/zażółć');
      // Desktop and Android keep their own defaults.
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
