import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { SearchView } from '@/views/SearchView';
import { BrulionClient, createMockTransport, type RpcParams } from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('Wave 8 Security UI: App Lock & Real Encrypted Notes', () => {
  it('configures App Lock PIN/policy from StatusBar and enforces retry backoff on LockScreenOverlay', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open AppLockModal from StatusBar shield button
    fireEvent.click(screen.getByTestId('statusbar-applock-settings-btn'));
    const modal = await screen.findByTestId('applock-modal');

    // Change PIN from default demo passphrase "brulion" to numeric PIN "4829"
    fireEvent.change(within(modal).getByTestId('applock-current-input'), {
      target: { value: 'brulion' },
    });
    fireEvent.change(within(modal).getByTestId('applock-new-input'), {
      target: { value: '4829' },
    });
    fireEvent.change(within(modal).getByTestId('applock-confirm-input'), {
      target: { value: '4829' },
    });
    fireEvent.change(within(modal).getByTestId('applock-hint-input'), {
      target: { value: 'Cztery cyfry' },
    });
    fireEvent.change(within(modal).getByTestId('applock-idle-select'), {
      target: { value: '5' },
    });
    fireEvent.click(within(modal).getByTestId('applock-bg-toggle'));
    fireEvent.click(within(modal).getByTestId('applock-save-btn'));

    await waitFor(() => {
      expect(useAppStore.getState().lockStatus.idleTimeoutMinutes).toBe(5);
      expect(useAppStore.getState().lockStatus.lockOnBackground).toBe(true);
      expect(useAppStore.getState().lockStatus.hint).toBe('Cztery cyfry');
    });

    // Lock immediately from inside AppLockModal
    fireEvent.click(within(modal).getByTestId('applock-lock-now-btn'));
    const overlay = await screen.findByTestId('lock-screen-overlay');
    expect(within(overlay).getByTestId('lock-custom-hint')).toHaveTextContent('Cztery cyfry');

    // 5 failed attempts trigger live exponential backoff cooldown
    const input = within(overlay).getByLabelText('Hasło odblokowujące');
    for (let attempt = 1; attempt <= 5; attempt += 1) {
      fireEvent.change(input, { target: { value: '0000' } });
      fireEvent.submit(input.closest('form')!);
      await waitFor(() => {
        expect(within(overlay).getByTestId('lock-failed-attempts')).toHaveTextContent(
          String(attempt),
        );
      });
    }

    const cooldown = await within(overlay).findByTestId('lock-cooldown');
    expect(cooldown).toHaveTextContent(/\d+\s*s/);
    expect(input).toBeDisabled();
  });

  it('tells at the start, and in the App Lock window, of a PIN that could not be read, until there is a new one', async () => {
    setViewportWidth(1280);
    const unread = 'Nie udało się odczytać pliku blokady aplikacji. Ustaw PIN ponownie.';
    const mock = createMockTransport();
    let fileProblem: string | undefined = unread;
    const client = new BrulionClient({
      kind: 'mock',
      async call(method, params) {
        if (method === 'lock.configure') {
          const answer = await mock.call('lock.configure', {
            ...(params as RpcParams<'lock.configure'>),
            // The PIN of the mock notebook, which stands for the one that could not be read.
            currentPassphrase: 'brulion',
          });
          fileProblem = undefined;
          return answer as never;
        }
        const answer = await mock.call(method, params);
        const isStatus = method === 'lock.status' || method === 'lock.activity';
        return isStatus && fileProblem
          ? ({ ...(answer as object), enabled: false, pinConfigured: false, fileProblem } as never)
          : answer;
      },
      subscribe: (listener) => mock.subscribe(listener),
    });
    render(<App client={client} />);
    await screen.findByTestId('journal-view');
    expect(screen.getAllByText(unread)).toHaveLength(1);

    fireEvent.click(screen.getByTestId('statusbar-applock-settings-btn'));
    const modal = await screen.findByTestId('applock-modal');
    expect(within(modal).getByTestId('applock-file-problem')).toHaveTextContent(unread);
    // The toast is gone: on a phone it lay on the window's buttons.
    expect(screen.getAllByText(unread)).toHaveLength(1);
    for (const field of ['applock-new-input', 'applock-confirm-input']) {
      fireEvent.change(within(modal).getByTestId(field), { target: { value: '4829' } });
    }
    fireEvent.click(within(modal).getByTestId('applock-save-btn'));
    await waitFor(() => expect(screen.queryByText(unread)).toBeNull());
    expect(within(modal).getByTestId('applock-remove-btn')).toBeInTheDocument();
  });

  it('locks, unlocks, re-locks, and permanently decrypts a .mdenc note without leaking plaintext', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open seeded encrypted .mdenc note
    await act(async () => {
      await useAppStore.getState().openPage('page-secret.mdenc');
    });
    const lockCard = await screen.findByTestId('encrypted-note-lock-card');
    expect(within(lockCard).getByTestId('encrypted-note-hint')).toHaveTextContent('Hasło demo');
    expect(screen.queryByText(/BRULION-VAULT-2026/)).not.toBeInTheDocument();

    // Wrong password shows error and stays locked
    const pwInput = within(lockCard).getByTestId('encrypted-note-unlock-input');
    fireEvent.change(pwInput, { target: { value: 'wrong-pw' } });
    fireEvent.click(within(lockCard).getByTestId('encrypted-note-unlock-btn'));
    await within(lockCard).findByTestId('encrypted-note-unlock-error');

    // Correct password unlocks the note and renders banner + decrypted content
    fireEvent.change(pwInput, { target: { value: 'brulion' } });
    fireEvent.click(within(lockCard).getByTestId('encrypted-note-unlock-btn'));
    await screen.findByTestId('encrypted-note-unlocked-banner');
    expect(screen.getByText(/BRULION-VAULT-2026/)).toBeInTheDocument();

    // Lock Note button clears session key and returns to lock card
    fireEvent.click(screen.getByTestId('page-lock-note-btn'));
    await screen.findByTestId('encrypted-note-lock-card');
    expect(screen.queryByText(/BRULION-VAULT-2026/)).not.toBeInTheDocument();

    // Unlock again and permanently decrypt back to plain note
    fireEvent.change(screen.getByTestId('encrypted-note-unlock-input'), {
      target: { value: 'brulion' },
    });
    fireEvent.click(screen.getByTestId('encrypted-note-unlock-btn'));
    await screen.findByTestId('encrypted-note-unlocked-banner');

    fireEvent.click(screen.getByTestId('page-decrypt-note-btn'));
    const decModal = await screen.findByTestId('note-encryption-modal');
    fireEvent.change(within(decModal).getByTestId('enc-modal-password-input'), {
      target: { value: 'brulion' },
    });
    fireEvent.click(within(decModal).getByTestId('enc-modal-submit-btn'));

    await waitFor(() => {
      expect(screen.queryByTestId('note-encryption-modal')).not.toBeInTheDocument();
      expect(screen.queryByTestId('encrypted-note-unlocked-banner')).not.toBeInTheDocument();
      expect(useAppStore.getState().activePage?.encrypted).toBeUndefined();
    });
  });

  it('encrypts an inline Meld Encrypt passage, clears keyring, reveals it, and decrypts in place', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    // Open NoteEncryptionModal (page "more" menu) and switch to inline passage tab
    fireEvent.click(await screen.findByTestId('page-desktop-more-btn'));
    fireEvent.click(screen.getByTestId('page-encrypt-btn'));
    const modal = await screen.findByTestId('note-encryption-modal');
    fireEvent.click(within(modal).getByRole('tab', { name: /Fragment tekstu/i }));

    // The WebView keeps no form history of the secret or its hint (WebView2's `Web Data`).
    expect(modal.querySelector('form')).toHaveAttribute('autocomplete', 'off');
    expect(within(modal).getByTestId('enc-inline-text-input')).toHaveAttribute(
      'autocomplete',
      'off',
    );
    expect(within(modal).getByTestId('enc-modal-hint-input')).toHaveAttribute(
      'autocomplete',
      'off',
    );

    fireEvent.change(within(modal).getByTestId('enc-inline-text-input'), {
      target: { value: 'Tajne hasło 999' },
    });
    fireEvent.change(within(modal).getByTestId('enc-modal-password-input'), {
      target: { value: 'sekret-inline' },
    });
    fireEvent.change(within(modal).getByTestId('enc-modal-confirm-input'), {
      target: { value: 'sekret-inline' },
    });
    fireEvent.change(within(modal).getByTestId('enc-modal-hint-input'), {
      target: { value: 'kod' },
    });
    fireEvent.click(within(modal).getByTestId('enc-modal-submit-btn'));

    const panel = await screen.findByTestId('inline-encrypted-spans-panel');
    expect(within(panel).getByTestId('inline-span-revealed-0')).toHaveTextContent(
      'Tajne hasło 999',
    );

    // Clear keyring -> span hides plaintext and requires password again
    await act(async () => {
      await useAppStore.getState().lockEncryptedNote();
    });
    const pwInput = await within(panel).findByTestId('inline-span-password-0');
    expect(screen.queryByTestId('inline-span-revealed-0')).not.toBeInTheDocument();

    // Reveal with correct password
    fireEvent.change(pwInput, { target: { value: 'sekret-inline' } });
    fireEvent.click(within(panel).getByTestId('inline-span-reveal-0'));
    await waitFor(() => {
      expect(within(panel).getByTestId('inline-span-revealed-0')).toHaveTextContent(
        'Tajne hasło 999',
      );
    });

    // Permanently decrypt in place using warm session keyring
    fireEvent.click(within(panel).getByTestId('inline-span-permanent-0'));
    await waitFor(() => {
      expect(screen.queryByTestId('inline-encrypted-spans-panel')).not.toBeInTheDocument();
      expect(useAppStore.getState().activePage?.content).toContain('Tajne hasło 999');
    });
  });

  it('keeps vault searches out of the WebView\'s form history', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    act(() => {
      useAppStore.setState({ searchQuery: 'gęślą jaźń' });
    });
    render(<SearchView />);
    expect(screen.getByRole('searchbox')).toHaveAttribute('autocomplete', 'off');
  });
});
