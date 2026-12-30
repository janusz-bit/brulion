import { loadBrowserParity } from '../browserClient';
import { isTauriRuntime } from '../transports/tauri';
import { isWasmRuntime } from '../transports/wasm';
import { extractNativeErrorMessage, invoke } from './internal';

export interface CalDavAccountDto {
  id: string;
  label: string;
  enabled: boolean;
  serverUrl: string;
  username: string;
  hasPassword: boolean;
  emailAddresses: string[];
  calendarUrl: string;
  calendarName: string;
  taskListUrl: string;
  syncTasksBidirectional: boolean;
  alarmsEnabled: boolean;
}

export interface SaveCalDavAccountPayload {
  id?: string;
  label: string;
  enabled?: boolean;
  serverUrl: string;
  username: string;
  password?: string | null;
  clearPassword?: boolean;
  emailAddresses?: string[];
  calendarUrl: string;
  calendarName?: string;
  taskListUrl: string;
  syncTasksBidirectional: boolean;
  alarmsEnabled?: boolean;
}

export interface CalDavConfigDto {
  enabled: boolean;
  serverUrl: string;
  username: string;
  hasPassword: boolean;
  emailAddresses: string[];
  calendarUrl: string;
  taskListUrl: string;
  icsFeedUrls: string[];
  syncTasksBidirectional: boolean;
  alarmsEnabled: boolean;
  extraAccounts: CalDavAccountDto[];
  lastSyncedAt: string;
}

export interface SaveCalDavConfigPayload {
  enabled: boolean;
  serverUrl: string;
  username: string;
  password?: string | null;
  clearPassword?: boolean;
  emailAddresses?: string[];
  calendarUrl: string;
  taskListUrl: string;
  icsFeedUrls: string[];
  syncTasksBidirectional: boolean;
  alarmsEnabled?: boolean;
  extraAccounts?: SaveCalDavAccountPayload[];
  accountId?: string;
}

export interface CalDavDiscoveredCalendar {
  url: string;
  displayName: string;
  supportsEvents: boolean;
  supportsTasks: boolean;
}

export interface CalDavTestResult {
  ok: boolean;
  message: string;
  calendars: CalDavDiscoveredCalendar[];
}

export interface CalDavSyncResult {
  ok: boolean;
  eventsSynced: number;
  tasksPulled: number;
  tasksPushed: number;
  /** Tasks were part of the run (task sync on): the two counts above are real, even at 0. */
  tasksSynced: boolean;
  /**
   * How many sources failed when the run ended without a connection error (`message` is then an
   * English fallback); 0 when it succeeded or when `message` is the error text itself.
   */
  failedSources: number;
  message: string;
}

export type CalendarParticipationStatus =
  | 'needsAction'
  | 'accepted'
  | 'tentative'
  | 'declined'
  | 'delegated';

export interface CalendarParticipantDto {
  address: string;
  name: string;
  status: CalendarParticipationStatus;
  role: string;
}

export interface CalDavCalendarSummaryDto {
  id: string;
  name: string;
  accountId: string;
  accountLabel: string;
  readOnly: boolean;
  showEvents: boolean;
  alarms: boolean;
  color: string;
}

export interface ExternalCalendarEventDto {
  id: string;
  title: string;
  date: string;
  startTime?: string;
  endTime?: string;
  allDay: boolean;
  calendarName: string;
  location: string;
  description: string;
  calendarId?: string;
  uid?: string;
  instance?: string;
  endDate?: string;
  readOnly?: boolean;
  recurring?: boolean;
  recurrenceRule?: string;
  reminderMinutes?: number;
  color?: string;
  organizer?: CalendarParticipantDto;
  attendees?: CalendarParticipantDto[];
  myStatus?: CalendarParticipationStatus;
  isOrganizer?: boolean;
}

export interface CalDavEventListResult {
  events: ExternalCalendarEventDto[];
  calendars: CalDavCalendarSummaryDto[];
}

export interface CalDavCreateEventPayload {
  calendarId: string;
  title: string;
  date: string;
  endDate?: string;
  allDay?: boolean;
  startTime?: string;
  endTime?: string;
  location?: string;
  description?: string;
  recurrenceRule?: string;
  reminderMinutes?: number | null;
  invitees?: string[];
}

export interface CalDavUpdateEventPayload {
  calendarId: string;
  uid: string;
  instance?: string;
  title?: string;
  date?: string;
  endDate?: string;
  allDay?: boolean;
  startTime?: string;
  endTime?: string;
  location?: string;
  description?: string;
  recurrenceRule?: string;
  reminderMinutes?: number | null;
  invitees?: string[];
}

export interface CalDavDeleteEventPayload {
  calendarId: string;
  uid: string;
  instance?: string;
}

