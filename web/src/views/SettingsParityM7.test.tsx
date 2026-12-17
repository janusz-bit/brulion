import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { en } from '@/i18n/en';
import { BrulionClient, createMockTransport, type AppSettingsSnapshot } from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { SettingsAiLocalSection } from './SettingsAiLocalSection';
import { SettingsEditorSection } from './SettingsEditorSection';
import { SettingsMcpSupervisorCard } from './SettingsMcpSupervisorCard';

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

  it('places About at the bottom of Settings navigation after Integrations & Tools and indexes Local AI, ACP, MCP, Vault Rules, URI links, and Chat Hooks', async () => {
    const { settings } = await renderSettings({ language: 'en' });

    const navButtons = Array.from(settings.querySelectorAll('.settings-nav-btn')).map((el) =>
      el.getAttribute('data-testid'),
    );
    const aiIdx = navButtons.indexOf('settings-nav-ai');
    const aboutIdx = navButtons.indexOf('settings-nav-about');
    expect(aiIdx).toBeGreaterThan(-1);
    expect(aboutIdx).toBeGreaterThan(aiIdx);
    expect(navButtons[navButtons.length - 1]).toBe('settings-nav-about');

    const integrationsGroup = within(settings).getByTestId('settings-group-integrations');
    const aboutNav = within(settings).getByTestId('settings-nav-about');
    expect(
      integrationsGroup.compareDocumentPosition(aboutNav) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();

    const searchInput = within(settings).getByTestId('settings-search-input');
    const expectedMatches: Array<{ query: string; section: string; matchId: string }> = [
      { query: 'gguf', section: 'settings-nav-ai', matchId: 'settings-search-match-ai-local' },
      { query: 'tailscale', section: 'settings-nav-ai', matchId: 'settings-search-match-ai-acp-share' },
      { query: 'mcp', section: 'settings-nav-ai', matchId: 'settings-search-match-ai-mcp-server' },
      {
        query: 'vault rules',
        section: 'settings-nav-automation',
        matchId: 'settings-search-match-automation-vault-rules',
      },
      {
        query: 'brulion://',
        section: 'settings-nav-automation',
        matchId: 'settings-search-match-automation-uri-links',
      },
      {
        query: 'chat hooks',
        section: 'settings-nav-automation',
        matchId: 'settings-search-match-automation-chat-hooks',
      },
    ];

    for (const item of expectedMatches) {
      fireEvent.change(searchInput, { target: { value: item.query } });
      expect(within(settings).getByTestId(item.section)).toBeInTheDocument();
      expect(within(settings).getByTestId(item.matchId)).toBeInTheDocument();
    }
  });

  it('exposes AI Settings in Command Palette and opens Settings directly on the AI section', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'en', platform: 'linux' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    const input = await screen.findByLabelText(en.palettePlaceholder);
    fireEvent.change(input, { target: { value: 'AI settings' } });

    const option = await screen.findByRole('option', { name: /AI settings/i });
    fireEvent.click(option);

    const settings = await screen.findByTestId('settings-view');
    expect(within(settings).getByTestId('settings-ai-section')).toBeInTheDocument();
  });

  it('hides dead-end Local LLM downloads/pickers and MCP server toggle on Android and catches RPC rejections cleanly', async () => {
    const unhandled: unknown[] = [];
    const onUnhandled = (reason: unknown) => unhandled.push(reason);
    process.on('unhandledRejection', onUnhandled);

    let cbId = 1;
    const invoke = vi.fn(async (cmd: string) => {
      if (cmd === 'plugin:event|listen') return cbId++;
      if (cmd === 'ai_local_models_status') {
        return {
          runtimeAvailable: true,
          runtimePath: '/usr/bin/llama-server',
          runningModelId: 'qwen-3b',
          activeModelId: 'qwen-3b',
          contextTokens: 8192,
          recommendedThreads: 4,
          models: [
            {
              id: 'qwen-3b',
              name: 'Qwen 3B Żółć',
              bytes: 2_000_000_000,
              quantization: 'Q4_K_M',
              format: 'GGUF',
              installed: false,
              own: false,
              sees: false,
              status: 'missing',
              percent: 0,
              receivedBytes: 0,
              totalBytes: 2_000_000_000,
              trainedContext: 8192,
            },
          ],
        };
      }
      if (cmd === 'ai_local_model_download') {
        throw new Error('Brak miejsca na dysku: żółć');
      }
      if (cmd === 'ai_local_stop_server') {
        throw new Error('Nie można zatrzymać serwera');
      }
      if (cmd === 'mcp_supervisor_status') {
        return {
          enabled: true,
          state: 'running',
          port: 8780,
          publicUrl: '',
          endpoint: 'http://127.0.0.1:8780/mcp',
          readOnly: false,
          hasPassword: false,
          failures: 0,
          maxFailures: 5,
          nextRestartDelayMs: 0,
          log: ['started'],
        };
      }
      if (cmd === 'mcp_supervisor_restart' || cmd === 'mcp_supervisor_clear_log' || cmd === 'mcp_supervisor_configure') {
        throw new Error('brulion-cli nie znaleziono');
      }
      return undefined;
    });

    window.__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc: vi.fn((p: string) => p),
      transformCallback: vi.fn(() => cbId++),
      unregisterCallback: vi.fn(),
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: vi.fn(),
    };

    try {
      // 1. Android: local LLM hides binary picker & GGUF download; MCP hides toggle & shows unavailable notice
      useAppStore.setState({ platform: 'android', language: 'en', toasts: [] });
      const androidView = render(
        <div>
          <SettingsAiLocalSection
            activeModelId=""
            contextTokens={8192}
            runtimePath=""
            onSelectModel={vi.fn()}
            onChangeContextTokens={vi.fn()}
            onChangeRuntimePath={vi.fn()}
          />
          <SettingsMcpSupervisorCard nativeTauri />
        </div>,
      );
      await act(settle);

      expect(screen.getByTestId('settings-ai-local-android-unavailable')).toBeInTheDocument();
      expect(screen.queryByTestId('settings-ai-local-runtime-pick')).not.toBeInTheDocument();
      expect(screen.queryByTestId('settings-ai-local-catalog')).not.toBeInTheDocument();
      expect(screen.queryByTestId('settings-ai-local-custom-add')).not.toBeInTheDocument();

      expect(screen.getByTestId('mcp-remote-android-unavailable')).toBeInTheDocument();
      expect(screen.queryByTestId('mcp-remote-toggle')).not.toBeInTheDocument();
      expect(invoke).not.toHaveBeenCalledWith('mcp_supervisor_status', expect.anything(), undefined);
      androidView.unmount();

      // 2. Desktop: RPC rejections are caught cleanly, reset downloading/busy state, and leave 0 unhandled rejections
      useAppStore.setState({ platform: 'linux', language: 'en', toasts: [] });
      render(
        <div>
          <SettingsAiLocalSection
            activeModelId="qwen-3b"
            contextTokens={8192}
            runtimePath="/usr/bin/llama-server"
            onSelectModel={vi.fn()}
            onChangeContextTokens={vi.fn()}
            onChangeRuntimePath={vi.fn()}
          />
          <SettingsMcpSupervisorCard nativeTauri />
        </div>,
      );
      await act(settle);

      // Failed download resets out of 'downloading' into 'failed' with inline alert
      fireEvent.click(screen.getByTestId('settings-ai-local-model-qwen-3b-download'));
      await act(settle);
      expect(screen.getByTestId('settings-ai-local-model-qwen-3b')).toHaveAttribute(
        'data-state',
        'failed',
      );
      expect(screen.getByTestId('settings-ai-local-model-qwen-3b-error')).toHaveTextContent(
        'Brak miejsca na dysku: żółć',
      );

      // Failed unload catches cleanly and resets unloading state
      const unloadBtn = screen.getByTestId('settings-ai-local-runtime-unload');
      fireEvent.click(unloadBtn);
      await act(settle);
      expect(unloadBtn).not.toBeDisabled();
      expect(screen.getByTestId('settings-ai-local-runtime-error')).toHaveTextContent(
        'Nie można zatrzymać serwera',
      );

      // MCP restart and read-only toggle rejections are caught cleanly and reset busy state
      const restartBtn = screen.getByTestId('mcp-remote-restart');
      fireEvent.click(restartBtn);
      await act(settle);
      expect(restartBtn).not.toBeDisabled();

      fireEvent.click(screen.getByTestId('mcp-remote-readonly-toggle'));
      await act(settle);

      await new Promise((r) => setTimeout(r, 0));
      expect(unhandled).toEqual([]);
      expect(useAppStore.getState().toasts.some((t) => t.tone === 'danger')).toBe(true);
    } finally {
      process.off('unhandledRejection', onUnhandled);
      delete window.__TAURI_INTERNALS__;
      delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
        .__TAURI_EVENT_PLUGIN_INTERNALS__;
    }
  });
});

