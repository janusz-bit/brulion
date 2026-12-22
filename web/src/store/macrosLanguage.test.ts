import { act } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

/**
 * The built-in macros are named by the engine in the interface language. When the language
 * changes, the list the dialogs and the editor show must follow at once — not on the next opening
 * of the notebook — and an answer that left before the change must never replace the new one.
 */

const PRISTINE = useAppStore.getState();

const NAMES = { en: 'Current date', pl: 'Bieżąca data', de: 'Aktuelles Datum' } as const;
type Lang = keyof typeof NAMES;

function macroNamed(language: Lang) {
  return [
    {
      id: 'builtin-date',
      name: NAMES[language],
      description: '',
      body: '{{date}}',
      trigger: 'date',
      builtIn: true,
    },
  ];
}

/** A transport whose `macros.list` answers in the language the engine has when it is asked. */
function languageAwareTransport() {
  const base = createMockTransport({ language: 'en' });
  let engineLanguage: Lang = 'en';
  const listeners = new Set<(event: unknown) => void>();
  const held: Array<() => void> = [];
  let holdNext = false;
  const transport: RpcTransport = {
    kind: 'mock',
    call: (method, params) => {
      if (method === 'macros.list') {
        const answer = { macros: macroNamed(engineLanguage) } as unknown as RpcResult<'macros.list'>;
        if (holdNext) {
          holdNext = false;
          return new Promise((resolve) => held.push(() => resolve(answer))) as never;
        }
        return Promise.resolve(answer) as never;
      }
      if (method === 'settings.set') {
        const language = (params as { patch?: { language?: Lang } }).patch?.language;
        if (language) engineLanguage = language;
      }
      return base.call(method, params as RpcParams<never>);
    },
    subscribe(listener) {
      listeners.add(listener as (event: unknown) => void);
      const unsub = base.subscribe(listener);
      return () => {
        listeners.delete(listener as (event: unknown) => void);
        unsub();
      };
    },
  };
  return {
    client: new BrulionClient(transport),
    holdNextList() {
      holdNext = true;
    },
    release(index = 0) {
      held[index]!();
    },
    async switchLanguage(language: Lang) {
      engineLanguage = language;
      const settings = { ...useAppStore.getState().settings!, language };
      await act(async () => {
        for (const listener of listeners) listener({ type: 'settings.changed', settings });
        await new Promise((r) => setTimeout(r, 0));
      });
    },
  };
}

function names() {
  return useAppStore.getState().userMacros.map((m) => m.name);
}

afterEach(() => {
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
});

describe('built-in macros follow the interface language', () => {
  it('reloads the list when the language changes', async () => {
    const engine = languageAwareTransport();
    await useAppStore.getState().bootstrap(engine.client);
    await useAppStore.getState().loadUserMacros();
    expect(names()).toEqual([NAMES.en]);

    await engine.switchLanguage('pl');
    expect(names()).toEqual([NAMES.pl]);

    await engine.switchLanguage('de');
    expect(names()).toEqual([NAMES.de]);
  });

  it('reloads the list when the user switches the language in the settings', async () => {
    const engine = languageAwareTransport();
    await useAppStore.getState().bootstrap(engine.client);
    await useAppStore.getState().loadUserMacros();
    expect(names()).toEqual([NAMES.en]);

    await useAppStore.getState().updateSettings({ language: 'pl' });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(names()).toEqual([NAMES.pl]);
  });

  it('an answer that left before the change does not replace the new one', async () => {
    const engine = languageAwareTransport();
    await useAppStore.getState().bootstrap(engine.client);

    engine.holdNextList();
    const late = useAppStore.getState().loadUserMacros();
    await engine.switchLanguage('pl');
    expect(names()).toEqual([NAMES.pl]);

    await act(async () => {
      engine.release();
      await late;
    });
    expect(names()).toEqual([NAMES.pl]);
  });
});
