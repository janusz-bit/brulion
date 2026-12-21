import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { en } from '@/i18n/en';
import type { BrulionClient, ShellEvent } from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { SettingsEditorSection } from './SettingsEditorSection';

type SpellConfig = { enabled: boolean; languages: string[]; dictionaryWords: string[] };

const SPELL: SpellConfig = { enabled: true, languages: ['en', 'pl', 'de'], dictionaryWords: [] };

/** Lets the code waiting on already settled promises run (a few turns: `await` chains). */
async function settle() {
  for (let i = 0; i < 30; i += 1) await Promise.resolve();
}

/**
 * A stand-in for the engine behind a client: it keeps the spellcheck settings, answers the three
 * methods the section calls from them and sends `vault.changed` to the listeners.
 *
 * As the engine does, it works a request out when the request arrives. `hold` keeps the answer of
 * the next call of a method back until the test lets it go, so an answer can arrive after
 * something else has happened; `failNext` makes the next call of a method fail.
 */
function fakeEngine(start: SpellConfig) {
  let config = start;
  const listeners = new Set<(event: ShellEvent) => void>();
  const calls: { method: string; params: unknown }[] = [];
  const held = new Map<string, Promise<void>[]>();
  const failing = new Map<string, number>();

  const work = (method: string, params: unknown): SpellConfig => {
    if (method === 'spell.setConfig') {
      config = { ...config, ...(params as Partial<SpellConfig>) };
    } else if (method === 'spell.addWord') {
      const { word } = params as { word: string };
      if (!config.dictionaryWords.includes(word)) {
        config = { ...config, dictionaryWords: [...config.dictionaryWords, word] };
      }
    } else if (method !== 'spell.getConfig') {
      throw new Error(`the section is not expected to call ${method}`);
    }
    return config;
  };

  const client = {
    call: vi.fn((method: string, params: unknown) => {
      calls.push({ method, params });
      const gate = held.get(method)?.shift() ?? Promise.resolve();
      const failures = failing.get(method) ?? 0;
      if (failures > 0) {
        failing.set(method, failures - 1);
        return gate.then(() => Promise.reject(new Error('zapis się nie powiódł')));
      }
      const answer = work(method, params);
      return gate.then(() => answer);
    }),
    on: vi.fn((type: string, handler: (event: ShellEvent) => void) => {
      const listener = (event: ShellEvent) => {
        if (event.type === type) handler(event);
      };
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    }),
    dispose: vi.fn(),
  } as unknown as BrulionClient;

  return {
    client,
    calls,
    listeners,
    get config() {
      return config;
    },
    /** Another device, a restore or an edit of the file adds `word` to the dictionary. */
    addOutside(word: string) {
      config = { ...config, dictionaryWords: [...config.dictionaryWords, word] };
    },
    /** The engine's event after it followed a change of the notebook's files. */
    vaultChanged() {
      const event: ShellEvent = { type: 'vault.changed', reason: 'pages', vaultPath: '/notatnik' };
      for (const listener of listeners) listener(event);
    },
    /** Keeps the answer of the next `method` call back; the returned function lets it go. */
    hold(method: string): () => void {
      let release!: () => void;
      const gate = new Promise<void>((resolve) => {
        release = resolve;
      });
      held.set(method, [...(held.get(method) ?? []), gate]);
      return release;
    },
    failNext(method: string) {
      failing.set(method, (failing.get(method) ?? 0) + 1);
    },
    sent(method: string) {
      return calls.filter((c) => c.method === method).map((c) => c.params);
    },
  };
}

