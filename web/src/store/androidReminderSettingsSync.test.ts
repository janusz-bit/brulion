import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ANDROID_ACTIVATION_EVENT,
  ANDROID_PLUGIN_NAME,
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import * as nativeBridge from '@/rpc/nativeBridge';
import { useAppStore } from './appStore';

const SCHEDULE = `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`;
const CALDAV_ALARMS = 'reminders_android_caldav_alarms';

interface ScheduleCall {
  items: Array<Record<string, unknown>>;
  settings?: Record<string, unknown>;
}

interface Harness {
  invoke: ReturnType<typeof vi.fn>;
  schedules: ScheduleCall[];
  /** How often the CalDAV alarms were asked for. */
  caldavRequests: () => number;
  /** Delivers a plugin event (a tapped notification) to the page's listeners. */
  emitPluginEvent: (event: string, payload: unknown) => void;
}

/** The Tauri runtime of the Android app: the plugin's scheduler and the app's own commands. */
function installAndroidTauri(caldavAlarms: () => unknown = () => []): Harness {
  let cbId = 1;
  let caldavRequests = 0;
  const schedules: ScheduleCall[] = [];
  const callbacks = new Map<number, (payload: unknown) => void>();
  const pluginChannels = new Map<string, Array<{ id: number; index: number }>>();
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') return cbId++;
    if (cmd.endsWith('|register_listener')) {
      const event = String(args.event ?? '');
      const channel = args.handler as { id: number };
      pluginChannels.set(event, [...(pluginChannels.get(event) ?? []), { id: channel.id, index: 0 }]);
      return undefined;
    }
    if (cmd === SCHEDULE) {
      const items = Array.isArray(args.items) ? (args.items as ScheduleCall['items']) : [];
      schedules.push({
        items,
        ...(args.settings ? { settings: args.settings as Record<string, unknown> } : {}),
      });
      return { scheduled: items.length, exact: true };
    }
    if (cmd === CALDAV_ALARMS) {
      caldavRequests += 1;
      return caldavAlarms();
    }
    if (cmd === 'caldav_create_event' || cmd === 'caldav_delete_event') {
      return { ok: true, synced: false, uid: 'dentysta-1', calendarId: 'c-praca', message: '' };
    }
    if (cmd === 'caldav_list_events') {
      return { events: [], calendars: [] };
    }
    return null;
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn((cb?: (payload: unknown) => void) => {
      const id = cbId++;
      if (cb) callbacks.set(id, cb);
      return id;
    }),
    unregisterCallback: vi.fn((id: number) => {
      callbacks.delete(id);
    }),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return {
    invoke,
    schedules,
    caldavRequests: () => caldavRequests,
    emitPluginEvent: (event, payload) => {
      for (const channel of pluginChannels.get(event) ?? []) {
        callbacks.get(channel.id)?.({ message: payload, index: channel.index });
        channel.index += 1;
      }
    },
  };
}

function androidTransport(): RpcTransport {
  const base = createMockTransport({ language: 'pl' });
  return {
    kind: 'tauri',
    call: async <M extends RpcMethodName>(method: M, params: RpcParams<M>) => {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return { ...(res as RpcResult<'app.bootstrap'>), platform: 'android' } as RpcResult<M>;
      }
      return res;
    },
    subscribe: (listener) => base.subscribe(listener),
    dispose: () => base.dispose?.(),
  };
}

async function settle(ms = 30): Promise<void> {
  await new Promise((r) => setTimeout(r, ms));
}

async function bootAndroid(): Promise<void> {
  await useAppStore.getState().bootstrap(new BrulionClient(androidTransport()));
  await settle();
}

