import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as rpc from '@/rpc';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { StartView } from './StartView';

describe('StartView gives the focus back', () => {
  const initialState = useAppStore.getState();
  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
    useAppStore.setState(initialState, true);
    resetOverlayStackForTests();
  });

  it('to what had it when Escape closes the start screen', async () => {
    useAppStore.setState({
      startScreenOpen: false,
      vaultPath: '/vaults/moj',
      recentVaults: [{ name: 'Mój Brulion', path: '/vaults/moj', lastOpened: '2026-12-18' }],
      refreshRecentVaults: vi.fn(async () => {}),
    });
    render(
      <>
        <button type="button" data-testid="opener">
          Notatniki
        </button>
        <StartView />
      </>,
    );
    screen.getByTestId('opener').focus();
    act(() => useAppStore.setState({ startScreenOpen: true }));
    await waitFor(() => expect(screen.getByTestId('start-recent-0')).toHaveFocus());
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(screen.queryByTestId('start-view')).toBeNull();
    expect(screen.getByTestId('opener')).toHaveFocus();
  });

  it('stays open when openVault returns false and closes only when it returns true', async () => {
    const openVault = vi.fn<() => Promise<boolean>>().mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    const saveDesktopSettings = vi.fn(async () => null);
    useAppStore.setState({
      startScreenOpen: true,
      vaultPath: '/vaults/biezacy',
      recentVaults: [
        { name: 'Żółty notatnik', path: '/vaults/zolty', lastOpened: '2026-12-20', available: true },
      ],
      refreshRecentVaults: vi.fn(async () => {}),
      openVault,
      saveDesktopSettings,
    });
    render(<StartView />);

    const row = await screen.findByTestId('start-recent-0');
    fireEvent.click(row);
    await waitFor(() => expect(openVault).toHaveBeenCalledWith('/vaults/zolty'));
    expect(screen.getByTestId('start-view')).toBeInTheDocument();
    expect(saveDesktopSettings).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId('start-recent-0'));
    await waitFor(() => expect(screen.queryByTestId('start-view')).toBeNull());
    expect(openVault).toHaveBeenCalledTimes(2);
    expect(saveDesktopSettings).toHaveBeenCalledWith({ onboardingCompleted: true });
  });

  it('stays open when locating a missing vault and openVault returns false', async () => {
    vi.spyOn(rpc, 'isDesktopTauri').mockReturnValue(true);
    vi.spyOn(rpc, 'pickVaultDirectory').mockResolvedValue('/vaults/przeniesiony');
    const openVault = vi.fn<() => Promise<boolean>>().mockResolvedValue(false);
    const deleteVault = vi.fn(async () => null);
    const saveDesktopSettings = vi.fn(async () => null);
    useAppStore.setState({
      platform: 'linux',
      startScreenOpen: true,
      vaultPath: '/vaults/biezacy',
      recentVaults: [
        { name: 'Zaginiony żółw', path: '/vaults/stary', lastOpened: '2026-12-10', available: false },
      ],
      refreshRecentVaults: vi.fn(async () => {}),
      openVault,
      deleteVault,
      saveDesktopSettings,
    });
    render(<StartView />);

    fireEvent.click(await screen.findByTestId('start-recent-0'));
    fireEvent.click(await screen.findByRole('button', { name: /Locate|Wskaż/i }));
    await waitFor(() => expect(openVault).toHaveBeenCalledWith('/vaults/przeniesiony'));
    expect(screen.getByTestId('start-view')).toBeInTheDocument();
    expect(deleteVault).not.toHaveBeenCalled();
    expect(saveDesktopSettings).not.toHaveBeenCalled();
  });
});
