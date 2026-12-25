import { act } from '@testing-library/react';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';

/** Another notebook of the mock, where today is a plain day. */
export const OTHER_NOTEBOOK = '/home/user/Inny notatnik';
/** The shell's `note_locked`, in the language of the app. */
export const DAY_IS_LOCKED =
  'The page “2026-12-24” is encrypted and locked. Unlock it, then try again.';

/**
 * The mock notebook; today's page in its first notebook is encrypted, and locked until `open`.
 * `isPlain`: that day is a plain one now; `nights`: another encrypted day has come since. (The bare
 * mock knows no encrypted today: it takes what the shell refuses.)
 */
export function encryptedToday() {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  const listeners = new Set<(event: ShellEvent) => void>();
  const server = { open: false, calls, todayId: '', isOther: false, isPlain: false, nights: 0 };
  let plainId = '';
  const transport: RpcTransport = {
    kind: base.kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      const id = (params as { pageId?: string }).pageId;
      const isToday = id !== undefined && id === server.todayId;
      if (method === 'encryption.status' && id?.endsWith('.mdenc')) {
        const isUnlocked = isToday && server.open;
        const status = { pageId: id, path: id, isEncryptedNote: true, isUnlocked };
        return { ...status, hint: '', inlineSpans: [], keyringCount: 0 } as unknown as RpcResult<M>;
      }
      if (method === 'encryption.decryptNotePermanently' && isToday) {
        const page = await base.call('page.read', { pageId: plainId });
        server.isPlain = true;
        return { ok: true, pageId: plainId, path: plainId, page } as unknown as RpcResult<M>;
      }
      const writes =
        method === 'journal.capture' ||
        method === 'tasks.add' ||
        (method === 'editor.command' && isToday);
      const isLocked = !server.open && !server.isOther && !server.isPlain;
      if (writes && isLocked) throw new RpcCallError(DAY_IS_LOCKED, 'note_locked');
      // (The page itself is the mock's plain one, under the name of the encrypted file.)
      const asked = isToday ? { ...params, pageId: plainId } : params;
      const answer = await base.call(method, asked);
      if (method === 'vault.open') {
        server.isOther = (params as RpcParams<'vault.open'>).path === OTHER_NOTEBOOK;
      }
      if (method === 'journal.list' && !server.isOther && !server.isPlain) {
        const list = answer as RpcResult<'journal.list'>;
        const days = list.days.map((day) => {
          if (!day.isToday) return day;
          plainId = day.pageId;
          const name = [day.date, ...(server.nights ? [server.nights] : [])].join(' ');
          server.todayId = `journals/${name}.mdenc`;
          return { ...day, pageId: server.todayId, blocks: [], encrypted: true };
        });
        return { ...list, days } as RpcResult<M>;
      }
      return answer;
    },
    subscribe: (listener) => {
      listeners.add(listener);
      const stop = base.subscribe(listener);
      return () => {
        listeners.delete(listener);
        stop();
      };
    },
  };
  const emit = (event: ShellEvent) =>
    act(async () => {
      for (const listener of listeners) listener(event);
    });
  return Object.assign(server, { client: new BrulionClient(transport), emit });
}
