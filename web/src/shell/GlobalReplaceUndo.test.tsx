import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type UiLanguage,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from './draftFlush';
import { applyReplaceInNotebook, namedPages, undoReplaceInNotebook } from './replaceActions';

/**
 * A replace in the whole notebook asks first, with the counts, and can be taken back from the
 * toast; pages left alone are named (docs/UI.md "Replace in the whole notebook").
 */

type Preview = RpcResult<'replace.preview'>;

/** `counts` matches on one page each. */
function previewOf(counts: number[]): Preview {
  return {
    totalMatches: counts.reduce((sum, n) => sum + n, 0),
    files: counts.map((count, i) => ({
      pageId: `Strona ${i + 1}.md`,
      pageTitle: `Strona ${i + 1}`,
      count,
      hash: `h${i + 1}`,
      samples: [{ line: 1, before: 'kot', after: 'pies' }],
    })),
  };
}

interface Calls {
  method: RpcMethodName;
  params: unknown;
}

function setup(
  language: UiLanguage,
  answers: {
    preview: () => Preview;
    apply?: () => RpcResult<'replace.apply'> | Promise<RpcResult<'replace.apply'>>;
    undo?: () => RpcResult<'replace.undo'> | Promise<RpcResult<'replace.undo'>>;
  },
) {
  const base = createMockTransport({ language });
  const calls: Calls[] = [];
  const transport: RpcTransport = {
    ...base,
    call: (async (method: RpcMethodName, params: never) => {
      if (method === 'replace.preview') {
        calls.push({ method, params });
        return answers.preview();
      }
      if (method === 'replace.apply' && answers.apply) {
        calls.push({ method, params });
        return answers.apply();
      }
      if (method === 'replace.undo' && answers.undo) {
        calls.push({ method, params });
        return answers.undo();
      }
      return base.call(method, params);
    }) as RpcTransport['call'],
  };
  return { client: new BrulionClient(transport), calls };
}

const WORDS = {
  en: { find: 'Find across notebook…', with: 'Replace with…', cancel: 'Cancel', undo: 'Undo' },
  pl: { find: 'Znajdź w całym brulionie…', with: 'Zamień na…', cancel: 'Anuluj', undo: 'Cofnij' },
  de: {
    find: 'Im gesamten Notizbuch suchen…',
    with: 'Ersetzen durch…',
    cancel: 'Abbrechen',
    undo: 'Rückgängig',
  },
} as const;

async function openWith(language: UiLanguage, client: BrulionClient, replacement = 'pies') {
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  act(() => useAppStore.getState().setGlobalReplaceOpen(true));
  const modal = await screen.findByTestId('global-replace-modal');
  fireEvent.change(within(modal).getByLabelText(WORDS[language].find), {
    target: { value: 'kot' },
  });
  fireEvent.change(within(modal).getByLabelText(WORDS[language].with), {
    target: { value: replacement },
  });
  await within(modal).findByTestId('replace-summary-bar');
  await waitFor(() => expect(within(modal).getByTestId('replace-apply-btn')).toBeEnabled());
  return modal;
}

async function ask(modal: HTMLElement) {
  fireEvent.click(within(modal).getByTestId('replace-apply-btn'));
  return screen.findByRole('alertdialog');
}

const DONE: RpcResult<'replace.apply'> = {
  replacedCount: 5,
  modifiedPages: 2,
  changed: [],
  failed: [],
  undoToken: 'replace-7',
};

afterEach(() => {
  act(() => useAppStore.setState({ toasts: [], globalReplaceOpen: false }));
  vi.restoreAllMocks();
});