export interface CalDavRsvpEventPayload {
  calendarId: string;
  uid: string;
  instance?: string;
  status: 'accepted' | 'tentative' | 'declined';
}

export interface CalDavEventMutationResult {
  ok: boolean;
  synced: boolean;
  uid: string;
  calendarId: string;
  message: string;
}

export const DEFAULT_CALDAV_CONFIG: CalDavConfigDto = {
  enabled: false,
  serverUrl: '',
  username: '',
  hasPassword: false,
  emailAddresses: [],
  calendarUrl: '',
  taskListUrl: '',
  icsFeedUrls: [],
  syncTasksBidirectional: false,
  alarmsEnabled: true,
  extraAccounts: [],
  lastSyncedAt: '',
};

function normalizeCalDavAccount(
  raw: Partial<CalDavAccountDto> | null | undefined,
): CalDavAccountDto {
  return {
    id: typeof raw?.id === 'string' ? raw.id : '',
    label: typeof raw?.label === 'string' ? raw.label : '',
    enabled: raw?.enabled !== false,
    serverUrl: typeof raw?.serverUrl === 'string' ? raw.serverUrl : '',
    username: typeof raw?.username === 'string' ? raw.username : '',
    hasPassword: Boolean(raw?.hasPassword),
    emailAddresses: Array.isArray(raw?.emailAddresses)
      ? raw.emailAddresses.filter((u): u is string => typeof u === 'string')
      : [],
    calendarUrl: typeof raw?.calendarUrl === 'string' ? raw.calendarUrl : '',
    calendarName: typeof raw?.calendarName === 'string' ? raw.calendarName : '',
    taskListUrl: typeof raw?.taskListUrl === 'string' ? raw.taskListUrl : '',
    syncTasksBidirectional: Boolean(raw?.syncTasksBidirectional),
    alarmsEnabled: raw?.alarmsEnabled !== false,
  };
}

function normalizeCalDavConfig(raw: Partial<CalDavConfigDto> | null | undefined): CalDavConfigDto {
  return {
    enabled: Boolean(raw?.enabled),
    serverUrl: typeof raw?.serverUrl === 'string' ? raw.serverUrl : '',
    username: typeof raw?.username === 'string' ? raw.username : '',
    hasPassword: Boolean(raw?.hasPassword),
    emailAddresses: Array.isArray(raw?.emailAddresses)
      ? raw.emailAddresses.filter((u): u is string => typeof u === 'string')
      : [],
    calendarUrl: typeof raw?.calendarUrl === 'string' ? raw.calendarUrl : '',
    taskListUrl: typeof raw?.taskListUrl === 'string' ? raw.taskListUrl : '',
    icsFeedUrls: Array.isArray(raw?.icsFeedUrls)
      ? raw.icsFeedUrls.filter((u): u is string => typeof u === 'string')
      : [],
    syncTasksBidirectional: Boolean(raw?.syncTasksBidirectional),
    alarmsEnabled: raw?.alarmsEnabled !== false,
    extraAccounts: Array.isArray(raw?.extraAccounts)
      ? raw.extraAccounts.map((a) => normalizeCalDavAccount(a))
      : [],
    lastSyncedAt: typeof raw?.lastSyncedAt === 'string' ? raw.lastSyncedAt : '',
  };
}

export async function caldavGetConfig(): Promise<CalDavConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).getBrowserCaldavConfig();
    }
    return { ...DEFAULT_CALDAV_CONFIG, emailAddresses: [], icsFeedUrls: [], extraAccounts: [] };
  }
  try {
    const res = await invoke<Partial<CalDavConfigDto>>('caldav_get_config');
    return normalizeCalDavConfig(res);
  } catch {
    return { ...DEFAULT_CALDAV_CONFIG, emailAddresses: [], icsFeedUrls: [], extraAccounts: [] };
  }
}

export async function caldavSaveConfig(payload: SaveCalDavConfigPayload): Promise<CalDavConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).saveBrowserCaldavConfig(payload);
    }
    return {
      enabled: Boolean(payload.enabled),
      serverUrl: payload.serverUrl.trim(),
      username: payload.username.trim(),
      hasPassword: payload.clearPassword
        ? false
        : typeof payload.password === 'string' && payload.password.length > 0,
      emailAddresses: (payload.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
      calendarUrl: payload.calendarUrl.trim(),
      taskListUrl: payload.taskListUrl.trim(),
      icsFeedUrls: payload.icsFeedUrls.map((u) => u.trim()).filter((u) => u.length > 0),
      syncTasksBidirectional: Boolean(payload.syncTasksBidirectional),
      alarmsEnabled: payload.alarmsEnabled !== false,
      extraAccounts: (payload.extraAccounts ?? []).map((acct, idx) => ({
        id: acct.id?.trim() || `acct-${idx + 1}`,
        label: acct.label.trim(),
        enabled: acct.enabled !== false,
        serverUrl: acct.serverUrl.trim(),
        username: acct.username.trim(),
        hasPassword: acct.clearPassword
          ? false
          : typeof acct.password === 'string' && acct.password.length > 0,
        emailAddresses: (acct.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
        calendarUrl: acct.calendarUrl.trim(),
        calendarName: (acct.calendarName ?? '').trim(),
        taskListUrl: acct.taskListUrl.trim(),
        syncTasksBidirectional: Boolean(acct.syncTasksBidirectional),
        alarmsEnabled: acct.alarmsEnabled !== false,
      })),
      lastSyncedAt: '',
    };
  }
  const res = await invoke<Partial<CalDavConfigDto>>('caldav_save_config', { config: payload });
  return normalizeCalDavConfig(res);
}

