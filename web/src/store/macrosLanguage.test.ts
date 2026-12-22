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
 * The built-in macros are named by the engine in the interface language, and the list is the
 * notebook's. The order of the answers: only the newest request (a list, a save or a delete) sets
 * it, and an answer for the notebook that was left never lands in the next one.
 */

const PRISTINE = useAppStore.getState();

const NAMES = { en: 'Current date', pl: 'Bieżąca data', de: 'Aktuelles Datum' } as const;
type Lang = keyof typeof NAMES;

function macroNamed(language: Lang, name: string = NAMES[language]) {
  return [
    {
      id: 'builtin-date',
      name,
      description: '',
      body: '{{date}}',
      trigger: 'date',
      builtIn: true,
      updatedAtMs: 0,
    },
  ];
}

/** A transport whose `macros.list` answers in the language the engine has when it is asked. */
function languageAwareTransport() {
  const base = createMockTransport({ language: 'en' });
  let engineLanguage: Lang = 'en';
  let listCalls = 0;
  const held: Array<() => void> = [];
  let holdNext = false;
  const saved: unknown[] = [];
  const heldSaves: Array<() => void> = [];
  let holdNextSave = false;
  const transport: RpcTransport = {
    kind: 'mock',
    call: (method, params) => {
      if (method === 'macros.list') {
        listCalls += 1;
        const answer = {
          macros: [...macroNamed(engineLanguage), ...saved],
        } as unknown as RpcResult<'macros.list'>;
        if (holdNext) {
          holdNext = false;
          return new Promise((resolve) => held.push(() => resolve(answer))) as never;
        }
        return Promise.resolve(answer) as never;
      }
      if (method === 'macros.save') {
        const p = params as RpcParams<'macros.save'>;
        const macro = {
          id: 'mine',
          name: p.name,
          description: '',
          body: p.body,
          trigger: p.trigger ?? 'mine',
          builtIn: false,
          updatedAtMs: 1,
        };
        const commit = () => {
          saved.push(macro);
          return { macro, macros: [...macroNamed(engineLanguage), ...saved] };
        };
        if (holdNextSave) {
          holdNextSave = false;
          return new Promise((resolve) => heldSaves.push(() => resolve(commit()))) as never;
        }
        return Promise.resolve(commit()) as never;
      }
      if (method === 'settings.set') {
        const language = (params as { patch?: { language?: Lang } }).patch?.language;
        if (language) engineLanguage = language;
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
    holdNextList() {
      holdNext = true;
    },
    release(index = 0) {
      held[index]!();
    },
    /** The next save waits for the engine, which writes it only when it is released. */
    holdNextSave() {
      holdNextSave = true;
    },
    releaseSave() {
      heldSaves[0]!();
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

describe('the order of the macro list answers', () => {
  it('an answer that left before a save does not overwrite the list the save set', async () => {
    const engine = languageAwareTransport();
    await useAppStore.getState().bootstrap(engine.client);

    engine.holdNextList();
    const late = useAppStore.getState().loadUserMacros();
    await useAppStore.getState().saveUserMacro({ name: 'Mine', body: 'x' });
    expect(names()).toEqual([NAMES.en, 'Mine']);

    await act(async () => {
      engine.release();
      await late;
    });
    expect(names()).toEqual([NAMES.en, 'Mine']);
  });

  it('a list the engine read before a save, asked for after it, does not hide the saved macro', async () => {
    const engine = languageAwareTransport();
    await useAppStore.getState().bootstrap(engine.client);

    engine.holdNextSave();
    const saving = useAppStore.getState().saveUserMacro({ name: 'Żółw', body: 'x' });
    await useAppStore.getState().loadUserMacros();
    expect(names()).toEqual([NAMES.en]);

    await act(async () => {
      engine.releaseSave();
      await saving;
      await Promise.resolve();
    });
    expect(names()).toEqual([NAMES.en, 'Żółw']);
  });

  it('the same notebook opened again has its macros', async () => {
    const engine = languageAwareTransport();
    await useAppStore.getState().bootstrap(engine.client);
    await useAppStore.getState().openVault('/notatnik');
    const path = useAppStore.getState().vaultPath;
    await useAppStore.getState().loadUserMacros();

    await useAppStore.getState().openVault(path);
    expect(useAppStore.getState().vaultPath).toBe(path);
    expect(names()).toEqual([NAMES.en]);
  });

  it('an answer for the notebook that was left does not land in the next one', async () => {
    const engine = languageAwareTransport();
    await useAppStore.getState().bootstrap(engine.client);
    await useAppStore.getState().loadUserMacros();

    engine.holdNextList();
    const late = useAppStore.getState().loadUserMacros();
    await useAppStore.getState().openVault('/inny-notatnik');
    expect(names()).toEqual([]);

    await act(async () => {
      engine.release();
      await late;
    });
    expect(names()).toEqual([]);
  });

  it('an answer that arrives after dispose sets nothing', async () => {
    const engine = languageAwareTransport();
    await useAppStore.getState().bootstrap(engine.client);

    engine.holdNextList();
    const late = useAppStore.getState().loadUserMacros();
    useAppStore.getState().dispose();
    await act(async () => {
      engine.release();
      await late;
    });
    expect(names()).toEqual([]);
  });

  it('an answer sent before a change of language does not put the old names back', async () => {
    const engine = languageAwareTransport();
    await useAppStore.getState().bootstrap(engine.client);

    engine.holdNextList();
    const late = useAppStore.getState().loadUserMacros();
    await useAppStore.getState().updateSettings({ language: 'pl' });
    await useAppStore.getState().loadUserMacros();
    expect(names()).toEqual([NAMES.pl]);

    await act(async () => {
      engine.release();
      await late;
    });
    expect(names()).toEqual([NAMES.pl]);
  });
});
