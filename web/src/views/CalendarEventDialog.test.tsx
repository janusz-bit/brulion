import { StrictMode } from 'react';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  DEFAULT_CALDAV_CONFIG,
  type CalDavEventMutationResult,
  type ExternalCalendarEventDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CalendarEventDialog } from './CalendarEventDialog';

// The store (loaded by src/test/setup.ts before any `vi.mock` here could apply) calls the real
// `@/rpc` CalDAV bridge, so the native side is mocked one level lower: the Tauri `invoke` that
// `caldavUpdateEvent` & co. call. Each spy below receives exactly the payload the dialog built.
const rpcMocks = {
  caldavUpdateEvent: vi.fn(),
  caldavDeleteEvent: vi.fn(),
  caldavRsvpEvent: vi.fn(),
  caldavListEvents: vi.fn(),
};

function installTauriInvoke() {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    switch (cmd) {
      case 'plugin:event|listen':
        return cbId++;
      case 'caldav_update_event':
        return rpcMocks.caldavUpdateEvent(args.event);
      case 'caldav_delete_event':
        return rpcMocks.caldavDeleteEvent(args.event);
      case 'caldav_rsvp_event':
        return rpcMocks.caldavRsvpEvent(args.rsvp);
      case 'caldav_list_events':
        return rpcMocks.caldavListEvents(args);
      default:
        return undefined;
    }
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => p),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
}

const OK: CalDavEventMutationResult = {
  ok: true,
  synced: true,
  uid: 'evt-1',
  calendarId: 'cal-work',
  message: '',
};

function fail(message: string): CalDavEventMutationResult {
  return { ...OK, ok: false, synced: false, message };
}

/** A recurring occurrence the user organizes and was invited to (so RSVP shows too). */
function makeEvent(overrides: Partial<ExternalCalendarEventDto> = {}): ExternalCalendarEventDto {
  return {
    id: 'cal-work::evt-1::20261209T100000',
    calendarId: 'cal-work',
    uid: 'evt-1',
    instance: '20261209T100000',
    calendarName: 'Praca',
    title: 'Spotkanie z Żółwiem — Łódź',
    date: '2026-12-09',
    endDate: '2026-12-09',
    startTime: '10:00',
    endTime: '11:00',
    allDay: false,
    location: 'Sala „Źdźbło” 4B',
    description: 'Omówić ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ',
    recurring: true,
    recurrenceRule: 'every week',
    reminderMinutes: 15,
    isOrganizer: true,
    organizer: { address: 'me@example.org', name: 'Ja', status: 'accepted', role: 'CHAIR' },
    attendees: [
      {
        address: 'zofia@example.org',
        name: 'Zofia Łęcka',
        status: 'needsAction',
        role: 'REQ-PARTICIPANT',
      },
    ],
    myStatus: 'needsAction',
    ...overrides,
  };
}

function renderDialog(event: ExternalCalendarEventDto | null, onClose = vi.fn()) {
  const utils = render(<CalendarEventDialog event={event} onClose={onClose} />);
  return { ...utils, onClose };
}

function dialog() {
  return screen.getByTestId('calendar-event-dialog');
}

function openEdit() {
  fireEvent.click(within(dialog()).getByTestId('calendar-event-edit-btn'));
  return within(dialog()).getByTestId('calendar-edit-title-input') as HTMLInputElement;
}

function field(id: string) {
  const el = dialog().querySelector<HTMLInputElement>(`#${id}`);
  if (!el) throw new Error(`no field #${id}`);
  return el;
}

function timeInput(which: 'Start' | 'End') {
  return within(dialog()).getByLabelText(`${which} time`) as HTMLInputElement;
}

/** The edit form's footer Cancel (the header's back arrow carries the same label). */
function footerCancel() {
  const buttons = within(dialog()).getAllByRole('button', { name: 'Cancel' });
  return buttons[buttons.length - 1]!;
}

function save() {
  fireEvent.click(within(dialog()).getByTestId('calendar-edit-save-btn'));
}

