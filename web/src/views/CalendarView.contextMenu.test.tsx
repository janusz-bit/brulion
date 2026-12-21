import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type CalDavConfigDto,
  type ExternalCalendarEventDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { longPress, rightClick, setViewport, useLongPressTimers } from '@/test/contextMenuUtils';

const TODAY = '2026-12-09';

function installMockTauriInvoke(handler: (cmd: string) => unknown) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string) => {
    if (cmd === 'plugin:event|listen') return cbId++;
    return handler(cmd);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => p),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return invoke;
}

const CALENDARS = [
  {
    id: 'cal-work',
    name: 'Praca',
    accountId: 'a-primary',
    accountLabel: 'Work',
    color: '#3b82f6',
    readOnly: false,
    showEvents: true,
    alarms: true,
  },
  {
    id: 'cal-holidays',
    name: 'Święta',
    accountId: 'a-primary',
    accountLabel: 'Work',
    color: '#22c55e',
    readOnly: true,
    showEvents: true,
    alarms: false,
  },
];

const WRITABLE: ExternalCalendarEventDto = {
  id: 'cal-work::evt-sync::20261209T100000',
  calendarId: 'cal-work',
  uid: 'evt-sync',
  instance: '20261209T100000',
  calendarName: 'Praca',
  title: 'Spotkanie z Żółwiem — Łódź',
  date: TODAY,
  endDate: TODAY,
  startTime: '10:00',
  endTime: '11:30',
  allDay: false,
  location: 'Sala 4B',
  description: '',
  readOnly: false,
  recurring: true,
  recurrenceRule: 'FREQ=WEEKLY;BYDAY=WE',
  reminderMinutes: 15,
  color: '#3b82f6',
  attendees: [],
  isOrganizer: true,
};

const READ_ONLY: ExternalCalendarEventDto = {
  id: 'cal-holidays::evt-holiday::20261209',
  calendarId: 'cal-holidays',
  uid: 'evt-holiday',
  instance: '',
  calendarName: 'Święta',
  title: 'Dzień Zażółć gęślą jaźń',
  date: TODAY,
  endDate: TODAY,
  allDay: true,
  location: '',
  description: '',
  readOnly: true,
  recurring: false,
  color: '#22c55e',
  attendees: [],
  isOrganizer: false,
};

function caldavConfig(): CalDavConfigDto {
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
  };
}

function transport(): RpcTransport {
  const base = createMockTransport({ language: 'en' });
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return { ...(res as RpcResult<'app.bootstrap'>), platform: 'linux' } as RpcResult<M>;
      }
      if (method === 'calendar.range') {
        return { ...(res as RpcResult<'calendar.range'>), today: TODAY } as RpcResult<M>;
      }
      return res;
    },
    subscribe: (listener) => base.subscribe(listener),
  };
}

let invoke: ReturnType<typeof installMockTauriInvoke>;

async function openCalendar(viewTab?: 'Week' | 'Day' | 'Agenda') {
  invoke = installMockTauriInvoke((cmd) => {
    switch (cmd) {
      case 'caldav_get_config':
        return caldavConfig();
      case 'caldav_list_events':
        return { events: [WRITABLE, READ_ONLY], calendars: CALENDARS };
      default:
        return undefined;
    }
  });
  render(<App client={new BrulionClient(transport())} />);
  await screen.findByTestId('journal-view');
  if (window.innerWidth < 720) {
    // The phone's shell has no desktop rail.
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'calendar' });
    });
  } else {
    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Calendar' }));
  }
  const view = await screen.findByTestId('calendar-view');
  if (viewTab) fireEvent.click(within(view).getByRole('tab', { name: viewTab }));
  return view;
}

function deleteCalls(): number {
  return invoke.mock.calls.filter(([cmd]) => cmd === 'caldav_delete_event').length;
}

