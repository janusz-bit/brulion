import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type CalDavConfigDto,
  type ExternalCalendarEventDto,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  buildMonthGrid,
  getIsoWeekNumber,
  layoutTimedBlocks,
  PHONE_TIMED_LAYOUT,
  safeCalendarColor,
} from './calendarHelpers';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createCalendarTransport(options?: {
  platform?: PlatformKind;
  todayOverride?: string;
  onCall?: (method: RpcMethodName, params: unknown) => void;
}): RpcTransport {
  const platform = options?.platform ?? 'linux';
  const base = createMockTransport();
  return {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      options?.onCall?.(method, params);
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
        } as RpcResult<M>;
      }
      if (method === 'calendar.range' && options?.todayOverride) {
        return {
          ...(res as RpcResult<'calendar.range'>),
          today: options.todayOverride,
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

const SAMPLE_CALENDARS = [
  {
    id: 'cal-work',
    name: 'Work Calendar',
    accountId: 'a-primary',
    accountLabel: 'Work',
    color: '#3b82f6',
    readOnly: false,
    showEvents: true,
    alarms: true,
  },
  {
    id: 'cal-holidays',
    name: 'Public Holidays',
    accountId: 'a-primary',
    accountLabel: 'Work',
    color: '#22c55e',
    readOnly: true,
    showEvents: true,
    alarms: false,
  },
];

function makeSampleEvents(): ExternalCalendarEventDto[] {
  return [
    {
      id: 'cal-work::evt-sync::20261209T100000',
      calendarId: 'cal-work',
      uid: 'evt-sync',
      instance: '20261209T100000',
      calendarName: 'Work Calendar',
      title: 'Weekly Architecture Review',
      date: '2026-12-09',
      endDate: '2026-12-09',
      startTime: '10:00',
      endTime: '11:30',
      allDay: false,
      location: 'Room 4B',
      description: 'Review CalDAV outbox and sync latency.',
      readOnly: false,
      recurring: true,
      recurrenceRule: 'FREQ=WEEKLY;BYDAY=WE',
      reminderMinutes: 15,
      color: '#3b82f6',
      organizer: {
        address: 'boss@example.com',
        name: 'Boss',
        status: 'accepted',
        role: 'CHAIR',
      },
      attendees: [
        {
          address: 'me@example.com',
          name: 'Me',
          status: 'needsAction',
          role: 'REQ-PARTICIPANT',
        },
        {
          address: 'alex@example.com',
          name: 'Alex',
          status: 'accepted',
          role: 'REQ-PARTICIPANT',
        },
      ],
      myStatus: 'needsAction',
      isOrganizer: false,
    },
    {
      id: 'cal-holidays::evt-holiday::20261209',
      calendarId: 'cal-holidays',
      uid: 'evt-holiday',
      instance: '',
      calendarName: 'Public Holidays',
      title: 'Company Summit Day',
      date: '2026-12-09',
      endDate: '2026-12-09',
      allDay: true,
      location: '',
      description: '',
      readOnly: true,
      recurring: false,
      color: '#22c55e',
      attendees: [],
      isOrganizer: false,
    },
  ];
}

function makeCaldavConfig(overrides?: Partial<CalDavConfigDto>): CalDavConfigDto {
  return {
    enabled: true,
    serverUrl: 'https://cal.example.com/dav',
    username: 'me@example.com',
    hasPassword: true,
    calendarUrl: 'https://cal.example.com/dav/work/',
    taskListUrl: 'https://cal.example.com/dav/tasks/',
    icsFeedUrls: [],
    syncTasksBidirectional: true,
    lastSyncedAt: '10:00',
    emailAddresses: ['me@example.com'],
    alarmsEnabled: true,
    extraAccounts: [],
    ...overrides,
  };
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

describe('calendarHelpers pure calculations', () => {
  it('computes accurate ISO-8601 week numbers across year boundaries', () => {
    expect(getIsoWeekNumber('2026-01-01')).toBe(1);
    expect(getIsoWeekNumber('2026-12-28')).toBe(53);
    expect(getIsoWeekNumber('2027-01-03')).toBe(53);
    expect(getIsoWeekNumber('2027-01-04')).toBe(1);
    expect(getIsoWeekNumber('2025-12-29')).toBe(1);
    expect(getIsoWeekNumber('2024-12-30')).toBe(1);
  });

  it('builds month grids with true ISO week numbers (never hardcoded 54)', () => {
    // December 2026 spans Mon 2026-11-30 through Sun 2027-01-03 (5 weeks: W49..W53)
    const dec2026 = buildMonthGrid(2026, 11);
    expect(dec2026).toHaveLength(5);
    expect(dec2026.map((row) => row.weekNumber)).toEqual([49, 50, 51, 52, 53]);
    expect(dec2026[0]?.days[0]?.date).toBe('2026-11-30');
    expect(dec2026[4]?.days[6]?.date).toBe('2027-01-03');

    // January 2027 starts on Fri Jan 1 (W53 of 2026) and wraps cleanly into W1..W4
    const jan2027 = buildMonthGrid(2027, 0);
    expect(jan2027.map((row) => row.weekNumber)).toEqual([53, 1, 2, 3, 4]);
  });

  it('assigns non-overlapping lanes in layoutTimedBlocks', () => {
    const { visible, overflow } = layoutTimedBlocks(
      [
        { id: 'a', startMinutes: 600, endMinutes: 660, data: 'a' }, // 10:00-11:00
        { id: 'b', startMinutes: 630, endMinutes: 720, data: 'b' }, // 10:30-12:00 (overlaps a)
        { id: 'c', startMinutes: 690, endMinutes: 750, data: 'c' }, // 11:30-12:30 (overlaps b, reuses lane 0)
        { id: 'd', startMinutes: 900, endMinutes: 960, data: 'd' }, // 15:00-16:00 (isolated)
      ],
      4,
    );
    expect(overflow).toHaveLength(0);
    const byId = new Map(visible.map((x) => [x.id, x]));
    expect(byId.get('a')?.lane).toBe(0);
    expect(byId.get('a')?.totalLanes).toBe(2);
    expect(byId.get('b')?.lane).toBe(1);
    expect(byId.get('b')?.totalLanes).toBe(2);
    expect(byId.get('c')?.lane).toBe(0);
    expect(byId.get('c')?.totalLanes).toBe(2);
    expect(byId.get('d')?.lane).toBe(0);
    expect(byId.get('d')?.totalLanes).toBe(1);
  });

  it('gives phone blocks 09:00 and 09:30 a lane each: 44 px of the first would cover the second', () => {
    const inputs = [
      { id: 'mleko', startMinutes: 540, endMinutes: 570, data: 'Kupić mleko' },
      { id: 'łódź', startMinutes: 570, endMinutes: 600, data: 'Pociąg do Łodzi' },
    ];
    const lanes = (options?: typeof PHONE_TIMED_LAYOUT) =>
      layoutTimedBlocks(inputs, 2, options).visible.map((b) => [b.id, b.lane, b.totalLanes]);

    expect(lanes(PHONE_TIMED_LAYOUT)).toEqual([
      ['mleko', 0, 2],
      ['łódź', 1, 2],
    ]);
    // With the mouse blocks keep the height of their time and the whole width.
    expect(lanes()).toEqual([
      ['mleko', 0, 1],
      ['łódź', 0, 1],
    ]);
  });

  it('keeps the last phone lane free for "+N", also of a block that could span into it', () => {
    const { visible, overflow } = layoutTimedBlocks(
      [
        { id: 'a', startMinutes: 540, endMinutes: 570, data: 'a' },
        { id: 'b', startMinutes: 540, endMinutes: 570, data: 'b' },
        { id: 'c', startMinutes: 540, endMinutes: 570, data: 'c' },
        { id: 'd', startMinutes: 590, endMinutes: 620, data: 'd' },
      ],
      2,
      PHONE_TIMED_LAYOUT,
    );
    expect(visible.map((b) => [b.id, b.lane, b.laneSpan, b.totalLanes])).toEqual([['a', 0, 1, 2]]);
    expect(overflow).toHaveLength(1);
    expect(overflow[0]?.count).toBe(3);
    // Everything of the day is either drawn or counted.
    expect(visible.length + (overflow[0]?.count ?? 0)).toBe(4);
  });

  it('validates server calendar colors strictly to #rrggbb', () => {
    expect(safeCalendarColor('#3b82f6')).toBe('#3b82f6');
    expect(safeCalendarColor('  #AABBCC ')).toBe('#AABBCC');
    expect(safeCalendarColor('red')).toBeUndefined();
    expect(safeCalendarColor('#fff')).toBeUndefined();
    expect(safeCalendarColor('url(javascript:alert(1))')).toBeUndefined();
  });
});

describe('CalendarView Day/Week views, Event & Add dialogs, and Multi-Account CalDAV', () => {
  it('initializes cursor to live backend today (not hardcoded Dec 2026) and displays true ISO week numbers', async () => {
    const client = new BrulionClient(
      createCalendarTransport({ platform: 'web', todayOverride: '2027-03-17' }),
    );
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Kalendarz' }),
    );
    const view = await screen.findByTestId('calendar-view');

    await waitFor(() => {
      expect(within(view).getByTestId('calendar-title').textContent).toMatch(/2027/);
    });
    expect(within(view).getByTestId('calendar-title').textContent).not.toMatch(/2026/);
    // March 2027 begins on Monday 2027-03-01, which is ISO week 9.
    const weekNums = Array.from(view.querySelectorAll('.calendar-weeknum')).map(
      (el) => el.textContent,
    );
    expect(weekNums).toEqual(['9', '10', '11', '12', '13']);
  });

  it('switches between Month, Week, Day, and Agenda views and supports keyboard shortcuts', async () => {
    const events = makeSampleEvents();
    installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'caldav_get_config':
          return makeCaldavConfig();
        case 'caldav_list_events':
          return { events, calendars: SAMPLE_CALENDARS };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createCalendarTransport({ platform: 'linux' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Kalendarz' }),
    );
    const view = await screen.findByTestId('calendar-view');

    // Switch to Week view via segmented control
    fireEvent.click(within(view).getByRole('tab', { name: 'Tydzień' }));
    const weekGrid = await within(view).findByTestId('calendar-week-grid');
    expect(await within(weekGrid).findByText('Weekly Architecture Review')).toBeInTheDocument();
    expect(within(weekGrid).getByText('Company Summit Day')).toBeInTheDocument();

    // Switch to Day view via keyboard shortcut 'd'
    fireEvent.keyDown(window, { key: 'd' });
    const dayView = await within(view).findByTestId('calendar-day-view');
    expect(within(dayView).getByTestId('calendar-open-journal')).toBeInTheDocument();

    // Switch to Agenda via 'a', back to Month via 'm'
    fireEvent.keyDown(window, { key: 'a' });
    await within(view).findByTestId('calendar-agenda-list');
    fireEvent.keyDown(window, { key: 'm' });
    await within(view).findByTestId('calendar-grid');
  });

  it('inspects, RSVPs, edits, and deletes a recurring CalDAV event via CalendarEventDialog', async () => {
    let events = makeSampleEvents();
    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'caldav_get_config':
          return makeCaldavConfig();
        case 'caldav_list_events':
          return { events, calendars: SAMPLE_CALENDARS };
        case 'caldav_rsvp_event': {
          const payload = args.rsvp as { status: 'accepted' | 'tentative' | 'declined' };
          events = events.map((ev) =>
            ev.uid === 'evt-sync' ? { ...ev, myStatus: payload.status } : ev,
          );
          return {
            ok: true,
            synced: true,
            uid: 'evt-sync',
            calendarId: 'cal-work',
            message: 'RSVP saved',
          };
        }
        case 'caldav_update_event': {
          const payload = args.event as { title: string };
          events = events.map((ev) =>
            ev.uid === 'evt-sync' ? { ...ev, title: payload.title } : ev,
          );
          return {
            ok: true,
            synced: true,
            uid: 'evt-sync',
            calendarId: 'cal-work',
            message: 'Updated',
          };
        }
        case 'caldav_delete_event': {
          events = events.filter((ev) => ev.uid !== 'evt-sync');
          return {
            ok: true,
            synced: true,
            uid: 'evt-sync',
            calendarId: 'cal-work',
            message: 'Deleted',
          };
        }
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createCalendarTransport({ platform: 'linux' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Kalendarz' }),
    );
    const view = await screen.findByTestId('calendar-view');

    // Switch to Week view and click the event block
    fireEvent.click(within(view).getByRole('tab', { name: 'Tydzień' }));
    const weekGrid = await within(view).findByTestId('calendar-week-grid');
    const eventBtn = await within(weekGrid).findByText('Weekly Architecture Review');
    fireEvent.click(eventBtn);

    const dialog = await screen.findByTestId('calendar-event-dialog');
    expect(dialog).toHaveTextContent('Weekly Architecture Review');
    expect(dialog).toHaveTextContent('Room 4B');
    expect(dialog).toHaveTextContent('Boss');

    // RSVP Accept
    fireEvent.click(within(dialog).getByTestId('calendar-rsvp-accept'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'caldav_rsvp_event',
        {
          rsvp: expect.objectContaining({
            calendarId: 'cal-work',
            uid: 'evt-sync',
            instance: '20261209T100000',
            status: 'accepted',
          }),
        },
        undefined,
      );
    });

    // Edit title & save
    fireEvent.click(within(dialog).getByTestId('calendar-event-edit-btn'));
    const titleInput = await within(dialog).findByTestId('calendar-edit-title-input');
    fireEvent.change(titleInput, { target: { value: 'Architecture Deep Dive' } });
    fireEvent.click(within(dialog).getByTestId('calendar-edit-save-btn'));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'caldav_update_event',
        {
          event: expect.objectContaining({
            calendarId: 'cal-work',
            uid: 'evt-sync',
            title: 'Architecture Deep Dive',
          }),
        },
        undefined,
      );
    });

    // Reopen updated event and perform two-step recurring delete (entire series)
    const updatedBtn = await within(weekGrid).findByText('Architecture Deep Dive');
    fireEvent.click(updatedBtn);
    const dialog2 = await screen.findByTestId('calendar-event-dialog');
    fireEvent.click(within(dialog2).getByTestId('calendar-event-delete-btn'));
    const confirmBar = await within(dialog2).findByTestId('calendar-delete-confirm');
    fireEvent.click(within(confirmBar).getByRole('tab', { name: 'Cała seria' }));
    fireEvent.click(within(confirmBar).getByTestId('calendar-delete-confirm-btn'));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'caldav_delete_event',
        {
          event: {
            calendarId: 'cal-work',
            uid: 'evt-sync',
          },
        },
        undefined,
      );
    });
  });

  it('creates both a CalDAV Event and a Vault Task/Alarm via CalendarAddDialog', async () => {
    const rpcCalls: Array<{ method: RpcMethodName; params: unknown }> = [];
    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'caldav_get_config':
          return makeCaldavConfig();
        case 'caldav_list_events':
          return { events: makeSampleEvents(), calendars: SAMPLE_CALENDARS };
        case 'caldav_create_event':
          return {
            ok: true,
            synced: true,
            uid: 'evt-new-1',
            calendarId: 'cal-work',
            message: 'Created',
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(
      createCalendarTransport({
        platform: 'linux',
        onCall: (method, params) => rpcCalls.push({ method, params }),
      }),
    );
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Kalendarz' }),
    );
    const view = await screen.findByTestId('calendar-view');

    // Wait for external calendars to finish loading before opening Add dialog
    await waitFor(() => {
      expect(useAppStore.getState().externalCalendarSummaries.length).toBeGreaterThan(0);
    });

    // Open Add dialog — with writable CalDAV calendars present, defaults to CalDAV event
    fireEvent.click(within(view).getByTestId('calendar-add-btn'));
    const addDialog = await screen.findByTestId('calendar-add-dialog');

    fireEvent.change(within(addDialog).getByTestId('calendar-add-title-input'), {
      target: { value: 'Design Kickoff' },
    });
    fireEvent.click(within(addDialog).getByTestId('calendar-add-submit-btn'));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'caldav_create_event',
        {
          event: expect.objectContaining({
            calendarId: 'cal-work',
            title: 'Design Kickoff',
          }),
        },
        undefined,
      );
    });

    // Reopen Add dialog, switch to Vault Task / Reminder, select Alarm, and submit
    fireEvent.click(within(view).getByTestId('calendar-add-btn'));
    const addDialog2 = await screen.findByTestId('calendar-add-dialog');
    const kindSwitch = within(addDialog2).getByTestId('calendar-add-kind');
    fireEvent.click(within(kindSwitch).getByRole('tab', { name: /Zadanie/i }));
    fireEvent.change(within(addDialog2).getByTestId('calendar-add-title-input'), {
      target: { value: 'Take medicine' },
    });
    const vaultKind = within(addDialog2).getByTestId('calendar-add-vault-kind');
    fireEvent.click(within(vaultKind).getByRole('tab', { name: /Alarm/i }));
    fireEvent.click(within(addDialog2).getByTestId('calendar-add-submit-btn'));

    await waitFor(() => {
      expect(
        rpcCalls.some(
          (c) =>
            c.method === 'tasks.add' &&
            (c.params as { text?: string; alarm?: boolean }).text === 'Take medicine' &&
            (c.params as { text?: string; alarm?: boolean }).alarm === true,
        ),
      ).toBe(true);
    });
  });

  it('manages multiple CalDAV accounts inside Settings → Sync (SettingsCalDavCard)', async () => {
    let savedConfig = makeCaldavConfig({
      extraAccounts: [
        {
          id: 'acct-work',
          label: 'Work Nextcloud',
          enabled: true,
          serverUrl: 'https://work.example.com/dav',
          username: 'jan@work.example.com',
          hasPassword: true,
          calendarUrl: 'https://work.example.com/dav/cal/',
          calendarName: 'Work',
          taskListUrl: '',
          syncTasksBidirectional: false,
          alarmsEnabled: true,
          emailAddresses: ['jan@work.example.com'],
        },
      ],
    });

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'sync_get_config':
          return {
            provider: 'local',
            serverUrl: '',
            remoteFolder: 'Brulion',
            username: '',
            hasPassword: false,
            localFolder: '',
            e2eEnabled: false,
            hasE2ePassphrase: false,
          };
        case 'github_get_config':
          return {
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
        case 'syncthing_get_config':
          return {
            apiUrl: 'http://127.0.0.1:8384',
            folderId: '',
            hasApiKey: false,
            hasStignore: false,
          };
        case 'caldav_get_config':
          return savedConfig;
        case 'caldav_save_config': {
          const next = args.config as Record<string, unknown>;
          savedConfig = {
            ...savedConfig,
            enabled: Boolean(next.enabled),
            serverUrl: String(next.serverUrl ?? ''),
            username: String(next.username ?? ''),
            calendarUrl: String(next.calendarUrl ?? ''),
            taskListUrl: String(next.taskListUrl ?? ''),
            alarmsEnabled: next.alarmsEnabled !== false,
            emailAddresses: Array.isArray(next.emailAddresses)
              ? (next.emailAddresses as string[])
              : [],
            extraAccounts: Array.isArray(next.extraAccounts)
              ? (next.extraAccounts as CalDavConfigDto['extraAccounts'])
              : [],
          };
          return savedConfig;
        }
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createCalendarTransport({ platform: 'linux' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
    );
    const settings = await screen.findByTestId('settings-view');
    fireEvent.click(within(settings).getByRole('button', { name: 'Synchronizacja' }));
    const syncSection = await within(settings).findByTestId('settings-sync-section');
    const card = await within(syncSection).findByTestId('settings-caldav-card');

    // Both primary and secondary account rows appear in the accordion list
    await within(card).findByText('Work Nextcloud');
    expect(within(card).getAllByTestId('caldav-account-row')).toHaveLength(2);

    // Add a third account and save
    fireEvent.click(within(card).getByTestId('caldav-account-add-btn'));
    fireEvent.change(within(card).getByTestId('caldav-account-label-input'), {
      target: { value: 'Family Radicale' },
    });
    fireEvent.change(within(card).getByTestId('caldav-server-url-input'), {
      target: { value: 'https://radicale.home/caldav' },
    });
    fireEvent.change(within(card).getByTestId('caldav-username-input'), {
      target: { value: 'family' },
    });
    fireEvent.change(within(card).getByTestId('caldav-account-emails-input'), {
      target: { value: 'family@home.local, spouse@home.local' },
    });
    fireEvent.click(within(card).getByTestId('caldav-save-btn'));

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'caldav_save_config',
        {
          config: expect.objectContaining({
            extraAccounts: expect.arrayContaining([
              expect.objectContaining({
                label: 'Family Radicale',
                serverUrl: 'https://radicale.home/caldav',
                emailAddresses: ['family@home.local', 'spouse@home.local'],
              }),
            ]),
          }),
        },
        undefined,
      );
    });
  });

  it('moves the day panel to a day of the shown month when shifting months instead of showing an unloaded day as empty', async () => {
    const base = createCalendarTransport({ platform: 'web', todayOverride: '2026-12-22' });
    const transport: RpcTransport = {
      kind: base.kind,
      subscribe: (listener) => base.subscribe(listener),
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        const res = await base.call(method, params);
        if (method === 'calendar.range') {
          const p = params as RpcParams<'calendar.range'>;
          const allItems = [
            {
              id: 'dec-item',
              date: '2026-12-22',
              kind: 'task' as const,
              title: 'Zadanie z grudnia — żółw',
              pageId: 'page-dec',
            },
            {
              id: 'jan-item',
              date: '2027-01-01',
              kind: 'task' as const,
              title: 'Nowy Rok — łąka',
              pageId: 'page-jan',
            },
          ].filter((it) => it.date >= p.start && it.date <= p.end);
          return {
            ...(res as RpcResult<'calendar.range'>),
            today: '2026-12-22',
            items: allItems,
          } as RpcResult<M>;
        }
        return res;
      },
    };

    const client = new BrulionClient(transport);
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Kalendarz' }),
    );
    let view = await screen.findByTestId('calendar-view');
    let panel = within(view).getByTestId('calendar-day-panel');

    await waitFor(() => {
      expect(within(panel).getByText('2026-12-22')).toBeInTheDocument();
      expect(within(panel).getByText('Zadanie z grudnia — żółw')).toBeInTheDocument();
    });

    // Next month (January 2027): selects 2027-01-01 and displays its loaded entry.
    fireEvent.click(within(view).getByTestId('calendar-next'));
    await waitFor(() => {
      expect(within(panel).getByText('2027-01-01')).toBeInTheDocument();
      expect(within(panel).getByText('Nowy Rok — łąka')).toBeInTheDocument();
    });

    // Left and opened again, the Calendar is where it was, the panel and the month alike.
    const rail = within(screen.getByTestId('desktop-rail'));
    fireEvent.click(rail.getByRole('button', { name: 'Dziennik' }));
    await waitFor(() => expect(screen.queryByTestId('calendar-view')).toBeNull());
    fireEvent.click(rail.getByRole('button', { name: 'Kalendarz' }));
    view = await screen.findByTestId('calendar-view');
    panel = within(view).getByTestId('calendar-day-panel');
    await waitFor(() => {
      expect(within(panel).getByText('2027-01-01')).toBeInTheDocument();
      expect(within(panel).getByText('Nowy Rok — łąka')).toBeInTheDocument();
      expect(view.querySelector('.calendar-cell[data-date="2027-01-15"]')).not.toBeNull();
    });

    // Previous month (back to December 2026, today's month): selects today (2026-12-22).
    fireEvent.click(within(view).getByTestId('calendar-prev'));
    await waitFor(() => {
      expect(within(panel).getByText('2026-12-22')).toBeInTheDocument();
      expect(within(panel).getByText('Zadanie z grudnia — żółw')).toBeInTheDocument();
    });

    // Previous month (November 2026): selects 2026-11-01, never keeping unloaded 2026-12-22.
    fireEvent.click(within(view).getByTestId('calendar-prev'));
    await waitFor(() => {
      expect(within(panel).getByText('2026-11-01')).toBeInTheDocument();
    });
  });
});
