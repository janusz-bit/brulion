import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('Phase 9 M4 Shell Modals & Overlays', () => {
  describe('VaultSwitcherModal', () => {
    it('opens from PageTree vault button, lists recent vaults, and switches active vault on one click', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      const vaultBtn = screen.getByTestId('pagetree-vault-btn');
      expect(vaultBtn).toHaveTextContent('Brulion roboczy');
      fireEvent.click(vaultBtn);

      const modal = await screen.findByTestId('vault-switcher-modal');
      expect(within(modal).getByText('~/Brulion')).toBeInTheDocument();
      expect(within(modal).getByText('Syncthing')).toBeInTheDocument();
      expect(within(modal).getByText('Notatki prywatne')).toBeInTheDocument();

      fireEvent.click(within(modal).getByTestId('vault-row-~/Dokumenty/Prywatne'));

      await waitFor(() => {
        expect(screen.queryByTestId('vault-switcher-modal')).not.toBeInTheDocument();
        expect(screen.getByTestId('pagetree-vault-btn')).toHaveTextContent('Notatki prywatne');
      });
      expect(screen.getByText('Przełączono brulion: Notatki prywatne')).toBeInTheDocument();
    });

    it('creates a new notebook from the inline form and activates it', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport({ platform: 'linux' }));
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
      const modal = await screen.findByTestId('vault-switcher-modal');

      const nameInput = within(modal).getByLabelText('Nazwa brulionu');
      const pathInput = within(modal).getByLabelText('Ścieżka folderu');
      fireEvent.change(nameInput, { target: { value: 'Projekty 2027' } });
      expect(pathInput).toHaveValue('~/Brulion/projekty-2027');

      fireEvent.change(pathInput, { target: { value: '~/Notatki/projekty-2027' } });
      fireEvent.submit(within(modal).getByTestId('vault-create-form'));

      await waitFor(() => {
        expect(screen.queryByTestId('vault-switcher-modal')).not.toBeInTheDocument();
        expect(screen.getByTestId('pagetree-vault-btn')).toHaveTextContent('Projekty 2027');
      });

      const status = await client.call('vault.status', {});
      expect(status.name).toBe('Projekty 2027');
      expect(status.path).toBe('~/Notatki/projekty-2027');
    });

    it('opens VaultSwitcherModal from MobileChrome drawer and via Command Palette', async () => {
      setViewportWidth(390);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      fireEvent.click(screen.getByRole('button', { name: 'Otwórz menu nawigacji' }));
      const drawer = await screen.findByTestId('mobile-drawer');
      fireEvent.click(within(drawer).getByTestId('mobile-vault-btn'));

      await screen.findByTestId('vault-switcher-modal');
      fireEvent.keyDown(window, { key: 'Escape' });
      expect(screen.queryByTestId('vault-switcher-modal')).not.toBeInTheDocument();

      // Reopen via Command Palette
      fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
      const input = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
      fireEvent.change(input, { target: { value: 'przelacz' } });
      fireEvent.keyDown(input, { key: 'Enter' });

      await screen.findByTestId('vault-switcher-modal');
    });

    it('opens VaultSwitcherModal from desktop Rail brand mark and SettingsView Vault section', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      fireEvent.click(screen.getByTestId('rail-vault-btn'));
      await screen.findByTestId('vault-switcher-modal');
      fireEvent.keyDown(window, { key: 'Escape' });
      expect(screen.queryByTestId('vault-switcher-modal')).not.toBeInTheDocument();

      fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }));
      const settings = await screen.findByTestId('settings-view');
      fireEvent.click(within(settings).getByRole('button', { name: 'Brulion' }));
      fireEvent.click(within(settings).getByRole('button', { name: 'Przełącz / utwórz brulion' }));
      await screen.findByTestId('vault-switcher-modal');
    });
  });

  describe('GlobalReplaceModal (Ctrl+Shift+H)', () => {
    it('opens with Ctrl+Shift+H, shows debounced grouped diff preview, supports per-page checkboxes, and applies replacements with toast', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      fireEvent.keyDown(window, { key: 'H', ctrlKey: true, shiftKey: true });
      const modal = await screen.findByTestId('global-replace-modal');

      const findInput = within(modal).getByLabelText('Znajdź w całym brulionie…');
      const replaceInput = within(modal).getByLabelText('Zamień na…');

      fireEvent.change(findInput, { target: { value: 'Tauri' } });
      fireEvent.change(replaceInput, { target: { value: 'Tauri2' } });

      const summary = await within(modal).findByTestId('replace-summary-bar');
      expect(summary).toHaveTextContent(/4 trafienia na 3 stronach/);

      const tauriCard = await within(modal).findByTestId('replace-file-page-tauri');
      expect(tauriCard).toHaveTextContent('Tauri2');

      // Deselect journal page so only remaining selected pages get replaced
      const journalCard = within(modal).getByTestId('replace-file-journal-2026-12-07');
      const journalCheckbox = within(journalCard).getByRole('checkbox');
      fireEvent.click(journalCheckbox);
      expect(journalCheckbox).not.toBeChecked();

      fireEvent.click(within(modal).getByTestId('replace-apply-btn'));
      fireEvent.click(await screen.findByTestId('replace-confirm-btn'));

      await waitFor(() => {
        expect(screen.getByText(/Zamieniono \d+ wystąpienia na \d+ stronach/)).toBeInTheDocument();
      });

      const updatedTauri = await client.call('page.read', { pageId: 'page-tauri' });
      expect(updatedTauri.content).toContain('Tauri2');

      // Excluded journal page kept original text
      const untouchedJournal = await client.call('page.read', { pageId: 'journal-2026-12-07' });
      expect(untouchedJournal.content).toContain('Tauri v2');
      expect(untouchedJournal.content).not.toContain('Tauri2');
    });

    it('supports case-sensitive and regex toggles and shows an error for invalid regex', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      fireEvent.keyDown(window, { key: 'h', ctrlKey: true, shiftKey: true });
      const modal = await screen.findByTestId('global-replace-modal');

      const caseToggle = within(modal).getByTestId('replace-toggle-case');
      const regexToggle = within(modal).getByTestId('replace-toggle-regex');
      const findInput = within(modal).getByLabelText('Znajdź w całym brulionie…');

      fireEvent.click(caseToggle);
      expect(caseToggle).toHaveAttribute('aria-pressed', 'true');
      fireEvent.change(findInput, { target: { value: 'TAURI_ONLY_UPPER' } });
      await waitFor(() => {
        expect(within(modal).getByText('Brak dopasowań dla „TAURI_ONLY_UPPER”')).toBeInTheDocument();
      });

      fireEvent.click(regexToggle);
      expect(regexToggle).toHaveAttribute('aria-pressed', 'true');
      fireEvent.change(findInput, { target: { value: '[invalid-regex' } });

      const err = await within(modal).findByTestId('replace-error');
      expect(err).toBeInTheDocument();
      expect(within(modal).getByTestId('replace-apply-btn')).toBeDisabled();
    });

    it('opens GlobalReplaceModal from SearchView, via Command Palette, and documents Ctrl+Shift+H in ShortcutsModal', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      // Open from SearchView
      fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Szukaj' }));
      const searchView = await screen.findByTestId('search-view');
      fireEvent.click(within(searchView).getByTestId('search-open-replace-btn'));
      await screen.findByTestId('global-replace-modal');
      fireEvent.keyDown(window, { key: 'Escape' });

      // Open via Command Palette
      fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
      const paletteInput = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
      fireEvent.change(paletteInput, { target: { value: 'zamien' } });
      fireEvent.keyDown(paletteInput, { key: 'Enter' });
      await screen.findByTestId('global-replace-modal');
      fireEvent.keyDown(window, { key: 'Escape' });

      // Listed in ShortcutsModal
      fireEvent.keyDown(window, { key: '?' });
      const shortcuts = await screen.findByTestId('shortcuts-modal');
      expect(within(shortcuts).getByText('Globalne szukaj i zamień')).toBeInTheDocument();
    });

    it('supports Select all / Deselect all toggle disabling Replace all when zero pages are selected', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      fireEvent.keyDown(window, { key: 'h', ctrlKey: true, shiftKey: true });
      const modal = await screen.findByTestId('global-replace-modal');
      const findInput = within(modal).getByLabelText('Znajdź w całym brulionie…');

      fireEvent.change(findInput, { target: { value: 'Nocny' } });
      await within(modal).findByTestId('replace-summary-bar');

      const applyBtn = within(modal).getByTestId('replace-apply-btn');
      expect(applyBtn).not.toBeDisabled();

      fireEvent.click(within(modal).getByRole('button', { name: 'Odznacz wszystkie' }));
      expect(applyBtn).toBeDisabled();

      fireEvent.click(within(modal).getByRole('button', { name: 'Zaznacz wszystkie' }));
      expect(applyBtn).not.toBeDisabled();
    });
  });

  describe('LockScreenOverlay', () => {
    it('locks from StatusBar, blocks shortcuts while locked, reports error on wrong passphrase, and unlocks with "brulion"', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      fireEvent.click(screen.getByTestId('statusbar-lock-btn'));
      const overlay = await screen.findByTestId('lock-screen-overlay');
      expect(within(overlay).getByText('Szyfrowany brulion')).toBeInTheDocument();
      expect(within(overlay).getByTestId('lock-demo-hint')).toHaveTextContent('brulion');

      // Global shortcuts are ignored while locked
      fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
      expect(screen.queryByLabelText('Wpisz polecenie lub nazwę strony…')).not.toBeInTheDocument();

      const input = within(overlay).getByLabelText('Hasło odblokowujące');
      fireEvent.change(input, { target: { value: 'bad-pass' } });
      fireEvent.submit(input.closest('form')!);

      const err = await within(overlay).findByTestId('lock-error');
      expect(err).toHaveTextContent('Nieprawidłowe hasło');

      // Toggle passphrase visibility
      fireEvent.click(within(overlay).getByRole('button', { name: 'Pokaż hasło' }));
      expect(input).toHaveAttribute('type', 'text');

      // Enter correct passphrase "brulion"
      fireEvent.change(input, { target: { value: 'brulion' } });
      fireEvent.submit(input.closest('form')!);

      await waitFor(() => {
        expect(screen.queryByTestId('lock-screen-overlay')).not.toBeInTheDocument();
      });
    });

    it('can be triggered from SettingsView Vault section and Command Palette', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      // Lock from SettingsView -> Vault
      fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }));
      const settings = await screen.findByTestId('settings-view');
      fireEvent.click(within(settings).getByRole('button', { name: 'Brulion' }));
      const vaultSection = await within(settings).findByTestId('settings-vault-section');
      fireEvent.click(within(vaultSection).getByTestId('settings-lock-btn'));

      const overlay = await screen.findByTestId('lock-screen-overlay');
      const input = within(overlay).getByLabelText('Hasło odblokowujące');
      fireEvent.change(input, { target: { value: 'brulion' } });
      fireEvent.submit(input.closest('form')!);
      await waitFor(() => {
        expect(screen.queryByTestId('lock-screen-overlay')).not.toBeInTheDocument();
      });

      // Lock via Command Palette
      fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
      const paletteInput = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
      fireEvent.change(paletteInput, { target: { value: 'zablokuj' } });
      fireEvent.keyDown(paletteInput, { key: 'Enter' });

      await screen.findByTestId('lock-screen-overlay');
    });

    it('renders LockScreenOverlay immediately when vault starts locked', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport({ startLocked: true }));
      render(<App client={client} />);

      await screen.findByTestId('lock-screen-overlay');
    });
  });

  describe('NotificationCenterPopover', () => {
    it('shows unread count badge in StatusBar, opens popover, navigates on item click, and marks all read', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      const badge = screen.getByTestId('statusbar-notifications-badge');
      expect(badge).toHaveTextContent('3');

      fireEvent.click(screen.getByTestId('statusbar-notifications-btn'));
      const popover = await screen.findByTestId('notification-center-popover');
      expect(within(popover).getByTestId('notif-unread-badge')).toHaveTextContent('3 nieprzeczytane');

      // Click agent notification -> navigates to AgentsView and closes popover
      fireEvent.click(within(popover).getByTestId('notification-item-notif-2'));
      await screen.findByTestId('agents-view');
      expect(screen.queryByTestId('notification-center-popover')).not.toBeInTheDocument();

      // Reopen and mark all read
      fireEvent.click(screen.getByTestId('statusbar-notifications-btn'));
      const reopened = await screen.findByTestId('notification-center-popover');
      fireEvent.click(within(reopened).getByTestId('notif-mark-all-read-btn'));

      await waitFor(() => {
        expect(screen.queryByTestId('statusbar-notifications-badge')).not.toBeInTheDocument();
        expect(within(reopened).getByTestId('notif-unread-badge')).toHaveTextContent(
          'Wszystkie przeczytane',
        );
      });
    });

    it('shows mobile bell badge in MobileChrome and opens mobile popover', async () => {
      setViewportWidth(390);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      expect(screen.getByTestId('mobile-notifications-badge')).toHaveTextContent('3');
      fireEvent.click(screen.getByTestId('mobile-notifications-btn'));

      const popover = await screen.findByTestId('notification-center-popover');
      expect(popover.className).toContain('notif-popover--mobile');

      fireEvent.keyDown(window, { key: 'Escape' });
      expect(screen.queryByTestId('notification-center-popover')).not.toBeInTheDocument();
    });

    it('opens NotificationCenterPopover via Command Palette and navigates to Attachments on system notification click', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport());
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
      const paletteInput = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
      fireEvent.change(paletteInput, { target: { value: 'powiadomienia' } });
      fireEvent.keyDown(paletteInput, { key: 'Enter' });

      const popover = await screen.findByTestId('notification-center-popover');
      fireEvent.click(within(popover).getByTestId('notification-item-notif-5'));

      await screen.findByTestId('attachments-view');
    });
  });

  describe('Phase 9 M4 i18n (EN & DE)', () => {
    it('renders complete English and German translations across M4 modals and overlays', async () => {
      setViewportWidth(1280);
      const client = new BrulionClient(createMockTransport({ language: 'en' }));
      render(<App client={client} />);
      await screen.findByTestId('journal-view');

      // English checks
      const rail = screen.getByTestId('desktop-rail');
      expect(within(rail).getByRole('button', { name: 'Attachments' })).toBeInTheDocument();

      fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
      const enVault = await screen.findByTestId('vault-switcher-modal');
      expect(within(enVault).getByText('Create new notebook')).toBeInTheDocument();
      fireEvent.keyDown(window, { key: 'Escape' });

      fireEvent.keyDown(window, { key: 'H', ctrlKey: true, shiftKey: true });
      const enReplace = await screen.findByTestId('global-replace-modal');
      expect(within(enReplace).getByText('Global search & replace')).toBeInTheDocument();
      fireEvent.keyDown(window, { key: 'Escape' });

      fireEvent.click(screen.getByTestId('statusbar-notifications-btn'));
      const enNotif = await screen.findByTestId('notification-center-popover');
      expect(within(enNotif).getByText('Mark all read')).toBeInTheDocument();
      fireEvent.keyDown(window, { key: 'Escape' });

      // Switch to German via Settings
      fireEvent.click(within(rail).getByRole('button', { name: 'Settings' }));
      const settings = await screen.findByTestId('settings-view');
      fireEvent.click(within(settings).getByRole('button', { name: 'Language' }));
      fireEvent.click(within(settings).getByRole('button', { name: /Deutsch/ }));

      await waitFor(() => {
        expect(within(rail).getByRole('button', { name: 'Anhänge' })).toBeInTheDocument();
      });

      fireEvent.keyDown(window, { key: 'H', ctrlKey: true, shiftKey: true });
      const deReplace = await screen.findByTestId('global-replace-modal');
      expect(within(deReplace).getByText('Global suchen & ersetzen')).toBeInTheDocument();
      fireEvent.keyDown(window, { key: 'Escape' });

      fireEvent.click(screen.getByTestId('statusbar-lock-btn'));
      const deLock = await screen.findByTestId('lock-screen-overlay');
      expect(within(deLock).getByText('Notizbuch gesperrt')).toBeInTheDocument();
      expect(within(deLock).getByText('Verschlüsseltes Notizbuch')).toBeInTheDocument();
    });
  });
});
