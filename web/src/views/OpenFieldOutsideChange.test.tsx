import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useEffect, useLayoutEffect } from 'react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type PageDetail,
  type RpcMethodName,
  type RpcTransport,
} from '@/rpc';
import { flushActiveEdits } from '@/shell/draftFlush';
import { useAppStore } from '@/store/appStore';

// Another program rewrites a note (or another page is opened) while the note's title or its Markdown
// source has the focus; the first key or the blur may come before the field shows the new text.

const PAGE = 'page-nocny2';
const OTHER = 'page-tauri';
const NOTE = '# Notatka\n\n- Pierwsza linia\n- Druga linia\n';
const OUTSIDE = `${NOTE}- Z telefonu: żółw\n`;

/** In the layout phase, among the passive effects, or right after the render that brings the page. */
type When = 'layout' | 'effect' | 'after';
let moment: { when: When; of: (page: PageDetail) => boolean; run: () => void } | null = null;

/** Runs `moment` once, right after the app's own effects of that phase. */
function Probe() {
  const page = useAppStore((s) => s.activePage);
  const at = (when: When) => {
    const now = moment;
    if (!now || now.when !== when || !page || !now.of(page)) return;
    moment = null;
    now.run();
  };
  useLayoutEffect(() => at('layout'), [page]);
  useEffect(() => {
    at('effect');
    void Promise.resolve().then(() => at('after'));
  }, [page]);
  return null;
}

async function start(pageId = PAGE) {
  const base = createMockTransport({ language: 'en' });
  await base.call('page.write', { pageId: PAGE, content: NOTE });
  const calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  const transport: RpcTransport = {
    ...base,
    call: (method, params) => {
      calls.push({ method, params });
      return base.call(method, params);
    },
  };
  const client = new BrulionClient(transport);
  render(
    <>
      <App client={client} />
      <Probe />
    </>,
  );
  await screen.findByTestId('journal-view');
  await open(pageId);
  const outsideEdit = async (content: string) => {
    await act(async () => {
      await base.call('page.write', { pageId: PAGE, content });
      await useAppStore.getState().refreshCoreData();
    });
  };
  const onDisk = async (id = PAGE) => (await base.call('page.read', { pageId: id })).content;
  const writes = () => calls.filter((c) => c.method === 'page.write').map((c) => c.params);
  const renames = () => calls.filter((c) => c.method === 'page.rename').map((c) => c.params);
  return { outsideEdit, onDisk, renames, writes };
}

async function open(pageId: string) {
  await act(async () => {
    await useAppStore.getState().openPage(pageId);
  });
  return screen.findByTestId('page-view');
}

const title = () => screen.getByLabelText('Page title') as HTMLInputElement;

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
});
afterEach(() => {
  moment = null;
  useAppStore.getState().dispose();
});