function lastUpdatePayload() {
  const calls = rpcMocks.caldavUpdateEvent.mock.calls;
  return calls[calls.length - 1]![0] as Record<string, unknown>;
}

beforeEach(() => {
  installTauriInvoke();
  rpcMocks.caldavUpdateEvent.mockReset().mockResolvedValue(OK);
  rpcMocks.caldavDeleteEvent.mockReset().mockResolvedValue(OK);
  rpcMocks.caldavRsvpEvent.mockReset().mockResolvedValue(OK);
  rpcMocks.caldavListEvents.mockReset().mockResolvedValue({ events: [], calendars: [] });
  useAppStore.setState({
    language: 'en',
    toasts: [],
    caldavConfig: { ...DEFAULT_CALDAV_CONFIG, username: 'me@example.org' },
  });
});

afterEach(() => {
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
});

describe('CalendarEventDialog save validation', () => {
  it('rejects an empty or whitespace-only title without an RPC call', async () => {
    renderDialog(makeEvent());
    const title = openEdit();
    fireEvent.change(title, { target: { value: '   \t ' } });
    // The Save button is disabled for a blank title; submitting the form must still refuse.
    expect(within(dialog()).getByTestId('calendar-edit-save-btn')).toBeDisabled();
    fireEvent.submit(title.closest('form')!);
    expect(await within(dialog()).findByRole('alert')).toHaveTextContent('Enter a title');
    expect(title).toHaveAttribute('aria-invalid', 'true');
    expect(rpcMocks.caldavUpdateEvent).not.toHaveBeenCalled();
  });

  it('rejects an end date before the start date without an RPC call', async () => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.change(field('cal-edit-end-date'), { target: { value: '2026-12-08' } });
    save();
    expect(await within(dialog()).findByRole('alert')).toHaveTextContent(
      'End must be after start',
    );
    expect(rpcMocks.caldavUpdateEvent).not.toHaveBeenCalled();
  });

  it.each([
    ['equal to', '10:00'],
    ['before', '09:30'],
  ])('rejects a same-day end time %s the start time without an RPC call', async (_, end) => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.change(timeInput('End'), { target: { value: end } });
    save();
    expect(await within(dialog()).findByRole('alert')).toHaveTextContent(
      'End must be after start',
    );
    expect(rpcMocks.caldavUpdateEvent).not.toHaveBeenCalled();
  });

  it('accepts an earlier end time when the event spans several days', async () => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.change(field('cal-edit-end-date'), { target: { value: '2026-12-10' } });
    fireEvent.change(timeInput('End'), { target: { value: '08:00' } });
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(1));
    expect(lastUpdatePayload()).toMatchObject({
      date: '2026-12-09',
      endDate: '2026-12-10',
      startTime: '10:00',
      endTime: '08:00',
    });
  });

  it.each([
    ['a bare name', 'anna@example.org, Żaneta', 'Żaneta'],
    ['a missing domain dot', 'jan@example', 'jan@example'],
    ['inner whitespace', 'jan kowalski@example.org', 'jan kowalski@example.org'],
  ])('rejects an invitee with %s without an RPC call', async (_, raw, bad) => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.change(field('cal-edit-invitees'), { target: { value: raw } });
    save();
    expect(await within(dialog()).findByRole('alert')).toHaveTextContent(
      `Invalid address: ${bad}`,
    );
    expect(rpcMocks.caldavUpdateEvent).not.toHaveBeenCalled();
  });

  it('clears a previous validation error once the input is valid', async () => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.change(timeInput('End'), { target: { value: '09:00' } });
    save();
    await within(dialog()).findByRole('alert');
    fireEvent.change(timeInput('End'), { target: { value: '12:00' } });
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(1));
    expect(within(dialog()).queryByRole('alert')).not.toBeInTheDocument();
  });
});

