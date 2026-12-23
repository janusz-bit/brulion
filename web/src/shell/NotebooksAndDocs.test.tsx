import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { resolvePageByWikilink } from './fuzzy';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('Notebooks management & built-in offline Documentation', () => {
  it('creates, removes from list, deletes from disk, and handles deleting the last notebook on desktop', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ platform: 'linux' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // 1. Create a new notebook
    fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
    const modal = await screen.findByTestId('vault-switcher-modal');
    fireEvent.change(within(modal).getByLabelText('Nazwa brulionu'), {
      target: { value: 'Projekty' },
    });
    fireEvent.submit(within(modal).getByTestId('vault-create-form'));
    await waitFor(() => {
      expect(screen.queryByTestId('vault-switcher-modal')).not.toBeInTheDocument();
      expect(screen.getByTestId('pagetree-vault-btn')).toHaveTextContent('Projekty');
    });

    // 2. Remove an inactive notebook from list only
    fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
    const reopened = await screen.findByTestId('vault-switcher-modal');
    fireEvent.click(within(reopened).getByTestId('vault-delete-btn-~/Dokumenty/Prywatne'));
    const confirm = await within(reopened).findByTestId('vault-delete-confirm');
    expect(within(confirm).getByTestId('vault-remove-from-list-btn')).toBeInTheDocument();
    expect(within(confirm).getByTestId('vault-delete-files-btn')).toBeInTheDocument();

    fireEvent.click(within(confirm).getByTestId('vault-remove-from-list-btn'));
    await waitFor(() => {
      expect(
        within(reopened).queryByTestId('vault-row-~/Dokumenty/Prywatne'),
      ).not.toBeInTheDocument();
    });
    expect(screen.getByText('Usunięto z listy: Notatki prywatne')).toBeInTheDocument();

    // 3. Delete the active notebook from disk -> auto-switches to remaining notebook
    fireEvent.click(within(reopened).getByTestId('vault-delete-btn-~/Brulion/projekty'));
    const confirmActive = await within(reopened).findByTestId('vault-delete-confirm');
    fireEvent.click(within(confirmActive).getByTestId('vault-delete-files-btn'));

    await waitFor(() => {
      expect(
        within(reopened).queryByTestId('vault-row-~/Brulion/projekty'),
      ).not.toBeInTheDocument();
      expect(screen.getByTestId('pagetree-vault-btn')).toHaveTextContent('Brulion roboczy');
    });

    // 4. Delete the last remaining notebook -> modal stays open with empty state
    fireEvent.click(within(reopened).getByTestId('vault-delete-btn-~/Brulion'));
    const confirmLast = await within(reopened).findByTestId('vault-delete-confirm');
    fireEvent.click(within(confirmLast).getByTestId('vault-delete-files-btn'));

    await within(reopened).findByTestId('vault-list-empty');
    expect(screen.getByTestId('vault-switcher-modal')).toBeInTheDocument();

    // 5. Creating a fresh notebook immediately restores workspace
    fireEvent.change(within(reopened).getByLabelText('Nazwa brulionu'), {
      target: { value: 'Nowy start' },
    });
    fireEvent.submit(within(reopened).getByTestId('vault-create-form'));
    await waitFor(() => {
      expect(screen.queryByTestId('vault-switcher-modal')).not.toBeInTheDocument();
      expect(screen.getByTestId('pagetree-vault-btn')).toHaveTextContent('Nowy start');
    });
  });

  it('says nothing was opened or deleted when the user stays with a text that is not saved', async () => {
    setViewportWidth(1280);
    const initial = useAppStore.getState();
    render(<App client={new BrulionClient(createMockTransport({ platform: 'linux' }))} />);
    await screen.findByTestId('journal-view');
    const answers = {
      openVault: vi.fn(async () => false),
      createVault: vi.fn(async () => false),
      deleteVault: vi.fn(async () => null),
    };
    useAppStore.setState(answers);
    try {
      fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
      const modal = await screen.findByTestId('vault-switcher-modal');
      const isIdle = () =>
        waitFor(() => expect(within(modal).getByTestId('vault-open-docs-btn')).toBeEnabled());

      fireEvent.click(within(modal).getByTestId('vault-row-~/Dokumenty/Prywatne'));
      await isIdle();
      fireEvent.change(within(modal).getByLabelText('Nazwa brulionu'), {
        target: { value: 'Żółty zeszyt' },
      });
      fireEvent.submit(within(modal).getByTestId('vault-create-form'));
      await isIdle();
      fireEvent.click(within(modal).getByTestId('vault-delete-btn-~/Brulion'));
      fireEvent.click(within(modal).getByTestId('vault-delete-files-btn'));
      await isIdle();
      expect(within(modal).getByLabelText('Nazwa brulionu')).toHaveValue('Żółty zeszyt');
      expect(within(modal).getByTestId('vault-delete-confirm')).toBeInTheDocument();

      act(() => useAppStore.getState().setVaultSwitcherOpen(false));
      await act(() => useAppStore.getState().navigate({ destination: 'settings' }));
      const settings = await screen.findByTestId('settings-view');
      fireEvent.click(within(settings).getByRole('button', { name: 'Brulion' }));
      fireEvent.click(await screen.findByTestId('settings-vault-delete-btn-~/Brulion'));
      fireEvent.click(screen.getByTestId('settings-vault-delete-files-btn'));
      await waitFor(() =>
        expect(screen.getByTestId('settings-vault-delete-files-btn')).toBeEnabled(),
      );

      expect(answers.openVault).toHaveBeenCalledOnce();
      expect(answers.createVault).toHaveBeenCalledOnce();
      expect(answers.deleteVault).toHaveBeenCalledTimes(2);
      expect(useAppStore.getState().toasts).toEqual([]);
    } finally {
      const { openVault, createVault, deleteVault } = initial;
      useAppStore.setState({ openVault, createVault, deleteVault });
    }
  });

  it('shows browser-appropriate delete confirmation on web platform', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ platform: 'web' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
    const modal = await screen.findByTestId('vault-switcher-modal');

    fireEvent.click(within(modal).getByTestId('vault-delete-btn-~/Dokumenty/Prywatne'));
    const confirm = await within(modal).findByTestId('vault-delete-confirm');
    expect(within(confirm).queryByTestId('vault-remove-from-list-btn')).not.toBeInTheDocument();
    expect(within(confirm).getByTestId('vault-delete-files-btn')).toHaveTextContent(
      'Usuń notatnik',
    );

    fireEvent.click(within(confirm).getByTestId('vault-delete-files-btn'));
    await waitFor(() => {
      expect(
        within(modal).queryByTestId('vault-row-~/Dokumenty/Prywatne'),
      ).not.toBeInTheDocument();
    });
  });

  it('opens built-in Documentation from VaultSwitcherModal, Rail, Shortcut, Settings, Command Palette, and returns to notebook', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ platform: 'linux' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open via VaultSwitcherModal
    fireEvent.click(screen.getByTestId('pagetree-vault-btn'));
    const modal = await screen.findByTestId('vault-switcher-modal');
    expect(within(modal).getByTestId('vault-docs-section')).toBeInTheDocument();
    fireEvent.click(within(modal).getByTestId('vault-open-docs-btn'));

    // Documentation banner & welcome page appear
    const banner = await screen.findByTestId('docs-vault-banner');
    expect(within(banner).getByText('Dokumentacja Brulionu')).toBeInTheDocument();
    expect(screen.getByTestId('pagetree-vault-btn')).toHaveTextContent('Dokumentacja Brulionu');
    await screen.findByTestId('page-view');

    // Return via banner button
    fireEvent.click(within(banner).getByTestId('docs-back-to-vault-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('docs-vault-banner')).not.toBeInTheDocument();
      expect(screen.getByTestId('pagetree-vault-btn')).toHaveTextContent('Brulion roboczy');
    });

    // Toggle open and closed via Ctrl+Shift+B
    fireEvent.keyDown(window, { key: 'B', ctrlKey: true, shiftKey: true });
    await screen.findByTestId('docs-vault-banner');
    fireEvent.keyDown(window, { key: 'b', ctrlKey: true, shiftKey: true });
    await waitFor(() => {
      expect(screen.queryByTestId('docs-vault-banner')).not.toBeInTheDocument();
    });

    // Open via desktop Rail button
    fireEvent.click(screen.getByTestId('rail-docs-btn'));
    await screen.findByTestId('docs-vault-banner');
    fireEvent.click(screen.getByTestId('rail-docs-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('docs-vault-banner')).not.toBeInTheDocument();
    });

    // Open via Command Palette
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const paletteInput = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
    fireEvent.change(paletteInput, { target: { value: 'dokumentacja' } });
    fireEvent.keyDown(paletteInput, { key: 'Enter' });
    await screen.findByTestId('docs-vault-banner');

    // Open ShortcutsModal and verify Ctrl+Shift+B is listed
    fireEvent.keyDown(window, { key: '?' });
    const shortcuts = await screen.findByTestId('shortcuts-modal');
    expect(
      within(shortcuts).getByText('Dokumentacja Brulionu / powrót do notatnika'),
    ).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });

    // Return to user vault, then open Documentation from Settings -> About and delete a vault in Settings -> Vault
    fireEvent.click(screen.getByTestId('docs-back-to-vault-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('docs-vault-banner')).not.toBeInTheDocument();
    });

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
    );
    const settings = await screen.findByTestId('settings-view');

    fireEvent.click(within(settings).getByRole('button', { name: 'Brulion' }));
    const vaultSection = await within(settings).findByTestId('settings-vault-section');
    fireEvent.click(within(vaultSection).getByTestId('settings-vault-delete-btn-~/Dokumenty/Prywatne'));
    const settingsConfirm = await within(vaultSection).findByTestId('settings-vault-delete-confirm');
    fireEvent.click(within(settingsConfirm).getByTestId('settings-vault-remove-from-list-btn'));
    await waitFor(() => {
      expect(
        within(vaultSection).queryByTestId('settings-vault-delete-btn-~/Dokumenty/Prywatne'),
      ).not.toBeInTheDocument();
    });

    fireEvent.click(within(settings).getByRole('button', { name: 'O aplikacji' }));
    const aboutSection = await within(settings).findByTestId('settings-about-section');
    fireEvent.click(within(aboutSection).getByTestId('settings-about-docs-btn'));
    await screen.findByTestId('docs-vault-banner');
  }, 20_000);

  it('exposes built-in Documentation from MobileChrome drawer and overflow menu on phone width', async () => {
    setViewportWidth(390);
    const client = new BrulionClient(createMockTransport({ platform: 'android' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open via mobile drawer
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByTestId('mobile-drawer-docs-btn'));
    await screen.findByTestId('docs-vault-banner');

    // Return via mobile overflow menu
    fireEvent.click(screen.getByTestId('mobile-overflow-btn'));
    const menu = await screen.findByTestId('mobile-overflow-menu');
    fireEvent.click(within(menu).getByTestId('mobile-overflow-docs-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('docs-vault-banner')).not.toBeInTheDocument();
    });
  });

  it('resolves wikilinks with headings, .md suffix, and filename stems cleanly', () => {
    const pages = [
      { id: 'Spis treści.md', title: 'Dokumentacja Brulionu', path: 'Spis treści.md' },
      { id: 'Linki.md', title: 'Linki, tagi i graf', path: 'Linki.md' },
      { id: 'guides/Start.md', title: 'Start Guide', path: 'guides/Start.md' },
    ];

    expect(resolvePageByWikilink(pages, 'Spis treści')?.id).toBe('Spis treści.md');
    expect(resolvePageByWikilink(pages, 'Spis treści.md')?.id).toBe('Spis treści.md');
    expect(resolvePageByWikilink(pages, 'Linki#Wikilinki')?.id).toBe('Linki.md');
    expect(resolvePageByWikilink(pages, 'Linki, tagi i graf^b12')?.id).toBe('Linki.md');
    expect(resolvePageByWikilink(pages, 'Start')?.id).toBe('guides/Start.md');
    expect(resolvePageByWikilink(pages, 'guides/Start')?.id).toBe('guides/Start.md');
    expect(resolvePageByWikilink(pages, '#same-page-anchor')).toBeUndefined();
  });
});
