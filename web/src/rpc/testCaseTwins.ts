import { createMockTransport } from './transports/mock';
import type { RpcTransport } from './client';

/**
 * For tests: the mock transport with the backend's `page.create`. A note whose name differs from
 * the asked one only in letter case is the answer (`existing`); a name taken as written is
 * numbered ("Zakupy 2").
 */
export function createCaseTwinTransport(): RpcTransport {
  const inner = createMockTransport();
  const titles = async () =>
    (await inner.call('tree.list', {})).folders.flatMap((folder) => folder.pages);
  return {
    kind: 'mock',
    subscribe: (listener) => inner.subscribe(listener),
    call: async (method, params) => {
      if (method !== 'page.create') return inner.call(method, params);
      const asked = ((params as { title?: string }).title ?? 'Bez tytułu').replace(/\.md$/i, '');
      const pages = await titles();
      const taken = (title: string) => pages.find((p) => p.title === title);
      const twin = pages.find((p) => p.title.toLowerCase() === asked.toLowerCase());
      if (twin && !taken(asked)) {
        const page = await inner.call('page.read', { pageId: twin.id });
        return { ...page, existing: true } as never;
      }
      let title = asked;
      for (let n = 2; taken(title); n += 1) title = `${asked} ${n}`;
      return inner.call('page.create', { ...(params as object), title }) as never;
    },
  };
}
