import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, type RpcMethodName, type RpcParams, type RpcResult, type RpcTransport } from '@/rpc';
import { createCaseTwinTransport } from '@/rpc/testCaseTwins';
import { useAppStore } from '@/store/appStore';
import { QuickCaptureBody } from './QuickCaptureWindow';

const OLD_NOTE = '---\ntags:\n  - osobiste\n---\n# żółć\r\n\r\nZażółć gęślą jaźń — nie nadpisuj!\n';
const originalMediaDevices = Object.getOwnPropertyDescriptor(navigator, 'mediaDevices');

function createRecordingCaseTwinClient() {
  const base = createCaseTwinTransport();
  const calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  const transport: RpcTransport = {
    kind: base.kind,
    call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return { client: new BrulionClient(transport), calls };
}

async function pageTitled(client: BrulionClient, title: string) {
  const tree = await client.call('tree.list', {});
  const found = tree.folders.flatMap((f) => f.pages).find((p) => p.title === title);
  return found ? client.call('page.read', { pageId: found.id }) : null;
}

describe('QuickCaptureWindow: capturing to a new page never overwrites a case-twin', () => {
  let client: BrulionClient;
  let calls: Array<{ method: RpcMethodName; params: unknown }>;

  beforeEach(async () => {
    window.localStorage.clear();
    useAppStore.getState().dispose();
    const setup = createRecordingCaseTwinClient();
    client = setup.client;
    calls = setup.calls;
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().navigate({ destination: 'journal' });

    Object.defineProperty(navigator, 'mediaDevices', {
      configurable: true,
      value: {
        getUserMedia: vi.fn(async () => ({
          getTracks: () => [{ stop: vi.fn() }],
        })),
      },
    });
    vi.stubGlobal(
      'MediaRecorder',
      class {
        state = 'inactive';
        mimeType = 'audio/webm';
        ondataavailable: ((ev: { data: Blob }) => void) | null = null;
        onstop: (() => void) | null = null;
        start() {
          this.state = 'recording';
        }
        stop() {
          this.state = 'inactive';
          this.ondataavailable?.({ data: new Blob(['nagranie-zolc'], { type: 'audio/webm' }) });
          this.onstop?.();
        }
      },
    );
  });

  afterEach(() => {
    cleanup();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    if (originalMediaDevices) {
      Object.defineProperty(navigator, 'mediaDevices', originalMediaDevices);
    } else {
      delete (navigator as { mediaDevices?: unknown }).mediaDevices;
    }
    useAppStore.getState().dispose();
    window.localStorage.clear();
  });

  it('keeps existing Polish case-twin "żółć" byte-identical and writes text to "Żółć 2"', async () => {
    const existing = await client.call('page.create', { title: 'żółć' });
    await client.call('page.write', { pageId: existing.id, content: OLD_NOTE });
    const before = await client.call('page.read', { pageId: existing.id });

    const onClose = vi.fn();
    render(<QuickCaptureBody host="modal" onClose={onClose} />);

    fireEvent.click(screen.getByTestId('capture-target-page'));
    fireEvent.change(screen.getByTestId('capture-title-input'), { target: { value: 'Żółć' } });
    fireEvent.change(screen.getByTestId('capture-textarea'), {
      target: { value: 'Nowa treść: ąćęłńóśźż' },
    });
    fireEvent.click(screen.getByTestId('capture-save-btn'));

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));

    // Existing case-twin must remain byte-identical.
    expect(await client.call('page.read', { pageId: existing.id })).toEqual(before);

    // New numbered page receives the captured text with its own numbered title.
    const created = await pageTitled(client, 'Żółć 2');
    expect(created).not.toBeNull();
    expect(created?.id).not.toBe(existing.id);
    expect(created?.title).toBe('Żółć 2');
    expect(created?.content).toBe('Nowa treść: ąćęłńóśźż');

    // Toast "Open" action opens the newly created numbered page, not the case-twin.
    const toast = useAppStore.getState().toasts.find((item) => item.tone === 'success');
    expect(toast?.message).toContain('Żółć 2');
    expect(toast?.onAction).toBeDefined();
    await useAppStore.getState().navigate({ destination: 'journal' });
    toast?.onAction?.();
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe(created?.id));
  });

  it('attaches voice recording to "Żółć 2" and leaves "żółć" untouched', async () => {
    const existing = await client.call('page.create', { title: 'żółć' });
    await client.call('page.write', { pageId: existing.id, content: OLD_NOTE });
    const before = await client.call('page.read', { pageId: existing.id });

    const onClose = vi.fn();
    render(<QuickCaptureBody host="modal" onClose={onClose} />);

    fireEvent.click(screen.getByTestId('capture-target-page'));
    fireEvent.change(screen.getByTestId('capture-title-input'), { target: { value: 'Żółć' } });
    fireEvent.change(screen.getByTestId('capture-textarea'), {
      target: { value: 'Notatka głosowa: gęślą jaźń' },
    });

    fireEvent.click(screen.getByTestId('voice-record-btn'));
    await screen.findByTestId('voice-stop-btn');
    fireEvent.click(screen.getByTestId('voice-stop-btn'));
    await screen.findByTestId('voice-filename');

    fireEvent.click(screen.getByTestId('capture-save-btn'));
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));

    expect(await client.call('page.read', { pageId: existing.id })).toEqual(before);

    const created = await pageTitled(client, 'Żółć 2');
    expect(created).not.toBeNull();
    expect(created?.id).not.toBe(existing.id);
    expect(created?.title).toBe('Żółć 2');
    expect(created?.content).toContain('Notatka głosowa: gęślą jaźń');
    expect(created?.content).toMatch(/!\[\[assets\/recording-.*\.webm\]\]/);

    const attachmentCalls = calls.filter((call) => call.method === 'page.saveAttachment');
    expect(attachmentCalls).toHaveLength(1);
    const attachmentParams = attachmentCalls[0]?.params as
      | RpcParams<'page.saveAttachment'>
      | undefined;
    expect(attachmentParams?.pageId).toBe(created?.id);

    const toast = useAppStore.getState().toasts.find((item) => item.tone === 'success');
    expect(toast?.onAction).toBeDefined();
    await useAppStore.getState().navigate({ destination: 'journal' });
    toast?.onAction?.();
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe(created?.id));
  });

  it.each(['journal', 'task'])('saves a recording for the %s, and keeps it when it is refused', async (target) => {
    const onClose = vi.fn();
    render(<QuickCaptureBody host="modal" onClose={onClose} />);
    fireEvent.click(screen.getByTestId(`capture-target-${target}`));
    fireEvent.change(screen.getByTestId('capture-textarea'), { target: { value: 'Gęślą jaźń' } });
    fireEvent.click(screen.getByTestId('voice-record-btn'));
    await screen.findByTestId('voice-stop-btn');
    const { call } = client;
    const refuse = (method: string) =>
      vi.spyOn(client, 'call').mockImplementation((async (asked: string, params: never) => {
        if (asked === method) throw new Error('dysk pełny');
        return call.call(client, asked as never, params);
      }) as never);
    const save = () => fireEvent.click(screen.getByTestId('capture-save-btn'));
    const saved = () => calls.filter(({ method }) => method === 'page.saveAttachment');

    // Refused itself, and then its text: it is still there, and is saved once.
    const writer = target === 'journal' ? 'journal.capture' : 'tasks.add';
    for (const method of ['page.saveAttachment', writer]) {
      const spy = refuse(method);
      save();
      expect(await screen.findByTestId('capture-error')).toHaveTextContent('dysk pełny');
      expect(screen.getByTestId('voice-filename')).toBeInTheDocument();
      await waitFor(() => expect(screen.getByTestId('capture-save-btn')).toBeEnabled());
      spy.mockRestore();
    }
    save();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(saved()).toHaveLength(1);
    expect(saved()[0]!.params).not.toHaveProperty('pageId');
    const written = calls.filter(({ method }) => method === writer);
    expect(written).toHaveLength(1);
    expect((written[0]!.params as { text: string }).text).toMatch(
      /^Gęślą jaźń\n\s*!\[\[assets\/recording-.*\.webm\]\]$/,
    );
  });

  it('creates "Żółć" directly when no case-twin exists', async () => {
    const onClose = vi.fn();
    render(<QuickCaptureBody host="modal" onClose={onClose} />);

    fireEvent.click(screen.getByTestId('capture-target-page'));
    fireEvent.change(screen.getByTestId('capture-title-input'), { target: { value: 'Żółć' } });
    fireEvent.change(screen.getByTestId('capture-textarea'), {
      target: { value: 'Czysta nowa strona: ąćęłńóśźż' },
    });
    fireEvent.click(screen.getByTestId('capture-save-btn'));

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));

    const created = await pageTitled(client, 'Żółć');
    expect(created).not.toBeNull();
    expect(created?.title).toBe('Żółć');
    expect(created?.content).toBe('Czysta nowa strona: ąćęłńóśźż');
    expect(await pageTitled(client, 'Żółć 2')).toBeNull();

    const toast = useAppStore.getState().toasts.find((item) => item.tone === 'success');
    await useAppStore.getState().navigate({ destination: 'journal' });
    toast?.onAction?.();
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe(created?.id));
  });

  it('shows an error and keeps "żółć" untouched when 2..=100 are exhausted', async () => {
    const base = createCaseTwinTransport();
    const existing = await base.call('page.create', { title: 'żółć' });
    await base.call('page.write', { pageId: existing.id, content: OLD_NOTE });
    const before = await base.call('page.read', { pageId: existing.id });
    const writeCalls: unknown[] = [];

    const exhaustedTransport: RpcTransport = {
      kind: base.kind,
      subscribe: (listener) => base.subscribe(listener),
      call: async <M extends RpcMethodName>(
        method: M,
        params: RpcParams<M>,
      ): Promise<RpcResult<M>> => {
        if (method === 'page.create') {
          const read = await base.call('page.read', { pageId: existing.id });
          return { ...read, existing: true } as RpcResult<M>;
        }
        if (method === 'page.write') {
          writeCalls.push(params);
        }
        return base.call(method, params);
      },
    };

    const exhaustedClient = new BrulionClient(exhaustedTransport);
    await useAppStore.getState().bootstrap(exhaustedClient);
    await useAppStore.getState().navigate({ destination: 'journal' });

    const onClose = vi.fn();
    render(<QuickCaptureBody host="modal" onClose={onClose} />);

    fireEvent.click(screen.getByTestId('capture-target-page'));
    fireEvent.change(screen.getByTestId('capture-title-input'), { target: { value: 'Żółć' } });
    fireEvent.change(screen.getByTestId('capture-textarea'), {
      target: { value: 'Nie wolno nadpisać' },
    });
    fireEvent.click(screen.getByTestId('capture-save-btn'));

    const errorEl = await screen.findByTestId('capture-error');
    expect(errorEl.textContent).toContain('already exists');
    expect(onClose).not.toHaveBeenCalled();
    expect(writeCalls).toEqual([]);
    expect(await base.call('page.read', { pageId: existing.id })).toEqual(before);
  });
});
