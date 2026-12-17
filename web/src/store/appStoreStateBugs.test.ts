import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type AttachmentItem,
  type AttachmentsListResult,
  type ExternalCalendarEventDto,
  type NavigateTarget,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from './appStore';

/**
 * Regression tests for four pieces of the store's state: the calendar range CalDAV changes list
 * again, `loadAttachments` against answers out of order, the PDF and web viewer targets of
 * Back/Forward, and what `openGymShortcut` leaves behind.
 */

const store = () => useAppStore.getState();

/** Lets every settled promise's continuations run. */
async function flush() {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
}

interface PendingCall {
  params: Record<string, unknown>;
  resolve: (value: unknown) => void;
  reject: (error: unknown) => void;
}

/** The mock notebook; once `hold` is called, calls of that method wait for the test's answer. */
function holdingTransport() {
  const base = createMockTransport({ language: 'pl' });
  const held = new Map<string, PendingCall[]>();
  const transport: RpcTransport = {
    kind: base.kind,
    call: ((method: string, params: Record<string, unknown>) => {
      const queue = held.get(method);
      if (!queue) {
        return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
      }
      return new Promise<unknown>((resolve, reject) => {
        queue.push({ params, resolve, reject });
      });
    }) as RpcTransport['call'],
    subscribe: base.subscribe,
    dispose: base.dispose,
  };
  return {
    transport,
    hold(method: string): PendingCall[] {
      const queue: PendingCall[] = [];
      held.set(method, queue);
      return queue;
    },
  };
}

async function setup() {
  const harness = holdingTransport();
  await store().bootstrap(new BrulionClient(harness.transport));
  return harness;
}

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  store().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('CalDAV changes list the visible calendar range again', () => {
  const VISIBLE = { start: '2027-01-25', end: '2027-02-28', view: 'month' as const };
  const JUNE = { start: '2026-06-01', end: '2026-06-30' };

  const meeting = (date: string): ExternalCalendarEventDto => ({
    id: `spotkanie-${date}`,
    title: 'Spotkanie żółw',
    date,
    allDay: true,
    calendarName: 'Praca',
    location: 'Łódź',
    description: '',
  });

  interface Listing {
    fromDate: string;
    toDate: string;
  }

  /** The native side: every change succeeds, a listing answers with one event on its first day. */
  function installCaldav(
    list: (range: Listing) => unknown = (range) => ({
      events: [meeting(range.fromDate)],
      calendars: [],
    }),
  ) {
    const listed: Listing[] = [];
    const done = { ok: true, synced: true, uid: 'żółw-1', calendarId: 'praca', message: '' };
    window.__TAURI_INTERNALS__ = {
      invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
        if (cmd === 'caldav_list_events') {
          const range = { fromDate: String(args.fromDate), toDate: String(args.toDate) };
          listed.push(range);
          return list(range);
        }
        if (/^caldav_(create_event|update_event|delete_event|rsvp_event|sync_now)$/.test(cmd)) {
          return done;
        }
        return undefined;
      }),
      convertFileSrc: vi.fn((p: string) => p),
      transformCallback: vi.fn(() => 1),
      unregisterCallback: vi.fn(),
    } as unknown as typeof window.__TAURI_INTERNALS__;
    return listed;
  }

  const ref = { calendarId: 'praca', uid: 'żółw-1' };
  const changes: Array<[string, () => Promise<{ ok: boolean }>]> = [
    ['syncCaldavNow', () => store().syncCaldavNow()],
    [
      'createCaldavEvent',
      () =>
        store().createCaldavEvent({
          calendarId: 'praca',
          title: 'Spotkanie żółw',
          date: '2026-06-15',
        }),
    ],
    [
      'updateCaldavEvent',
      () => store().updateCaldavEvent({ ...ref, title: 'Spotkanie żółw', date: '2026-06-15' }),
    ],
    ['deleteCaldavEvent', () => store().deleteCaldavEvent(ref)],
    ['rsvpCaldavEvent', () => store().rsvpCaldavEvent({ ...ref, status: 'accepted' })],
  ];

  beforeEach(async () => {
    await setup();
    useAppStore.setState({
      selectedCalendarDate: '2026-06-15',
      // Only the listing of events is looked at here.
      loadTasks: vi.fn().mockResolvedValue(undefined),
      refreshCoreData: vi.fn().mockResolvedValue(undefined),
    });
  });

  it.each(changes)('%s keeps the events of the visible range', async (_name, change) => {
    const listed = installCaldav();
    useAppStore.setState({ calendarRange: VISIBLE, externalCalendarEvents: [] });

    expect((await change()).ok).toBe(true);

    expect(listed).toEqual([{ fromDate: VISIBLE.start, toDate: VISIBLE.end }]);
    expect(store().externalCalendarEvents.map((ev) => [ev.title, ev.date])).toEqual([
      ['Spotkanie żółw', VISIBLE.start],
    ]);
  });

  it.each(changes)(
    "%s lists the selected day's month while no range was loaded",
    async (_name, change) => {
      const listed = installCaldav();
      useAppStore.setState({ calendarRange: null });

      expect((await change()).ok).toBe(true);

      expect(listed).toEqual([{ fromDate: JUNE.start, toDate: JUNE.end }]);
    },
  );

  it('drops a listing that answers after the calendar moved to another month', async () => {
    let answer: (value: unknown) => void = () => {};
    installCaldav(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );
    useAppStore.setState({ calendarRange: VISIBLE });
    const change = store().deleteCaldavEvent(ref);
    await flush();

    useAppStore.setState({
      calendarRange: { start: '2027-03-01', end: '2027-03-31', view: 'month' },
      externalCalendarEvents: [meeting('2027-03-08')],
    });
    answer({ events: [meeting('2027-02-01')], calendars: [] });
    await change;

    expect(store().externalCalendarEvents.map((ev) => ev.date)).toEqual(['2027-03-08']);
  });
});

