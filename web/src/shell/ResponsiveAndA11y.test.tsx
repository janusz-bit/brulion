import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  NOCNY2_CSS_VARS,
  PAPIER2_CSS_VARS,
} from '@/rpc';

function setViewportSize(width: number, height: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  Object.defineProperty(window, 'innerHeight', {
    writable: true,
    configurable: true,
    value: height,
  });
  fireEvent(window, new Event('resize'));
}

describe('Responsive viewport breakpoints, theme tokens & modal accessibility', () => {
  it('renders Phone breakpoint (390×844) with Mobile App Bar, floating 4-item pill, and drawer open/close via scrim & Escape', async () => {
    setViewportSize(390, 844);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    const shell = screen.getByTestId('app-shell');
    expect(shell).toHaveAttribute('data-viewport', 'phone');
    expect(screen.getByTestId('mobile-appbar')).toBeInTheDocument();

    const pill = screen.getByTestId('mobile-pill');
    expect(pill).toBeInTheDocument();
    const pillButtons = within(pill).getAllByRole('button');
    expect(pillButtons).toHaveLength(4);
    expect(pillButtons[0]).toHaveAttribute('aria-current', 'page');

    // Desktop-only chrome stays hidden on phone
    expect(screen.queryByTestId('desktop-rail')).not.toBeInTheDocument();
    expect(screen.queryByTestId('page-tree')).not.toBeInTheDocument();
    expect(screen.queryByTestId('tab-strip')).not.toBeInTheDocument();
    expect(screen.queryByTestId('status-bar')).not.toBeInTheDocument();

    // Open left drawer and close it via Escape
    const openMenuBtn = screen.getByRole('button', { name: 'Otwórz menu nawigacji' });
    fireEvent.click(openMenuBtn);
    expect(screen.getByTestId('mobile-drawer')).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('mobile-drawer')).not.toBeInTheDocument();
    });

    // Reopen left drawer and close via scrim mousedown
    fireEvent.click(openMenuBtn);
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.mouseDown(drawer.parentElement!);
    await waitFor(() => {
      expect(screen.queryByTestId('mobile-drawer')).not.toBeInTheDocument();
    });

    // Open right inspector drawer and close via Escape
    const openInspectorBtns = screen.getAllByRole('button', { name: 'Otwórz inspektor' });
    fireEvent.click(openInspectorBtns[0]!);
    expect(screen.getByTestId('mobile-inspector')).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByTestId('mobile-inspector')).not.toBeInTheDocument();
    });
  });

  it('renders Tablet breakpoint (820×1180) with fixed narrow rail and unobstructed reading sheet', async () => {
    setViewportSize(820, 1180);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    const shell = screen.getByTestId('app-shell');
    expect(shell).toHaveAttribute('data-viewport', 'tablet');

    const rail = screen.getByTestId('desktop-rail');
    expect(rail.className).toContain('shell-rail--tablet');
    expect(rail).toHaveAttribute('data-expanded', 'false');

    // Tablet rail stays compact even on pointer hover
    fireEvent.pointerEnter(rail);
    expect(rail).toHaveAttribute('data-expanded', 'false');

    // Neither mobile pill chrome nor desktop multi-column sidebars appear on tablet
    expect(screen.queryByTestId('mobile-appbar')).not.toBeInTheDocument();
    expect(screen.queryByTestId('mobile-pill')).not.toBeInTheDocument();
    expect(screen.queryByTestId('page-tree')).not.toBeInTheDocument();
    expect(screen.queryByTestId('tab-strip')).not.toBeInTheDocument();
    expect(screen.queryByTestId('inspector')).not.toBeInTheDocument();
    expect(screen.queryByTestId('status-bar')).not.toBeInTheDocument();

    // Navigation from tablet rail switches main landmark cleanly
    fireEvent.click(within(rail).getByRole('button', { name: 'Zadania' }));
    await screen.findByTestId('tasks-view');
    expect(screen.getByRole('main')).toHaveAttribute('aria-label', 'Zadania');
  });

  it('renders Desktop breakpoint (1440×900) with full chrome, Ctrl+\\ inspector toggle, F8 focus mode, and live resize transitions', async () => {
    setViewportSize(1440, 900);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    const shell = screen.getByTestId('app-shell');
    expect(shell).toHaveAttribute('data-viewport', 'desktop');
    expect(screen.getByTestId('desktop-rail')).toBeInTheDocument();
    expect(screen.getByTestId('page-tree')).toBeInTheDocument();
    expect(screen.getByTestId('tab-strip')).toBeInTheDocument();
    expect(screen.getByTestId('inspector')).toBeInTheDocument();
    expect(screen.getByTestId('status-bar')).toBeInTheDocument();
    expect(screen.getByRole('main')).toHaveAttribute('aria-label', 'Dziennik');

    // Ctrl+\ toggles inspector off and on
    fireEvent.keyDown(window, { key: '\\', ctrlKey: true });
    expect(screen.queryByTestId('inspector')).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: '\\', ctrlKey: true });
    expect(screen.getByTestId('inspector')).toBeInTheDocument();

    // F8 enters Focus Mode hiding chrome; Escape exits Focus Mode
    fireEvent.keyDown(window, { key: 'F8' });
    expect(shell).toHaveAttribute('data-focus-mode', 'true');
    expect(screen.queryByTestId('desktop-rail')).not.toBeInTheDocument();
    expect(screen.queryByTestId('page-tree')).not.toBeInTheDocument();
    expect(screen.queryByTestId('tab-strip')).not.toBeInTheDocument();
    expect(screen.queryByTestId('inspector')).not.toBeInTheDocument();
    expect(screen.queryByTestId('status-bar')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Wyjdź z trybu skupienia' })).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(shell).toHaveAttribute('data-focus-mode', 'false');
    expect(screen.getByTestId('desktop-rail')).toBeInTheDocument();
    expect(screen.getByTestId('status-bar')).toBeInTheDocument();

    // Live resize transitions across Desktop -> Tablet -> Phone -> Desktop
    setViewportSize(820, 1180);
    await waitFor(() => {
      expect(shell).toHaveAttribute('data-viewport', 'tablet');
    });
    expect(screen.queryByTestId('status-bar')).not.toBeInTheDocument();

    setViewportSize(390, 844);
    await waitFor(() => {
      expect(shell).toHaveAttribute('data-viewport', 'phone');
    });
    expect(screen.getByTestId('mobile-pill')).toBeInTheDocument();

    setViewportSize(1440, 900);
    await waitFor(() => {
      expect(shell).toHaveAttribute('data-viewport', 'desktop');
    });
    expect(screen.getByTestId('status-bar')).toBeInTheDocument();
  });

  it('toggles Nocny 2 (dark) and Papier 2 (light) themes and synchronizes --brulion-* CSS custom properties on document.documentElement', async () => {
    setViewportSize(1440, 900);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    const root = document.documentElement;
    expect(root.dataset.theme).toBe('dark');
    expect(root.style.colorScheme).toBe('dark');
    expect(root.style.getPropertyValue('--brulion-bg')).toBe(NOCNY2_CSS_VARS['--brulion-bg']);
    expect(root.style.getPropertyValue('--brulion-bg-rail')).toBe(NOCNY2_CSS_VARS['--brulion-bg-rail']);
    expect(root.style.getPropertyValue('--brulion-fg')).toBe(NOCNY2_CSS_VARS['--brulion-fg']);
    expect(root.style.getPropertyValue('--brulion-accent')).toBe(NOCNY2_CSS_VARS['--brulion-accent']);
    expect(root.style.getPropertyValue('--brulion-border')).toBe(NOCNY2_CSS_VARS['--brulion-border']);

    // Toggle to Papier 2 light theme via Rail theme button
    fireEvent.click(screen.getByRole('button', { name: 'Przełącz na jasny motyw' }));

    await waitFor(() => {
      expect(root.dataset.theme).toBe('light');
    });
    expect(root.style.colorScheme).toBe('light');
    expect(root.style.getPropertyValue('--brulion-bg')).toBe(PAPIER2_CSS_VARS['--brulion-bg']);
    expect(root.style.getPropertyValue('--brulion-bg-rail')).toBe(PAPIER2_CSS_VARS['--brulion-bg-rail']);
    expect(root.style.getPropertyValue('--brulion-fg')).toBe(PAPIER2_CSS_VARS['--brulion-fg']);
    expect(root.style.getPropertyValue('--brulion-accent')).toBe(PAPIER2_CSS_VARS['--brulion-accent']);
    expect(root.style.getPropertyValue('--brulion-border')).toBe(PAPIER2_CSS_VARS['--brulion-border']);

    // Toggle back to Nocny 2 dark theme
    fireEvent.click(screen.getByRole('button', { name: 'Przełącz na ciemny motyw' }));

    await waitFor(() => {
      expect(root.dataset.theme).toBe('dark');
    });
    expect(root.style.colorScheme).toBe('dark');
    expect(root.style.getPropertyValue('--brulion-bg')).toBe(NOCNY2_CSS_VARS['--brulion-bg']);
    expect(root.style.getPropertyValue('--brulion-accent')).toBe(NOCNY2_CSS_VARS['--brulion-accent']);
  });

  it('manages dialog role, initial focus, Escape closing, and focus restoration across all 5 shell modals', async () => {
    setViewportSize(1440, 900);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    // 1. CommandPalette (Ctrl+K)
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const paletteDialog = await screen.findByRole('dialog', { name: 'Paleta poleceń' });
    expect(paletteDialog).toHaveAttribute('aria-modal', 'true');
    const paletteInput = within(paletteDialog).getByLabelText('Wpisz polecenie lub nazwę strony…');
    await waitFor(() => {
      expect(paletteInput).toHaveFocus();
    });
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Paleta poleceń' })).not.toBeInTheDocument();
    });

    // 2. QuickSwitcher (Ctrl+O)
    fireEvent.keyDown(window, { key: 'o', ctrlKey: true });
    const switcherDialog = await screen.findByRole('dialog', { name: 'Szybkie przejście do strony' });
    expect(switcherDialog).toHaveAttribute('aria-modal', 'true');
    const switcherInput = within(switcherDialog).getByLabelText('Przejdź do strony…');
    await waitFor(() => {
      expect(switcherInput).toHaveFocus();
    });
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: 'Szybkie przejście do strony' }),
      ).not.toBeInTheDocument();
    });

    // 3. GlobalReplaceModal (Ctrl+Shift+H)
    fireEvent.keyDown(window, { key: 'H', ctrlKey: true, shiftKey: true });
    const replaceDialog = await screen.findByRole('dialog', { name: 'Globalne szukaj i zamień' });
    expect(replaceDialog).toHaveAttribute('aria-modal', 'true');
    const replaceFindInput = within(replaceDialog).getByLabelText('Znajdź w całym brulionie…');
    await waitFor(() => {
      expect(replaceFindInput).toHaveFocus();
    });
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: 'Globalne szukaj i zamień' }),
      ).not.toBeInTheDocument();
    });

    // 4. ShortcutsModal (?)
    fireEvent.keyDown(window, { key: '?' });
    const shortcutsDialog = await screen.findByRole('dialog', { name: 'Skróty klawiszowe' });
    expect(shortcutsDialog).toHaveAttribute('aria-modal', 'true');
    const shortcutsFilter = within(shortcutsDialog).getByLabelText('Filtruj skróty…');
    await waitFor(() => {
      expect(shortcutsFilter).toHaveFocus();
    });
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Skróty klawiszowe' })).not.toBeInTheDocument();
    });

    // 5. VaultSwitcherModal (button trigger -> focuses input -> Escape closes & restores trigger focus)
    const vaultTrigger = screen.getByTestId('pagetree-vault-btn');
    vaultTrigger.focus();
    expect(vaultTrigger).toHaveFocus();
    fireEvent.click(vaultTrigger);

    const vaultDialog = await screen.findByRole('dialog', { name: 'Bruliony' });
    expect(vaultDialog).toHaveAttribute('aria-modal', 'true');
    const vaultNameInput = within(vaultDialog).getByLabelText('Nazwa brulionu');
    await waitFor(() => {
      expect(vaultNameInput).toHaveFocus();
    });
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Bruliony' })).not.toBeInTheDocument();
    });
    expect(vaultTrigger).toHaveFocus();
  });

  it('keeps Focus Mode active when Escape closes an open modal layered on top of Focus Mode', async () => {
    setViewportSize(1440, 900);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);

    await screen.findByTestId('journal-view');

    const shell = screen.getByTestId('app-shell');
    fireEvent.keyDown(window, { key: 'F8' });
    expect(shell).toHaveAttribute('data-focus-mode', 'true');

    // Open Command Palette inside Focus Mode
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    await screen.findByRole('dialog', { name: 'Paleta poleceń' });

    // First Escape closes only the modal, keeping Focus Mode enabled
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Paleta poleceń' })).not.toBeInTheDocument();
    });
    expect(shell).toHaveAttribute('data-focus-mode', 'true');

    // Second Escape exits Focus Mode
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(shell).toHaveAttribute('data-focus-mode', 'false');
  });
});