export async function caldavTestConnection(
  payload?: SaveCalDavConfigPayload,
): Promise<CalDavTestResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestCaldavConnection(payload);
    }
    return {
      ok: false,
      message: 'CalDAV calendar discovery is available only in the desktop or Android app.',
      calendars: [],
    };
  }
  try {
    const res = await invoke<Partial<CalDavTestResult>>(
      'caldav_test_connection',
      payload ? { config: payload } : {},
    );
    const calendars: CalDavDiscoveredCalendar[] = Array.isArray(res?.calendars)
      ? res.calendars
          .filter((c): c is CalDavDiscoveredCalendar => Boolean(c && typeof c.url === 'string'))
          .map((c) => ({
            url: c.url,
            displayName: typeof c.displayName === 'string' ? c.displayName : c.url,
            supportsEvents: Boolean(c.supportsEvents),
            supportsTasks: Boolean(c.supportsTasks),
          }))
      : [];
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
      calendars,
    };
  } catch (err) {
    return {
      ok: false,
      message: extractNativeErrorMessage(err),
      calendars: [],
    };
  }
}

export async function caldavSyncNow(): Promise<CalDavSyncResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      eventsSynced: 0,
      tasksPulled: 0,
      tasksPushed: 0,
      tasksSynced: false,
      failedSources: 0,
      message: 'CalDAV synchronization is available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavSyncResult>>('caldav_sync_now');
  return {
    ok: Boolean(res?.ok),
    eventsSynced: typeof res?.eventsSynced === 'number' ? res.eventsSynced : 0,
    tasksPulled: typeof res?.tasksPulled === 'number' ? res.tasksPulled : 0,
    tasksPushed: typeof res?.tasksPushed === 'number' ? res.tasksPushed : 0,
    // A native side from before `tasksSynced` sent the counts only: tasks moved if any count is not 0.
    tasksSynced:
      typeof res?.tasksSynced === 'boolean'
        ? res.tasksSynced
        : (res?.tasksPulled ?? 0) > 0 || (res?.tasksPushed ?? 0) > 0,
    failedSources: typeof res?.failedSources === 'number' ? res.failedSources : 0,
    message: typeof res?.message === 'string' ? res.message : '',
  };
}

function normalizeParticipationStatus(raw: unknown): CalendarParticipationStatus {
  switch (raw) {
    case 'accepted':
    case 'tentative':
    case 'declined':
    case 'delegated':
      return raw;
    default:
      return 'needsAction';
  }
}

function normalizeParticipant(raw: unknown): CalendarParticipantDto | undefined {
  if (!raw || typeof raw !== 'object') return undefined;
  const p = raw as Partial<CalendarParticipantDto>;
  if (typeof p.address !== 'string' || p.address.length === 0) return undefined;
  return {
    address: p.address,
    name: typeof p.name === 'string' ? p.name : '',
    status: normalizeParticipationStatus(p.status),
    role: typeof p.role === 'string' ? p.role : 'REQ-PARTICIPANT',
  };
}