describe('Calendar event context menu', () => {
  beforeEach(() => {
    window.localStorage.clear();
    resetOverlayStackForTests();
    setViewport(1280, 900);
  });
  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    resetOverlayStackForTests();
    useAppStore.getState().dispose();
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__;
  });

  it('opens on a timed block of the week grid with Open, Edit and Delete for a writable event', async () => {
    const view = await openCalendar('Week');
    const grid = await within(view).findByTestId('calendar-week-grid');
    const block = (await within(grid).findByText(WRITABLE.title)).closest('button')!;

    const event = rightClick(block, 300, 200);

    expect(event.defaultPrevented).toBe(true);
    const menu = screen.getByTestId('calendar-event-context-menu');
    expect(menu.getAttribute('aria-label')).toBe(`Actions for event “${WRITABLE.title}”`);
    expect(['open', 'edit', 'delete'].map((id) => screen.getByTestId(`calendar-ctx-${id}`).textContent)).toEqual([
      'Open',
      'Edit',
      'Delete',
    ]);
  });

  it('Open shows the inspect view; Edit shows the form', async () => {
    const view = await openCalendar('Week');
    const grid = await within(view).findByTestId('calendar-week-grid');
    const block = (await within(grid).findByText(WRITABLE.title)).closest('button')!;

    rightClick(block);
    fireEvent.click(screen.getByTestId('calendar-ctx-open'));
    expect(await screen.findByTestId('calendar-event-edit-btn')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    await waitFor(() => expect(screen.queryByTestId('calendar-event-dialog')).toBeNull());

    rightClick(block);
    fireEvent.click(screen.getByTestId('calendar-ctx-edit'));
    const title = (await screen.findByTestId('calendar-edit-title-input')) as HTMLInputElement;
    expect(title.value).toBe(WRITABLE.title);
  });

  it('Delete lands on the dialog’s confirmation with its scope chooser, and deletes nothing itself', async () => {
    const view = await openCalendar('Week');
    const grid = await within(view).findByTestId('calendar-week-grid');
    const block = (await within(grid).findByText(WRITABLE.title)).closest('button')!;
    rightClick(block);

    fireEvent.click(screen.getByTestId('calendar-ctx-delete'));

    expect(await screen.findByTestId('calendar-delete-confirm')).toBeInTheDocument();
    expect(screen.getByText('This occurrence')).toBeInTheDocument();
    expect(deleteCalls()).toBe(0);
  });

  it('gives a read-only event no menu and leaves its right-click alone', async () => {
    const view = await openCalendar('Week');
    const grid = await within(view).findByTestId('calendar-week-grid');
    const pill = (await within(grid).findByText(READ_ONLY.title)).closest('button')!;

    const event = rightClick(pill);

    expect(event.defaultPrevented).toBe(false);
    expect(screen.queryByTestId('calendar-event-context-menu')).toBeNull();
  });

  it('opens on the day view’s timed block and on the agenda row', async () => {
    const view = await openCalendar('Day');
    const dayView = await within(view).findByTestId('calendar-day-view');
    rightClick((await within(dayView).findByText(WRITABLE.title)).closest('button')!);
    expect(screen.getByTestId('calendar-event-context-menu')).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId('calendar-ctx-open'), { key: 'Escape' });
    expect(screen.queryByTestId('calendar-event-context-menu')).toBeNull();

    fireEvent.click(within(view).getByRole('tab', { name: 'Agenda' }));
    const agenda = await within(view).findByTestId('calendar-agenda-list');
    rightClick((await within(agenda).findByText(WRITABLE.title)).closest('button')!);
    expect(screen.getByTestId('calendar-event-context-menu')).toBeInTheDocument();
  });

  it('opens from the keyboard and gives the focus back to the event on Escape', async () => {
    const view = await openCalendar('Week');
    const grid = await within(view).findByTestId('calendar-week-grid');
    const block = (await within(grid).findByText(WRITABLE.title)).closest('button')!;
    block.focus();

    fireEvent.keyDown(block, { key: 'ContextMenu' });
    expect(screen.getByTestId('calendar-event-context-menu')).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId('calendar-ctx-open'), { key: 'Escape' });

    expect(screen.queryByTestId('calendar-event-context-menu')).toBeNull();
    expect(block).toHaveFocus();
  });

  it('opens on a long press on the phone without opening the event', async () => {
    setViewport(390, 844);
    const view = await openCalendar('Agenda');
    const agenda = await within(view).findByTestId('calendar-agenda-list');
    const row = (await within(agenda).findByText(WRITABLE.title)).closest('button')!;
    useLongPressTimers();

    longPress(row);
    fireEvent.click(row);

    expect(screen.getByTestId('calendar-event-context-menu')).toHaveAttribute('data-placement', 'sheet');
    expect(screen.queryByTestId('calendar-event-dialog')).toBeNull();
  });
});
