import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createSpyPlatformTransport(platform: PlatformKind): RpcTransport {
  const base = createMockTransport();
  return {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function installMockTauriInvoke(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      return cbId++;
    }
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
  return invoke;
}

async function openSettingsSyncSection() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
  );
  const settings = await screen.findByTestId('settings-view');
  fireEvent.click(within(settings).getByRole('button', { name: 'Synchronizacja' }));
  return within(settings).findByTestId('settings-sync-section');
}

beforeEach(() => {
  window.localStorage.clear();
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Wave 11A: GitHub/GitLab/Codeberg, CalDAV & Syncthing UI', () => {
  it('configures, tests, and syncs GitHub/GitLab/Codeberg repository inside Settings → Sync', async () => {
    let savedGithub = {
      hostKind: 'github',
      apiBaseUrl: '',
      owner: '',
      repo: '',
      branch: 'main',
      subdir: '',
      hasToken: false,
      autoPullOnOpen: false,
      commitAuthorName: '',
      commitAuthorEmail: '',
      lastSyncedAt: '',
      lastCommitSha: '',
    };

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'sync_get_config':
          return { provider: 'local', serverUrl: '', remoteFolder: 'Brulion', username: '', hasPassword: false, localFolder: '', e2eEnabled: false, hasE2ePassphrase: false };
        case 'github_get_config':
          return savedGithub;
        case 'github_save_config': {
          const cfg = args.config as Record<string, unknown>;
          savedGithub = {
            ...savedGithub,
            hostKind: String(cfg.hostKind ?? 'github'),
            apiBaseUrl: String(cfg.apiBaseUrl ?? ''),
            owner: String(cfg.owner ?? ''),
            repo: String(cfg.repo ?? ''),
            branch: String(cfg.branch ?? 'main'),
            subdir: String(cfg.subdir ?? ''),
            hasToken: Boolean(cfg.token) || (savedGithub.hasToken && !cfg.clearToken),
          };
          return savedGithub;
        }
        case 'github_test_connection':
          return {
            ok: true,
            message: 'Connected to jan/notatki (main @ 1234abcd, read/write)',
            defaultBranch: 'main',
            headSha: '1234abcd5678ef90',
          };
        case 'github_sync_now':
          savedGithub = { ...savedGithub, lastSyncedAt: '15:10', lastCommitSha: '9988aabb7766' };
          return {
            ok: true,
            pulledFiles: 2,
            pushedFiles: 1,
            headSha: '9988aabb7766',
            conflicts: [],
            message: 'Synced (↓2 ↑1)',
          };
        case 'caldav_get_config':
          return { enabled: false, serverUrl: '', username: '', hasPassword: false, calendarUrl: '', taskListUrl: '', icsFeedUrls: [], syncTasksBidirectional: false, lastSyncedAt: '' };
        case 'syncthing_get_config':
          return { apiUrl: 'http://127.0.0.1:8384', folderId: '', hasApiKey: false, hasStignore: false };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const syncSection = await openSettingsSyncSection();

    const ghCard = await within(syncSection).findByTestId('settings-github-card');
    fireEvent.click(within(ghCard).getByRole('tab', { name: 'Codeberg / Forgejo' }));

    const apiInput = within(ghCard).getByTestId('github-api-base-input');
    fireEvent.change(apiInput, { target: { value: 'https://codeberg.org' } });
    fireEvent.change(within(ghCard).getByTestId('github-owner-input'), { target: { value: 'jan' } });
    fireEvent.change(within(ghCard).getByTestId('github-repo-input'), { target: { value: 'notatki' } });
    fireEvent.change(within(ghCard).getByTestId('github-token-input'), {
      target: { value: 'cb_pat_secret' },
    });

    fireEvent.click(within(ghCard).getByTestId('github-test-btn'));
    const statusBanner = await within(ghCard).findByTestId('github-status-banner');
    expect(statusBanner).toHaveTextContent('Connected to jan/notatki');

    fireEvent.click(within(ghCard).getByTestId('github-sync-btn'));
    const syncBanner = await within(ghCard).findByTestId('github-sync-banner');
    expect(syncBanner).toHaveTextContent('Synced (↓2 ↑1)');
    expect(syncBanner).toHaveTextContent('9988aabb');

    expect(invoke).toHaveBeenCalledWith(
      'github_sync_now',
      { mode: 'sync' },
      undefined,
    );
  });

  it('discovers CalDAV calendars, toggles bidirectional tasks, checks Syncthing status, and writes .stignore', async () => {
    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'sync_get_config':
          return { provider: 'local', serverUrl: '', remoteFolder: 'Brulion', username: '', hasPassword: false, localFolder: '', e2eEnabled: false, hasE2ePassphrase: false };
        case 'github_get_config':
          return { hostKind: 'github', apiBaseUrl: '', owner: '', repo: '', branch: 'main', subdir: '', hasToken: false, autoPullOnOpen: false, commitAuthorName: '', commitAuthorEmail: '', lastSyncedAt: '', lastCommitSha: '' };
        case 'caldav_get_config':
          return { enabled: false, serverUrl: '', username: '', hasPassword: false, calendarUrl: '', taskListUrl: '', icsFeedUrls: [], syncTasksBidirectional: false, lastSyncedAt: '' };
        case 'caldav_save_config': {
          const cfg = args.config as Record<string, unknown>;
          return {
            enabled: Boolean(cfg.enabled),
            serverUrl: String(cfg.serverUrl ?? ''),
            username: String(cfg.username ?? ''),
            hasPassword: Boolean(cfg.password),
            calendarUrl: String(cfg.calendarUrl ?? ''),
            taskListUrl: String(cfg.taskListUrl ?? ''),
            icsFeedUrls: Array.isArray(cfg.icsFeedUrls) ? cfg.icsFeedUrls : [],
            syncTasksBidirectional: Boolean(cfg.syncTasksBidirectional),
            lastSyncedAt: '15:20',
          };
        }
        case 'caldav_test_connection':
          return {
            ok: true,
            message: 'Connected — discovered 2 calendar(s)',
            calendars: [
              {
                url: 'https://dav.example.org/calendars/jan/home/',
                displayName: 'Personal',
                supportsEvents: true,
                supportsTasks: false,
              },
              {
                url: 'https://dav.example.org/calendars/jan/tasks/',
                displayName: 'Work Tasks',
                supportsEvents: false,
                supportsTasks: true,
              },
            ],
          };
        case 'caldav_sync_now':
          return {
            ok: true,
            eventsSynced: 9,
            tasksPulled: 3,
            tasksPushed: 1,
            message: 'Synced 9 event(s), ↓3 / ↑1 task(s)',
          };
        case 'caldav_list_events':
          return { events: [] };
        case 'syncthing_get_config':
          return { apiUrl: 'http://127.0.0.1:8384', folderId: '', hasApiKey: false, hasStignore: false };
        case 'syncthing_status':
          return {
            ok: true,
            state: 'idle',
            folderId: 'vault-sync',
            folderLabel: 'Brulion',
            completionPercent: 100,
            needFiles: 0,
            globalFiles: 88,
            needBytes: 0,
            globalBytes: 420_000,
            connectedDevices: 2,
            errors: 0,
            message: "Folder 'vault-sync': idle (100.0% in sync, 2 connected peer(s))",
          };
        case 'syncthing_write_stignore':
          return { written: true, path: '/vault/.stignore', alreadyExisted: false };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const syncSection = await openSettingsSyncSection();

    // CalDAV discovery & selection
    const caldavCard = await within(syncSection).findByTestId('settings-caldav-card');
    fireEvent.change(within(caldavCard).getByTestId('caldav-server-url-input'), {
      target: { value: 'https://dav.example.org' },
    });
    fireEvent.change(within(caldavCard).getByTestId('caldav-username-input'), {
      target: { value: 'jan' },
    });
    fireEvent.change(within(caldavCard).getByTestId('caldav-password-input'), {
      target: { value: 'caldav-pass' },
    });

    fireEvent.click(within(caldavCard).getByTestId('caldav-discover-btn'));
    const discovered = await within(caldavCard).findByTestId('caldav-discovered-list');
    expect(discovered).toHaveTextContent('Personal');
    expect(discovered).toHaveTextContent('Work Tasks');

    fireEvent.click(within(discovered).getByRole('button', { name: 'Użyj jako kalendarz' }));
    fireEvent.click(within(discovered).getByRole('button', { name: 'Użyj jako zadania' }));

    expect((within(caldavCard).getByTestId('caldav-calendar-url-input') as HTMLInputElement).value).toBe(
      'https://dav.example.org/calendars/jan/home/',
    );
    expect((within(caldavCard).getByTestId('caldav-task-list-url-input') as HTMLInputElement).value).toBe(
      'https://dav.example.org/calendars/jan/tasks/',
    );

    fireEvent.click(within(caldavCard).getByTestId('caldav-sync-btn'));
    const calSyncBanner = await within(caldavCard).findByTestId('caldav-sync-banner');
    expect(calSyncBanner).toHaveTextContent('Synced 9 event(s), ↓3 / ↑1 task(s)');

    // Syncthing check status + write .stignore
    const stCard = await within(syncSection).findByTestId('settings-syncthing-card');
    fireEvent.change(within(stCard).getByTestId('syncthing-api-key-input'), {
      target: { value: 'st-api-key' },
    });
    fireEvent.click(within(stCard).getByTestId('syncthing-check-btn'));

    const stBanner = await within(stCard).findByTestId('syncthing-status-banner');
    expect(stBanner).toHaveTextContent('idle');
    expect(stBanner).toHaveTextContent('100.0%');
    expect(stBanner).toHaveTextContent('88');

    fireEvent.click(within(stCard).getByTestId('syncthing-stignore-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'syncthing_write_stignore',
        { overwrite: false },
        undefined,
      );
    });
  });

  it('renders external CalDAV/ICS events cleanly in CalendarView and CalDAV sync button in TasksView when enabled', async () => {
    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'caldav_list_events':
          return {
            events: [
              {
                id: 'c-events:evt-1:2026-12-07:11:00',
                title: 'External Architecture Sync',
                date: '2026-12-07',
                startTime: '11:00',
                endTime: '12:00',
                allDay: false,
                calendarName: 'Team Calendar',
                location: 'Room A',
                description: 'Quarterly sync',
              },
            ],
          };
        case 'caldav_get_config':
          return {
            enabled: true,
            serverUrl: 'https://dav.example.org',
            username: 'jan',
            hasPassword: true,
            calendarUrl: 'https://dav.example.org/calendars/jan/home/',
            taskListUrl: 'https://dav.example.org/calendars/jan/tasks/',
            icsFeedUrls: [],
            syncTasksBidirectional: true,
            lastSyncedAt: '10:45',
          };
        case 'caldav_sync_now':
          return {
            ok: true,
            eventsSynced: 4,
            tasksPulled: 2,
            tasksPushed: 1,
            message: 'Synced 4 event(s), ↓2 / ↑1 task(s)',
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open CalendarView -> external event shows in selected day panel
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Kalendarz' }),
    );
    const calView = await screen.findByTestId('calendar-view');
    const extEvent = await within(calView).findByTestId('calendar-external-event');
    expect(extEvent).toHaveTextContent('External Architecture Sync');
    expect(extEvent).toHaveTextContent('Team Calendar');
    expect(extEvent).toHaveTextContent('11:00–12:00');
    expect(extEvent).toHaveTextContent('Room A');

    // Open TasksView -> compact CalDAV tasks sync trigger & last synced pill appear
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Zadania' }),
    );
    const tasksView = await screen.findByTestId('tasks-view');
    const syncBtn = await within(tasksView).findByTestId('tasks-caldav-sync-btn');
    expect(within(tasksView).getByTestId('tasks-caldav-last-sync')).toHaveTextContent('10:45');

    fireEvent.click(syncBtn);
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('caldav_sync_now', {}, undefined);
    });
  });

  it('hides CalDAV tasks sync button and external calendar clutter when unconfigured', async () => {
    installMockTauriInvoke((cmd) => {
      if (cmd === 'caldav_get_config') {
        return {
          enabled: false,
          serverUrl: '',
          username: '',
          hasPassword: false,
          calendarUrl: '',
          taskListUrl: '',
          icsFeedUrls: [],
          syncTasksBidirectional: false,
          lastSyncedAt: '',
        };
      }
      if (cmd === 'caldav_list_events') {
        return { events: [] };
      }
      return undefined;
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Kalendarz' }),
    );
    const calView = await screen.findByTestId('calendar-view');
    expect(within(calView).queryByTestId('calendar-external-event')).not.toBeInTheDocument();

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Zadania' }),
    );
    const tasksView = await screen.findByTestId('tasks-view');
    expect(within(tasksView).queryByTestId('tasks-caldav-sync-btn')).not.toBeInTheDocument();
  });
});