describe('the question before a replace in the whole notebook', () => {
  it.each([
    ['en', [1], 'This replaces 1 occurrence on 1 page.', '“kot” becomes “pies”.'],
    ['en', [3, 2], 'This replaces 5 occurrences on 2 pages.', '“kot” becomes “pies”.'],
    ['pl', [1], 'Zamiana obejmie 1 wystąpienie na 1 stronie.', '„kot” zmieni się w „pies”.'],
    ['pl', [1, 1], 'Zamiana obejmie 2 wystąpienia na 2 stronach.', '„kot” zmieni się w „pies”.'],
    ['pl', [3, 2], 'Zamiana obejmie 5 wystąpień na 2 stronach.', '„kot” zmieni się w „pies”.'],
    ['de', [1], 'Das ersetzt 1 Treffer auf 1 Seite.', '„kot“ wird zu „pies“.'],
    ['de', [3, 2], 'Das ersetzt 5 Treffer auf 2 Seiten.', '„kot“ wird zu „pies“.'],
  ] as const)('says how much changes (%s, %j)', async (language, counts, said, texts) => {
    const { client, calls } = setup(language, { preview: () => previewOf([...counts]) });
    const question = await ask(await openWith(language, client));
    expect(within(question).getByTestId('replace-confirm-counts')).toHaveTextContent(said);
    expect(question).toHaveTextContent(texts);
    expect(calls.some((c) => c.method === 'replace.apply')).toBe(false);
  });

  it('writes nothing when it is cancelled, by the button or with Escape', async () => {
    const apply = vi.fn(() => DONE);
    const { client } = setup('pl', { preview: () => previewOf([3, 2]), apply });
    const modal = await openWith('pl', client);

    let question = await ask(modal);
    const cancel = within(question).getByTestId('replace-confirm-cancel');
    expect(cancel).toHaveTextContent('Anuluj');
    expect(cancel).toHaveFocus();
    fireEvent.click(cancel);
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());

    question = await ask(modal);
    expect(question).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    expect(screen.getByTestId('global-replace-modal')).toBeInTheDocument();
    expect(apply).not.toHaveBeenCalled();
  });

  it('says that the text is removed when nothing replaces it', async () => {
    const { client } = setup('pl', { preview: () => previewOf([1]) });
    const question = await ask(await openWith('pl', client, ''));
    expect(question).toHaveTextContent('„kot” zostanie usunięte.');
  });

  it('shows a replacement with `$` as it was typed', async () => {
    const { client } = setup('pl', { preview: () => previewOf([1]) });
    const question = await ask(await openWith('pl', client, '$& i $$'));
    expect(question).toHaveTextContent('„kot” zmieni się w „$& i $$”.');
  });

  it('applies the ticked pages as they were previewed and leaves the ticks', async () => {
    const { client, calls } = setup('pl', {
      preview: () => previewOf([3, 2, 4]),
      apply: () => DONE,
    });
    const modal = await openWith('pl', client);
    const second = within(within(modal).getByTestId('replace-file-Strona 2.md')).getByRole(
      'checkbox',
    );
    fireEvent.click(second);
    const question = await ask(modal);
    expect(question).toHaveTextContent('Zamiana obejmie 7 wystąpień na 2 stronach.');
    fireEvent.click(within(question).getByTestId('replace-confirm-btn'));

    await screen.findByText('Zamieniono 5 wystąpień na 2 stronach');
    const applied = calls.find((c) => c.method === 'replace.apply')!
      .params as RpcParams<'replace.apply'>;
    expect(applied.pageIds).toEqual(['Strona 1.md', 'Strona 3.md']);
    expect(applied.expectedHashes).toEqual({ 'Strona 1.md': 'h1', 'Strona 3.md': 'h3' });
    await waitFor(() => {
      const again = within(screen.getByTestId('replace-file-Strona 2.md')).getByRole('checkbox');
      expect(again).not.toBeChecked();
    });
  });

  it('cannot be asked while the matches of a newer text are not known', async () => {
    let answer: ((value: Preview) => void) | null = null;
    let hold = false;
    const { client } = setup('pl', {
      preview: () =>
        hold
          ? (new Promise<Preview>((resolve) => {
              answer = resolve;
            }) as unknown as Preview)
          : previewOf([3]),
    });
    const modal = await openWith('pl', client);
    hold = true;
    fireEvent.change(within(modal).getByLabelText(WORDS.pl.find), { target: { value: 'pies' } });
    expect(within(modal).getByTestId('replace-apply-btn')).toBeDisabled();
    await waitFor(() => expect(answer).not.toBeNull());
    await act(async () => answer!(previewOf([1])));
    expect(within(modal).getByTestId('replace-apply-btn')).toBeEnabled();
  });
});

