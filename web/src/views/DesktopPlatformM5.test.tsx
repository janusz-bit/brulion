import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  diagClearLogs,
  diagLogEvent,
  type RecentVault,
} from '@/rpc';
import { executeIpcUiRequest } from '@/shell/ipcDomBridge';
import { ShortcutField } from '@/shell/ShortcutField';
import { useAppStore } from '@/store/appStore';

function createTestClient(): BrulionClient {
  return new BrulionClient(createMockTransport());
}

describe('Milestone 5 — Desktop Platform, Windows, Diagnostics & Onboarding', () => {
  beforeEach(async () => {
    localStorage.clear();
    await diagClearLogs();
    useAppStore.getState().dispose();
  });

  afterEach(() => {
    cleanup();
    delete window.__TAURI_INTERNALS__;
    useAppStore.getState().dispose();
    localStorage.clear();
  });

  it('runs the 4-step IntroView onboarding wizard across language, look, reminders and notes', async () => {
    const client = createTestClient();
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    // Simulate desktop Tauri runtime so desktop reminder switches & notebook folder row render
    window.__TAURI_INTERNALS__ = {
      invoke: vi.fn(async (...args: unknown[]) => {
        const cmd = args[0];
        if (cmd === 'desktop_get_settings' || cmd === 'desktop_save_settings') {
          return { onboardingCompleted: false, closeToTray: true, startAtLogin: false };
        }
        return undefined;
      }),
      transformCallback: vi.fn(() => 0),
    };
    useAppStore.setState({ platform: 'linux', defaultVaultPath: '/home/demo/Brulion' });
    useAppStore.getState().setIntroOpen(true, true);
    const intro = await screen.findByTestId('intro-view');
    expect(intro).toHaveAttribute('data-step', 'language');
    expect(screen.getByTestId('intro-step-count').textContent).toMatch(/1.*4/);
    expect(screen.getByTestId('intro-date-hint')).toBeInTheDocument();

    // Switch language to English live
    fireEvent.click(screen.getByTestId('intro-lang-en'));
    await waitFor(() => {
      expect(useAppStore.getState().language).toBe('en');
    });

    // Step 2: Look, 4 theme tiles, 7 accent swatches, scale, reduce motion, preview
    fireEvent.click(screen.getByTestId('intro-next-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('intro-view')).toHaveAttribute('data-step', 'look');
    });
    expect(screen.getByTestId('intro-theme-graphite')).toBeInTheDocument();
    expect(screen.getByTestId('intro-theme-dark')).toBeInTheDocument();
    expect(screen.getByTestId('intro-theme-light')).toBeInTheDocument();
    expect(screen.getByTestId('intro-theme-system')).toBeInTheDocument();
    expect(screen.getByTestId('intro-preview')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('intro-theme-light'));
    await waitFor(() => {
      expect(useAppStore.getState().dark).toBe(false);
    });
    fireEvent.click(screen.getByTestId('intro-accent-teal'));
    await waitFor(() => {
      expect(useAppStore.getState().accent).toBe('teal');
    });
    fireEvent.click(screen.getByTestId('intro-reduce-motion'));
    await waitFor(() => {
      expect(useAppStore.getState().reduceMotion).toBe(true);
    });

    // Step 3: Permissions & Reminders
    fireEvent.click(screen.getByTestId('intro-next-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('intro-view')).toHaveAttribute('data-step', 'permissions');
    });
    expect(screen.getByTestId('intro-reminders-switch')).toBeInTheDocument();
    expect(screen.getByTestId('intro-tray-switch')).toBeInTheDocument();
    expect(screen.getByTestId('intro-autostart-switch')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('intro-test-notif-btn'));
    expect(await screen.findByTestId('intro-test-notif-feedback')).toBeInTheDocument();

    // Step 4: Notes style (Outline vs Document) + default folder
    fireEvent.click(screen.getByTestId('intro-next-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('intro-view')).toHaveAttribute('data-step', 'notes');
    });
    expect(screen.getByTestId('intro-style-outline')).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(screen.getByTestId('intro-style-document'));
    expect(screen.getByTestId('intro-style-document')).toHaveAttribute('aria-checked', 'true');
    expect(useAppStore.getState().pendingNotebookStyle).toBe('document');
    expect(screen.getByTestId('intro-notebook-folder')).toBeInTheDocument();
    expect(screen.getByTestId('intro-choose-another-btn')).toBeInTheDocument();
    expect(screen.getByTestId('intro-connect-nextcloud-btn')).toBeInTheDocument();

    // Finishing rerun closes wizard cleanly
    fireEvent.click(screen.getByTestId('intro-next-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('intro-view')).not.toBeInTheDocument();
    });
  });

  it('renders StartView for both first-run and returning users with missing-folder handling and undo remove', async () => {
    const sampleRecents: RecentVault[] = [
      {
        name: 'Notatki',
        path: '/home/demo/Dokumenty/Brulion',
        lastOpened: '2026-12-10',
        syncLabel: 'Nextcloud',
        available: true,
      },
      {
        name: 'Archiwum',
        path: '/mnt/usb/Archiwum',
        lastOpened: '2026-11-02',
        syncLabel: undefined,
        available: false,
      },
    ];
    const baseTransport = createMockTransport();
    const client = new BrulionClient({
      ...baseTransport,
      async call(method, params) {
        const res = await baseTransport.call(method, params);
        if (method === 'vault.status' && res && typeof res === 'object') {
          return { ...res, recentVaults: sampleRecents } as typeof res;
        }
        return res;
      },
    });
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    // Returning user with an available Nextcloud vault and a missing folder
    useAppStore.setState({
      platform: 'linux',
      recentVaults: sampleRecents,
    });
    useAppStore.getState().setStartScreenOpen(true, 'switch');

    const startView = await screen.findByTestId('start-view');
    expect(startView).toHaveAttribute('data-returning', 'true');
    expect(screen.getByTestId('start-recents')).toBeInTheDocument();
    expect(screen.getByTestId('start-open-panel')).toBeInTheDocument();
    expect(screen.getByTestId('start-action-import')).toBeInTheDocument();
    expect(screen.getByTestId('start-action-sync')).toBeInTheDocument();
    expect(screen.getByTestId('start-action-github')).toBeInTheDocument();
    expect(screen.getByTestId('start-action-sample')).toBeInTheDocument();

    // Clicking a missing recent expands inline Locate / Remove actions instead of crashing
    fireEvent.click(screen.getByTestId('start-recent-1'));
    expect(await screen.findByTestId('start-recent-remove-1')).toBeInTheDocument();

    // Removing a recent hides it optimistically and offers an Undo toast
    fireEvent.click(screen.getByTestId('start-recent-remove-1'));
    await waitFor(() => {
      expect(screen.queryByTestId('start-recent-1')).not.toBeInTheDocument();
    });
    expect(useAppStore.getState().toasts.some((toast) => Boolean(toast.onAction))).toBe(true);
    // Undo restores the removed recent entry immediately
    const undoToast = useAppStore.getState().toasts.find((toast) => Boolean(toast.onAction));
    undoToast?.onAction?.();
    expect(await screen.findByTestId('start-recent-1')).toBeInTheDocument();

    // First-run layout (no recent notebooks) shows the 4-item About guide
    useAppStore.setState({ recentVaults: [] });
    await waitFor(() => {
      expect(screen.getByTestId('start-view')).toHaveAttribute('data-returning', 'false');
    });
    expect(screen.getByTestId('start-about-docs')).toBeInTheDocument();

    // Opening sample notebook dismisses StartView and switches to documentation vault
    fireEvent.click(screen.getByTestId('start-action-sample'));
    await waitFor(() => {
      expect(screen.queryByTestId('start-view')).not.toBeInTheDocument();
    });
  });

  it('StartView keeps a missing notebook in the list when the folder picked for it was not opened', async () => {
    const missing = '/mnt/usb/Żółte notatki';
    const base = createMockTransport();
    const client = new BrulionClient({
      ...base,
      async call(method, params) {
        const res = await base.call(method, params);
        if (method !== 'vault.status') return res;
        const recent = { name: 'Żółte notatki', path: missing, lastOpened: '2026-11-02' };
        return { ...(res as object), recentVaults: [{ ...recent, available: false }] } as typeof res;
      },
    });
    render(<App client={client} />);
    await screen.findByTestId('app-shell');
    const { openVault, deleteVault } = useAppStore.getState();
    const open = vi.fn(async () => false);
    const remove = vi.fn(async () => null);
    window.__TAURI_INTERNALS__ = {
      invoke: vi.fn(async (...args: unknown[]) =>
        args[0] === 'plugin:dialog|open' ? '/home/demo/Notatki' : {},
      ),
      transformCallback: vi.fn(() => 0),
    };
    useAppStore.setState({ platform: 'linux', language: 'pl', openVault: open, deleteVault: remove });
    try {
      useAppStore.getState().setStartScreenOpen(true, 'switch');
      fireEvent.click(await screen.findByText('Nie znaleziono folderu'));
      fireEvent.click(await screen.findByRole('button', { name: 'Wskaż folder…' }));
      await waitFor(() => expect(open).toHaveBeenCalledExactlyOnceWith('/home/demo/Notatki'));
      expect(remove).not.toHaveBeenCalled();
      expect(screen.getByTestId('start-view')).toBeInTheDocument();
      // Wait for busyAction to clear so the second click is not ignored.
      expect(await screen.findByTestId('start-recent-remove-0')).toBeInTheDocument();

      open.mockResolvedValue(true);
      const draftOf = (path: string) =>
        window.localStorage.getItem(`brulion.quickCapture.draft.v2:${path}`);
      window.localStorage.setItem(`brulion.quickCapture.draft.v2:${missing}`, 'Kupić żółty ser');
      fireEvent.click(screen.getByRole('button', { name: 'Wskaż folder…' }));
      await waitFor(() => expect(screen.queryByTestId('start-view')).not.toBeInTheDocument());
      expect(open).toHaveBeenCalledTimes(2);
      expect(remove).toHaveBeenCalledExactlyOnceWith(missing, false);
      // What was typed for it is where it is now.
      expect(draftOf(missing)).toBeNull();
      expect(draftOf(useAppStore.getState().vaultPath)).toBe('Kupić żółty ser');
    } finally {
      useAppStore.setState({ openVault, deleteVault });
    }
  });

  it('LogsView folds its filters behind a button that says when one is on (low windows show only the button)', async () => {
    await diagLogEvent('sync', 'error', 'Upload failed: 507 Insufficient Storage');
    await diagLogEvent('index', 'info', 'Indexed 120 pages');

    const client = createTestClient();
    render(<App client={client} />);
    await screen.findByTestId('app-shell');
    useAppStore.getState().setLogsOpen(true);
    const modal = await screen.findByTestId('logs-modal');

    const toggle = screen.getByTestId('logs-filters-toggle');
    expect(toggle).toHaveAccessibleName('Filtry');
    expect(toggle).toHaveAttribute('aria-controls', 'logs-filters');
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(toggle).toHaveAttribute('data-active', 'false');
    expect(modal).toHaveAttribute('data-filters-open', 'false');
    // The filters are in the document (a normal window shows them), folded only by CSS.
    expect(document.getElementById('logs-filters')).toContainElement(screen.getByTestId('logs-cat-io'));

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(modal).toHaveAttribute('data-filters-open', 'true');

    // A filter that is on shows on the button even when the filters are folded again.
    fireEvent.click(screen.getByTestId('logs-cat-sync'));
    fireEvent.click(toggle);
    expect(modal).toHaveAttribute('data-filters-open', 'false');
    expect(toggle).toHaveAttribute('data-active', 'true');
    expect(toggle).toHaveAccessibleDescription(screen.getByTestId('logs-count').textContent!);

    // Used in a tall window, they stay when a phone's keyboard makes it low, and one press folds them.
    const search = modal.querySelector<HTMLInputElement>('.logs-filters__search input')!;
    act(() => search.focus());
    expect(modal).toHaveAttribute('data-filters-open', 'true');
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(toggle);
    expect(modal).toHaveAttribute('data-filters-open', 'false');
    act(() => toggle.focus());

    // "/" in the list goes to the search field, so it unfolds the filters first.
    fireEvent.keyDown(screen.getByTestId('logs-list'), { key: '/' });
    expect(modal).toHaveAttribute('data-filters-open', 'true');
    expect(search).toHaveFocus();
  });

  it('filters, searches, expands and clears entries in LogsView', async () => {
    await diagLogEvent('sync', 'error', 'Upload failed: 507 Insufficient Storage');
    await diagLogEvent('net', 'warning', 'Retrying in 30 s');
    await diagLogEvent('index', 'info', 'Indexed 120 pages');

    const client = createTestClient();
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    useAppStore.getState().setLogsOpen(true);
    await screen.findByTestId('logs-modal');

    // Problem badge counts warnings + errors = 2
    await waitFor(() => {
      expect(screen.getByTestId('logs-problem-badge')).toHaveTextContent('2');
    });
    expect(screen.getAllByTestId('logs-row')).toHaveLength(3);

    // Filter by category: sync
    fireEvent.click(screen.getByTestId('logs-cat-sync'));
    expect(screen.getAllByTestId('logs-row')).toHaveLength(1);
    fireEvent.click(screen.getByTestId('logs-cat-all'));

    // Filter by severity: errors
    fireEvent.click(screen.getByTestId('logs-severity-errors'));
    expect(screen.getAllByTestId('logs-row')).toHaveLength(1);
    fireEvent.click(screen.getByTestId('logs-severity-all'));

    // Expand first row detail
    const firstRowBtn = screen.getAllByTestId('logs-row')[0]!.querySelector('button')!;
    fireEvent.click(firstRowBtn);
    expect(await screen.findByTestId('logs-row-detail')).toBeInTheDocument();

    // Toggle detailed logging switch
    const detailedSwitch = screen.getByTestId('logs-detailed-switch');
    expect(detailedSwitch).toHaveAttribute('aria-checked', 'false');
    fireEvent.click(detailedSwitch);
    await waitFor(() => {
      expect(detailedSwitch).toHaveAttribute('aria-checked', 'true');
    });

    // Two-step clear
    fireEvent.click(screen.getByTestId('logs-clear-btn'));
    fireEvent.click(await screen.findByTestId('logs-clear-confirm-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('logs-empty')).toBeInTheDocument();
    });
  });

  it('captures journal note in QuickCaptureModal and renders standalone quick-capture window', async () => {
    const client = createTestClient();
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    useAppStore.getState().openQuickCapture('Buy coffee');
    await screen.findByTestId('quick-capture');
    expect(screen.getByTestId('quick-capture')).toHaveAttribute('data-host', 'modal');

    const textarea = screen.getByTestId('capture-textarea') as HTMLTextAreaElement;
    expect(textarea.value).toBe('Buy coffee');

    // Clicking hint chip inserts tag syntax
    fireEvent.click(screen.getByTestId('capture-hint-tag'));
    expect(textarea.value).toContain('#');

    // Switch target to page shows title input
    fireEvent.click(screen.getByTestId('capture-target-page'));
    expect(screen.getByTestId('capture-title-input')).toBeInTheDocument();

    // Switch back to journal and save
    fireEvent.click(screen.getByTestId('capture-target-journal'));
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('quick-capture')).not.toBeInTheDocument();
    });

    cleanup();

    // Standalone OS window route
    render(<App client={createTestClient()} windowKindOverride="quick-capture" windowInitialTextOverride="Standalone note" />);
    const winRoot = await screen.findByTestId('window-root');
    expect(winRoot).toHaveAttribute('data-window', 'quick-capture');
    await screen.findByTestId('quick-capture');
    expect(screen.queryByTestId('app-shell')).not.toBeInTheDocument();
  });

  it('renders TrayCalendarWindow with week strip, month grid toggle, task undo and inline capture', async () => {
    const client = createTestClient();
    render(<App client={client} windowKindOverride="tray-calendar" />);

    const winRoot = await screen.findByTestId('window-root');
    expect(winRoot).toHaveAttribute('data-window', 'tray-calendar');
    await screen.findByTestId('tray-popup');
    expect(screen.getByTestId('tray-week')).toBeInTheDocument();
    expect(screen.queryByTestId('tray-month')).not.toBeInTheDocument();

    // Expand month grid
    fireEvent.click(screen.getByTestId('tray-month-toggle'));
    expect(await screen.findByTestId('tray-month')).toBeInTheDocument();

    // Inline capture adds a task
    const input = screen.getByTestId('tray-capture-input');
    fireEvent.change(input, { target: { value: 'Call architect' } });
    fireEvent.submit(screen.getByTestId('tray-capture'));
    await waitFor(() => {
      expect((screen.getByTestId('tray-capture-input') as HTMLInputElement).value).toBe('');
    });
  });

  it('renders standalone PageWindowShell without split button and with breadcrumb & return button', async () => {
    const client = createTestClient();
    const tree = await client.call('tree.list', {});
    const firstPage = tree.folders.flatMap((f) => f.pages)[0]!;

    render(
      <App
        client={client}
        windowKindOverride="page"
        windowPageIdOverride={firstPage.id}
      />,
    );

    const shell = await screen.findByTestId('page-window-shell');
    expect(shell).toHaveAttribute('data-window', 'page');
    await waitFor(() => {
      expect(screen.getByTestId('page-window-title')).toHaveTextContent(firstPage.title);
    });
    expect(screen.getByTestId('page-window-back-btn')).toBeDisabled();
    expect(screen.getByTestId('page-window-forward-btn')).toBeDisabled();
    expect(screen.getByTestId('page-window-return-btn')).toBeInTheDocument();
    expect(screen.queryByTestId('page-split-btn')).not.toBeInTheDocument();
    expect(screen.queryByTestId('page-open-window-btn')).not.toBeInTheDocument();
  });

  it('shows ShellUpdateBanner and ShellTimerBanner in shell-banners stack and handles actions', async () => {
    const client = createTestClient();
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    // Trigger available update
    useAppStore.setState({
      updateStatus: {
        currentVersion: '0.43.0',
        latestVersion: '0.44.0',
        updateAvailable: true,
        releaseUrl: 'https://github.com/janusz-bit/brulion/releases/tag/v0.44.0',
        dismissedVersion: '',
        checkedAt: new Date().toISOString(),
      },
      updateDismissedSession: false,
    });

    const updateBanner = await screen.findByTestId('shell-update-banner');
    expect(updateBanner).toBeInTheDocument();
    expect(screen.getByTestId('shell-update-version')).toHaveTextContent('v0.44.0');

    // Start a global timer (e.g. from Gym)
    const timerId = useAppStore.getState().startGlobalTimer({
      id: 'gym-rest',
      kind: 'rest',
      subject: 'Back squat',
      durationSeconds: 90,
      originDestination: 'gym',
    });

    const timerBanner = await screen.findByTestId('shell-timer-banner');
    expect(timerBanner).toHaveAttribute('data-state', 'running');
    expect(screen.getByTestId('shell-timer-label').textContent).toContain('Back squat');
    expect(screen.getByTestId('shell-timer-jump-btn')).toBeInTheDocument();

    // Pause, +30s, mark done, restart, dismiss
    fireEvent.click(screen.getByTestId('shell-timer-pause-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('shell-timer-banner')).toHaveAttribute('data-state', 'paused');
    });

    fireEvent.click(screen.getByTestId('shell-timer-add30-btn'));
    expect(useAppStore.getState().activeTimers[0]!.durationSeconds).toBe(120);

    useAppStore.getState().markGlobalTimerDone(timerId);
    await waitFor(() => {
      expect(screen.getByTestId('shell-timer-banner')).toHaveAttribute('data-state', 'done');
    });
    expect(screen.getByTestId('shell-timer-restart-btn')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('shell-timer-dismiss-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('shell-timer-banner')).not.toBeInTheDocument();
    });

    // Skip update version hides banner and persists dismissedVersion
    fireEvent.click(screen.getByTestId('shell-update-skip-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('shell-update-banner')).not.toBeInTheDocument();
    });
  });

  it('renders Settings -> Application (system) section and ShortcutField key recorder', async () => {
    const client = createTestClient();
    render(<App client={client} />);
    await screen.findByTestId('app-shell');

    await useAppStore.getState().openSettingsSection('system');
    await screen.findByTestId('settings-system-section');

    expect(screen.getByTestId('settings-system-updates')).toBeInTheDocument();
    expect(screen.getByTestId('settings-license-link')).toHaveAttribute('rel', 'noreferrer');
    expect(screen.getByTestId('settings-source-link')).toHaveAttribute('rel', 'noreferrer');

    // Check for updates transitions status to current
    fireEvent.click(screen.getByTestId('settings-check-updates-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('settings-update-status')).toHaveAttribute('data-state', 'current');
    });

    // Open event log button opens LogsView modal
    fireEvent.click(screen.getByTestId('settings-open-logs-btn'));
    expect(await screen.findByTestId('logs-modal')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('logs-close-btn'));

    // Re-run welcome wizard opens IntroView
    fireEvent.click(screen.getByTestId('settings-rerun-intro-btn'));
    expect(await screen.findByTestId('intro-view')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('intro-close-btn'));

    // Test ShortcutField recording in isolation
    let recorded = 'CommandOrControl+Shift+Space';
    const { rerender } = render(
      <ShortcutField
        value={recorded}
        onChange={(v) => {
          recorded = v;
        }}
        testId="test-shortcut"
        ariaLabel="Shortcut"
        recordingLabel="Press keys…"
        emptyLabel="Not set"
      />,
    );
    const field = screen.getByTestId('test-shortcut');
    fireEvent.click(field);
    expect(field).toHaveAttribute('data-recording', 'true');
    fireEvent.keyDown(field, { key: 'k', ctrlKey: true, altKey: true });
    expect(recorded).toBe('CommandOrControl+Alt+K');

    rerender(
      <ShortcutField
        value={recorded}
        onChange={(v) => {
          recorded = v;
        }}
        testId="test-shortcut"
        ariaLabel="Shortcut"
        recordingLabel="Press keys…"
        emptyLabel="Not set"
      />,
    );
    fireEvent.click(screen.getByTestId('test-shortcut'));
    fireEvent.keyDown(screen.getByTestId('test-shortcut'), { key: 'Backspace' });
    expect(recorded).toBe('');
  });

  it('executes live DOM automation requests through ipcDomBridge', async () => {
    let clicked = false;
    render(
      <div>
        <input data-testid="ipc-demo-input" defaultValue="" />
        <button
          type="button"
          data-testid="ipc-demo-btn"
          onClick={() => {
            clicked = true;
          }}
        >
          Trigger IPC
        </button>
      </div>,
    );

    // The control protocol's own method names and parameters, as the shell passes them on
    // (`src-tauri/src/ipc_server.rs`); `shell/ipcDomBridge.test.tsx` covers the bridge in full.
    const findRes = await executeIpcUiRequest({
      reqId: 1,
      method: 'find',
      params: { objectName: 'ipc-demo-btn' },
    });
    expect(findRes.ok).toBe(true);
    expect((findRes.result as { total: number }).total).toBe(1);

    await executeIpcUiRequest({
      reqId: 2,
      method: 'click',
      params: { objectName: 'ipc-demo-input' },
    });
    const typeRes = await executeIpcUiRequest({
      reqId: 3,
      method: 'type',
      params: { text: 'hello cli' },
    });
    expect(typeRes.ok).toBe(true);
    expect((screen.getByTestId('ipc-demo-input') as HTMLInputElement).value).toBe('hello cli');

    const clickRes = await executeIpcUiRequest({
      reqId: 4,
      method: 'click',
      params: { text: 'Trigger IPC' },
    });
    expect(clickRes.ok).toBe(true);
    expect(clicked).toBe(true);
  });
});
