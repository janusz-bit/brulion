import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    configurable: true,
    writable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

async function renderSettings(opts?: {
  language?: 'en' | 'pl' | 'de';
  platform?: 'linux' | 'web' | 'android';
  section?:
    | 'appearance'
    | 'editor'
    | 'layout'
    | 'shortcuts'
    | 'media'
    | 'vault'
    | 'security'
    | 'extensions';
}) {
  setViewportWidth(1280);
  const client = new BrulionClient(
    createMockTransport({
      language: opts?.language ?? 'en',
      platform: opts?.platform ?? 'linux',
    }),
  );
  render(<App client={client} />);
  await screen.findByTestId('journal-view');

  const rail = screen.getByTestId('desktop-rail');
  fireEvent.click(within(rail).getByRole('button', { name: /Settings|Ustawienia|Einstellungen/ }));
  const settings = await screen.findByTestId('settings-view', undefined, { timeout: 10_000 });

  if (opts?.section && opts.section !== 'appearance') {
    fireEvent.click(within(settings).getByTestId(`settings-nav-${opts.section}`));
  }
  return { client, settings };
}

describe('Milestone 7: Full Settings, Themes, Layout & Shortcuts Parity', () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute('data-surface');
    document.documentElement.removeAttribute('data-density');
    document.documentElement.style.fontSize = '';
  });

  it('controls Theme Mode, Light/Dark Surface presets, Custom Accent dialog with WCAG badge, Scale, Density, Font Picker, and Reset Look', async () => {
    const { settings } = await renderSettings({ language: 'en', section: 'appearance' });

    // Switch to Light mode & pick a light surface preset
    fireEvent.click(within(settings).getByTestId('settings-theme-mode-light'));
    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe('light');
    });

    fireEvent.click(within(settings).getByTestId('settings-light-surface-paper'));
    await waitFor(() => {
      expect(document.documentElement.dataset.surface).toBe('paper');
    });

    // Switch back to Dark mode & pick Ink dark surface
    fireEvent.click(within(settings).getByTestId('settings-theme-mode-dark'));
    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe('dark');
    });
    fireEvent.click(within(settings).getByTestId('settings-dark-surface-ink'));
    await waitFor(() => {
      expect(document.documentElement.dataset.surface).toBe('ink');
    });

    // Custom Accent dialog: invalid hex rejected, valid hex with leading '#' accepted + WCAG badge shown
    fireEvent.click(within(settings).getByTestId('settings-custom-accent-btn'));
    const accentDialog = await screen.findByTestId('custom-accent-dialog');
    const hexInput = within(accentDialog).getByTestId('custom-accent-hex-input');

    fireEvent.change(hexInput, { target: { value: 'zzzz' } });
    expect(within(accentDialog).getByRole('alert')).toBeInTheDocument();
    expect(within(accentDialog).getByTestId('custom-accent-apply')).toBeDisabled();

    fireEvent.change(hexInput, { target: { value: '#1f7a8c' } });
    expect(within(accentDialog).queryByRole('alert')).not.toBeInTheDocument();
    expect(within(accentDialog).getByTestId('custom-accent-contrast')).toBeInTheDocument();
    expect(within(accentDialog).getByTestId('custom-accent-apply')).not.toBeDisabled();

    fireEvent.click(within(accentDialog).getByTestId('custom-accent-apply'));
    await waitFor(() => {
      expect(screen.queryByTestId('custom-accent-dialog')).not.toBeInTheDocument();
      expect(useAppStore.getState().accent).toBe('custom');
    });

    // Density & Interface scale
    fireEvent.click(within(settings).getByTestId('settings-density-compact'));
    await waitFor(() => {
      expect(document.documentElement.dataset.density).toBe('compact');
    });

    fireEvent.click(within(settings).getByTestId('settings-interface-scale-inc'));
    await waitFor(() => {
      expect(useAppStore.getState().interfaceScale).toBe(105);
    });

    // Font picker dialog: search, category tabs, selection & apply
    fireEvent.click(within(settings).getByTestId('settings-font-pick-ui'));
    const fontDialog = await screen.findByTestId('font-picker-dialog');
    const fontSearch = within(fontDialog).getByTestId('font-picker-search');
    fireEvent.change(fontSearch, { target: { value: 'Inter' } });
    const fontList = within(fontDialog).getByTestId('font-picker-list');
    expect(within(fontList).getByText('Inter')).toBeInTheDocument();
    fireEvent.click(within(fontList).getByText('Inter'));
    fireEvent.click(within(fontDialog).getByTestId('font-picker-apply'));
    await waitFor(() => {
      expect(screen.queryByTestId('font-picker-dialog')).not.toBeInTheDocument();
      expect(useAppStore.getState().uiFont).toBe('Inter');
    });

    // Reset look inline confirmation restores defaults
    fireEvent.click(within(settings).getByTestId('settings-reset-look-btn'));
    const confirmBox = await within(settings).findByTestId('settings-reset-look-confirm');
    fireEvent.click(within(confirmBox).getByRole('button', { name: 'Reset' }));
    await waitFor(() => {
      expect(useAppStore.getState().interfaceScale).toBe(100);
      expect(useAppStore.getState().density).toBe('comfortable');
      expect(useAppStore.getState().uiFont).toBe('');
      expect(useAppStore.getState().accent).toBe('coral');
    });
  });

  it('validates Vault Structure formats with live previews and auto-saves valid changes', async () => {
    const { settings } = await renderSettings({ language: 'en', section: 'vault' });

    const dailyFormat = await within(settings).findByTestId('settings-vault-field-journalFileFormat');
    const preview = within(settings).getByTestId('settings-vault-format-preview-journalFileFormat');
    expect(preview.textContent).toContain('.md');

    // Invalid token blocks save & displays inline error preview
    fireEvent.change(dailyFormat, { target: { value: 'yyyy-QQ-dd' } });
    expect(dailyFormat).toHaveAttribute('aria-invalid', 'true');
    expect(preview.textContent).toContain('QQ');

    // Restore valid format -> error clears and saves cleanly
    fireEvent.change(dailyFormat, { target: { value: 'yyyy-MM-dd' } });
    fireEvent.blur(dailyFormat);
    await waitFor(() => {
      expect(dailyFormat).not.toHaveAttribute('aria-invalid', 'true');
    });
  });

  it('manages Editor typography, width, spellcheck min-1 language guard, and personal dictionary with Polish diacritics', async () => {
    const { settings } = await renderSettings({ language: 'en', section: 'editor' });

    expect(await within(settings).findByTestId('settings-editor-sample')).toBeInTheDocument();

    // Font size stepper
    const sizeInput = within(settings).getByTestId(
      'settings-editor-editorFontSize',
    ) as HTMLInputElement;
    const beforeSize = Number(sizeInput.value);
    fireEvent.change(sizeInput, { target: { value: String(beforeSize + 2) } });
    await waitFor(() => {
      expect(useAppStore.getState().settings?.editorFontSize).toBe(beforeSize + 2);
    });

    // Width segmented control
    fireEvent.click(within(settings).getByTestId('settings-editor-width-wide'));
    await waitFor(() => {
      expect(useAppStore.getState().settings?.editorWidth).toBe('wide');
    });

    // Spellcheck languages: turn off 2 of 3 -> 3rd cannot be disabled
    fireEvent.click(within(settings).getByTestId('settings-spell-lang-de'));
    fireEvent.click(within(settings).getByTestId('settings-spell-lang-pl'));
    fireEvent.click(within(settings).getByTestId('settings-spell-lang-en'));
    expect(
      await within(settings).findByText(/Keep at least one language on/i),
    ).toBeInTheDocument();

    // Personal dictionary: add Polish word, reject duplicate, then remove word
    const dictInput = within(settings).getByTestId('settings-spell-dict-input');
    fireEvent.change(dictInput, { target: { value: 'żółw' } });
    fireEvent.keyDown(dictInput, { key: 'Enter' });
    await waitFor(() => {
      expect(within(settings).getByTestId('settings-spell-dict-word-żółw')).toBeInTheDocument();
    });

    fireEvent.change(dictInput, { target: { value: 'żółw' } });
    fireEvent.keyDown(dictInput, { key: 'Enter' });
    expect(await within(settings).findByRole('alert')).toBeInTheDocument();

    fireEvent.click(within(settings).getByTestId('settings-spell-dict-remove-żółw'));
    await waitFor(() => {
      expect(
        within(settings).queryByTestId('settings-spell-dict-word-żółw'),
      ).not.toBeInTheDocument();
    });
  });

  it('handles Media OCR Tesseract validation, Semantic & Whisper model downloads, and web-build notice', async () => {
    const { settings } = await renderSettings({ language: 'en', section: 'media' });

    // Enable OCR first so fieldset is unlocked
    const ocrToggle = await within(settings).findByTestId('settings-ocr-toggle');
    if (ocrToggle.getAttribute('aria-checked') !== 'true') {
      fireEvent.click(ocrToggle);
    }

    // OCR languages 3-letter validation
    const ocrInput = await within(settings).findByTestId('settings-ocr-lang-input');
    await waitFor(() => {
      expect(ocrInput).not.toBeDisabled();
    });
    fireEvent.change(ocrInput, { target: { value: 'pl' } });
    fireEvent.keyDown(ocrInput, { key: 'Enter' });
    expect(await within(settings).findByRole('alert')).toBeInTheDocument();

    fireEvent.change(ocrInput, { target: { value: 'deu' } });
    fireEvent.keyDown(ocrInput, { key: 'Enter' });
    await waitFor(() => {
      expect(within(settings).getByTestId('settings-ocr-lang-deu')).toBeInTheDocument();
    });

    // Whisper auto-transcribe switch disabled until a Whisper model is downloaded
    const autoTranscribe = within(settings).getByTestId('settings-whisper-auto-transcribe');
    expect(autoTranscribe).toBeDisabled();

    fireEvent.click(within(settings).getByTestId('settings-whisper-download'));
    await waitFor(() => {
      expect(within(settings).getByTestId('settings-whisper-auto-transcribe')).not.toBeDisabled();
    });

    // Semantic model download & delete with inline confirm
    fireEvent.click(within(settings).getByTestId('settings-semantic-model-download'));
    await waitFor(() => {
      expect(within(settings).getByTestId('settings-semantic-model-delete')).toBeInTheDocument();
    });
    fireEvent.click(within(settings).getByTestId('settings-semantic-model-delete'));
    const delConfirm = await within(settings).findByTestId(
      'settings-semantic-model-delete-confirm',
    );
    fireEvent.click(within(delConfirm).getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(within(settings).getByTestId('settings-semantic-model-download')).toBeInTheDocument();
    });
  });

  it('edits and restores built-in extension source with dirty-close confirm and configures Flashcards FSRS', async () => {
    const { settings } = await renderSettings({ language: 'en', section: 'extensions' });

    // Toggle extension notifications
    const notifSwitch = within(settings).getByTestId('settings-ext-notifications-toggle');
    fireEvent.click(notifSwitch);
    await waitFor(() => {
      expect(useAppStore.getState().settings?.extensionNotifications).toBe(false);
    });

    // Open Edit source modal on ext-habits
    fireEvent.click(within(settings).getByTestId('settings-ext-edit-ext-habits'));
    const modal = await screen.findByTestId('extension-source-modal');
    const textarea = within(modal).getByTestId('extension-source-textarea') as HTMLTextAreaElement;

    fireEvent.change(textarea, { target: { value: `${textarea.value}\n-- customized by test` } });

    // Closing while dirty triggers inline discard confirmation
    fireEvent.click(within(modal).getByRole('button', { name: 'Close' }));
    const discardBox = await within(modal).findByTestId('extension-source-discard');
    fireEvent.click(within(discardBox).getByRole('button', { name: 'Keep editing' }));

    // Save changes -> marks extension as Modified
    fireEvent.click(within(modal).getByTestId('extension-source-save'));
    await waitFor(() => {
      expect(within(settings).getByTestId('settings-ext-restore-ext-habits')).toBeInTheDocument();
    });

    // Close clean modal and restore built-in from row inline confirm
    fireEvent.click(within(modal).getByRole('button', { name: 'Close' }));
    await waitFor(() => {
      expect(screen.queryByTestId('extension-source-modal')).not.toBeInTheDocument();
    });

    fireEvent.click(within(settings).getByTestId('settings-ext-restore-ext-habits'));
    const restoreConfirm = await within(settings).findByTestId(
      'settings-ext-restore-confirm-ext-habits',
    );
    fireEvent.click(within(restoreConfirm).getByRole('button', { name: 'Restore built-in' }));
    await waitFor(() => {
      expect(
        within(settings).queryByTestId('settings-ext-restore-ext-habits'),
      ).not.toBeInTheDocument();
    });

    // Flashcards FSRS card is mounted & Fit button works
    const fcCard = within(settings).getByTestId('settings-flashcards-card');
    expect(fcCard).toBeInTheDocument();
    fireEvent.click(within(fcCard).getByTestId('settings-flashcards-fit-btn'));
    await waitFor(() => {
      expect(within(fcCard).getByTestId('settings-flashcards-fit-status')).toBeInTheDocument();
    });
  }, 20_000); // Several dialogs in a row: slow on a loaded CI runner (timed out at 5 s).

  it('reorders Rail items with focus preservation, enforces Bottom Bar max-5 limit, updates brulion-layout DSL, and resets Layout', async () => {
    const { settings } = await renderSettings({ language: 'en', section: 'layout' });

    const dslPre = await within(settings).findByTestId('settings-layout-dsl-preview');
    expect(dslPre.textContent).toContain('#rail(');

    // Move 2nd rail item up
    const moveUpBtn = within(settings).getByTestId('settings-layout-rail-item-calendar-up');
    moveUpBtn.focus();
    fireEvent.click(moveUpBtn);
    await waitFor(() => {
      const items = useAppStore.getState().uiLayout?.railItems ?? [];
      expect(items[0]?.id).toBe('calendar');
    });

    // Bottom bar counter shows 5 / 5 by default -> 6th candidate toggle is disabled
    const counter = within(settings).getByTestId('settings-layout-bottom-count');
    expect(counter.textContent).toContain('5 / 5');
    expect(within(settings).getByTestId('settings-layout-bottom-item-habits-toggle')).toBeDisabled();

    // Turn off 'allPages' -> counter drops to 4 / 5 -> 'habits' becomes enabled
    fireEvent.click(within(settings).getByTestId('settings-layout-bottom-item-allPages-toggle'));
    await waitFor(() => {
      expect(within(settings).getByTestId('settings-layout-bottom-count').textContent).toContain(
        '4 / 5',
      );
      expect(
        within(settings).getByTestId('settings-layout-bottom-item-habits-toggle'),
      ).not.toBeDisabled();
    });

    // Reset layout inline confirmation
    fireEvent.click(within(settings).getByTestId('settings-layout-reset-btn'));
    const resetConfirm = await within(settings).findByTestId('settings-layout-reset-confirm');
    fireEvent.click(within(resetConfirm).getByRole('button', { name: 'Reset' }));
    await waitFor(() => {
      expect(useAppStore.getState().uiLayout?.railItems[0]?.id).toBe('journals');
    });
  });

  it('renders Security & Privacy controls, PIN-gated biometric switch, Android FLAG_SECURE, never-forget warning, and Privacy Policy modal', async () => {
    const { settings } = await renderSettings({
      language: 'en',
      platform: 'android',
      section: 'security',
    });

    // With PIN absent, biometric switch must be disabled
    act(() => {
      useAppStore.setState((s) => ({
        lockStatus: {
          ...s.lockStatus,
          configured: false,
          pinConfigured: false,
          enabled: false,
        },
      }));
    });
    expect(within(settings).getByTestId('settings-security-biometric')).toBeDisabled();

    // Once PIN is configured, biometric switch unlocks
    act(() => {
      useAppStore.setState((s) => ({
        lockStatus: {
          ...s.lockStatus,
          configured: true,
          pinConfigured: true,
          enabled: true,
        },
      }));
    });
    expect(within(settings).getByTestId('settings-security-biometric')).not.toBeDisabled();

    // Android FLAG_SECURE segmented control is visible on Android
    expect(within(settings).getByTestId('settings-security-flag-secure-always')).toBeInTheDocument();
    fireEvent.click(within(settings).getByTestId('settings-security-flag-secure-always'));
    await waitFor(() => {
      expect(useAppStore.getState().settings?.screenSecurity).toBe('always');
    });

    // Encryption timeout = never shows warning
    const encSelect = within(settings).getByTestId('settings-security-enc-timeout');
    fireEvent.change(encSelect, { target: { value: 'never' } });
    await waitFor(() => {
      expect(useAppStore.getState().settings?.encryptionKeyTimeoutMinutes).toBe(-1);
    });
    expect(
      within(settings).getByText(/The key stays in memory until Brulion closes/i),
    ).toBeInTheDocument();

    // Privacy policy modal opens and closes cleanly
    fireEvent.click(within(settings).getByTestId('settings-privacy-policy-btn'));
    const policyModal = await screen.findByTestId('privacy-policy-modal');
    expect(policyModal).toBeInTheDocument();
    fireEvent.click(within(policyModal).getByTestId('privacy-policy-close'));
    await waitFor(() => {
      expect(screen.queryByTestId('privacy-policy-modal')).not.toBeInTheDocument();
    });
  });

  it('records shortcuts, rejects reserved combos, detects conflicts with Assign here, restores all, and redirects from ShortcutsModal', async () => {
    const { settings } = await renderSettings({ language: 'en', section: 'shortcuts' });

    // Vim mode toggle shows info callout
    const vimToggle = await within(settings).findByTestId('settings-shortcuts-vim-toggle');
    fireEvent.click(vimToggle);
    await waitFor(() => {
      expect(useAppStore.getState().settings?.vimMode).toBe(true);
    });
    expect(
      within(settings).getByText(/normal-mode keys come first inside the editor/i),
    ).toBeInTheDocument();

    // Pick first two command rows and start recording
    const firstCmd = useAppStore.getState().commands[0]!;
    const secondCmd = useAppStore.getState().commands[1]!;
    const recBtn = within(settings).getByTestId(`settings-shortcut-record-${firstCmd.id}`);
    fireEvent.click(recBtn);

    // Reserved shortcut Ctrl+Q rejected (keeps recorder active for immediate retry)
    fireEvent.keyDown(recBtn, { key: 'q', ctrlKey: true });
    expect(await within(settings).findByRole('alert')).toBeInTheDocument();

    // Assign custom shortcut Ctrl+Alt+P to firstCmd directly while recorder stays active
    fireEvent.keyDown(recBtn, { key: 'p', ctrlKey: true, altKey: true });
    await waitFor(() => {
      expect(
        useAppStore.getState().hotkeys.find((h) => h.commandId === firstCmd.id)?.keys,
      ).toBe('Ctrl+Alt+P');
    });

    // Try assigning the same Ctrl+Alt+P to secondCmd -> conflict banner + Assign here
    const recBtn2 = within(settings).getByTestId(`settings-shortcut-record-${secondCmd.id}`);
    fireEvent.click(recBtn2);
    fireEvent.keyDown(recBtn2, { key: 'p', ctrlKey: true, altKey: true });
    const conflictBanner = await within(settings).findByTestId('settings-shortcut-conflict');
    expect(conflictBanner).toBeInTheDocument();
    fireEvent.click(within(conflictBanner).getByTestId('settings-shortcut-assign-here'));
    await waitFor(() => {
      expect(
        useAppStore.getState().hotkeys.find((h) => h.commandId === secondCmd.id)?.keys,
      ).toBe('Ctrl+Alt+P');
    });

    // Restore all shortcuts inline confirmation
    fireEvent.click(within(settings).getByTestId('settings-shortcuts-restore-all'));
    const restoreConfirm = await within(settings).findByTestId(
      'settings-shortcuts-restore-all-confirm',
    );
    fireEvent.click(within(restoreConfirm).getByRole('button', { name: 'Reset' }));
    await waitFor(() => {
      expect(useAppStore.getState().hotkeys).toEqual([]);
    });

    // ShortcutsModal Customize button opens Settings -> Shortcuts
    act(() => {
      useAppStore.getState().setShortcutsOpen(true);
    });
    const modal = await screen.findByTestId('shortcuts-modal');
    fireEvent.click(within(modal).getByTestId('shortcuts-modal-customize'));
    await waitFor(() => {
      expect(screen.queryByTestId('shortcuts-modal')).not.toBeInTheDocument();
    });
    expect(within(settings).getByTestId('settings-section-shortcuts')).toBeInTheDocument();
  });

  it('shows web-build notice in Media section when running on web platform', async () => {
    const spy = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      const { settings } = await renderSettings({
        language: 'en',
        platform: 'web',
        section: 'media',
      });
      const ocrCard = await within(settings).findByTestId('settings-ocr-card');
      expect(ocrCard.querySelector('.io-web-notice')).toBeInTheDocument();
    } finally {
      spy.mockRestore();
    }
  });
});