describe('the page title', () => {
  const leave: Array<[string, () => void]> = [
    ['blur', () => fireEvent.blur(title())],
    ['Enter', () => fireEvent.keyDown(title(), { key: 'Enter' })],
  ];
  const whens = ['layout', 'effect', 'after'] as const;

  it.each(leave.flatMap(([name, run]) => whens.map((when) => [name, when, run] as const)))(
    'renames no page when another one is opened over it and nothing was typed (%s, %s)',
    async (_name, when, run) => {
      const { renames } = await start();
      act(() => title().focus());
      let shown = '';
      moment = {
        when,
        of: (page) => page.id === OTHER,
        run: () => {
          shown = title().value;
          run();
        },
      };
      await open(OTHER);
      expect(moment).toBeNull();
      expect(shown).toBe(useAppStore.getState().activePage!.title);
      expect(renames()).toEqual([]);
    },
  );

  it.each(leave.flatMap(([name, run]) => whens.map((when) => [name, when, run] as const)))(
    'does not put an old title back over a new one (%s, %s)',
    async (_name, when, run) => {
      const { renames } = await start();
      act(() => title().focus());
      moment = { when, of: (page) => page.title === 'Żółw z telefonu', run };
      await act(async () => {
        useAppStore.setState((s) => ({
          activePage: { ...s.activePage!, title: 'Żółw z telefonu' },
        }));
      });
      expect(moment).toBeNull();
      expect(renames()).toEqual([]);
      expect(title()).toHaveValue('Żółw z telefonu');
    },
  );

  it.each(whens)('never shows the title typed for the page left (%s)', async (when) => {
    await start();
    act(() => title().focus());
    fireEvent.change(title(), { target: { value: 'Zażółć gęślą jaźń' } });
    let shown = '';
    moment = { when, of: (page) => page.id === OTHER, run: () => (shown = title().value) };
    await open(OTHER);
    expect(shown).toBe(useAppStore.getState().activePage!.title);
  });

  it('renames the page it was typed for when another one is opened over it', async () => {
    const { renames } = await start();
    const other = (await useAppStore.getState().client!.call('page.read', { pageId: OTHER })).title;
    act(() => title().focus());
    fireEvent.change(title(), { target: { value: 'Zażółć gęślą jaźń' } });
    await open(OTHER);
    await waitFor(() =>
      expect(renames()).toEqual([{ pageId: PAGE, title: 'Zażółć gęślą jaźń' }]),
    );
    expect(title()).toHaveValue(other);
  });

  it('is one rename for Enter and the blur after it, and shows the new title meanwhile', async () => {
    const { renames } = await start();
    act(() => title().focus());
    fireEvent.change(title(), { target: { value: 'Źdźbło' } });
    fireEvent.keyDown(title(), { key: 'Enter' });
    expect(title()).toHaveValue('Źdźbło');
    fireEvent.blur(title());
    await waitFor(() => expect(useAppStore.getState().activePage!.title).toBe('Źdźbło'));
    expect(renames()).toEqual([{ pageId: PAGE, title: 'Źdźbło' }]);
  });
});

describe('the Source editor', () => {
  const source = () => screen.getByTestId('source-editor') as HTMLTextAreaElement;
  const openSource = async () => {
    fireEvent.click(within(screen.getByTestId('page-view')).getByRole('tab', { name: 'Source' }));
    await screen.findByTestId('source-editor');
  };
  /** One more letter in the first line, as a key typed into the field as it is shown now. */
  const typeKey = () =>
    fireEvent.change(source(), {
      target: { value: source().value.replace('Pierwsza linia', 'Pierwsza linia!') },
    });

  it.each(['layout', 'effect', 'after'] as const)(
    'keeps an outside change when a key comes in its first moment (%s)',
    async (when) => {
      const { outsideEdit, onDisk } = await start();
      await openSource();
      moment = { when, of: (page) => page.content === OUTSIDE, run: typeKey };
      await outsideEdit(OUTSIDE);
      expect(moment).toBeNull();
      const both = OUTSIDE.replace('Pierwsza linia', 'Pierwsza linia!');
      await waitFor(async () => expect(await onDisk()).toBe(both), { timeout: 3000 });
      await waitFor(() => expect(source()).toHaveValue(both));
    },
  );

  it.each(['layout', 'effect', 'after'] as const)(
    'writes nothing when its save is asked for in that moment and nothing was typed (%s)',
    async (when) => {
      const { outsideEdit, onDisk, renames, writes } = await start();
      await openSource();
      act(() => title().focus());
      fireEvent.change(title(), { target: { value: 'Źdźbło' } });
      moment = {
        when,
        of: (page) => page.content === OUTSIDE,
        run: () => {
          void flushActiveEdits();
          // A rename saves the text of the Source editor first.
          fireEvent.blur(title());
        },
      };
      await outsideEdit(OUTSIDE);
      expect(moment).toBeNull();
      await waitFor(() => expect(renames()).toHaveLength(1));
      expect(writes()).toEqual([]);
      expect(await onDisk()).toBe(OUTSIDE);
      await waitFor(() => expect(source()).toHaveValue(OUTSIDE));
    },
  );

  it('never puts the text of the page left into the one opened', async () => {
    const { onDisk } = await start();
    await openSource();
    await act(async () => {
      await useAppStore.getState().updateSettings({ editorSourceMode: true });
    });
    moment = {
      when: 'after',
      of: (page) => page.id === OTHER,
      run: () => {
        expect(source().value).toBe(useAppStore.getState().activePage!.content);
        fireEvent.change(source(), { target: { value: `Żółw\n${source().value}` } });
      },
    };
    await open(OTHER);
    expect(moment).toBeNull();
    await waitFor(async () => expect(await onDisk(OTHER)).toContain('Żółw'), { timeout: 3000 });
    expect(await onDisk(OTHER)).not.toContain('Pierwsza linia');
    expect(await onDisk()).toBe(NOTE);
  });

  it('saves a title being typed with the text, once', async () => {
    const { onDisk, renames } = await start();
    await openSource();
    typeKey();
    act(() => title().focus());
    fireEvent.change(title(), { target: { value: 'Źdźbło' } });
    // Ctrl+S and the like: no blur of the title comes first.
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(title()).toHaveValue('Źdźbło');
    await waitFor(() => expect(useAppStore.getState().activePage!.title).toBe('Źdźbło'));
    expect(await onDisk()).toBe(NOTE.replace('Pierwsza linia', 'Pierwsza linia!'));
    fireEvent.blur(title());
    expect(title()).toHaveValue('Źdźbło');
    expect(renames()).toEqual([]);
  });

  it('saves what was typed into the page left', async () => {
    const { onDisk } = await start();
    await openSource();
    typeKey();
    await open(OTHER);
    await waitFor(async () =>
      expect(await onDisk()).toBe(NOTE.replace('Pierwsza linia', 'Pierwsza linia!')),
    );
  });
});

