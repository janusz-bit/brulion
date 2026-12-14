import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { IpcUiReplyPayload, IpcUiRequestPayload } from '@/rpc';

/**
 * The remote control's DOM bridge is a chunk of its own, loaded with the first request
 * (`ipcUiRequests.ts`). Here its loading is held back to see that nothing that comes meanwhile
 * is lost or answered out of turn.
 */

const h = vi.hoisted(() => {
  let release: () => void = () => {};
  let gate = Promise.resolve();
  return {
    loads: 0,
    failNext: false,
    handled: [] as number[],
    replies: [] as IpcUiReplyPayload[],
    hold() {
      gate = new Promise<void>((resolve) => {
        release = resolve;
      });
    },
    release: () => release(),
    gate: () => gate,
  };
});

vi.mock('@/rpc', () => ({
  ipcUiReply: async (reply: IpcUiReplyPayload) => {
    h.replies.push(reply);
  },
}));

const request = (reqId: number): IpcUiRequestPayload => ({ reqId, method: 'find', params: {} });

async function settle(): Promise<void> {
  for (let i = 0; i < 10; i += 1) await Promise.resolve();
  await new Promise((resolve) => setTimeout(resolve, 0));
}

beforeEach(() => {
  // A fresh `ipcUiRequests.ts` and a fresh, not yet loaded bridge for every test.
  vi.resetModules();
  vi.doUnmock('./ipcDomBridge');
  vi.doMock('./ipcDomBridge', async () => {
    h.loads += 1;
    await h.gate();
    if (h.failNext) {
      h.failNext = false;
      throw new Error('chunk fetch failed');
    }
    return {
      handleIncomingIpcUiRequest: (req: IpcUiRequestPayload) => {
        h.handled.push(req.reqId);
      },
    };
  });
  h.loads = 0;
  h.failNext = false;
  h.handled.length = 0;
  h.replies.length = 0;
});

afterEach(() => {
  h.release();
});

describe('the remote control loads its DOM bridge with the first request', () => {
  it('answers every request that came while the bridge loaded, in the order they came', async () => {
    h.hold();
    const { handleIpcUiRequest } = await import('./ipcUiRequests');
    handleIpcUiRequest(request(1));
    handleIpcUiRequest(request(2));
    handleIpcUiRequest(request(3));
    await settle();
    expect(h.handled).toEqual([]);

    h.release();
    await settle();
    expect(h.handled).toEqual([1, 2, 3]);

    handleIpcUiRequest(request(4));
    await settle();
    expect(h.handled).toEqual([1, 2, 3, 4]);
    expect(h.loads).toBe(1);
    expect(h.replies).toEqual([]);
  });

  it('answers a failed load as a failure and loads again with the next request', async () => {
    h.failNext = true;
    const { handleIpcUiRequest } = await import('./ipcUiRequests');
    handleIpcUiRequest(request(7));
    await settle();
    expect(h.handled).toEqual([]);
    expect(h.replies).toHaveLength(1);
    expect(h.replies[0]).toMatchObject({ reqId: 7, ok: false, errorCode: 'failed' });
    expect(h.replies[0]!.errorMessage).toContain('could not load its remote control');

    handleIpcUiRequest(request(8));
    await settle();
    expect(h.handled).toEqual([8]);
  });

  it('does not load the bridge before a request comes', async () => {
    await import('./ipcUiRequests');
    await settle();
    expect(h.loads).toBe(0);
  });
});