export async function caldavListEvents(
  fromDate: string,
  toDate: string,
): Promise<CalDavEventListResult> {
  if (!isTauriRuntime()) {
    return { events: [], calendars: [] };
  }
  try {
    const res = await invoke<Partial<CalDavEventListResult>>('caldav_list_events', {
      fromDate,
      toDate,
    });
    const events: ExternalCalendarEventDto[] = Array.isArray(res?.events)
      ? res.events
          .filter(
            (ev): ev is ExternalCalendarEventDto =>
              Boolean(ev && typeof ev.id === 'string' && typeof ev.date === 'string'),
          )
          .map((ev) => {
            const organizer = normalizeParticipant(ev.organizer);
            const attendees = Array.isArray(ev.attendees)
              ? ev.attendees
                  .map((a) => normalizeParticipant(a))
                  .filter((a): a is CalendarParticipantDto => Boolean(a))
              : [];
            return {
              id: ev.id,
              title: typeof ev.title === 'string' ? ev.title : '',
              date: ev.date,
              ...(typeof ev.startTime === 'string' && ev.startTime.length > 0
                ? { startTime: ev.startTime }
                : {}),
              ...(typeof ev.endTime === 'string' && ev.endTime.length > 0
                ? { endTime: ev.endTime }
                : {}),
              allDay: Boolean(ev.allDay),
              calendarName: typeof ev.calendarName === 'string' ? ev.calendarName : '',
              location: typeof ev.location === 'string' ? ev.location : '',
              description: typeof ev.description === 'string' ? ev.description : '',
              ...(typeof ev.calendarId === 'string' && ev.calendarId.length > 0
                ? { calendarId: ev.calendarId }
                : {}),
              ...(typeof ev.uid === 'string' && ev.uid.length > 0 ? { uid: ev.uid } : {}),
              ...(typeof ev.instance === 'string' && ev.instance.length > 0
                ? { instance: ev.instance }
                : {}),
              ...(typeof ev.endDate === 'string' && ev.endDate.length > 0
                ? { endDate: ev.endDate }
                : {}),
              readOnly: Boolean(ev.readOnly),
              recurring: Boolean(ev.recurring),
              recurrenceRule: typeof ev.recurrenceRule === 'string' ? ev.recurrenceRule : '',
              ...(typeof ev.reminderMinutes === 'number'
                ? { reminderMinutes: ev.reminderMinutes }
                : {}),
              color: typeof ev.color === 'string' ? ev.color : '',
              ...(organizer ? { organizer } : {}),
              attendees,
              ...(typeof ev.myStatus === 'string'
                ? { myStatus: normalizeParticipationStatus(ev.myStatus) }
                : {}),
              isOrganizer: Boolean(ev.isOrganizer),
            };
          })
      : [];
    const calendars: CalDavCalendarSummaryDto[] = Array.isArray(res?.calendars)
      ? res.calendars
          .filter(
            (c): c is CalDavCalendarSummaryDto =>
              Boolean(c && typeof c.id === 'string' && c.id.length > 0),
          )
          .map((c) => ({
            id: c.id,
            name: typeof c.name === 'string' ? c.name : c.id,
            accountId: typeof c.accountId === 'string' ? c.accountId : '',
            accountLabel: typeof c.accountLabel === 'string' ? c.accountLabel : '',
            readOnly: Boolean(c.readOnly),
            showEvents: c.showEvents !== false,
            alarms: c.alarms !== false,
            color: typeof c.color === 'string' ? c.color : '',
          }))
      : [];
    return { events, calendars };
  } catch {
    return { events: [], calendars: [] };
  }
}

function normalizeMutationResult(
  raw: Partial<CalDavEventMutationResult> | null | undefined,
  fallbackCalendarId: string,
  fallbackUid = '',
): CalDavEventMutationResult {
  return {
    ok: Boolean(raw?.ok),
    synced: Boolean(raw?.synced),
    uid: typeof raw?.uid === 'string' ? raw.uid : fallbackUid,
    calendarId: typeof raw?.calendarId === 'string' ? raw.calendarId : fallbackCalendarId,
    message: typeof raw?.message === 'string' ? raw.message : '',
  };
}

export async function caldavCreateEvent(
  payload: CalDavCreateEventPayload,
): Promise<CalDavEventMutationResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      synced: false,
      uid: '',
      calendarId: payload.calendarId,
      message: 'CalDAV events are available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavEventMutationResult>>('caldav_create_event', {
    event: payload,
  });
  return normalizeMutationResult(res, payload.calendarId);
}

export async function caldavUpdateEvent(
  payload: CalDavUpdateEventPayload,
): Promise<CalDavEventMutationResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      synced: false,
      uid: payload.uid,
      calendarId: payload.calendarId,
      message: 'CalDAV events are available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavEventMutationResult>>('caldav_update_event', {
    event: payload,
  });
  return normalizeMutationResult(res, payload.calendarId, payload.uid);
}

export async function caldavDeleteEvent(
  payload: CalDavDeleteEventPayload,
): Promise<CalDavEventMutationResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      synced: false,
      uid: payload.uid,
      calendarId: payload.calendarId,
      message: 'CalDAV events are available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavEventMutationResult>>('caldav_delete_event', {
    event: payload,
  });
  return normalizeMutationResult(res, payload.calendarId, payload.uid);
}

export async function caldavRsvpEvent(
  payload: CalDavRsvpEventPayload,
): Promise<CalDavEventMutationResult> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      synced: false,
      uid: payload.uid,
      calendarId: payload.calendarId,
      message: 'CalDAV invitations are available only in the desktop or Android app.',
    };
  }
  const res = await invoke<Partial<CalDavEventMutationResult>>('caldav_rsvp_event', {
    rsvp: payload,
  });
  return normalizeMutationResult(res, payload.calendarId, payload.uid);
}