describe('Android reminder settings and CalDAV alarms reach the native scheduler', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
  });

  it('sends the sound modes, the snooze length and the missed toggle with the schedule', async () => {
    const harness = installAndroidTauri();
    await bootAndroid();

    // What the app starts with reaches the phone on the first sync already.
    expect(harness.schedules.length).toBeGreaterThanOrEqual(1);
    expect(harness.schedules.at(-1)?.settings).toEqual({
      snoozeMinutes: 10,
      notifyMissed: true,
      reminderSound: 'default',
      alarmSound: 'default',
    });

    const changes: Array<{
      patch: Parameters<ReturnType<typeof useAppStore.getState>['updateSettings']>[0];
      expected: Record<string, unknown>;
    }> = [
      {
        patch: { reminderSound: { mode: 'silent', uri: '', title: '' } },
        expected: { reminderSound: 'silent' },
      },
      {
        patch: { alarmSound: { mode: 'vibrate', uri: '', title: '' } },
        expected: { alarmSound: 'vibrate' },
      },
      { patch: { snoozeMinutes: 30 }, expected: { snoozeMinutes: 30 } },
      { patch: { notifyMissed: false }, expected: { notifyMissed: false } },
    ];
    for (const { patch, expected } of changes) {
      const before = harness.schedules.length;
      await useAppStore.getState().updateSettings(patch);
      await settle();
      // Every one of these settings is its own reason to tell the phone.
      expect(harness.schedules.length, JSON.stringify(patch)).toBeGreaterThan(before);
      expect(harness.schedules.at(-1)?.settings).toMatchObject(expected);
    }

    expect(harness.schedules.at(-1)?.settings).toEqual({
      snoozeMinutes: 30,
      notifyMissed: false,
      reminderSound: 'silent',
      alarmSound: 'vibrate',
    });
  });

  it('keeps the settings on the way when reminders are turned off', async () => {
    const harness = installAndroidTauri();
    await bootAndroid();
    await useAppStore.getState().updateSettings({ snoozeMinutes: 45 });
    await useAppStore.getState().updateSettings({ remindersEnabled: false });
    await settle();

    const last = harness.schedules.at(-1);
    expect(last?.items).toEqual([]);
    expect(last?.settings).toMatchObject({ snoozeMinutes: 45 });
  });

  it('clamps the snooze length to 1–120 minutes and passes only known sound modes', () => {
    const base = {
      notifyMissed: true,
      reminderSound: { mode: 'default', uri: '', title: '' },
      alarmSound: { mode: 'custom', uri: 'android-channel:alarm', title: 'Budzik — żółw' },
    } as const;
    expect(nativeBridge.androidReminderSettingsFrom({ ...base, snoozeMinutes: 500 })).toEqual({
      snoozeMinutes: 120,
      notifyMissed: true,
      reminderSound: 'default',
      alarmSound: 'custom',
    });
    expect(
      nativeBridge.androidReminderSettingsFrom({ ...base, snoozeMinutes: 0 }).snoozeMinutes,
    ).toBe(1);
    expect(
      nativeBridge.androidReminderSettingsFrom({ ...base, snoozeMinutes: 29.6 }).snoozeMinutes,
    ).toBe(30);
    // Not a number: the phone keeps what it has.
    expect(
      nativeBridge.androidReminderSettingsFrom({ ...base, snoozeMinutes: Number.NaN }),
    ).not.toHaveProperty('snoozeMinutes');
    const odd = nativeBridge.androidReminderSettingsFrom({
      ...base,
      snoozeMinutes: 10,
      reminderSound: { mode: 'loud' as never, uri: '', title: '' },
    });
    expect(odd).not.toHaveProperty('reminderSound');
  });

  it('adds the cached CalDAV alarms to the schedule and leaves them out when reminders are off', async () => {
    const at = Date.now() + 6 * 60 * 60_000;
    const dentist = {
      id: 1_234_567,
      title: 'Wizyta u dentysty ąę',
      body: 'Praca · jutro 10:00 · Gabinet „Uśmiech”',
      at,
      alarm: false,
      path: 'calendar:2026-12-24',
      line: 0,
    };
    const harness = installAndroidTauri(() => [
      dentist,
      // What is not a reminder is dropped, not sent on.
      { id: 'x', title: 'zepsute' },
      null,
    ]);
    await bootAndroid();

    expect(harness.caldavRequests()).toBeGreaterThanOrEqual(1);
    expect(harness.schedules.at(-1)?.items).toContainEqual(dentist);

    const asked = harness.caldavRequests();
    await useAppStore.getState().updateSettings({ remindersEnabled: false });
    await settle();
    expect(harness.schedules.at(-1)?.items).toEqual([]);
    expect(harness.caldavRequests()).toBe(asked);
  });

  it('builds the schedule again when a calendar event is added or deleted on the phone', async () => {
    const dentist = {
      id: 1_234_567,
      title: 'Wizyta u dentysty ąę',
      body: 'Praca · jutro 10:00',
      at: Date.now() + 6 * 60 * 60_000,
      alarm: false,
      path: 'calendar:2026-12-24',
      line: 0,
    };
    // The calendar store as the phone has it: empty until the event is added.
    let cached: unknown[] = [];
    const harness = installAndroidTauri(() => cached);
    await bootAndroid();
    expect(harness.schedules.at(-1)?.items).not.toContainEqual(dentist);

    cached = [dentist];
    let before = harness.schedules.length;
    const created = await useAppStore.getState().createCaldavEvent({
      calendarId: 'c-praca',
      title: 'Wizyta u dentysty ąę',
      date: '2026-12-24',
      startTime: '10:00',
      reminderMinutes: 30,
    });
    await settle();
    expect(created.ok).toBe(true);
    expect(harness.schedules.length).toBeGreaterThan(before);
    expect(harness.schedules.at(-1)?.items).toContainEqual(dentist);

    cached = [];
    before = harness.schedules.length;
    await useAppStore.getState().deleteCaldavEvent({ calendarId: 'c-praca', uid: 'dentysta-1' });
    await settle();
    expect(harness.schedules.length).toBeGreaterThan(before);
    expect(harness.schedules.at(-1)?.items).not.toContainEqual(dentist);
  });

  it('still schedules the notes’ reminders when the CalDAV alarms cannot be read', async () => {
    const harness = installAndroidTauri(() => {
      throw new Error('backend not ready');
    });
    await bootAndroid();
    expect(harness.schedules.length).toBeGreaterThanOrEqual(1);
    expect(harness.schedules.at(-1)?.settings).toMatchObject({ notifyMissed: true });
  });

  it('gives a CalDAV alarm another id when a note’s reminder already has it', () => {
    const note = { id: 7, title: 'Notatka', body: '', at: 10, alarm: false, path: 'a.md', line: 0 };
    const event = { ...note, title: 'Wizyta u dentysty ąę', path: 'calendar:2026-12-24' };
    const next = { ...event, id: 8, title: 'Źrebię' };
    const merged = nativeBridge.mergeAndroidReminders([note], [event, next]);
    expect(merged.map((r) => r.title)).toEqual(['Notatka', 'Wizyta u dentysty ąę', 'Źrebię']);
    expect(new Set(merged.map((r) => r.id)).size).toBe(3);
    expect(merged[0]).toEqual(note);
    // The id space is int32: the search for a free one wraps around instead of leaving it.
    const top = { ...note, id: 2_147_483_647 };
    const wrapped = nativeBridge.mergeAndroidReminders([top], [{ ...event, id: 2_147_483_647 }]);
    expect(wrapped[1]?.id).toBe(-2_147_483_648);
  });

  it('opens the calendar on the event’s day when a CalDAV alarm is tapped', async () => {
    const harness = installAndroidTauri();
    await bootAndroid();
    const openPage = vi.spyOn(useAppStore.getState(), 'openPage');

    harness.emitPluginEvent(ANDROID_ACTIVATION_EVENT, { path: 'calendar:2026-12-24', line: 0 });
    await settle();

    expect(openPage).not.toHaveBeenCalled();
    expect(useAppStore.getState().activeDestination).toBe('calendar');
  });
});