describe('the toast of a replace and its Undo', () => {
  async function apply(modal: HTMLElement) {
    fireEvent.click(within(await ask(modal)).getByTestId('replace-confirm-btn'));
  }

  it.each(['en', 'pl', 'de'] as const)('takes the replace back (%s)', async (language) => {
    const undo = vi.fn(() => ({ restoredPages: 2, changed: [], failed: [] }));
    const { client, calls } = setup(language, {
      preview: () => previewOf([3, 2]),
      apply: () => DONE,
      undo,
    });
    await apply(await openWith(language, client));
    // It works after the window was closed, once: the toast goes with the press.
    const button = await screen.findByRole('button', { name: WORDS[language].undo });
    act(() => useAppStore.getState().setGlobalReplaceOpen(false));
    fireEvent.click(button);
    const said = { en: 'Undone on 2 pages', pl: 'Cofnięto na 2 stronach', de: 'Auf 2 Seiten rückgängig gemacht' };
    await screen.findByText(said[language]);
    expect(calls.find((c) => c.method === 'replace.undo')?.params).toEqual({ token: 'replace-7' });
    expect(screen.queryByRole('button', { name: WORDS[language].undo })).toBeNull();
    expect(undo).toHaveBeenCalledTimes(1);
  });

  it('leaves one Undo on screen, the one that still works', async () => {
    let done = 0;
    const { client, calls } = setup('pl', {
      preview: () => previewOf([3, 2]),
      apply: () => {
        done += 1;
        return { ...DONE, replacedCount: 4 + done, undoToken: `replace-${done}` };
      },
      undo: () => ({ restoredPages: 2, changed: [], failed: [] }),
    });
    const modal = await openWith('pl', client);
    await apply(modal);
    await screen.findByText('Zamieniono 5 wystąpień na 2 stronach');
    await waitFor(() => expect(within(modal).getByTestId('replace-apply-btn')).toBeEnabled());
    await apply(modal);
    await screen.findByText('Zamieniono 6 wystąpień na 2 stronach');
    expect(screen.queryByText('Zamieniono 5 wystąpień na 2 stronach')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Cofnij' }));
    await screen.findByText('Cofnięto na 2 stronach');
    expect(calls.find((c) => c.method === 'replace.undo')?.params).toEqual({ token: 'replace-2' });
  });

  it('shows the matches again in the open window after the undo', async () => {
    let left = previewOf([3, 2]);
    const { client } = setup('pl', {
      preview: () => left,
      apply: () => {
        left = previewOf([]);
        return DONE;
      },
      undo: () => {
        left = previewOf([3, 2]);
        return { restoredPages: 2, changed: [], failed: [] };
      },
    });
    const modal = await openWith('pl', client);
    await apply(modal);
    await within(modal).findByText('Brak dopasowań dla „kot”');
    fireEvent.click(await screen.findByRole('button', { name: 'Cofnij' }));
    expect(await within(modal).findByTestId('replace-summary-bar')).toHaveTextContent(
      '5 trafień na 2 stronach',
    );
  });

  it('names the pages the replace left alone, and why', async () => {
    const { client } = setup('pl', {
      preview: () => previewOf([1, 1, 1]),
      apply: () => ({
        ...DONE,
        changed: [{ pageId: 'Żółw.md', pageTitle: 'Żółw' }],
        failed: [{ pageId: 'a/Plan.md', pageTitle: 'Plan' }],
      }),
    });
    await apply(await openWith('pl', client));
    await screen.findByText('Pominięto, zmienione od czasu podglądu: Żółw');
    expect(screen.getByText('Nie udało się zmienić: Plan')).toBeInTheDocument();
    expect(screen.getByText('Zamieniono 5 wystąpień na 2 stronach')).toBeInTheDocument();
  });

  it('has no Undo when nothing was written', async () => {
    const { client } = setup('pl', {
      preview: () => previewOf([1]),
      apply: () => ({
        replacedCount: 0,
        modifiedPages: 0,
        changed: [{ pageId: 'Żółw.md', pageTitle: 'Żółw' }],
        failed: [],
        undoToken: null,
      }),
    });
    await apply(await openWith('pl', client));
    await screen.findByText('Pominięto, zmienione od czasu podglądu: Żółw');
    expect(screen.queryByRole('button', { name: 'Cofnij' })).toBeNull();
    expect(screen.queryByText(/Zamieniono/)).toBeNull();
  });

  it('says which pages an undo left and which failed, and tries those again', async () => {
    const answers: RpcResult<'replace.undo'>[] = [
      {
        restoredPages: 1,
        changed: [{ pageId: 'Żółw.md', pageTitle: 'Żółw' }],
        failed: [{ pageId: 'Plan.md', pageTitle: 'Plan' }],
      },
      { restoredPages: 1, changed: [], failed: [] },
    ];
    const undo = vi.fn(() => answers.shift()!);
    const { client } = setup('pl', { preview: () => previewOf([1, 1]), apply: () => DONE, undo });
    await apply(await openWith('pl', client));
    fireEvent.click(await screen.findByRole('button', { name: 'Cofnij' }));
    await screen.findByText('Nie cofnięto, zmienione po zamianie: Żółw');
    expect(screen.getByText('Cofnięto na 1 stronie')).toBeInTheDocument();
    const failed = screen.getByText('Nie udało się zmienić: Plan').closest('.b-toast')!;
    fireEvent.click(within(failed as HTMLElement).getByRole('button', { name: 'Spróbuj ponownie' }));
    await waitFor(() => expect(undo).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.queryByText('Nie udało się zmienić: Plan')).toBeNull());
  });

  it('says so when the replace can no longer be undone', async () => {
    const { client } = setup('pl', {
      preview: () => previewOf([1]),
      apply: () => DONE,
      undo: () => {
        throw new RpcCallError('This replace can no longer be undone', 'not_found');
      },
    });
    await apply(await openWith('pl', client));
    fireEvent.click(await screen.findByRole('button', { name: 'Cofnij' }));
    await screen.findByText('Tej zamiany nie można już cofnąć');
  });
});