describe('CalendarEventDialog updateCaldavEvent payload', () => {
  it('sends this occurrence with its instance and without a recurrence rule', async () => {
    const { onClose } = renderDialog(makeEvent());
    openEdit();
    expect(field('cal-edit-repeat')).toBeDisabled();
    save();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(1);
    expect(lastUpdatePayload()).toStrictEqual({
      calendarId: 'cal-work',
      uid: 'evt-1',
      instance: '20261209T100000',
      title: 'Spotkanie z Żółwiem — Łódź',
      date: '2026-12-09',
      endDate: '2026-12-09',
      allDay: false,
      startTime: '10:00',
      endTime: '11:00',
      location: 'Sala „Źdźbło” 4B',
      description: 'Omówić ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ',
      reminderMinutes: 15,
      invitees: ['zofia@example.org'],
    });
    expect(useAppStore.getState().toasts.map((t) => t.message)).toContain('Event updated');
  });

  it('sends the entire series without an instance and with the chosen rule', async () => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.click(within(dialog()).getByRole('tab', { name: 'Entire series' }));
    expect(field('cal-edit-repeat')).toBeEnabled();
    fireEvent.change(field('cal-edit-repeat'), { target: { value: '__custom__' } });
    fireEvent.change(field('cal-edit-custom-rule'), { target: { value: '  every 2 weeks  ' } });
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(1));
    const payload = lastUpdatePayload();
    expect(payload).not.toHaveProperty('instance');
    expect(payload.recurrenceRule).toBe('every 2 weeks');
    expect(payload.uid).toBe('evt-1');
  });

  it('sends an empty rule to clear the series repetition', async () => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.click(within(dialog()).getByRole('tab', { name: 'Entire series' }));
    fireEvent.change(field('cal-edit-repeat'), { target: { value: '' } });
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(1));
    expect(lastUpdatePayload()).toHaveProperty('recurrenceRule', '');
    expect(lastUpdatePayload()).not.toHaveProperty('instance');
  });

  it('edits a non-recurring event as a whole: no instance, rule kept', async () => {
    renderDialog(
      makeEvent({
        id: 'cal-work::evt-1',
        instance: undefined,
        recurring: false,
        recurrenceRule: '',
        isOrganizer: false,
      }),
    );
    openEdit();
    // No scope switch for a single event, and no invitee field for a guest.
    expect(within(dialog()).queryByRole('tab', { name: 'This occurrence' })).toBeNull();
    expect(dialog().querySelector('#cal-edit-invitees')).toBeNull();
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(1));
    const payload = lastUpdatePayload();
    expect(payload).not.toHaveProperty('instance');
    expect(payload).not.toHaveProperty('invitees');
    expect(payload).toHaveProperty('recurrenceRule', '');
  });

  it('drops start and end times for an all-day event', async () => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.click(within(dialog()).getByTestId('calendar-edit-allday-switch'));
    expect(within(dialog()).queryByLabelText('Start time')).toBeNull();
    fireEvent.change(field('cal-edit-end-date'), { target: { value: '2026-12-11' } });
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(1));
    const payload = lastUpdatePayload();
    expect(payload).toMatchObject({ allDay: true, date: '2026-12-09', endDate: '2026-12-11' });
    expect(payload).not.toHaveProperty('startTime');
    expect(payload).not.toHaveProperty('endTime');
  });

  it('skips the time check for an all-day event', async () => {
    renderDialog(makeEvent({ allDay: true, startTime: undefined, endTime: undefined }));
    openEdit();
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(1));
    expect(lastUpdatePayload()).not.toHaveProperty('startTime');
  });

  it('round-trips Polish text unchanged and normalizes invitee addresses', async () => {
    renderDialog(makeEvent());
    const title = openEdit();
    fireEvent.change(title, { target: { value: '  Zażółć gęślą jaźń — Łódź  ' } });
    fireEvent.change(field('cal-edit-location'), { target: { value: 'Kraków, ul. Źródlana 5' } });
    fireEvent.change(dialog().querySelector('#cal-edit-desc')!, {
      target: { value: 'Pierwsza linia: ąćęłńóśźż\nDruga linia: ĄĆĘŁŃÓŚŹŻ' },
    });
    fireEvent.change(field('cal-edit-invitees'), {
      target: {
        value: 'mailto:Żaneta@Łódź.pl; zofia@example.org;ŻANETA@ŁÓDŹ.PL, ,MAILTO:jan@example.org',
      },
    });
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(1));
    expect(lastUpdatePayload()).toMatchObject({
      title: 'Zażółć gęślą jaźń — Łódź',
      location: 'Kraków, ul. Źródlana 5',
      description: 'Pierwsza linia: ąćęłńóśźż\nDruga linia: ĄĆĘŁŃÓŚŹŻ',
      invitees: ['żaneta@łódź.pl', 'zofia@example.org', 'jan@example.org'],
    });
  });

  it('keeps the form open with the server message when the update fails', async () => {
    rpcMocks.caldavUpdateEvent.mockResolvedValueOnce(fail('412 Precondition Failed'));
    const { onClose } = renderDialog(makeEvent());
    openEdit();
    save();
    expect(await within(dialog()).findByRole('alert')).toHaveTextContent(
      '412 Precondition Failed',
    );
    expect(onClose).not.toHaveBeenCalled();
    const saveBtn = within(dialog()).getByTestId('calendar-edit-save-btn');
    expect(saveBtn).toBeEnabled();
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it('shows a thrown RPC error and re-enables saving', async () => {
    rpcMocks.caldavUpdateEvent.mockRejectedValueOnce(new Error('Brak połączenia'));
    renderDialog(makeEvent());
    openEdit();
    save();
    expect(await within(dialog()).findByRole('alert')).toHaveTextContent('Brak połączenia');
    expect(within(dialog()).getByTestId('calendar-edit-save-btn')).toBeEnabled();
  });

  it('can save again after the dialog was closed and reopened', async () => {
    // CalendarView keeps the dialog mounted and passes `event={null}` while it is closed, so the
    // state of one save must not leak into the next opening.
    const ev = makeEvent();
    const { onClose, rerender } = renderDialog(ev);
    openEdit();
    save();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    rerender(<CalendarEventDialog event={null} onClose={onClose} />);
    rerender(<CalendarEventDialog event={{ ...ev }} onClose={onClose} />);
    openEdit();
    const saveBtn = within(dialog()).getByTestId('calendar-edit-save-btn');
    expect(saveBtn).toBeEnabled();
    expect(saveBtn).toHaveTextContent('Save');
    save();
    await waitFor(() => expect(rpcMocks.caldavUpdateEvent).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(2));
  });
});