describe('loadAttachments with answers out of order', () => {
  const attachment = (path: string): AttachmentItem => ({
    id: path,
    kind: 'pdf',
    name: path.split('/').pop()!,
    path,
    referencedBy: [],
    sizeBytes: 10,
    updatedAt: '2026-12-17',
  });
  const answer = (path: string, totalBytes: number): AttachmentsListResult => ({
    items: [attachment(path)],
    totalBytes,
  });
  const shown = () => store().attachments.map((item) => item.path);

  it('keeps the newer answer when the older request answers last', async () => {
    const harness = await setup();
    const pending = harness.hold('attachments.list');

    const first = store().loadAttachments('all', 'z');
    const second = store().loadAttachments('pdf', 'załącznik');
    expect(pending.map((call) => call.params.query)).toEqual(['z', 'załącznik']);

    pending[1]!.resolve(answer('Załączniki/Załącznik ąćęłńóśźż.pdf', 222));
    await second;
    pending[0]!.resolve(answer('Załączniki/zbędny.pdf', 111));
    await first;

    expect(shown()).toEqual(['Załączniki/Załącznik ąćęłńóśźż.pdf']);
    expect(store().attachmentsTotalBytes).toBe(222);
    expect(store().attachmentsKind).toBe('pdf');
    expect(store().attachmentsQuery).toBe('załącznik');
  });

  it('ignores the failure of a superseded request and reports that of the latest', async () => {
    const harness = await setup();
    const pending = harness.hold('attachments.list');

    const first = store().loadAttachments('all', 'ż');
    const second = store().loadAttachments('all', 'żó');
    pending[0]!.reject(new Error('stare'));
    await expect(first).resolves.toBeUndefined();
    pending[1]!.reject(new Error('nowe'));
    await expect(second).rejects.toThrow('nowe');
  });

  it('drops an answer about a notebook that is no longer open', async () => {
    const harness = await setup();
    const pending = harness.hold('attachments.list');
    const before = shown();

    const load = store().loadAttachments('all', '');
    useAppStore.setState({ vaultPath: '/inny-notatnik-źdźbło' });
    pending[0]!.resolve(answer('Załączniki/z-poprzedniego.pdf', 1));
    await load;

    expect(shown()).toEqual(before);
  });
});

