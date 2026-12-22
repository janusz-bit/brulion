import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

/**
 * A change of the interface language loads the macro list again, once in an ordinary notebook, and
 * the built-in macros come in the new language; in the documentation notebook too, whether its
 * folder changes with the language or not.
 */

const PRISTINE = useAppStore.getState();

const NAMES = { en: 'Current date', pl: 'Bieżąca data', de: 'Aktuelles Datum' } as const;
type Lang = keyof typeof NAMES;

function engine() {
  const base = createMockTransport({ language: 'en' });
  let language: Lang = 'en';
  let listCalls = 0;
  const transport: RpcTransport = {
    kind: 'mock',
    call: (method, params) => {
      if (method === 'macros.list') {
        listCalls += 1;
        return Promise.resolve({
          macros: [
            {
              id: 'builtin-date',
              name: NAMES[language],
              description: '',
              body: '{{date}}',
              trigger: 'date',
              builtIn: true,
              updatedAtMs: 0,
            },
          ],
        } as unknown as RpcResult<'macros.list'>) as never;
      }
      if (method === 'settings.set') {
        const next = (params as { patch?: { language?: Lang } }).patch?.language;
        if (next) language = next;
      }
      if (method === 'vault.openDocs') {
        const next = (params as { language?: Lang }).language;
        if (next) language = next;
      }
      return base.call(method, params as RpcParams<never>);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return {
    client: new BrulionClient(transport),
    get listCalls() {
      return listCalls;
    },
  };
}

async function settle() {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 50));
  });
}

const names = () => useAppStore.getState().userMacros.map((m) => m.name);

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
});

describe('the macro list and a change of the interface language', () => {
  it('is loaded once for one change, in the new language', async () => {
    const e = engine();
    render(<App client={e.client} />);
    await screen.findByTestId('journal-view');
    await settle();
    expect(names()).toEqual([NAMES.en]);

    const before = e.listCalls;
    await act(async () => {
      await useAppStore.getState().updateSettings({ language: 'pl' });
    });
    await settle();
    expect(e.listCalls - before).toBe(1);
    expect(names()).toEqual([NAMES.pl]);
  });

  it('comes in the new language in the documentation notebook too', async () => {
    const e = engine();
    render(<App client={e.client} />);
    await screen.findByTestId('journal-view');
    await act(async () => {
      await useAppStore.getState().openDocsVault();
    });
    await settle();
    expect(useAppStore.getState().isDocsVault).toBe(true);
    expect(names()).toEqual([NAMES.en]);

    await act(async () => {
      await useAppStore.getState().updateSettings({ language: 'de' });
    });
    await settle();
    expect(useAppStore.getState().isDocsVault).toBe(true);
    expect(names()).toEqual([NAMES.de]);

    // Changed from outside (`brulion-cli app set language pl`): the notebook's folder stays.
    const path = useAppStore.getState().vaultPath;
    await act(async () => {
      await e.client.call('settings.set', { patch: { language: 'pl' } });
    });
    await settle();
    expect(useAppStore.getState().vaultPath).toBe(path);
    expect(names()).toEqual([NAMES.pl]);
  });
});
