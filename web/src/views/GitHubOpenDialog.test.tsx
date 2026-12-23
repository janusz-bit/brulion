import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { GitHubOpenDialog } from './GitHubOpenDialog';

const FOLDER = '/home/jan/Żółte notatki';

describe('a repository cloned as a notebook', () => {
  const openVault = vi.fn(async (_path: string) => true);
  const onClose = vi.fn();

  beforeEach(async () => {
    await useAppStore
      .getState()
      .bootstrap(new BrulionClient(createMockTransport({ language: 'en', platform: 'linux' })));
    openVault.mockClear();
    onClose.mockClear();
    useAppStore.setState({ openVault });
    Object.assign(window, {
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } },
        invoke: async (command: string) =>
          command === 'github_clone_as_vault'
            ? { ok: true, vaultPath: FOLDER, pulledFiles: 2, headSha: 'abc1234', message: '' }
            : null,
      },
    });
  });

  afterEach(() => {
    cleanup();
    delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    useAppStore.getState().dispose();
    useAppStore.setState(useAppStore.getInitialState(), true);
  });

  const clone = async () => {
    render(<GitHubOpenDialog open onClose={onClose} />);
    for (const [field, value] of [
      ['owner', 'jan'],
      ['repo', 'notatki'],
      ['dest', FOLDER],
      ['name', 'Żółte notatki'],
    ]) {
      fireEvent.change(screen.getByTestId(`github-open-${field}-input`), { target: { value } });
    }
    await act(async () => fireEvent.click(screen.getByTestId('github-open-submit-btn')));
    await waitFor(() => expect(openVault).toHaveBeenCalled());
  };

  it('is opened as any notebook, so that what is typed in the open one is saved before', async () => {
    await clone();
    expect(openVault.mock.calls).toEqual([[FOLDER]]);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('leaves the dialog open when the user stays in the open notebook', async () => {
    openVault.mockResolvedValueOnce(false);
    await clone();
    await waitFor(() => expect(screen.getByTestId('github-open-submit-btn')).toBeEnabled());
    expect(onClose).not.toHaveBeenCalled();
    expect(useAppStore.getState().toasts).toEqual([]);
  });

  it('leaves the dialog open, and says why, when the clone cannot be opened', async () => {
    openVault.mockRejectedValueOnce(new Error('dysk pełny'));
    await clone();
    expect(await screen.findByText(/dysk pełny/)).toBeVisible();
    expect(screen.getByTestId('github-open-submit-btn')).toBeEnabled();
    expect(onClose).not.toHaveBeenCalled();
    expect(useAppStore.getState().toasts).toEqual([]);
  });
});