describe('the front matter of an encrypted note', () => {
  const PASSWORD = 'Źdźbło trawy';
  const state = useAppStore.getState;
  const plain = (yaml: string) => `---\n${yaml}\n---\n- blok\n`;
  const editor = () => screen.getByTestId('properties-frontmatter-editor');
  const openYaml = (root: () => HTMLElement) => async () =>
    fireEvent.click(within(root()).getByTestId('properties-view-tab-frontmatter'));
  /** Whether `text` is anywhere on the page: written, or in a field. */
  const isOnPage = (text: string) =>
    document.body.textContent!.includes(text) ||
    [...document.querySelectorAll('input, textarea')].some((el) =>
      (el as HTMLInputElement).value.includes(text),
    );

  /** `PAGE`, encrypted and unlocked, with its properties open as YAML. */
  async function startEncrypted(place: 'page' | 'dialog') {
    const app = await start();
    await app.outsideEdit(plain('pin: 1111'));
    let id = '';
    await act(async () => {
      id = (await state().encryptNote(PAGE, PASSWORD)).pageId;
    });
    await open(id);
    if (!screen.queryByTestId('page-properties')) {
      fireEvent.click(screen.getByTestId('page-properties-toggle'));
    }
    if (place === 'dialog') {
      fireEvent.click(screen.getByRole('button', { name: 'All properties' }));
      await screen.findByTestId('properties-modal');
      await openYaml(() => screen.getByTestId('properties-modal'))();
    } else {
      await openYaml(() => screen.getByTestId('page-properties'))();
    }
    return { ...app, id };
  }
  const unlockNote = (id: string) =>
    act(async () => {
      expect((await state().unlockEncryptedNote(id, PASSWORD)).ok).toBe(true);
    });

  it.each(['page', 'dialog'] as const)(
    'is saved before a lock and gone from the screen after it (%s)',
    async (place) => {
      const { id } = await startEncrypted(place);

      fireEvent.change(editor(), { target: { value: 'pin: 2222' } });
      await act(async () => state().lockEncryptedNote(id));
      expect(isOnPage('2222')).toBe(false);
      expect(screen.queryByTestId('properties-frontmatter-editor')).toBeNull();
      await unlockNote(id);
      expect(state().activePage!.content).toBe(plain('pin: 2222'));
      await waitFor(() => expect(editor()).toHaveValue('pin: 2222'));

      fireEvent.change(editor(), { target: { value: 'pin: 3333' } });
      await act(async () => state().lockVault());
      expect(isOnPage('3333')).toBe(false);
      await act(async () => {
        // (The mock shell's own PIN.)
        expect((await state().unlockVault('brulion')).unlocked).toBe(true);
      });
      expect(isOnPage('3333')).toBe(false);
      await unlockNote(id);
      expect(state().activePage!.content).toBe(plain('pin: 3333'));
      await waitFor(() => expect(editor()).toHaveValue('pin: 3333'));
    },
  );

  it.each(['page', 'dialog'] as const)(
    'is in no message when it could not be saved before the lock (%s)',
    async (place) => {
      const { id } = await startEncrypted(place);
      fireEvent.change(editor(), { target: { value: 'pin: 2222' } });
      // The key is gone already, as when its time has run out.
      await state().client!.call('encryption.lockNote', { pageId: id });
      await act(async () => state().lockEncryptedNote(id));
      expect(isOnPage('2222')).toBe(false);
      expect(JSON.stringify(state().toasts)).not.toContain('2222');
      expect(state().toasts.map((toast) => toast.message)).toContainEqual(
        expect.stringMatching(/^Your text in “.+” on the page “.+” was not saved\./),
      );
    },
  );
});