describe('another notebook, the lock, two presses at once', () => {
  const OTHER = '~/Notatki prywatne';
  const openOther = () =>
    act(async () => {
      await useAppStore.getState().openVault(OTHER);
    });

  it('sends one replace however often yes is pressed before the window is drawn again', async () => {
    const apply = vi.fn(() => DONE);
    const { client } = setup('pl', { preview: () => previewOf([3, 2]), apply });
    const question = await ask(await openWith('pl', client));
    const yes = within(question).getByTestId('replace-confirm-btn');
    await act(async () => {
      yes.click();
      yes.click();
    });
    await screen.findByText('Zamieniono 5 wystąpień na 2 stronach');
    expect(apply).toHaveBeenCalledTimes(1);
  });

  it('closes the window and its question when another notebook opens', async () => {
    const apply = vi.fn(() => DONE);
    const { client } = setup('pl', { preview: () => previewOf([3, 2]), apply });
    await ask(await openWith('pl', client));
    await openOther();
    expect(useAppStore.getState().vaultPath).toBe(OTHER);
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(screen.queryByTestId('global-replace-modal')).toBeNull();
    expect(apply).not.toHaveBeenCalled();
  });

  it('sends nothing to the notebook that was opened while the typed text was being saved', async () => {
    const calls: RpcMethodName[] = [];
    const base = createMockTransport();
    const client = new BrulionClient({
      ...base,
      call: ((method: RpcMethodName, params: never) => {
        if (method.startsWith('replace.')) calls.push(method);
        return base.call(method, params);
      }) as RpcTransport['call'],
    });
    await useAppStore.getState().bootstrap(client);
    const store = useAppStore.getState();
    const what = { find: 'Tauri', replace: 'X' };
    const attempts = [
      () => store.previewReplace(what),
      () => store.applyReplace(what),
      () => store.undoReplace('replace-7'),
    ];
    for (const [i, attempt] of attempts.entries()) {
      let saved = () => {};
      const editor = (event: Event) =>
        (event as CustomEvent<FlushActiveEditDetail>).detail.promises.push(
          new Promise<void>((resolve) => {
            saved = resolve;
          }),
        );
      window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, editor);
      const answer = attempt();
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, editor);
      await useAppStore.getState().openVault(`~/Inny ${i}`);
      saved();
      expect(await answer).toEqual(i === 0 ? { totalMatches: 0, files: [] } : null);
    }
    expect(calls).toEqual([]);
  });

  it('tells nothing in the next notebook of what was still under way in the last one', async () => {
    let finish = () => {};
    const later = <T,>(answer: T) =>
      new Promise<T>((resolve) => {
        finish = () => resolve(answer);
      });
    const { client, calls } = setup('pl', {
      preview: () => previewOf([3, 2]),
      apply: () => later(DONE),
      undo: () => later({ restoredPages: 2, changed: [], failed: [] }),
    });
    await useAppStore.getState().bootstrap(client);
    const what = { find: 'kot', replace: 'pies' };
    const attempts = [
      () => applyReplaceInNotebook(what),
      () => undoReplaceInNotebook('replace-7'),
    ];
    for (const [i, attempt] of attempts.entries()) {
      const told = attempt();
      await waitFor(() => expect(calls).toHaveLength(i + 1));
      await useAppStore.getState().openVault(`~/Inny ${i}`);
      finish();
      await told;
      expect(useAppStore.getState().toasts).toEqual([]);
    }
  });

  it('tells nothing in a notebook opened while the pages were read again, or before an undo failed', async () => {
    let leave = () => {};
    const { client } = setup('pl', {
      preview: () => previewOf([3, 2]),
      apply: () => DONE,
      undo: () => {
        leave();
        return Promise.reject(new Error('disk full'));
      },
    });
    await useAppStore.getState().bootstrap(client);
    const { vaultPath, refreshCoreData } = useAppStore.getState();
    const openOtherNow = () => useAppStore.setState({ vaultPath: '~/Inny' });

    useAppStore.setState({ refreshCoreData: async () => openOtherNow() });
    await applyReplaceInNotebook({ find: 'kot', replace: 'pies' });
    useAppStore.setState({ vaultPath, refreshCoreData });
    expect(useAppStore.getState().toasts).toEqual([]);

    leave = openOtherNow;
    await undoReplaceInNotebook('replace-7');
    expect(useAppStore.getState().toasts).toEqual([]);
  });

  it('offers no Undo in the next notebook, nor behind the app lock', async () => {
    for (const leave of [
      openOther,
      () =>
        act(async () => {
          await useAppStore.getState().lockVault();
        }),
    ]) {
      const { client } = setup('pl', { preview: () => previewOf([3, 2]), apply: () => DONE });
      const modal = await openWith('pl', client);
      fireEvent.click(within(await ask(modal)).getByTestId('replace-confirm-btn'));
      await screen.findByText('Zamieniono 5 wystąpień na 2 stronach');
      await leave();
      await waitFor(() =>
        expect(screen.queryByText('Zamieniono 5 wystąpień na 2 stronach')).toBeNull(),
      );
      cleanup();
      act(() => useAppStore.getState().dispose());
    }
  });

  it.each([
    ['en', 'Replaced 5 occurrences across 2 pages. That is too much text for one “Undo”; the version history of each page has its old text.'],
    ['pl', 'Zamieniono 5 wystąpień na 2 stronach. To za dużo tekstu na jedno „Cofnij”; stary tekst każdej strony jest w jej historii wersji.'],
    ['de', '5 Treffer auf 2 Seiten ersetzt. Das ist zu viel Text für ein „Rückgängig“; der alte Text jeder Seite steht in ihrem Versionsverlauf.'],
  ] as const)('says where the old texts are when there is no Undo (%s)', async (language, said) => {
    const { client } = setup(language, {
      preview: () => previewOf([3, 2]),
      apply: () => ({ ...DONE, undoToken: null }),
    });
    const question = await ask(await openWith(language, client));
    fireEvent.click(within(question).getByTestId('replace-confirm-btn'));
    await screen.findByText(said);
    expect(screen.queryByRole('button', { name: WORDS[language].undo })).toBeNull();
  });
});