/** A promise settled by the test, standing for a save that is still on its way. */
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** Lets the code waiting on an already settled promise run (a few turns: `await` chains). */
async function settle() {
  for (let i = 0; i < 10; i += 1) await Promise.resolve();
}

describe('Settings › Editor: the save status after an unmount and with overlapping saves', () => {
  type SpellConfig = { enabled: boolean; languages: string[]; dictionaryWords: string[] };
  type Save<T> = ReturnType<typeof deferred<T>>;

  const SPELL: SpellConfig = { enabled: true, languages: ['en', 'pl', 'de'], dictionaryWords: [] };
  const storeUpdateSettings = useAppStore.getState().updateSettings;

  let settingsSaves: { patch: Partial<AppSettingsSnapshot>; save: Save<void> }[];
  let spellSaves: Save<SpellConfig>[];
  /** The spellcheck saves as they were sent: `spellCalls[i].save` is `spellSaves[i]`. */
  let spellCalls: { method: string; params: unknown; save: Save<SpellConfig> }[];
  /** What `spell.getConfig` answers when the section mounts. */
  let spellAtStart: SpellConfig;
  /** What the engine has saved since (`answer`): `spell.getConfig` answers it from then on. */
  let spellSaved: SpellConfig | null;
  let consoleError: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    vi.useFakeTimers();
    consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    settingsSaves = [];
    spellSaves = [];
    spellCalls = [];
    spellAtStart = SPELL;
    spellSaved = null;
    const client = {
      call: vi.fn((method: string, params: unknown) => {
        if (method === 'spell.getConfig') return Promise.resolve(spellSaved ?? spellAtStart);
        const save = deferred<SpellConfig>();
        spellSaves.push(save);
        spellCalls.push({ method, params, save });
        return save.promise;
      }),
      on: vi.fn(() => () => {}), // no `vault.changed` in these tests
      dispose: vi.fn(),
    } as unknown as BrulionClient;
    useAppStore.setState({
      client,
      language: 'en',
      settings: mockAppSettings({ language: 'en' }),
      updateSettings: (patch) => {
        const save = deferred<void>();
        settingsSaves.push({ patch, save });
        return save.promise;
      },
    });
  });

  afterEach(() => {
    cleanup(); // before the store changes under a section that is still mounted
    vi.useRealTimers();
    consoleError.mockRestore();
    useAppStore.setState({ updateSettings: storeUpdateSettings });
  });

  async function mountEditor() {
    const view = render(<SettingsEditorSection />);
    await act(settle); // spell.getConfig answers
    return view;
  }

  function status(): 'idle' | 'saving' | 'saved' | 'error' {
    const el = screen.getByTestId('settings-editor-status');
    if (el.classList.contains('sp-save-status--saved')) return 'saved';
    if (el.classList.contains('sp-save-status--error')) return 'error';
    return el.textContent === en.settingsSaving ? 'saving' : 'idle';
  }

  async function finish(save: Save<void> | Save<SpellConfig>, outcome: 'resolves' | 'rejects') {
    await act(async () => {
      if (outcome === 'resolves') (save as Save<unknown>).resolve(SPELL);
      else save.reject(new Error('zapis się nie powiódł'));
      await settle();
    });
  }

  /** The engine's answer to a spellcheck save: the settings as they are after it. */
  async function answer(save: Save<SpellConfig>, config: SpellConfig) {
    await act(async () => {
      spellSaved = config;
      save.resolve(config);
      await settle();
    });
  }

  function tryAgain() {
    fireEvent.click(
      within(screen.getByTestId('settings-editor-status')).getByRole('button', {
        name: en.commonRetry,
      }),
    );
  }

  function addWord(word: string) {
    const input = screen.getByTestId('settings-spell-dict-input');
    fireEvent.change(input, { target: { value: word } });
    fireEvent.keyDown(input, { key: 'Enter' });
  }

  function shownWords() {
    return screen
      .queryAllByTestId(/^settings-spell-dict-word-/)
      .map((el) => el.textContent);
  }

  it.each([
    { kind: 'a settings patch', testId: 'settings-editor-wordCountShown', outcome: 'resolves' },
    { kind: 'a settings patch', testId: 'settings-editor-wordCountShown', outcome: 'rejects' },
    { kind: 'a spellcheck change', testId: 'settings-spell-lang-de', outcome: 'resolves' },
    { kind: 'a spellcheck change', testId: 'settings-spell-lang-de', outcome: 'rejects' },
  ] as const)(
    'leaves no timer behind when it unmounts while $kind is being saved and the save $outcome',
    async ({ testId, outcome }) => {
      const view = await mountEditor();
      fireEvent.click(screen.getByTestId(testId));
      expect(status()).toBe('saving');
      const save = settingsSaves[0]?.save ?? spellSaves[0]!;
      expect(vi.getTimerCount()).toBe(0);

      view.unmount();
      await finish(save, outcome);

      // Nothing is left to run against the unmounted component (or a torn-down jsdom).
      expect(vi.getTimerCount()).toBe(0);
      vi.advanceTimersByTime(5000);
      expect(consoleError).not.toHaveBeenCalled();
    },
  );

  it('keeps one "saved" timer when saves follow one another, and none after the unmount', async () => {
    const view = await mountEditor();

    fireEvent.click(screen.getByTestId('settings-spell-lang-de'));
    await finish(spellSaves[0]!, 'resolves');
    expect(status()).toBe('saved');
    expect(vi.getTimerCount()).toBe(1);

    // The next save starts before the two seconds are over: the first timer must not go on to
    // clear this save's status, nor outlive the component.
    await act(async () => {
      vi.advanceTimersByTime(1500);
    });
    fireEvent.click(screen.getByTestId('settings-spell-lang-pl'));
    expect(vi.getTimerCount()).toBe(0);
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(status()).toBe('saving');
    await finish(spellSaves[1]!, 'resolves');
    expect(status()).toBe('saved');
    expect(vi.getTimerCount()).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1999);
    });
    expect(status()).toBe('saved');
    await act(async () => {
      vi.advanceTimersByTime(1);
    });
    expect(status()).toBe('idle');

    fireEvent.click(screen.getByTestId('settings-editor-typewriterScrolling'));
    await finish(settingsSaves[0]!.save, 'resolves');
    expect(vi.getTimerCount()).toBe(1);
    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('says "saving" until the last of the overlapping saves has settled', async () => {
    await mountEditor();
    fireEvent.click(screen.getByTestId('settings-editor-wordCountShown'));
    fireEvent.click(screen.getByTestId('settings-editor-typewriterScrolling'));
    expect(settingsSaves).toHaveLength(2);

    // The earlier save's answer neither shows "saved" nor starts the timer that hides it.
    await finish(settingsSaves[0]!.save, 'resolves');
    expect(status()).toBe('saving');
    expect(vi.getTimerCount()).toBe(0);

    await finish(settingsSaves[1]!.save, 'resolves');
    expect(status()).toBe('saved');
    await act(async () => {
      vi.advanceTimersByTime(2000);
    });
    expect(status()).toBe('idle');
    expect(consoleError).not.toHaveBeenCalled();
  });

  it.each([
    { name: 'before', order: [0, 1] },
    { name: 'after', order: [1, 0] },
  ] as const)(
    'shows a failed save that settled $name a later successful one, and "Try again" sends it again',
    async ({ order }) => {
      await mountEditor();
      fireEvent.click(screen.getByTestId('settings-editor-wordCountShown'));
      fireEvent.click(screen.getByTestId('settings-editor-typewriterScrolling'));
      expect(settingsSaves.map((s) => s.patch)).toEqual([
        { wordCountShown: false },
        { typewriterScrolling: true },
      ]);

      for (const index of order) {
        await finish(settingsSaves[index]!.save, index === 0 ? 'rejects' : 'resolves');
      }
      expect(status()).toBe('error');
      expect(vi.getTimerCount()).toBe(0);

      fireEvent.click(
        within(screen.getByTestId('settings-editor-status')).getByRole('button', {
          name: en.commonRetry,
        }),
      );
      expect(settingsSaves).toHaveLength(3);
      expect(settingsSaves[2]!.patch).toEqual({ wordCountShown: false });
      expect(status()).toBe('saving');
      await finish(settingsSaves[2]!.save, 'resolves');
      expect(status()).toBe('saved');
      expect(consoleError).not.toHaveBeenCalled();
    },
  );

  /** One spellcheck change of each kind, with the request it sends and what shows it took hold. */
  const SPELL_CHANGES: {
    name: string;
    start: SpellConfig;
    change: () => void;
    request: { method: string; params: unknown };
    saved: SpellConfig;
    took: () => boolean;
  }[] = [
    {
      name: 'turning a language off',
      start: SPELL,
      change: () => fireEvent.click(screen.getByTestId('settings-spell-lang-de')),
      request: { method: 'spell.setConfig', params: { languages: ['en', 'pl'] } },
      saved: { ...SPELL, languages: ['en', 'pl'] },
      took: () =>
        screen.getByTestId('settings-spell-lang-de').getAttribute('aria-pressed') === 'false',
    },
    {
      name: 'turning spellcheck off',
      start: SPELL,
      change: () => fireEvent.click(screen.getByTestId('settings-editor-spellCheck')),
      request: { method: 'spell.setConfig', params: { enabled: false } },
      saved: { ...SPELL, enabled: false },
      took: () =>
        screen.getByTestId('settings-editor-spellCheck').getAttribute('aria-checked') === 'false',
    },
    {
      name: 'adding a dictionary word',
      start: { ...SPELL, dictionaryWords: ['gęś'] },
      change: () => addWord('zażółć'),
      request: { method: 'spell.addWord', params: { word: 'zażółć' } },
      saved: { ...SPELL, dictionaryWords: ['gęś', 'zażółć'] },
      took: () => shownWords().join() === 'gęś,zażółć',
    },
    {
      name: 'removing a dictionary word',
      start: { ...SPELL, dictionaryWords: ['gęś', 'zażółć'] },
      change: () => {
        fireEvent.click(screen.getByTestId('settings-spell-dict-remove-zażółć'));
        act(() => {
          vi.advanceTimersByTime(20); // the token field moves the focus on the next frame
        });
      },
      request: { method: 'spell.setConfig', params: { dictionaryWords: ['gęś'] } },
      saved: { ...SPELL, dictionaryWords: ['gęś'] },
      took: () => shownWords().join() === 'gęś',
    },
  ];

  describe.each(SPELL_CHANGES)('"Try again" after $name failed', (spellChange) => {
    it.each([
      { name: 'sends it again and shows it saved', failures: 1 },
      { name: 'keeps it to send once more when it fails again', failures: 2 },
    ] as const)('$name', async ({ failures }) => {
      spellAtStart = spellChange.start;
      await mountEditor();
      expect(spellChange.took()).toBe(false);

      spellChange.change();
      await act(settle); // a removal reads the dictionary before it sends the list
      expect(spellCalls).toHaveLength(1);
      expect(spellCalls[0]).toMatchObject(spellChange.request);

      for (let attempt = 0; attempt < failures; attempt += 1) {
        await finish(spellCalls[attempt]!.save, 'rejects');
        expect(status()).toBe('error');
        expect(spellChange.took()).toBe(false); // nothing is shown that the engine did not save
        expect(vi.getTimerCount()).toBe(0);

        tryAgain();
        expect(status()).toBe('saving');
        await act(settle);
        expect(spellCalls).toHaveLength(attempt + 2);
        expect(spellCalls[attempt + 1]).toMatchObject(spellChange.request);
        expect(status()).toBe('saving');
      }

      await answer(spellCalls[failures]!.save, spellChange.saved);
      expect(status()).toBe('saved');
      expect(spellChange.took()).toBe(true);
      expect(spellCalls).toHaveLength(failures + 1);
      await act(async () => {
        vi.advanceTimersByTime(2000);
      });
      expect(status()).toBe('idle');
      expect(spellChange.took()).toBe(true);
      expect(vi.getTimerCount()).toBe(0);
      expect(consoleError).not.toHaveBeenCalled();
    });
  });

  it.each([
    { name: 'the spellcheck save', stillFailing: 'spell' },
    { name: 'the settings patch', stillFailing: 'settings' },
  ] as const)(
    '"Try again" sends a failed settings patch and a failed spellcheck save, then only $name that failed again',
    async ({ stillFailing }) => {
      await mountEditor();
      fireEvent.click(screen.getByTestId('settings-editor-wordCountShown'));
      fireEvent.click(screen.getByTestId('settings-spell-lang-de'));
      expect(status()).toBe('saving');
      await finish(settingsSaves[0]!.save, 'rejects');
      expect(status()).toBe('saving');
      await finish(spellCalls[0]!.save, 'rejects');
      expect(status()).toBe('error');

      tryAgain();
      expect(status()).toBe('saving');
      expect(settingsSaves.map((s) => s.patch)).toEqual([
        { wordCountShown: false },
        { wordCountShown: false },
      ]);
      expect(spellCalls.map((c) => c.params)).toEqual([
        { languages: ['en', 'pl'] },
        { languages: ['en', 'pl'] },
      ]);

      const lessDe = { ...SPELL, languages: ['en', 'pl'] };
      if (stillFailing === 'spell') {
        await finish(settingsSaves[1]!.save, 'resolves');
        expect(status()).toBe('saving');
        await finish(spellCalls[1]!.save, 'rejects');
      } else {
        await answer(spellCalls[1]!.save, lessDe);
        expect(status()).toBe('saving');
        await finish(settingsSaves[1]!.save, 'rejects');
      }
      expect(status()).toBe('error');
      expect(vi.getTimerCount()).toBe(0);

      // The save that went through is not sent a third time; the other one still is.
      tryAgain();
      expect(status()).toBe('saving');
      if (stillFailing === 'spell') {
        expect(settingsSaves).toHaveLength(2);
        expect(spellCalls).toHaveLength(3);
        expect(spellCalls[2]!.params).toEqual({ languages: ['en', 'pl'] });
        await answer(spellCalls[2]!.save, lessDe);
      } else {
        expect(spellCalls).toHaveLength(2);
        expect(settingsSaves).toHaveLength(3);
        expect(settingsSaves[2]!.patch).toEqual({ wordCountShown: false });
        await finish(settingsSaves[2]!.save, 'resolves');
      }
      expect(status()).toBe('saved');
      expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'false');
      expect(consoleError).not.toHaveBeenCalled();
    },
  );

  it.each(['resolves', 'rejects'] as const)(
    'leaves no timer behind when it unmounts while a spellcheck "Try again" is on its way and the save %s',
    async (outcome) => {
      const view = await mountEditor();
      addWord('zażółć');
      await finish(spellCalls[0]!.save, 'rejects');
      expect(status()).toBe('error');

      tryAgain();
      expect(spellCalls).toHaveLength(2);
      expect(status()).toBe('saving');
      expect(vi.getTimerCount()).toBe(0);

      view.unmount();
      await finish(spellCalls[1]!.save, outcome);

      expect(vi.getTimerCount()).toBe(0);
      vi.advanceTimersByTime(5000);
      expect(consoleError).not.toHaveBeenCalled();
    },
  );

  it('retries a failed spellcheck save in StrictMode and leaves no timer after the unmount', async () => {
    const view = render(
      <StrictMode>
        <SettingsEditorSection />
      </StrictMode>,
    );
    await act(settle);

    addWord('zażółć');
    await finish(spellCalls[0]!.save, 'rejects');
    expect(status()).toBe('error');

    tryAgain();
    expect(spellCalls).toHaveLength(2);
    expect(spellCalls[1]).toMatchObject({ method: 'spell.addWord', params: { word: 'zażółć' } });
    await answer(spellCalls[1]!.save, { ...SPELL, dictionaryWords: ['zażółć'] });
    expect(status()).toBe('saved');
    expect(shownWords()).toEqual(['zażółć']);
    expect(vi.getTimerCount()).toBe(1);

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('"Try again" takes out both words whose removal failed, each from the list as it then is', async () => {
    spellAtStart = { ...SPELL, dictionaryWords: ['gęś', 'kot', 'zażółć'] };
    await mountEditor();
    fireEvent.click(screen.getByTestId('settings-spell-dict-remove-gęś'));
    fireEvent.click(screen.getByTestId('settings-spell-dict-remove-kot'));
    await act(settle); // the first removal has read the dictionary and sent its list

    // One list at a time: a second list worked out before the first answer would put "gęś" back.
    expect(spellCalls.map((c) => c.params)).toEqual([{ dictionaryWords: ['kot', 'zażółć'] }]);
    await finish(spellCalls[0]!.save, 'rejects');
    expect(status()).toBe('saving');
    expect(spellCalls[1]!.params).toEqual({ dictionaryWords: ['gęś', 'zażółć'] });
    await finish(spellCalls[1]!.save, 'rejects');
    expect(status()).toBe('error');
    expect(shownWords()).toEqual(['gęś', 'kot', 'zażółć']);

    tryAgain();
    expect(status()).toBe('saving');
    await act(settle);
    expect(spellCalls).toHaveLength(3);
    expect(spellCalls[2]!.params).toEqual({ dictionaryWords: ['kot', 'zażółć'] });
    await answer(spellCalls[2]!.save, { ...SPELL, dictionaryWords: ['kot', 'zażółć'] });
    expect(status()).toBe('saving');
    expect(spellCalls).toHaveLength(4);
    expect(spellCalls[3]!.params).toEqual({ dictionaryWords: ['zażółć'] });
    await answer(spellCalls[3]!.save, { ...SPELL, dictionaryWords: ['zażółć'] });

    expect(status()).toBe('saved');
    expect(shownWords()).toEqual(['zażółć']);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('"Try again" of a failed removal keeps a word that was added meanwhile', async () => {
    spellAtStart = { ...SPELL, dictionaryWords: ['kot'] };
    await mountEditor();
    fireEvent.click(screen.getByTestId('settings-spell-dict-remove-kot'));
    addWord('zażółć');
    await act(settle);
    expect(spellCalls.map((c) => c.params)).toEqual([{ dictionaryWords: [] }]);

    await finish(spellCalls[0]!.save, 'rejects');
    expect(spellCalls[1]).toMatchObject({ method: 'spell.addWord', params: { word: 'zażółć' } });
    await answer(spellCalls[1]!.save, { ...SPELL, dictionaryWords: ['kot', 'zażółć'] });
    expect(status()).toBe('error');
    expect(shownWords()).toEqual(['kot', 'zażółć']);

    // The list that failed was `[]`: sent again as it was, it would take "zażółć" out as well.
    tryAgain();
    await act(settle);
    expect(spellCalls).toHaveLength(3);
    expect(spellCalls[2]!.params).toEqual({ dictionaryWords: ['zażółć'] });
    await answer(spellCalls[2]!.save, { ...SPELL, dictionaryWords: ['zażółć'] });
    expect(status()).toBe('saved');
    expect(shownWords()).toEqual(['zażółć']);
    expect(consoleError).not.toHaveBeenCalled();
  });
});
