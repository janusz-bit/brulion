import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useRef, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type AcpAgentInfoDto,
  type AgentThread,
  type ExternalCalendarEventDto,
  type HabitEntry,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AcpDelegateModal } from '@/views/AcpDelegateModal';
import { CalendarAddDialog } from '@/views/CalendarAddDialog';
import { CalendarEventDialog } from '@/views/CalendarEventDialog';
import { HabitFormModal } from '@/views/HabitFormModal';
import { handleAndroidBack } from './androidBack';
import { forgetCaptureDrafts } from './captureDraft';
import { DrawingBoardModal } from './DrawingBoardModal';
import { resetOverlayStackForTests } from './overlayStack';
import { QuickCaptureBody } from './QuickCaptureWindow';
import {
  clearAllSessionDrafts,
  draftsToAskAbout,
  keepDraftsAgain,
  letGoOfDrafts,
  unsavedDrafts,
  watchSessionDrafts,
} from './sessionDrafts';
import { askAboutTexts, useUnsavedSources } from './sourceSaves';
import { UnsavedSourceQuestion } from './UnsavedSourceQuestion';
import { DiscardConfirm, useDiscardConfirm } from './useDiscardConfirm';

function GenericDiscardDialog({
  open,
  initialDirty = false,
  askOnQuit,
  formLabel,
  onClose,
}: {
  open: boolean;
  initialDirty?: boolean;
  askOnQuit?: boolean;
  formLabel?: string;
  onClose: () => void;
}) {
  const [text, setText] = useState(initialDirty ? 'Wstępne ąćęłńóśźż' : '');
  const inputRef = useRef<HTMLInputElement | null>(null);
  const discard = useDiscardConfirm({
    dirty: text.trim().length > 0,
    open,
    fallbackFocusRef: inputRef,
    onDiscard: onClose,
    ...(askOnQuit !== undefined ? { askOnQuit } : {}),
    ...(formLabel !== undefined ? { formLabel } : {}),
  });

  if (!open) return null;
  return (
    <div className="b-modal" data-testid="generic-modal">
      <input
        ref={inputRef}
        data-testid="generic-input"
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <button type="button" data-testid="generic-close" onClick={discard.requestClose}>
        Close
      </button>
      <DiscardConfirm discard={discard} testId="generic-discard" />
    </div>
  );
}

function makeHabit(overrides: Partial<HabitEntry> = {}): HabitEntry {
  return {
    id: 'h-1',
    name: 'Czytanie książek żółwia',
    kind: 'boolean',
    scheduleKind: 'daily',
    targetPerWeek: 7,
    weekdays: [],
    last14Days: Array.from({ length: 14 }, () => false),
    completedDates: [],
    skippedDates: [],
    completedToday: false,
    streak: 0,
    bestStreak: 0,
    completionRate: 0,
    completionRate30d: 0,
    valuesByDate: {},
    ...overrides,
  };
}

function makeEvent(overrides: Partial<ExternalCalendarEventDto> = {}): ExternalCalendarEventDto {
  return {
    id: 'cal-work::evt-1::20261209T100000',
    calendarId: 'cal-work',
    uid: 'evt-1',
    instance: '20261209T100000',
    calendarName: 'Praca',
    title: 'Tajne spotkanie o żółwiu',
    date: '2026-12-09',
    endDate: '2026-12-09',
    startTime: '10:00',
    endTime: '11:00',
    allDay: false,
    location: 'Sala Źdźbło',
    description: 'Notatki ąćęłńóśźż',
    recurring: false,
    recurrenceRule: '',
    reminderMinutes: 15,
    isOrganizer: true,
    organizer: { address: 'me@example.org', name: 'Ja', status: 'accepted', role: 'CHAIR' },
    attendees: [],
    myStatus: 'accepted',
    ...overrides,
  };
}

function makeThread(): AgentThread {
  return {
    id: 't-1',
    title: 'Wątek żółwia',
    acpAgentId: 'agent-1',
    createdAt: '2026-12-20T10:00:00Z',
    updatedAt: '2026-12-20T10:00:00Z',
    messages: [],
  } as unknown as AgentThread;
}