describe('text typed and not saved yet', () => {
  it('is saved before the preview, the replace and the undo look at the files', async () => {
    const order: string[] = [];
    const { client } = setup('pl', {
      preview: () => {
        order.push('preview');
        return previewOf([1]);
      },
      apply: () => {
        order.push('apply');
        return DONE;
      },
      undo: () => {
        order.push('undo');
        return { restoredPages: 0, changed: [], failed: [] };
      },
    });
    const editor = (event: Event) => {
      const { promises } = (event as CustomEvent<FlushActiveEditDetail>).detail;
      promises.push(
        new Promise<void>((resolve) => {
          setTimeout(() => {
            order.push('saved');
            resolve();
          }, 5);
        }),
      );
    };
    useAppStore.setState({ client });
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, editor);
    try {
      const store = useAppStore.getState();
      await store.previewReplace({ find: 'kot', replace: 'pies' });
      await store.applyReplace({ find: 'kot', replace: 'pies' });
      await store.undoReplace('replace-7');
    } finally {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, editor);
    }
    expect(order).toEqual(['saved', 'preview', 'saved', 'apply', 'saved', 'undo']);
  });
});

describe('namedPages', () => {
  const page = (pageId: string, pageTitle: string) => ({ pageId, pageTitle });

  it('names three and counts the rest', () => {
    const pages = ['Żółw', 'Plan', 'Zakupy', 'Dom', 'Las'].map((t) => page(`${t}.md`, t));
    expect(namedPages('pl', pages.slice(0, 3))).toBe('Żółw, Plan, Zakupy');
    expect(namedPages('pl', pages)).toBe('Żółw, Plan, Zakupy i jeszcze 2');
    expect(namedPages('en', pages)).toBe('Żółw, Plan, Zakupy and 2 more');
    expect(namedPages('de', pages)).toBe('Żółw, Plan, Zakupy und 2 weitere');
  });

  it('tells two pages of one title apart by their paths', () => {
    expect(namedPages('pl', [page('a/Plan.md', 'Plan'), page('b/Plan.md', 'Plan')])).toBe(
      'a/Plan, b/Plan',
    );
  });
});