describe('CalendarEventDialog RSVP', () => {
  it('sends the reply for this occurrence and keeps it on success', async () => {
    renderDialog(makeEvent());
    fireEvent.click(within(dialog()).getByTestId('calendar-rsvp-accept'));
    await waitFor(() => expect(rpcMocks.caldavRsvpEvent).toHaveBeenCalledTimes(1));
    expect(rpcMocks.caldavRsvpEvent).toHaveBeenCalledWith({
      calendarId: 'cal-work',
      uid: 'evt-1',
      instance: '20261209T100000',
      status: 'accepted',
    });
    await waitFor(() =>
      expect(useAppStore.getState().toasts.map((t) => t.message)).toContain('Reply sent'),
    );
  });

  it('sends a series reply without an instance', async () => {
    renderDialog(makeEvent());
    const scope = within(dialog()).getByTestId('calendar-rsvp-scope');
    fireEvent.click(within(scope).getByRole('tab', { name: 'Entire series' }));
    fireEvent.click(within(dialog()).getByTestId('calendar-rsvp-decline'));
    await waitFor(() => expect(rpcMocks.caldavRsvpEvent).toHaveBeenCalledTimes(1));
    expect(rpcMocks.caldavRsvpEvent).toHaveBeenCalledWith({
      calendarId: 'cal-work',
      uid: 'evt-1',
      status: 'declined',
    });
  });

  it('shows the choice at once and disables the bar while the reply is on its way', async () => {
    let resolve!: (r: CalDavEventMutationResult) => void;
    rpcMocks.caldavRsvpEvent.mockReturnValueOnce(new Promise((r) => (resolve = r)));
    renderDialog(makeEvent({ myStatus: 'declined' }));
    const accept = within(dialog()).getByTestId('calendar-rsvp-accept');
    fireEvent.click(accept);
    expect(accept).toHaveAttribute('aria-checked', 'true');
    expect(within(dialog()).getByTestId('calendar-rsvp-decline')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    expect(within(dialog()).getByTestId('calendar-rsvp-tentative')).toBeDisabled();
    // A second click while busy sends nothing more.
    fireEvent.click(within(dialog()).getByTestId('calendar-rsvp-tentative'));
    await act(async () => resolve(fail('Odmowa serwera')));
    expect(rpcMocks.caldavRsvpEvent).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['a refused reply', () => rpcMocks.caldavRsvpEvent.mockResolvedValueOnce(fail('403 Zabronione')), '403 Zabronione'],
    ['a thrown error', () => rpcMocks.caldavRsvpEvent.mockRejectedValueOnce(new Error('Brak sieci')), 'Brak sieci'],
  ])('rolls the choice back and shows the error after %s', async (_, arrange, message) => {
    arrange();
    renderDialog(makeEvent({ myStatus: 'tentative' }));
    fireEvent.click(within(dialog()).getByTestId('calendar-rsvp-decline'));
    const bar = within(dialog()).getByTestId('calendar-rsvp-bar');
    expect(await within(bar).findByRole('alert')).toHaveTextContent(message);
    expect(within(dialog()).getByTestId('calendar-rsvp-tentative')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(within(dialog()).getByTestId('calendar-rsvp-decline')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    for (const id of ['calendar-rsvp-accept', 'calendar-rsvp-tentative', 'calendar-rsvp-decline']) {
      expect(within(dialog()).getByTestId(id)).toBeEnabled();
    }
    expect(useAppStore.getState().toasts).toHaveLength(0);
  });

  it('clears the previous RSVP error on the next attempt', async () => {
    rpcMocks.caldavRsvpEvent.mockResolvedValueOnce(fail('Pierwsza porażka'));
    renderDialog(makeEvent());
    fireEvent.click(within(dialog()).getByTestId('calendar-rsvp-accept'));
    const bar = within(dialog()).getByTestId('calendar-rsvp-bar');
    await within(bar).findByRole('alert');
    fireEvent.click(within(dialog()).getByTestId('calendar-rsvp-accept'));
    await waitFor(() => expect(rpcMocks.caldavRsvpEvent).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(within(bar).queryByRole('alert')).toBeNull());
  });
});

describe('CalendarEventDialog delete', () => {
  it('focuses Cancel in the confirmation and cancels without an RPC call', async () => {
    renderDialog(makeEvent());
    fireEvent.click(within(dialog()).getByTestId('calendar-event-delete-btn'));
    const confirm = within(dialog()).getByTestId('calendar-delete-confirm');
    const cancel = within(confirm).getByRole('button', { name: 'Cancel' });
    await waitFor(() => expect(cancel).toHaveFocus());
    fireEvent.click(cancel);
    expect(within(dialog()).queryByTestId('calendar-delete-confirm')).toBeNull();
    expect(rpcMocks.caldavDeleteEvent).not.toHaveBeenCalled();
  });

  it('deletes this occurrence with its instance', async () => {
    const { onClose } = renderDialog(makeEvent());
    fireEvent.click(within(dialog()).getByTestId('calendar-event-delete-btn'));
    fireEvent.click(within(dialog()).getByTestId('calendar-delete-confirm-btn'));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(rpcMocks.caldavDeleteEvent).toHaveBeenCalledWith({
      calendarId: 'cal-work',
      uid: 'evt-1',
      instance: '20261209T100000',
    });
    expect(useAppStore.getState().toasts.map((t) => t.message)).toContain('Event deleted');
  });

  it('deletes the entire series without an instance', async () => {
    const { onClose } = renderDialog(makeEvent());
    fireEvent.click(within(dialog()).getByTestId('calendar-event-delete-btn'));
    const confirm = within(dialog()).getByTestId('calendar-delete-confirm');
    fireEvent.click(within(confirm).getByRole('tab', { name: 'Entire series' }));
    fireEvent.click(within(confirm).getByTestId('calendar-delete-confirm-btn'));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(rpcMocks.caldavDeleteEvent).toHaveBeenCalledWith({
      calendarId: 'cal-work',
      uid: 'evt-1',
    });
  });

  it.each([
    ['a refused delete', () => rpcMocks.caldavDeleteEvent.mockResolvedValueOnce(fail('404 Nie znaleziono')), '404 Nie znaleziono'],
    ['a thrown error', () => rpcMocks.caldavDeleteEvent.mockRejectedValueOnce(new Error('Przekroczono czas')), 'Przekroczono czas'],
  ])('restores the confirmation and shows the error after %s', async (_, arrange, message) => {
    arrange();
    const { onClose } = renderDialog(makeEvent());
    fireEvent.click(within(dialog()).getByTestId('calendar-event-delete-btn'));
    fireEvent.click(within(dialog()).getByTestId('calendar-delete-confirm-btn'));
    expect(await within(dialog()).findByRole('alert')).toHaveTextContent(message);
    expect(onClose).not.toHaveBeenCalled();
    const retry = within(dialog()).getByTestId('calendar-delete-confirm-btn');
    expect(retry).toBeEnabled();
    expect(retry).toHaveTextContent('Delete');
    fireEvent.click(retry);
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(rpcMocks.caldavDeleteEvent).toHaveBeenCalledTimes(2);
  });

  it('does not offer edit or delete for a read-only event', () => {
    renderDialog(makeEvent({ readOnly: true }));
    expect(within(dialog()).queryByTestId('calendar-event-delete-btn')).toBeNull();
    expect(within(dialog()).queryByTestId('calendar-event-edit-btn')).toBeNull();
    expect(within(dialog()).queryByTestId('calendar-rsvp-bar')).toBeNull();
  });
});

describe('CalendarEventDialog hydration and dirty tracking', () => {
  it('keeps unsaved edits when the same event re-renders with fresh data', () => {
    const ev = makeEvent();
    const { onClose, rerender } = renderDialog(ev);
    const title = openEdit();
    fireEvent.change(title, { target: { value: 'Moja niezapisana zmiana' } });
    rerender(
      <CalendarEventDialog
        event={{ ...ev, title: 'Zmiana z serwera', myStatus: 'accepted' }}
        onClose={onClose}
      />,
    );
    expect(within(dialog()).getByTestId('calendar-edit-title-input')).toHaveValue(
      'Moja niezapisana zmiana',
    );
  });

  it('follows a new RSVP status of the same event while idle', () => {
    const ev = makeEvent({ myStatus: 'needsAction' });
    const { onClose, rerender } = renderDialog(ev);
    rerender(<CalendarEventDialog event={{ ...ev, myStatus: 'accepted' }} onClose={onClose} />);
    expect(within(dialog()).getByTestId('calendar-rsvp-accept')).toHaveAttribute(
      'aria-checked',
      'true',
    );
  });

  it('re-hydrates every field and returns to inspect mode for another event id', () => {
    const { onClose, rerender } = renderDialog(makeEvent());
    const title = openEdit();
    fireEvent.change(title, { target: { value: 'Porzucona zmiana' } });
    const other = makeEvent({
      id: 'cal-work::evt-2',
      uid: 'evt-2',
      instance: undefined,
      recurring: false,
      recurrenceRule: '',
      title: 'Kolacja w Gdańsku',
      location: 'Gdańsk',
    });
    rerender(<CalendarEventDialog event={other} onClose={onClose} />);
    expect(within(dialog()).getByTestId('calendar-event-dialog-title')).toHaveTextContent(
      'Kolacja w Gdańsku',
    );
    expect(openEdit()).toHaveValue('Kolacja w Gdańsku');
    expect(field('cal-edit-location')).toHaveValue('Gdańsk');
  });

  it('tracks isDirty: a clean form leaves at once, a changed one asks first', () => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.click(footerCancel());
    expect(within(dialog()).queryByTestId('calendar-edit-title-input')).toBeNull();

    const title = openEdit();
    fireEvent.change(title, { target: { value: 'Nowy tytuł' } });
    fireEvent.click(footerCancel());
    const ask = within(dialog()).getByTestId('calendar-event-discard-confirm');
    expect(ask).toHaveTextContent('Discard your changes?');
    fireEvent.click(within(ask).getByRole('button', { name: 'Keep editing' }));
    expect(within(dialog()).getByTestId('calendar-edit-title-input')).toHaveValue('Nowy tytuł');

    // Typing the original value back makes the form clean again.
    fireEvent.change(title, { target: { value: 'Spotkanie z Żółwiem — Łódź' } });
    fireEvent.click(footerCancel());
    expect(within(dialog()).queryByTestId('calendar-event-discard-confirm')).toBeNull();
    expect(within(dialog()).queryByTestId('calendar-edit-title-input')).toBeNull();
  });

  it('asks before closing a dirty form and restores the event on discard', () => {
    const { onClose } = renderDialog(makeEvent());
    openEdit();
    fireEvent.click(within(dialog()).getByTestId('calendar-edit-allday-switch'));
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Close' }));
    expect(onClose).not.toHaveBeenCalled();
    const ask = within(dialog()).getByTestId('calendar-event-discard-confirm');
    expect(ask).toHaveTextContent('Discard your changes?');
    fireEvent.click(within(ask).getByRole('button', { name: 'Discard' }));
    expect(within(dialog()).getByTestId('calendar-event-dialog-title')).toHaveTextContent(
      'Spotkanie z Żółwiem — Łódź',
    );
    expect(openEdit()).toHaveValue('Spotkanie z Żółwiem — Łódź');
    expect(within(dialog()).getByTestId('calendar-edit-allday-switch')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Close' }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('counts changes of every edited field, invitees and reminder included', () => {
    renderDialog(makeEvent());
    openEdit();
    fireEvent.change(field('cal-edit-reminder'), { target: { value: '60' } });
    fireEvent.click(footerCancel());
    expect(within(dialog()).getByTestId('calendar-event-discard-confirm')).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Keep editing' }));
    fireEvent.change(field('cal-edit-reminder'), { target: { value: '15' } });
    fireEvent.change(field('cal-edit-invitees'), {
      target: { value: 'zofia@example.org, piotr@example.org' },
    });
    fireEvent.click(footerCancel());
    expect(within(dialog()).getByTestId('calendar-event-discard-confirm')).toBeInTheDocument();
  });
});

describe('CalendarEventDialog initial mode (the calendar context menu)', () => {
  it('opens as the inspect view by default', () => {
    renderDialog(makeEvent());
    expect(within(dialog()).getByTestId('calendar-event-edit-btn')).toBeInTheDocument();
    expect(within(dialog()).queryByTestId('calendar-delete-confirm')).toBeNull();
    expect(within(dialog()).queryByTestId('calendar-edit-title-input')).toBeNull();
  });

  it('opens straight in the edit form with the event’s own values', () => {
    render(<CalendarEventDialog event={makeEvent()} initialMode="edit" onClose={vi.fn()} />);
    const title = within(dialog()).getByTestId('calendar-edit-title-input') as HTMLInputElement;
    expect(title.value).toBe('Spotkanie z Żółwiem — Łódź');
  });

  it('opens with the delete confirmation asked, and deletes nothing until it is confirmed', () => {
    render(<CalendarEventDialog event={makeEvent()} initialMode="confirm-delete" onClose={vi.fn()} />);
    expect(within(dialog()).getByTestId('calendar-delete-confirm')).toBeInTheDocument();
    expect(rpcMocks.caldavDeleteEvent).not.toHaveBeenCalled();
  });

  it('keeps a series’ scope chooser on the confirmation of a recurring occurrence', () => {
    render(<CalendarEventDialog event={makeEvent()} initialMode="confirm-delete" onClose={vi.fn()} />);
    const confirm = within(dialog()).getByTestId('calendar-delete-confirm');
    expect(within(confirm).getByText('This occurrence')).toBeInTheDocument();
    expect(within(confirm).getByText('Entire series')).toBeInTheDocument();
  });

  it('opens a read-only event as inspect whatever the mode, as it has no Edit or Delete', () => {
    const readOnly = makeEvent({ readOnly: true });
    render(<CalendarEventDialog event={readOnly} initialMode="edit" onClose={vi.fn()} />);
    expect(within(dialog()).queryByTestId('calendar-edit-title-input')).toBeNull();
    expect(within(dialog()).queryByTestId('calendar-event-edit-btn')).toBeNull();
  });

  it('exports the predicate the menu and the dialog share', async () => {
    const { isCalendarEventWritable } = await import('./CalendarEventDialog');
    expect(isCalendarEventWritable(makeEvent())).toBe(true);
    expect(isCalendarEventWritable(makeEvent({ readOnly: true }))).toBe(false);
    expect(isCalendarEventWritable(makeEvent({ uid: undefined }))).toBe(false);
    expect(isCalendarEventWritable(makeEvent({ calendarId: undefined }))).toBe(false);
  });

  it('focuses the title input on repeated initialMode="edit" opens while kept mounted', async () => {
    const onClose = vi.fn();
    const { rerender } = render(
      <CalendarEventDialog event={makeEvent({ id: 'e1' })} initialMode="edit" onClose={onClose} />,
    );
    await waitFor(() =>
      expect(within(dialog()).getByTestId('calendar-edit-title-input')).toHaveFocus(),
    );

    rerender(<CalendarEventDialog event={null} initialMode="edit" onClose={onClose} />);
    rerender(
      <CalendarEventDialog event={makeEvent({ id: 'e2' })} initialMode="edit" onClose={onClose} />,
    );
    await waitFor(() =>
      expect(within(dialog()).getByTestId('calendar-edit-title-input')).toHaveFocus(),
    );
  });

  it('focuses the delete cancel button on repeated initialMode="confirm-delete" opens while kept mounted', async () => {
    const onClose = vi.fn();
    const { rerender } = render(
      <CalendarEventDialog
        event={makeEvent({ id: 'e1' })}
        initialMode="confirm-delete"
        onClose={onClose}
      />,
    );
    await waitFor(() => {
      const confirm = within(dialog()).getByTestId('calendar-delete-confirm');
      expect(within(confirm).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    });

    rerender(<CalendarEventDialog event={null} initialMode="confirm-delete" onClose={onClose} />);
    rerender(
      <CalendarEventDialog
        event={makeEvent({ id: 'e2' })}
        initialMode="confirm-delete"
        onClose={onClose}
      />,
    );
    await waitFor(() => {
      const confirm = within(dialog()).getByTestId('calendar-delete-confirm');
      expect(within(confirm).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    });
  });

  it('focuses the close button in inspect mode under StrictMode', async () => {
    render(
      <StrictMode>
        <CalendarEventDialog event={makeEvent({ id: 'e-strict' })} onClose={vi.fn()} />
      </StrictMode>,
    );
    await waitFor(() =>
      expect(within(dialog()).getByRole('button', { name: 'Close' })).toHaveFocus(),
    );
  });
});