describe('Settings › Editor: the personal dictionary follows the notebook while the section is open', () => {
  let engine: ReturnType<typeof fakeEngine>;
  let consoleError: ReturnType<typeof vi.spyOn>;

  function useEngine(next: ReturnType<typeof fakeEngine>) {
    engine = next;
    useAppStore.setState({ client: next.client });
  }

  beforeEach(() => {
    vi.useFakeTimers();
    consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    useAppStore.setState({ language: 'en', settings: mockAppSettings({ language: 'en' }) });
    useEngine(fakeEngine({ ...SPELL, dictionaryWords: ['gęś', 'kot'] }));
  });

  afterEach(() => {
    cleanup(); // before the store changes under a section that is still mounted
    vi.useRealTimers();
    consoleError.mockRestore();
  });

  async function mountEditor() {
    const view = render(<SettingsEditorSection />);
    await act(settle); // spell.getConfig answers
    return view;
  }

  function shownWords() {
    return screen.queryAllByTestId(/^settings-spell-dict-word-/).map((el) => el.textContent);
  }

  function status(): 'idle' | 'saving' | 'saved' | 'error' {
    const el = screen.getByTestId('settings-editor-status');
    if (el.classList.contains('sp-save-status--saved')) return 'saved';
    if (el.classList.contains('sp-save-status--error')) return 'error';
    return el.textContent === en.settingsSaving ? 'saving' : 'idle';
  }

  async function removeWord(word: string) {
    fireEvent.click(screen.getByTestId(`settings-spell-dict-remove-${word}`));
    await act(async () => {
      vi.advanceTimersByTime(20); // the token field moves the focus on the next frame
      await settle();
    });
  }

  function addWord(word: string) {
    const input = screen.getByTestId('settings-spell-dict-input');
    fireEvent.change(input, { target: { value: word } });
    fireEvent.keyDown(input, { key: 'Enter' });
  }

  async function vaultChanged() {
    await act(async () => {
      engine.vaultChanged();
      await settle();
    });
  }

  it('shows a word added outside once the notebook reports the change, without a remount', async () => {
    await mountEditor();
    expect(shownWords()).toEqual(['gęś', 'kot']);
    const gesBefore = screen.getByTestId('settings-spell-dict-word-gęś');

    engine.addOutside('żółć');
    expect(shownWords()).toEqual(['gęś', 'kot']); // nothing has told the section yet
    await vaultChanged();

    expect(shownWords()).toEqual(['gęś', 'kot', 'żółć']);
    expect(screen.getByText(en.editorSetDictCountMany.replace('{count}', '3'))).toBeInTheDocument();
    expect(screen.getByTestId('settings-spell-dict-word-gęś')).toBe(gesBefore); // the same section
    expect(engine.sent('spell.setConfig')).toEqual([]); // reading is not saving
    expect(status()).toBe('idle');
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('shows the other spellcheck settings changed outside as well', async () => {
    await mountEditor();
    await act(async () => {
      await engine.client.call('spell.setConfig', { enabled: false, languages: ['pl'] });
    });
    await vaultChanged();

    expect(screen.getByTestId('settings-editor-spellCheck')).toHaveAttribute(
      'aria-checked',
      'false',
    );
    expect(screen.getByTestId('settings-spell-lang-pl')).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'false');
  });

  it('removing a word after the notebook reported an outside addition keeps the added word', async () => {
    await mountEditor();
    engine.addOutside('żółć');
    await vaultChanged();

    await removeWord('kot');

    expect(engine.sent('spell.setConfig')).toEqual([{ dictionaryWords: ['gęś', 'żółć'] }]);
    expect(engine.config.dictionaryWords).toEqual(['gęś', 'żółć']);
    expect(shownWords()).toEqual(['gęś', 'żółć']);
    expect(status()).toBe('saved');
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('removing a word before the notebook reported an outside addition keeps the added word', async () => {
    await mountEditor();
    engine.addOutside('gęślą'); // the section still shows the list without it
    expect(shownWords()).toEqual(['gęś', 'kot']);

    await removeWord('kot');

    expect(engine.sent('spell.setConfig')).toEqual([{ dictionaryWords: ['gęś', 'gęślą'] }]);
    expect(engine.config.dictionaryWords).toEqual(['gęś', 'gęślą']);
    expect(shownWords()).toEqual(['gęś', 'gęślą']);
    expect(status()).toBe('saved');

    // The report that comes late changes nothing and saves nothing.
    await vaultChanged();
    expect(shownWords()).toEqual(['gęś', 'gęślą']);
    expect(engine.sent('spell.setConfig')).toHaveLength(1);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('removing two words in a row after an outside addition keeps the added word', async () => {
    await mountEditor();
    engine.addOutside('żółć');

    fireEvent.click(screen.getByTestId('settings-spell-dict-remove-gęś'));
    fireEvent.click(screen.getByTestId('settings-spell-dict-remove-kot'));
    await act(async () => {
      vi.advanceTimersByTime(20);
      await settle();
    });

    expect(engine.sent('spell.setConfig')).toEqual([
      { dictionaryWords: ['kot', 'żółć'] },
      { dictionaryWords: ['żółć'] },
    ]);
    expect(shownWords()).toEqual(['żółć']);
  });

  it('waits with the refresh for a save on its way and does not undo what that save shows ahead', async () => {
    await mountEditor();
    const answerSave = engine.hold('spell.setConfig');
    fireEvent.click(screen.getByTestId('settings-spell-lang-de'));
    expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'false');
    expect(status()).toBe('saving');

    engine.addOutside('żółć');
    await vaultChanged();
    // The language stays as the user set it while its save is unanswered.
    expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'false');
    expect(status()).toBe('saving');

    await act(async () => {
      answerSave();
      await settle();
    });
    expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'false');
    expect(shownWords()).toEqual(['gęś', 'kot', 'żółć']);
    expect(engine.config).toEqual({
      ...SPELL,
      languages: ['en', 'pl'],
      dictionaryWords: ['gęś', 'kot', 'żółć'],
    });
    expect(status()).toBe('saved');
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('a refresh answered late does not take back a save made after it was asked', async () => {
    await mountEditor();
    const answerRefresh = engine.hold('spell.getConfig');
    await vaultChanged(); // the refresh reads ['gęś', 'kot'] and its answer is on its way

    const answerAdding = engine.hold('spell.addWord');
    addWord('zażółć');
    fireEvent.click(screen.getByTestId('settings-spell-lang-de'));
    await act(settle);
    expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'false');
    expect(engine.sent('spell.addWord')).toEqual([]); // the saves wait for the refresh's answer

    await act(async () => {
      answerRefresh();
      await settle();
    });
    // The refresh's answer still has German on: what the user set ahead of its save stays shown.
    expect(engine.sent('spell.addWord')).toEqual([{ word: 'zażółć' }]);
    expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'false');
    expect(status()).toBe('saving');

    await act(async () => {
      answerAdding();
      await settle();
    });

    expect(engine.config).toEqual({
      ...SPELL,
      languages: ['en', 'pl'],
      dictionaryWords: ['gęś', 'kot', 'zażółć'],
    });
    expect(shownWords()).toEqual(['gęś', 'kot', 'zażółć']);
    expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'false');
    expect(status()).toBe('saved');
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('answers a burst of reports with at most two reads', async () => {
    await mountEditor();
    const readsAtMount = engine.sent('spell.getConfig').length;
    const answerRefresh = engine.hold('spell.getConfig');

    engine.addOutside('żółć');
    await act(async () => {
      for (let i = 0; i < 20; i += 1) engine.vaultChanged();
      await settle();
    });
    engine.addOutside('gęślą'); // after the first read was worked out
    await act(async () => {
      answerRefresh();
      await settle();
    });

    // One read on its way, one waiting for the reports that came while it was.
    expect(engine.sent('spell.getConfig').length - readsAtMount).toBe(2);
    expect(shownWords()).toEqual(['gęś', 'kot', 'żółć', 'gęślą']);
  });

  it('"Try again" after a failed removal reads the dictionary again and keeps words added outside', async () => {
    const view = await mountEditor();
    engine.addOutside('żółć');
    engine.failNext('spell.setConfig');

    await removeWord('kot');
    expect(status()).toBe('error');
    expect(engine.config.dictionaryWords).toEqual(['gęś', 'kot', 'żółć']);
    expect(shownWords()).toEqual(['gęś', 'kot', 'żółć']); // what the engine has, nothing ahead
    expect(vi.getTimerCount()).toBe(0);

    engine.addOutside('gęślą'); // one more before the user tries again
    fireEvent.click(
      within(screen.getByTestId('settings-editor-status')).getByRole('button', {
        name: en.commonRetry,
      }),
    );
    expect(status()).toBe('saving');
    await act(settle);

    expect(engine.sent('spell.setConfig')).toEqual([
      { dictionaryWords: ['gęś', 'żółć'] },
      { dictionaryWords: ['gęś', 'żółć', 'gęślą'] },
    ]);
    expect(engine.config.dictionaryWords).toEqual(['gęś', 'żółć', 'gęślą']);
    expect(shownWords()).toEqual(['gęś', 'żółć', 'gęślą']);
    expect(status()).toBe('saved');
    expect(vi.getTimerCount()).toBe(1);

    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('a removal whose read of the dictionary fails is kept for "Try again"', async () => {
    await mountEditor();
    engine.addOutside('żółć');
    engine.failNext('spell.getConfig');

    await removeWord('kot');
    expect(status()).toBe('error');
    expect(engine.sent('spell.setConfig')).toEqual([]); // no list worked out from an old answer
    expect(shownWords()).toEqual(['gęś', 'kot']);

    fireEvent.click(
      within(screen.getByTestId('settings-editor-status')).getByRole('button', {
        name: en.commonRetry,
      }),
    );
    await act(settle);
    expect(engine.sent('spell.setConfig')).toEqual([{ dictionaryWords: ['gęś', 'żółć'] }]);
    expect(shownWords()).toEqual(['gęś', 'żółć']);
    expect(status()).toBe('saved');
    expect(consoleError).not.toHaveBeenCalled();
  });

  it.each(['answers', 'fails'] as const)(
    'leaves nothing behind when it unmounts while a refresh is on its way and the read %s',
    async (outcome) => {
      const view = await mountEditor();
      expect(engine.listeners.size).toBe(1);
      if (outcome === 'fails') engine.failNext('spell.getConfig');
      const answerRefresh = engine.hold('spell.getConfig');
      engine.addOutside('żółć');
      await vaultChanged();
      const reads = engine.sent('spell.getConfig').length;
      expect(reads).toBe(2); // the mount's and the refresh's

      view.unmount();
      expect(engine.listeners.size).toBe(0);
      engine.vaultChanged(); // nobody listens
      await act(async () => {
        answerRefresh();
        await settle();
      });

      expect(engine.sent('spell.getConfig')).toHaveLength(reads);
      expect(vi.getTimerCount()).toBe(0);
      vi.advanceTimersByTime(5000);
      expect(consoleError).not.toHaveBeenCalled();
    },
  );

  it('listens once in StrictMode, follows the notebook and stops listening on the unmount', async () => {
    const view = render(
      <StrictMode>
        <SettingsEditorSection />
      </StrictMode>,
    );
    await act(settle);
    expect(engine.listeners.size).toBe(1);
    expect(shownWords()).toEqual(['gęś', 'kot']);

    engine.addOutside('żółć');
    await vaultChanged();
    expect(shownWords()).toEqual(['gęś', 'kot', 'żółć']);

    await removeWord('gęś');
    expect(engine.sent('spell.setConfig')).toEqual([{ dictionaryWords: ['kot', 'żółć'] }]);
    expect(shownWords()).toEqual(['kot', 'żółć']);

    view.unmount();
    expect(engine.listeners.size).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('does not show the answer to a save of a client that was replaced meanwhile', async () => {
    await mountEditor();
    const old = engine;
    const answerOldSave = old.hold('spell.setConfig');
    fireEvent.click(screen.getByTestId('settings-spell-lang-de'));
    expect(old.sent('spell.setConfig')).toEqual([{ languages: ['en', 'pl'] }]);

    await act(async () => {
      useEngine(fakeEngine({ ...SPELL, dictionaryWords: ['źdźbło'] }));
      await settle();
    });
    expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'true');

    await act(async () => {
      answerOldSave();
      await settle();
    });
    // The old client's languages are not the new client's.
    expect(screen.getByTestId('settings-spell-lang-de')).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByTestId('settings-spell-lang-pl'));
    await act(settle);
    expect(engine.sent('spell.setConfig')).toEqual([{ languages: ['en', 'de'] }]);
    expect(shownWords()).toEqual(['źdźbło']);
    expect(consoleError).not.toHaveBeenCalled();
  });

  it('drops the answers of a client that was replaced and follows the new one', async () => {
    await mountEditor();
    const old = engine;
    const answerOldRefresh = old.hold('spell.getConfig');
    old.addOutside('żółć');
    await vaultChanged(); // the old client's refresh is on its way

    await act(async () => {
      useEngine(fakeEngine({ ...SPELL, languages: ['pl'], dictionaryWords: ['źdźbło'] }));
      await settle();
    });
    expect(old.listeners.size).toBe(0);
    expect(engine.listeners.size).toBe(1);
    // The new client's settings do not wait for the old client's unanswered request.
    expect(shownWords()).toEqual(['źdźbło']);

    await act(async () => {
      answerOldRefresh();
      await settle();
    });
    expect(shownWords()).toEqual(['źdźbło']);
    expect(screen.getByTestId('settings-spell-lang-en')).toHaveAttribute('aria-pressed', 'false');

    // The next changes are worked out from the new client's settings, not the old client's answer.
    fireEvent.click(screen.getByTestId('settings-spell-lang-en'));
    await act(settle);
    expect(engine.sent('spell.setConfig')).toEqual([{ languages: ['pl', 'en'] }]);
    engine.addOutside('gęślą');
    await vaultChanged();
    await removeWord('źdźbło');
    expect(engine.sent('spell.setConfig')).toEqual([
      { languages: ['pl', 'en'] },
      { dictionaryWords: ['gęślą'] },
    ]);
    expect(old.sent('spell.setConfig')).toEqual([]);
    expect(shownWords()).toEqual(['gęślą']);
    expect(consoleError).not.toHaveBeenCalled();
  });
});
