import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { StartView } from './StartView';

describe('StartView gives the focus back', () => {
  const initialState = useAppStore.getState();
  afterEach(() => {
    cleanup();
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
});