const AGENTS: AcpAgentInfoDto[] = [
  { id: 'agent-1', name: 'Agent A', installed: true } as AcpAgentInfoDto,
  { id: 'agent-2', name: 'Agent B', installed: true } as AcpAgentInfoDto,
];

function clickModalScrim() {
  const backdrops = document.body.querySelectorAll<HTMLElement>('.b-modal-backdrop');
  const topBackdrop = backdrops[backdrops.length - 1];
  expect(topBackdrop).toBeTruthy();
  fireEvent.mouseDown(topBackdrop!);
}

describe('open dirty forms and quick capture titles participate in quit confirmation', () => {
  beforeEach(async () => {
    localStorage.clear();
    clearAllSessionDrafts();
    resetOverlayStackForTests();
    await loadLanguage('en');
    useAppStore.setState({ language: 'en' });
  });

  afterEach(() => {
    useUnsavedSources.getState().answer(false);
    cleanup();
    useAppStore.getState().dispose();
    useAppStore.setState(useAppStore.getInitialState(), true);
    clearAllSessionDrafts();
    resetOverlayStackForTests();
    localStorage.clear();
    vi.restoreAllMocks();
  });

  it('generic useDiscardConfirm registers live form drafts, notifies watchers, respects letGo/keepAgain, and cleans up', async () => {
    const watched = vi.fn();
    const stop = watchSessionDrafts(watched);
    const onClose = vi.fn();

    const { rerender, unmount } = render(
      <GenericDiscardDialog open onClose={onClose} formLabel="Formularz: ąćęłńóśźż" />,
    );
    expect(unsavedDrafts()).toEqual([]);

    const input = screen.getByTestId('generic-input');
    fireEvent.change(input, { target: { value: 'Poufna treść żółwia' } });
    fireEvent.input(input, { target: { value: 'Poufna treść żółwia' } });

    expect(unsavedDrafts()).toHaveLength(1);
    expect(unsavedDrafts()[0]).toMatchObject({
      kind: 'form',
      name: 'Formularz: ąćęłńóśźż',
      hidden: false,
      secret: false,
    });
    expect(draftsToAskAbout()).toHaveLength(1);
    await waitFor(() => expect(watched).toHaveBeenCalled());

    // Remembered discard silences the current revision; editing again re-arms with a fresh token.
    letGoOfDrafts();
    expect(draftsToAskAbout()).toEqual([]);
    fireEvent.change(input, { target: { value: 'Zmieniona treść źdźbło' } });
    fireEvent.input(input, { target: { value: 'Zmieniona treść źdźbło' } });
    expect(draftsToAskAbout()).toHaveLength(1);

    // Another window staying re-arms all drafts.
    letGoOfDrafts();
    expect(draftsToAskAbout()).toEqual([]);
    keepDraftsAgain();
    expect(draftsToAskAbout()).toHaveLength(1);

    // Cleaning the field removes the form draft.
    fireEvent.change(input, { target: { value: '' } });
    expect(unsavedDrafts()).toEqual([]);

    // Dirty again, then opt out with askOnQuit: false removes it.
    fireEvent.change(input, { target: { value: 'Jeszcze raz' } });
    expect(unsavedDrafts()).toHaveLength(1);
    rerender(<GenericDiscardDialog open askOnQuit={false} onClose={onClose} />);
    expect(unsavedDrafts()).toEqual([]);

    // Re-enable, then confirmDiscard removes it.
    rerender(<GenericDiscardDialog open onClose={onClose} />);
    expect(unsavedDrafts()).toHaveLength(1);
    fireEvent.click(screen.getByTestId('generic-close'));
    fireEvent.click(screen.getByTestId('discard-confirm-discard'));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(unsavedDrafts()).toEqual([]);

    // Dirty on unmount cleans up; clearAllSessionDrafts resets registered form drafts too.
    rerender(<GenericDiscardDialog key="dirty-clear" open initialDirty onClose={onClose} />);
    expect(unsavedDrafts()).toHaveLength(1);
    clearAllSessionDrafts();
    expect(unsavedDrafts()).toEqual([]);
    rerender(<GenericDiscardDialog key="dirty-unmount" open initialDirty onClose={onClose} />);
    expect(unsavedDrafts()).toHaveLength(1);
    unmount();
    expect(unsavedDrafts()).toEqual([]);
    stop();
  });

  it('CalendarAddDialog and CalendarEventDialog register form drafts without leaking field values', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const addView = render(
      <CalendarAddDialog
        initial={{ date: '2026-12-30', startTime: '10:00', allDay: false }}
        onClose={vi.fn()}
      />,
    );
    expect(unsavedDrafts()).toEqual([]);
    fireEvent.change(screen.getByTestId('calendar-add-title-input'), {
      target: { value: 'Poufna wizyta u żółwia ąćęłńóśźż' },
    });
    expect(unsavedDrafts()).toHaveLength(1);
    expect(unsavedDrafts()[0]).toMatchObject({ kind: 'form', name: 'Add to calendar' });
    expect(draftsToAskAbout()).toHaveLength(1);

    const qView = render(<UnsavedSourceQuestion />);
    let resolved = false;
    act(() => {
      void askAboutTexts([], draftsToAskAbout).then((v) => {
        resolved = v;
      });
    });
    const dialog = await screen.findByRole('alertdialog', { name: 'Unsaved changes' });
    expect(dialog).toHaveTextContent('Your changes in “Add to calendar” are not saved.');
    expect(dialog).not.toHaveTextContent('Poufna wizyta');
    act(() => {
      useUnsavedSources.getState().answer(false);
    });
    expect(resolved).toBe(false);
    addView.unmount();
    expect(unsavedDrafts()).toEqual([]);

    // CalendarEventDialog: inspect and clean edit do not register; dirty edit registers with static label.
    const eventView = render(
      <CalendarEventDialog event={makeEvent()} initialMode="inspect" onClose={vi.fn()} />,
    );
    expect(unsavedDrafts()).toEqual([]);
    fireEvent.click(screen.getByTestId('calendar-event-edit-btn'));
    expect(unsavedDrafts()).toEqual([]);
    fireEvent.change(screen.getByTestId('calendar-edit-title-input'), {
      target: { value: 'Nowy poufny tytuł ąćęłńóśźż' },
    });
    expect(unsavedDrafts()).toHaveLength(1);
    expect(unsavedDrafts()[0]).toMatchObject({ kind: 'form', name: 'Edit event' });
    expect(draftsToAskAbout()).toHaveLength(1);

    act(() => {
      void askAboutTexts([], draftsToAskAbout);
    });
    const editDialog = await screen.findByRole('alertdialog', { name: 'Unsaved changes' });
    expect(editDialog).toHaveTextContent('Your changes in “Edit event” are not saved.');
    expect(editDialog).not.toHaveTextContent('Tajne spotkanie');
    expect(editDialog).not.toHaveTextContent('Nowy poufny tytuł');

    // Hidden behind App Lock.
    act(() => {
      useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked: true } }));
    });
    expect(screen.queryByRole('alertdialog')).toBeNull();
    act(() => {
      useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked: false } }));
    });
    act(() => {
      useUnsavedSources.getState().answer(false);
    });
    eventView.unmount();
    qView.unmount();
    expect(unsavedDrafts()).toEqual([]);
  });

  it('HabitFormModal asks before closing and registers in unsavedDrafts for create and edit', async () => {
    const onClose = vi.fn();
    const onSave = vi.fn(async () => true);

    // Clean create closes immediately without asking.
    const { rerender, unmount } = render(
      <HabitFormModal open habit={null} onClose={onClose} onSave={onSave} />,
    );
    expect(unsavedDrafts()).toEqual([]);
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId('habit-form-discard-confirm')).toBeNull();
    onClose.mockClear();

    // Dirty create registers and asks on Esc, scrim, Close, Cancel, and Android Back.
    fireEvent.change(screen.getByTestId('habit-form-name'), {
      target: { value: 'Ćwiczenia: żółć ąćęłńóśźż' },
    });
    expect(unsavedDrafts()).toHaveLength(1);
    expect(unsavedDrafts()[0]).toMatchObject({ kind: 'form', name: 'New habit' });
    expect(draftsToAskAbout()).toHaveLength(1);

    for (const how of ['esc', 'scrim', 'cancel', 'back'] as const) {
      if (how === 'esc') fireEvent.keyDown(window, { key: 'Escape' });
      else if (how === 'scrim') clickModalScrim();
      else if (how === 'cancel') fireEvent.click(screen.getByTestId('habit-form-cancel'));
      else {
        act(() => {
          expect(handleAndroidBack()).toBe(true);
        });
      }

      expect(onClose).not.toHaveBeenCalled();
      const ask = screen.getByTestId('habit-form-discard-confirm');
      expect(ask).toHaveTextContent('Discard your changes?');
      const keepBtn = screen.getByTestId('habit-form-discard-keep');
      expect(keepBtn).toHaveFocus();
      fireEvent.click(keepBtn);
      expect(screen.queryByTestId('habit-form-discard-confirm')).toBeNull();
    }

    // Confirming Discard closes and clears the form draft.
    fireEvent.click(screen.getByTestId('habit-form-cancel'));
    fireEvent.click(screen.getByTestId('habit-form-discard-btn'));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(unsavedDrafts()).toEqual([]);
    onClose.mockClear();

    // Edit mode: clean closes at once, dirty registers and reverting removes it.
    const existing = makeHabit();
    rerender(<HabitFormModal open habit={existing} onClose={onClose} onSave={onSave} />);
    expect(unsavedDrafts()).toEqual([]);
    fireEvent.change(screen.getByTestId('habit-form-name'), {
      target: { value: `${existing.name} codziennie` },
    });
    expect(unsavedDrafts()).toHaveLength(1);
    expect(unsavedDrafts()[0]).toMatchObject({ kind: 'form', name: 'Edit habit' });
    fireEvent.change(screen.getByTestId('habit-form-name'), {
      target: { value: existing.name },
    });
    expect(unsavedDrafts()).toEqual([]);

    // Mid-flight save prevents Discard/close.
    let resolveSave!: (ok: boolean) => void;
    const slowSave = vi.fn(
      () =>
        new Promise<boolean>((resolve) => {
          resolveSave = resolve;
        }),
    );
    rerender(<HabitFormModal open habit={existing} onClose={onClose} onSave={slowSave} />);
    fireEvent.change(screen.getByTestId('habit-form-name'), {
      target: { value: `${existing.name}!` },
    });
    fireEvent.click(screen.getByTestId('habit-form-save'));
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('habit-form-discard-confirm')).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
    await act(async () => {
      resolveSave(true);
    });
    expect(onClose).toHaveBeenCalledTimes(1);
    rerender(<HabitFormModal open={false} habit={existing} onClose={onClose} onSave={slowSave} />);
    expect(unsavedDrafts()).toEqual([]);
    unmount();
  });

  it('Quick Capture with only a non-empty page title registers in unsavedDrafts and clears on submit/clear', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    const vault = useAppStore.getState().vaultPath;

    const { unmount } = render(<QuickCaptureBody host="modal" onClose={vi.fn()} />);
    fireEvent.click(screen.getByTestId('capture-target-page'));
    fireEvent.change(screen.getByTestId('capture-title-input'), {
      target: { value: 'Zażółć gęślą jaźń' },
    });

    // Never persisted to localStorage, yet tracked as an unsaved capture draft for quit.
    expect(localStorage.getItem(`brulion.quickCapture.draft.v2:${vault}`)).toBeNull();
    expect(unsavedDrafts()).toHaveLength(1);
    expect(unsavedDrafts()[0]).toMatchObject({ kind: 'capture', vaultPath: vault });
    expect(draftsToAskAbout()).toHaveLength(1);

    // Editing the title after a remembered discard asks again.
    letGoOfDrafts();
    expect(draftsToAskAbout()).toEqual([]);
    fireEvent.change(screen.getByTestId('capture-title-input'), {
      target: { value: 'Zażółć gęślą jaźń — ciąg dalszy' },
    });
    expect(draftsToAskAbout()).toHaveLength(1);

    // Quit dialog renders the capture line without leaking the title text.
    const qView = render(<UnsavedSourceQuestion />);
    act(() => {
      void askAboutTexts([], draftsToAskAbout);
    });
    const dialog = await screen.findByRole('alertdialog', { name: 'Unsaved changes' });
    expect(dialog).toHaveTextContent('Your quick capture is not saved.');
    expect(dialog).not.toHaveTextContent('Zażółć');
    act(() => {
      useUnsavedSources.getState().answer(false);
    });
    qView.unmount();

    // Clearing the title removes it from unsavedDrafts.
    fireEvent.change(screen.getByTestId('capture-title-input'), { target: { value: '' } });
    expect(unsavedDrafts()).toEqual([]);

    // Re-type title + body and submit: both clear.
    fireEvent.change(screen.getByTestId('capture-title-input'), {
      target: { value: 'Nowa strona żółwia' },
    });
    fireEvent.change(screen.getByTestId('capture-textarea'), {
      target: { value: 'Treść strony' },
    });
    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(unsavedDrafts()).toEqual([]));

    // Re-type title, then forgetCaptureDrafts removes it cleanly.
    fireEvent.change(screen.getByTestId('capture-title-input'), {
      target: { value: 'Do zapomnienia ąćęłńóśźż' },
    });
    expect(unsavedDrafts()).toHaveLength(1);
    act(() => {
      forgetCaptureDrafts(vault);
    });
    expect(unsavedDrafts()).toEqual([]);
    unmount();
  });

  it('DrawingBoardModal is not double-counted in unsavedDrafts', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    const { unmount } = render(<DrawingBoardModal />);
    act(() => {
      useAppStore.getState().openDrawingBoard();
    });
    fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
    const canvas = screen.getByTestId('drawing-svg-canvas');
    for (const [type, x, y] of [
      ['pointerdown', 30, 30],
      ['pointermove', 80, 60],
      ['pointermove', 130, 95],
      ['pointerup', 130, 95],
    ] as const) {
      const e = new MouseEvent(type, { bubbles: true, clientX: x, clientY: y });
      Object.defineProperty(e, 'pointerType', { value: 'mouse' });
      Object.defineProperty(e, 'pressure', { value: 0.5 });
      fireEvent(canvas, e);
    }
    const drafts = unsavedDrafts();
    expect(drafts).toHaveLength(1);
    expect(drafts[0]?.kind).toBe('drawing');
    unmount();
  });

  it('AcpDelegateModal registers a form draft when standalone, and does not double-count when onPrompt is wired', () => {
    const standalone = render(
      <AcpDelegateModal
        open
        onClose={vi.fn()}
        parentThread={makeThread()}
        agents={AGENTS}
        isCodeProject={false}
        onSubmit={async () => {}}
      />,
    );
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Zadanie dla agenta ąćęłńóśźż' } });
    expect(unsavedDrafts()).toHaveLength(1);
    expect(unsavedDrafts()[0]).toMatchObject({ kind: 'form' });
    standalone.unmount();
    expect(unsavedDrafts()).toEqual([]);

    const withOnPrompt = render(
      <AcpDelegateModal
        open
        onClose={vi.fn()}
        onPrompt={vi.fn()}
        parentThread={makeThread()}
        agents={AGENTS}
        isCodeProject={false}
        onSubmit={async () => {}}
      />,
    );
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Zadanie przez onPrompt' } });
    expect(unsavedDrafts()).toEqual([]);
    withOnPrompt.unmount();
  });

  it('UnsavedSourceQuestion renders generic form draft without name cleanly', async () => {
    const dialogView = render(<GenericDiscardDialog open initialDirty onClose={vi.fn()} />);
    const qView = render(<UnsavedSourceQuestion />);
    act(() => {
      void askAboutTexts([], draftsToAskAbout);
    });
    const dialog = await screen.findByRole('alertdialog', { name: 'Unsaved changes' });
    expect(dialog).toHaveTextContent('Your changes in an open form are not saved.');
    expect(within(dialog).getByTestId('unsaved-draft')).toHaveTextContent(
      'Your changes in an open form are not saved.',
    );
    act(() => {
      useUnsavedSources.getState().answer(false);
    });
    qView.unmount();
    dialogView.unmount();
  });
});