describe('the YAML editor of the page and of the dialog', () => {
  const state = useAppStore.getState;
  const plain = (yaml: string) => `---\n${yaml}\n---\n- blok\n`;
  const editor = () => screen.getByTestId('properties-frontmatter-editor');

  async function openYaml(place: 'page' | 'dialog') {
    const app = await start();
    await app.outsideEdit(plain('stan: otwarte'));
    if (!screen.queryByTestId('page-properties')) {
      fireEvent.click(screen.getByTestId('page-properties-toggle'));
    }
    let root = screen.getByTestId('page-properties');
    if (place === 'dialog') {
      fireEvent.click(within(root).getByRole('button', { name: 'All properties' }));
      root = await screen.findByTestId('properties-modal');
    }
    fireEvent.click(within(root).getByTestId('properties-view-tab-frontmatter'));
    expect(editor()).toHaveValue('stan: otwarte');
    return app;
  }

  it.each(['page', 'dialog'] as const)(
    'drops what is typed at Escape, and only then lets go of it (%s)',
    async (place) => {
      const { onDisk } = await openYaml(place);
      act(() => editor().focus());
      fireEvent.change(editor(), { target: { value: 'stan: ' } });
      // A composition has an Escape of its own.
      fireEvent.keyDown(editor(), { key: 'Escape', isComposing: true, keyCode: 229 });
      expect(editor()).toHaveValue('stan: ');
      // (The page listens on the window: an open find bar would close with it.)
      const reached = vi.fn();
      window.addEventListener('keydown', reached);
      const taken = fireEvent.keyDown(editor(), { key: 'Escape' });
      window.removeEventListener('keydown', reached);
      expect(taken).toBe(false);
      expect(reached).not.toHaveBeenCalled();
      expect(editor()).toHaveValue('stan: otwarte');
      expect(editor()).toHaveFocus();

      const passed = fireEvent.keyDown(editor(), { key: 'Escape' });
      if (place === 'dialog') {
        await waitFor(() => expect(screen.queryByTestId('properties-modal')).toBeNull());
      } else {
        expect(passed).toBe(true);
      }
      expect(await onDisk()).toBe(plain('stan: otwarte'));
    },
  );

  it.each(['page', 'dialog'] as const)(
    'saves once when its editor is closed before the answer (%s)',
    async (place) => {
      const { onDisk } = await openYaml(place);
      const { client } = state();
      const call = client!.call.bind(client);
      const sent: unknown[] = [];
      let release = () => {};
      client!.call = (async (method: RpcMethodName, params: never) => {
        if (method !== 'page.write') return call(method, params);
        sent.push(params);
        const answer = await call(method, params);
        await new Promise<void>((resolve) => (release = resolve));
        return answer;
      }) as never;
      fireEvent.change(editor(), { target: { value: 'stan: świeże' } });
      fireEvent.keyDown(editor(), { key: 'Enter', ctrlKey: true });
      await waitFor(() => expect(sent).toHaveLength(1));
      fireEvent.click(
        within(
          screen.getByTestId(place === 'dialog' ? 'properties-modal' : 'page-properties'),
        ).getByTestId('properties-view-tab-properties'),
      );
      expect(screen.queryByTestId('properties-frontmatter-editor')).toBeNull();
      await act(async () => release());
      expect(sent).toHaveLength(1);
      expect(state().toasts).toEqual([]);
      expect(await onDisk()).toBe(plain('stan: świeże'));
    },
  );

  it('neither writes nor says anything when the note has the text already', async () => {
    const { outsideEdit, onDisk, writes } = await openYaml('dialog');
    fireEvent.change(editor(), { target: { value: 'stan: świeże' } });
    const outside = `${plain('stan: świeże')}- z telefonu: żółw\n`;
    await outsideEdit(outside);
    await act(async () => fireEvent.click(screen.getByTestId('properties-frontmatter-apply')));
    // The one that was refused.
    expect(writes()).toHaveLength(1);
    expect(state().toasts).toEqual([]);
    expect(await onDisk()).toBe(outside);
  });
});