describe('Back and Forward over PDF files and web viewer addresses', () => {
  const pdf = (filePath: string): NavigateTarget => ({ destination: 'pdf', filePath });
  const web = (url: string): NavigateTarget => ({ destination: 'webViewer', url });

  /** What the viewers show: the file or the address of the selected tab. */
  function viewed(): string | undefined {
    const { tabs, activeTabId, activeDestination } = store();
    const target = tabs.find((tab) => tab.id === activeTabId)?.target;
    expect(target?.destination).toBe(activeDestination);
    return target?.filePath ?? target?.url ?? target?.destination;
  }
  const spots = (entries: NavigateTarget[]) =>
    entries.map((entry) => entry.filePath ?? entry.url ?? entry.destination);

  const cases: Array<[string, NavigateTarget, NavigateTarget]> = [
    [
      'two PDF files',
      pdf('Załączniki/umowa-źródłowa.pdf#page=3'),
      pdf('Załączniki/drugi-żółw.pdf'),
    ],
    [
      'two pages of one PDF file',
      pdf('Załączniki/umowa-źródłowa.pdf#page=3'),
      pdf('Załączniki/umowa-źródłowa.pdf#page=7'),
    ],
    [
      'two web viewer addresses',
      web('https://example.org/zażółć#gęślą'),
      web('https://example.org/jaźń'),
    ],
  ];
  const name = (target: NavigateTarget) => target.filePath ?? target.url!;

  it.each(cases)('restores %s', async (_label, first, second) => {
    await setup();
    await store().navigate(first);
    await store().navigate(second);
    expect(spots(store().historyBack)).toEqual(['journal', name(first)]);

    await store().goBack();
    expect(viewed()).toBe(name(first));
    expect(spots(store().historyForward)).toEqual([name(second)]);

    await store().goForward();
    expect(viewed()).toBe(name(second));
    expect(spots(store().historyBack)).toEqual(['journal', name(first)]);
    expect(store().historyForward).toEqual([]);

    // The spot itself again is no step.
    await store().navigate(second);
    expect(spots(store().historyBack)).toEqual(['journal', name(first)]);
  });

  it.each(cases)('restores %s switched between as tabs', async (_label, first, second) => {
    await setup();
    await store().navigate(first, { newTab: true });
    const firstTab = store().activeTabId;
    await store().navigate(second, { newTab: true });
    useAppStore.setState({ historyBack: [], historyForward: [] });

    // `selectTab` selects the tab before it navigates: the spot left is still the second one.
    await store().selectTab(firstTab);
    expect(spots(store().historyBack)).toEqual([name(second)]);
    await store().goBack();
    expect(viewed()).toBe(name(second));
    await store().goForward();
    expect(viewed()).toBe(name(first));
  });

  it('comes back to the PDF file from a view of another kind', async () => {
    await setup();
    const contract = 'Załączniki/umowa-źródłowa.pdf#page=3';
    await store().navigate(pdf(contract));
    await store().navigate({ destination: 'tasks' });
    expect(spots(store().historyBack)).toEqual(['journal', contract]);

    await store().goBack();
    expect(viewed()).toBe(contract);
    expect(store().historyForward.map((entry) => [entry.destination, entry.filePath])).toEqual([
      ['tasks', undefined],
    ]);
  });
});

describe('openGymShortcut', () => {
  it('opens the gym and leaves no pending request to the extensions view', async () => {
    await setup();
    await store().openGymShortcut();
    expect(store().activeDestination).toBe('gym');
    expect(store().preferredExtensionId).toBeNull();

    await store().navigate({ destination: 'extensions' });
    expect(store().activeDestination).toBe('extensions');
    expect(store().preferredExtensionId).not.toBe('gym');
  });
});
