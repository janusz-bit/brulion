import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  CloudAirtableTableDto,
  MsAuthPollResult,
  MsAuthStartResult,
} from '@/rpc/nativeBridge';
import { CloudImportPanel, type CloudImportSelection } from './ImportWizardPanels';

const bridge = vi.hoisted(() => ({
  cloudMsTodoStartAuth: vi.fn(),
  cloudMsTodoPollAuth: vi.fn(),
  cloudMsTodoCancelAuth: vi.fn(),
  cloudOneNoteListNotebooks: vi.fn(),
  cloudTodoistVerify: vi.fn(),
  cloudAirtableListBases: vi.fn(),
  cloudAirtableListTables: vi.fn(),
}));

vi.mock('@/rpc/nativeBridge', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc/nativeBridge')>();
  return { ...actual, ...bridge };
});

const POLISH = 'Zażółć gęślą jaźń — ąćęłńóśźż';

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (v: T) => void;
  reject: (e: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function baseSelection(over: Partial<CloudImportSelection> = {}): CloudImportSelection {
  return {
    service: 'mstodo',
    msSessionId: null,
    msSignedIn: false,
    oneNoteNotebookIds: [],
    todoistToken: '',
    todoistVerified: false,
    airtableToken: '',
    airtableBaseId: '',
    airtableBaseName: '',
    airtableTableId: '',
    ...over,
  };
}

/** The parent keeps the selection in state, like SettingsView does. */
function Harness({
  initial,
  onChangeSpy,
  latest,
}: {
  initial: CloudImportSelection;
  onChangeSpy: (next: CloudImportSelection) => void;
  latest: { current: CloudImportSelection };
}) {
  const [value, setValue] = useState(initial);
  latest.current = value;
  return (
    <>
      <button
        type="button"
        aria-label="Edit token"
        data-testid="parent-edit-todoist-token"
        onClick={() => setValue((v) => ({ ...v, todoistToken: POLISH }))}
      />
      <CloudImportPanel
        value={value}
        nativeTauri
        onChange={(next) => {
          onChangeSpy(next);
          setValue(next);
        }}
      />
    </>
  );
}

async function flush() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

function mount(initial: CloudImportSelection) {
  const onChangeSpy = vi.fn<(next: CloudImportSelection) => void>();
  const latest = { current: initial };
  const view = render(<Harness initial={initial} onChangeSpy={onChangeSpy} latest={latest} />);
  return { onChangeSpy, latest, view };
}

async function startMsAuth() {
  fireEvent.change(screen.getByTestId('io-import-ms-client-id-input'), {
    target: { value: 'client-ąę' },
  });
  fireEvent.click(screen.getByTestId('io-import-oauth-signin-btn'));
  await flush();
}

const unhandled: unknown[] = [];
const onUnhandled = (reason: unknown) => {
  unhandled.push(reason);
};

beforeEach(() => {
  vi.useFakeTimers();
  unhandled.length = 0;
  process.on('unhandledRejection', onUnhandled);
  for (const fn of Object.values(bridge)) fn.mockReset();
  bridge.cloudMsTodoCancelAuth.mockResolvedValue(true);
  bridge.cloudMsTodoStartAuth.mockResolvedValue({
    sessionId: 'sess-1',
    userCode: 'ABCD-EFGH',
    verificationUri: 'https://microsoft.com/devicelogin',
    expiresInSeconds: 900,
    intervalSeconds: 5,
  });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  process.off('unhandledRejection', onUnhandled);
});

describe('CloudImportPanel — Microsoft device-code poll', () => {
  it('never reverts the service or a token typed after switching away mid-poll, and stops polling', async () => {
    const { latest, onChangeSpy } = mount(baseSelection());
    await startMsAuth();
    expect(latest.current.msSessionId).toBe('sess-1');

    const poll = deferred<MsAuthPollResult>();
    bridge.cloudMsTodoPollAuth.mockReturnValueOnce(poll.promise);
    await act(async () => {
      vi.advanceTimersByTime(5000);
    });
    expect(bridge.cloudMsTodoPollAuth).toHaveBeenCalledTimes(1);

    // Switch to Todoist and type a token while the poll is still in flight.
    fireEvent.click(screen.getByTestId('io-import-cloud-service-todoist'));
    fireEvent.change(screen.getByTestId('io-import-todoist-token-input'), {
      target: { value: POLISH },
    });
    expect(latest.current.service).toBe('todoist');

    const callsBefore = onChangeSpy.mock.calls.length;
    await act(async () => {
      poll.resolve({ status: 'signed_in', expiresInSeconds: 800, account: 'jan@example.com' });
      await Promise.resolve();
    });
    await flush();

    expect(latest.current.service).toBe('todoist');
    expect(latest.current.todoistToken).toBe(POLISH);
    expect(latest.current.msSignedIn).toBe(false);
    expect(onChangeSpy.mock.calls.length).toBe(callsBefore);

    bridge.cloudMsTodoPollAuth.mockResolvedValue({ status: 'pending', expiresInSeconds: 700 });
    await act(async () => {
      vi.advanceTimersByTime(30_000);
    });
    expect(bridge.cloudMsTodoPollAuth).toHaveBeenCalledTimes(1);
  });

  it('drops a sign-in that resolves after the service switched away while starting', async () => {
    const start = deferred<MsAuthStartResult>();
    bridge.cloudMsTodoStartAuth.mockReturnValueOnce(start.promise);
    const { latest } = mount(baseSelection());
    await startMsAuth();

    fireEvent.click(screen.getByTestId('io-import-cloud-service-todoist'));
    fireEvent.change(screen.getByTestId('io-import-todoist-token-input'), {
      target: { value: POLISH },
    });

    await act(async () => {
      start.resolve({
        sessionId: 'sess-late',
        userCode: 'LATE-CODE',
        verificationUri: 'https://microsoft.com/devicelogin',
        expiresInSeconds: 900,
        intervalSeconds: 5,
      });
      await Promise.resolve();
    });
    await flush();

    expect(latest.current.service).toBe('todoist');
    expect(latest.current.todoistToken).toBe(POLISH);
    expect(latest.current.msSessionId).toBeNull();
    expect(bridge.cloudMsTodoCancelAuth).toHaveBeenCalledWith('sess-late');
    await act(async () => {
      vi.advanceTimersByTime(30_000);
    });
    expect(bridge.cloudMsTodoPollAuth).not.toHaveBeenCalled();
  });

  it('merges signed_in into the latest value while still on Microsoft', async () => {
    const { latest } = mount(baseSelection());
    await startMsAuth();

    // The parent changes a field after sign-in started.
    fireEvent.click(screen.getByTestId('parent-edit-todoist-token'));
    expect(latest.current.todoistToken).toBe(POLISH);

    bridge.cloudMsTodoPollAuth.mockResolvedValueOnce({
      status: 'signed_in',
      expiresInSeconds: 800,
      account: 'jan@example.com',
    });
    await act(async () => {
      vi.advanceTimersByTime(5000);
    });
    await flush();

    expect(latest.current.msSignedIn).toBe(true);
    expect(latest.current.msSessionId).toBe('sess-1');
    expect(latest.current.service).toBe('mstodo');
    expect(latest.current.todoistToken).toBe(POLISH);
  });

  it('leaks no timers and calls no onChange after unmount', async () => {
    const { onChangeSpy, view } = mount(baseSelection());
    await startMsAuth();
    const poll = deferred<MsAuthPollResult>();
    bridge.cloudMsTodoPollAuth.mockReturnValueOnce(poll.promise);
    await act(async () => {
      vi.advanceTimersByTime(5000);
    });
    const calls = onChangeSpy.mock.calls.length;

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    expect(bridge.cloudMsTodoCancelAuth).toHaveBeenCalledWith('sess-1');

    await act(async () => {
      poll.resolve({ status: 'signed_in', expiresInSeconds: 800 });
      await Promise.resolve();
    });
    vi.advanceTimersByTime(60_000);
    expect(onChangeSpy.mock.calls.length).toBe(calls);
    expect(bridge.cloudMsTodoPollAuth).toHaveBeenCalledTimes(1);
  });
});

describe('CloudImportPanel — Airtable base picker', () => {
  const tablesA: CloudAirtableTableDto[] = [{ id: 'tblA', name: 'Tabela Łódź', fields: 3 }];
  const tablesB: CloudAirtableTableDto[] = [{ id: 'tblB', name: 'Tabela Żółw', fields: 5 }];

  async function loadBases() {
    bridge.cloudAirtableListBases.mockResolvedValueOnce([
      { id: 'baseA', name: 'Baza Łódź' },
      { id: 'baseB', name: 'Baza Żółw' },
    ]);
    bridge.cloudAirtableListTables.mockResolvedValueOnce(tablesA);
    fireEvent.click(screen.getByTestId('io-import-airtable-load-btn'));
    await flush();
    await flush();
  }

  function tableOptions(): string[] {
    const select = screen.getByTestId('io-import-airtable-table-select') as HTMLSelectElement;
    return Array.from(select.options)
      .map((o) => o.value)
      .filter(Boolean);
  }

  it.each([
    ['B resolves before A', true],
    ['A resolves before B', false],
  ])('keeps base B when %s', async (_label, bFirst) => {
    const { latest } = mount(
      baseSelection({ service: 'airtable', airtableToken: 'pat-ąę' }),
    );
    await loadBases();
    // Start from an empty base so selecting A is a change.
    fireEvent.change(screen.getByTestId('io-import-airtable-base-select'), {
      target: { value: '' },
    });
    await flush();

    const a = deferred<CloudAirtableTableDto[]>();
    const b = deferred<CloudAirtableTableDto[]>();
    bridge.cloudAirtableListTables.mockReturnValueOnce(a.promise).mockReturnValueOnce(b.promise);

    fireEvent.change(screen.getByTestId('io-import-airtable-base-select'), {
      target: { value: 'baseA' },
    });
    fireEvent.change(screen.getByTestId('io-import-airtable-base-select'), {
      target: { value: 'baseB' },
    });
    fireEvent.click(screen.getByTestId('parent-edit-todoist-token'));

    const order = bFirst ? [() => b.resolve(tablesB), () => a.resolve(tablesA)] : [
      () => a.resolve(tablesA),
      () => b.resolve(tablesB),
    ];
    for (const step of order) {
      await act(async () => {
        step();
        await Promise.resolve();
      });
      await flush();
    }

    expect(latest.current.airtableBaseId).toBe('baseB');
    expect(latest.current.airtableBaseName).toBe('Baza Żółw');
    expect(latest.current.airtableTableId).toBe('tblB');
    expect(latest.current.todoistToken).toBe(POLISH);
    expect(tableOptions()).toEqual(['tblB']);
  });

  it('ignores a stale rejection and surfaces a current one without unhandled rejections', async () => {
    const { latest } = mount(baseSelection({ service: 'airtable', airtableToken: 'pat' }));
    await loadBases();

    const b = deferred<CloudAirtableTableDto[]>();
    const a = deferred<CloudAirtableTableDto[]>();
    bridge.cloudAirtableListTables.mockReturnValueOnce(b.promise).mockReturnValueOnce(a.promise);
    fireEvent.change(screen.getByTestId('io-import-airtable-base-select'), {
      target: { value: 'baseB' },
    });
    fireEvent.change(screen.getByTestId('io-import-airtable-base-select'), {
      target: { value: 'baseA' },
    });
    await act(async () => {
      a.resolve(tablesA);
      await Promise.resolve();
    });
    await flush();
    await act(async () => {
      b.reject(new Error('Baza Żółw: błąd sieci'));
      await Promise.resolve();
    });
    await flush();

    expect(latest.current.airtableBaseId).toBe('baseA');
    expect(latest.current.airtableTableId).toBe('tblA');
    expect(screen.queryByRole('alert')).toBeNull();

    const c = deferred<CloudAirtableTableDto[]>();
    bridge.cloudAirtableListTables.mockReturnValueOnce(c.promise);
    fireEvent.change(screen.getByTestId('io-import-airtable-base-select'), {
      target: { value: 'baseB' },
    });
    await act(async () => {
      c.reject(new Error('Baza Żółw: odmowa'));
      await Promise.resolve();
    });
    await flush();
    expect(screen.getByRole('alert')).toHaveTextContent('Baza Żółw: odmowa');
    expect(latest.current.airtableBaseId).toBe('baseB');
    expect(unhandled).toEqual([]);
  });

  it('drops tables that arrive after switching away from Airtable', async () => {
    const { latest } = mount(baseSelection({ service: 'airtable', airtableToken: 'pat' }));
    await loadBases();
    const b = deferred<CloudAirtableTableDto[]>();
    bridge.cloudAirtableListTables.mockReturnValueOnce(b.promise);
    fireEvent.change(screen.getByTestId('io-import-airtable-base-select'), {
      target: { value: 'baseB' },
    });
    fireEvent.click(screen.getByTestId('io-import-cloud-service-todoist'));
    fireEvent.change(screen.getByTestId('io-import-todoist-token-input'), {
      target: { value: POLISH },
    });
    await act(async () => {
      b.resolve(tablesB);
      await Promise.resolve();
    });
    await flush();
    expect(latest.current.service).toBe('todoist');
    expect(latest.current.todoistToken).toBe(POLISH);
    expect(latest.current.airtableTableId).toBe('');
  });
});

describe('CloudImportPanel — Todoist verify', () => {
  it('does not revert a token edited while verification is in flight', async () => {
    const { latest } = mount(baseSelection({ service: 'todoist', todoistToken: 'stary' }));
    const verify = deferred<{ ok: boolean; message?: string }>();
    bridge.cloudTodoistVerify.mockReturnValueOnce(verify.promise);
    fireEvent.click(screen.getByTestId('io-import-todoist-verify-btn'));
    fireEvent.change(screen.getByTestId('io-import-todoist-token-input'), {
      target: { value: POLISH },
    });
    await act(async () => {
      verify.resolve({ ok: true });
      await Promise.resolve();
    });
    await flush();
    expect(latest.current.todoistToken).toBe(POLISH);
    expect(latest.current.todoistVerified).toBe(false);
  });
});