describe('a property renamed while another program changes it', () => {
  it('says that the page has both names', async () => {
    const { outsideEdit } = await start();
    await outsideEdit('---\nstan: otwarte\n---\n- blok\n');
    const { client } = useAppStore.getState();
    const call = client!.call.bind(client);
    client!.call = (async (method: RpcMethodName, params: never) => {
      if (method === 'page.deleteProperty') throw new Error('changed');
      return call(method, params);
    }) as never;
    if (!screen.queryByTestId('page-properties')) {
      fireEvent.click(screen.getByTestId('page-properties-toggle'));
    }
    await act(async () => useAppStore.getState().setPageProperty(PAGE, 'stan', 'otwarte'));
    fireEvent.doubleClick(await screen.findByTestId('typed-prop-key-stan'));
    const field = screen.getByLabelText('Rename stan');
    fireEvent.change(field, { target: { value: 'kolor' } });
    await act(async () => fireEvent.blur(field));
    expect(useAppStore.getState().toasts.map((toast) => toast.message)).toEqual([
      'The page has both now: “stan” as it is in the file, and beside it the new name with the value from before.',
    ]);
    expect(useAppStore.getState().activePage!.properties.map((prop) => prop.key)).toEqual(
      expect.arrayContaining(['stan', 'kolor']),
    );
  });
});

describe('a journal day in Source mode', () => {
  it.each([
    ['a key comes', true],
    ['its save is asked for', false],
  ])('keeps an outside change when %s before the field shows it', async (_name, typed) => {
    const DAY = 'journal-2026-12-04';
    const base = createMockTransport({ language: 'en' });
    let hold = false;
    let release: (() => void) | null = null;
    const writes: unknown[] = [];
    const transport: RpcTransport = {
      ...base,
      call: async (method, params) => {
        if (method === 'page.write') writes.push(params);
        const answer = await base.call(method, params);
        if (hold && method === 'page.read') {
          await new Promise<void>((resolve) => {
            release = resolve;
          });
        }
        return answer;
      },
    };
    render(<App client={new BrulionClient(transport)} />);
    await screen.findByTestId('journal-view');
    await act(async () => {
      await useAppStore.getState().updateSettings({ editorSourceMode: true });
    });
    const field = (await screen.findByTestId(`journal-day-source-${DAY}`)) as HTMLTextAreaElement;
    await waitFor(() => expect(field).not.toBeDisabled());
    const before = field.value;
    const outside = `${before.trimEnd()}\n- Z telefonu: żółw\n`;

    await base.call('page.write', { pageId: DAY, content: outside });
    hold = true;
    act(() => {
      useAppStore.setState((s) => ({
        journalDays: s.journalDays.map((day) =>
          day.pageId === DAY
            ? { ...day, blocks: [...day.blocks, { id: 'z-telefonu', text: 'Z telefonu', indent: 0 }] }
            : day,
        ),
      }));
    });
    await waitFor(() => expect(release).not.toBeNull());
    hold = false;
    await act(async () => {
      release!();
      // The answer is taken in; the render that shows it waits for the end of this `act`.
      for (let i = 0; i < 10; i += 1) await Promise.resolve();
      expect(field.value).toBe(before);
      if (typed) {
        fireEvent.change(field, { target: { value: `Najpierw.\n${before}` } });
      } else {
        void flushActiveEdits();
        fireEvent.blur(field);
      }
    });
    if (!typed) {
      await waitFor(() => expect(field).toHaveValue(outside));
      expect(writes).toEqual([]);
      expect((await base.call('page.read', { pageId: DAY })).content).toBe(outside);
      return;
    }
    fireEvent.blur(field);
    await waitFor(async () => {
      const saved = (await base.call('page.read', { pageId: DAY })).content;
      expect(saved).toContain('Najpierw.');
      expect(saved).toContain('Z telefonu: żółw');
    });
  });
});
