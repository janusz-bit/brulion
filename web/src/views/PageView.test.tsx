import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, type RpcMethodName, type RpcTransport } from '@/rpc';
import { saveOpenFields } from '@/shell/draftFlush';
import { useAppStore } from '@/store/appStore';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

async function openPageInApp(pageId = 'page-nocny2', transport?: RpcTransport) {
  setDesktopViewport();
  const client = new BrulionClient(transport ?? createMockTransport({ language: 'en' }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');

  await act(async () => {
    await useAppStore.getState().openPage(pageId);
  });
  const pageView = await screen.findByTestId('page-view');
  return { client, pageView };
}

describe('PageView Source mode auto-save and flush regression tests (B1)', () => {
  it('preserves edits with Polish diacritics when switching immediately from Source to Outline without clicking Save', async () => {
    const { client, pageView } = await openPageInApp('page-nocny2');
    const polishContent = '- Nagłówek: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ\n- Druga linia po polsku: żółć gęślą jaźń';

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.change(editor, { target: { value: polishContent } });

    // Switch immediately to Outline before debounce fires and without clicking Save.
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Outline' }));

    await waitFor(() => {
      expect(within(pageView).queryByLabelText('Page Markdown source')).not.toBeInTheDocument();
      expect(within(pageView).getByText(/ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ/)).toBeInTheDocument();
      expect(within(pageView).getByText(/żółć gęślą jaźń/)).toBeInTheDocument();
    });

    const persisted = await client.call('page.read', { pageId: 'page-nocny2' });
    expect(persisted.content).toBe(polishContent);
  });

  it('preserves edits with Polish diacritics when switching immediately from Source to Reading without clicking Save', async () => {
    const { client, pageView } = await openPageInApp('page-nocny2');
    const polishContent = '## Notatka czytelnicza ąćęłńóśźż\nZażółć gęślą jaźń w trybie czytania.';

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.change(editor, { target: { value: polishContent } });

    // Switch immediately to Reading mode before debounce fires.
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));

    const readingView = await within(pageView).findByTestId('page-reading-view');
    expect(readingView).toHaveTextContent('Notatka czytelnicza ąćęłńóśźż');
    expect(readingView).toHaveTextContent('Zażółć gęślą jaźń w trybie czytania.');

    const persisted = await client.call('page.read', { pageId: 'page-nocny2' });
    expect(persisted.content).toBe(polishContent);
  });

  it('debounces and auto-saves Source mode edits without clicking Save', async () => {
    const { client, pageView } = await openPageInApp('page-nocny2');
    const polishContent = '# Auto-zapis ąćęłńóśźż\nTreść zapisana automatycznie.';

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.change(editor, { target: { value: polishContent } });

    // Saved indicator should appear once debounced auto-save finishes.
    await within(pageView).findByText('Saved', {}, { timeout: 2000 });

    const persisted = await client.call('page.read', { pageId: 'page-nocny2' });
    expect(persisted.content).toBe(polishContent);
  });

  it('flushes dirty Source edits to the original page when switching to another page', async () => {
    const { client, pageView } = await openPageInApp('page-nocny2');
    const originalTauri = await client.call('page.read', { pageId: 'page-tauri' });
    const polishContent = 'Edycja przed zmianą strony: ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ';

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.change(editor, { target: { value: polishContent } });

    // Switch immediately to another page while dirty (before debounce fires).
    await act(async () => {
      await useAppStore.getState().openPage('page-tauri');
    });

    await waitFor(async () => {
      const persistedOrig = await client.call('page.read', { pageId: 'page-nocny2' });
      expect(persistedOrig.content).toBe(polishContent);
    });

    // Newly opened page must not have been overwritten with the previous page's draft.
    const persistedTarget = await client.call('page.read', { pageId: 'page-tauri' });
    expect(persistedTarget.content).toBe(originalTauri.content);
  });

  it('flushes dirty Source edits when unmounting PageView', async () => {
    const { client, pageView } = await openPageInApp('page-nocny2');
    const polishContent = 'Edycja przed odmontowaniem widoku: ąćęłńóśźż';

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.change(editor, { target: { value: polishContent } });

    // Navigate away to Journal so PageView unmounts before debounce fires.
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'journal' });
    });
    await screen.findByTestId('journal-view');

    await waitFor(async () => {
      const persisted = await client.call('page.read', { pageId: 'page-nocny2' });
      expect(persisted.content).toBe(polishContent);
    });
  });

  it('supports Ctrl+S immediate save and never overwrites title or sends empty title on save', async () => {
    const baseTransport = createMockTransport({ language: 'en' });
    const writeCalls: Array<{ pageId: string; content: string; title?: string }> = [];
    const wrappedTransport: RpcTransport = {
      ...baseTransport,
      call: async (method, params) => {
        if (method === 'page.write') {
          writeCalls.push(params as { pageId: string; content: string; title?: string });
        }
        return baseTransport.call(method, params);
      },
    };

    const { client, pageView } = await openPageInApp('page-nocny2', wrappedTransport);
    const originalPage = await client.call('page.read', { pageId: 'page-nocny2' });

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));

    // Clear title input without committing (empty titleDraft).
    const titleInput = within(pageView).getByLabelText('Page title');
    fireEvent.change(titleInput, { target: { value: '   ' } });

    const editor = await within(pageView).findByLabelText('Page Markdown source');
    const polishContent = 'Zapis przez Ctrl+S: ąćęłńóśźż';
    fireEvent.change(editor, { target: { value: polishContent } });

    fireEvent.keyDown(editor, { key: 's', ctrlKey: true });

    await within(pageView).findByText('Saved');
    expect(writeCalls.length).toBeGreaterThanOrEqual(1);
    const lastWrite = writeCalls[writeCalls.length - 1]!;
    expect(lastWrite.content).toBe(polishContent);
    expect(lastWrite.title).toBeUndefined();

    const persisted = await client.call('page.read', { pageId: 'page-nocny2' });
    expect(persisted.title).toBe(originalPage.title);
    expect(persisted.content).toBe(polishContent);
  });

  it('does not clobber newer typing when an earlier in-flight auto-save resolves', async () => {
    const baseTransport = createMockTransport({ language: 'en' });
    let releaseFirstWrite: (() => void) | null = null;
    let writeCount = 0;

    const wrappedTransport: RpcTransport = {
      ...baseTransport,
      call: async (method, params) => {
        if (method === 'page.write') {
          writeCount += 1;
          if (writeCount === 1) {
            await new Promise<void>((resolve) => {
              releaseFirstWrite = resolve;
            });
          }
        }
        return baseTransport.call(method, params);
      },
    };

    const { client, pageView } = await openPageInApp('page-nocny2', wrappedTransport);

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = (await within(pageView).findByLabelText(
      'Page Markdown source',
    )) as HTMLTextAreaElement;

    const firstDraft = 'Pierwsza wersja ąćęłńóśźż';
    const secondDraft = 'Pierwsza wersja ąćęłńóśźż + dopisek w trakcie zapisu';

    fireEvent.change(editor, { target: { value: firstDraft } });
    // Trigger immediate save for firstDraft (stays in-flight until releaseFirstWrite is called).
    fireEvent.click(within(pageView).getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(releaseFirstWrite).not.toBeNull();
    });

    // User keeps typing while the first save is still in-flight.
    fireEvent.change(editor, { target: { value: secondDraft } });

    // First save now completes; textarea must NOT revert to firstDraft.
    await act(async () => {
      releaseFirstWrite?.();
      await Promise.resolve();
    });

    expect(editor.value).toBe(secondDraft);

    // Wait for debounced save of secondDraft to complete.
    await waitFor(
      async () => {
        const persisted = await client.call('page.read', { pageId: 'page-nocny2' });
        expect(persisted.content).toBe(secondDraft);
      },
      { timeout: 2000 },
    );

    expect(editor.value).toBe(secondDraft);
    expect(vi.isFakeTimers()).toBe(false);
  });
});

describe('PageView Source mode: an outside change that arrives while typing', () => {
  const PAGE = 'page-nocny2';
  const BASE = '# Notatka\n\n- Pierwsza linia\n- Druga linia\n';
  const TYPED = '# Notatka\n\n- Pierwsza linia: Zażółć gęślą jaźń\n- Druga linia\n';

  type WriteCall = {
    pageId: string;
    content: string;
    title?: string;
    baseContent?: string;
    vaultPath?: string;
  };
  const vaultPath = '~/Brulion';

  /**
   * The note holding `base`, open in Source mode; `writes` are Source mode's own `page.write`s,
   * and `beforeWrite` (given the write's number, from 1) can hold one back on its way.
   */
  async function openSource(base: string, beforeWrite?: (nth: number) => Promise<void>) {
    const baseTransport = createMockTransport({ language: 'en' });
    await baseTransport.call('page.write', { pageId: PAGE, content: base });
    const writes: WriteCall[] = [];
    const transport: RpcTransport = {
      ...baseTransport,
      call: async (method, params) => {
        if (method === 'page.write') {
          writes.push({ ...(params as WriteCall) });
          await beforeWrite?.(writes.length);
        }
        return baseTransport.call(method, params);
      },
    };
    const { client, pageView } = await openPageInApp(PAGE, transport);
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = (await within(pageView).findByLabelText(
      'Page Markdown source',
    )) as HTMLTextAreaElement;
    // A textarea gives its text back with `\n` line endings, whatever the note has.
    expect(editor.value).toBe(base.replace(/\r\n/g, '\n'));
    /**
     * Another program (sync, an agent, a hook) rewrites the note, and the app hears of it. (No
     * `waitFor` here: it never returns while `setTimeout` is held.)
     */
    const outsideEdit = async (content: string) => {
      await act(async () => {
        await baseTransport.call('page.write', { pageId: PAGE, content });
        await useAppStore.getState().refreshCoreData();
      });
      expect(useAppStore.getState().activePage?.content).toBe(content);
    };
    const onDisk = async () => (await client.call('page.read', { pageId: PAGE })).content;
    return { pageView, editor, writes, outsideEdit, onDisk };
  }

  /** Runs `steps` with the 450 ms autosave held back: it fires only when they advance the time. */
  async function withAutosaveHeld(steps: () => Promise<void>) {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    try {
      await steps();
    } finally {
      vi.useRealTimers();
    }
  }

  /** Types `typed`, lets `beforeAutosave` happen, and only then lets the autosave fire. */
  async function typeThenAutosave(
    editor: HTMLTextAreaElement,
    typed: string,
    beforeAutosave: () => Promise<void>,
  ) {
    await withAutosaveHeld(async () => {
      fireEvent.change(editor, { target: { value: typed } });
      await beforeAutosave();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(500);
      });
    });
  }

  const toastMessages = () => useAppStore.getState().toasts.map((toast) => toast.message);

  it('saves against the text the draft was made from and merges an outside line into it', async () => {
    const { editor, writes, outsideEdit, onDisk } = await openSource(BASE);
    const outside = `${BASE}- Notatka z telefonu: żółw\n`;
    const merged = `${TYPED}- Notatka z telefonu: żółw\n`;

    await typeThenAutosave(editor, TYPED, async () => {
      await outsideEdit(outside);
      // Nothing of the draft was written yet: the outside change came first.
      expect(writes).toEqual([]);
    });

    // The draft was made from the note before the outside change, and its save says so.
    expect(writes[0]).toEqual({ pageId: PAGE, content: TYPED, baseContent: BASE, vaultPath });
    await waitFor(async () => {
      expect(await onDisk()).toBe(merged);
    });
    // What is written in the end was made from the note as the other program left it.
    expect(writes.at(-1)).toEqual({ pageId: PAGE, content: merged, baseContent: outside, vaultPath });
    await waitFor(() => {
      expect(editor.value).toBe(merged);
    });
    expect(toastMessages()).toContain(
      'This note changed in its file while you were typing. Both changes are in it now.',
    );
  });

  it('keeps both versions when the very line typed in changed outside, and says so', async () => {
    const { editor, writes, outsideEdit, onDisk } = await openSource(BASE);
    const outside = '# Notatka\n\n- Pierwsza linia z telefonu: żółw\n- Druga linia\n';
    const both =
      '# Notatka\n\n- Pierwsza linia z telefonu: żółw\n- Pierwsza linia: Zażółć gęślą jaźń\n- Druga linia\n';

    await typeThenAutosave(editor, TYPED, () => outsideEdit(outside));

    expect(writes[0]).toEqual({ pageId: PAGE, content: TYPED, baseContent: BASE, vaultPath });
    await waitFor(async () => {
      expect(await onDisk()).toBe(both);
    });
    await waitFor(() => {
      expect(editor.value).toBe(both);
    });
    expect(toastMessages()).toContain(
      'The lines you were typing in changed in the file too. Both versions are kept: the lines from the file, and yours right below them.',
    );
  });

  it('keeps the caret where the typing is when outside lines come in above it', async () => {
    const { editor, outsideEdit, onDisk } = await openSource(BASE);
    const outside = `# Notatka\n- Z telefonu: żółw\n\n- Pierwsza linia\n- Druga linia\n`;
    const merged = `# Notatka\n- Z telefonu: żółw\n\n- Pierwsza linia: Zażółć gęślą jaźń\n- Druga linia\n`;
    const caretInTyped = TYPED.indexOf(' jaźń');

    await typeThenAutosave(editor, TYPED, async () => {
      act(() => {
        editor.focus();
      });
      editor.setSelectionRange(caretInTyped, caretInTyped);
      await outsideEdit(outside);
    });

    await waitFor(async () => {
      expect(await onDisk()).toBe(merged);
    });
    await waitFor(() => {
      expect(editor.value).toBe(merged);
    });
    expect(editor.selectionStart).toBe(merged.indexOf(' jaźń'));
    expect(editor.selectionEnd).toBe(merged.indexOf(' jaźń'));
  });

  it('merges into what was typed meanwhile when the save comes back with the conflict late', async () => {
    let releaseFirstWrite: (() => void) | null = null;
    const { editor, writes, outsideEdit, onDisk } = await openSource(BASE, async (nth) => {
      if (nth === 1) {
        await new Promise<void>((resolve) => {
          releaseFirstWrite = resolve;
        });
      }
    });
    const outside = `${BASE}- Notatka z telefonu: żółw\n`;
    const typedMore = '# Notatka\n\n- Pierwsza linia: Zażółć gęślą jaźń\n- Druga linia i dalej: łąka\n';
    const merged = `${typedMore}- Notatka z telefonu: żółw\n`;

    await typeThenAutosave(editor, TYPED, async () => {
      await outsideEdit(outside);
    });
    // The save is on its way (held), and the typing goes on.
    await waitFor(() => {
      expect(releaseFirstWrite).not.toBeNull();
    });
    await withAutosaveHeld(async () => {
      fireEvent.change(editor, { target: { value: typedMore } });
      await act(async () => {
        releaseFirstWrite?.();
        await vi.advanceTimersByTimeAsync(0);
      });
      // The conflict's answer is merged into the draft as it is now, not as it was sent.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(500);
      });
    });

    await waitFor(async () => {
      expect(await onDisk()).toBe(merged);
    });
    expect(editor.value).toBe(merged);
    expect(writes[0]).toEqual({ pageId: PAGE, content: TYPED, baseContent: BASE, vaultPath });
    // Nothing made from the note before the outside change is written over it later.
    for (const write of writes.slice(1)) {
      expect(write.content).toBe(merged);
      expect([outside, merged]).toContain(write.baseContent);
    }
  });

  it('a save queued behind the one that met the conflict writes the merged draft, not its own older text', async () => {
    let releaseFirstWrite: (() => void) | null = null;
    const { pageView, editor, writes, outsideEdit, onDisk } = await openSource(
      BASE,
      async (nth) => {
        if (nth === 1) {
          await new Promise<void>((resolve) => {
            releaseFirstWrite = resolve;
          });
        }
      },
    );
    const outside = `${BASE}- Notatka z telefonu: żółw\n`;
    const typedMore = '# Notatka\n\n- Pierwsza linia: Zażółć gęślą jaźń\n- Druga linia i dalej: łąka\n';
    const merged = `${typedMore}- Notatka z telefonu: żółw\n`;

    await typeThenAutosave(editor, TYPED, async () => {
      await outsideEdit(outside);
    });
    await waitFor(() => {
      expect(releaseFirstWrite).not.toBeNull();
    });
    await withAutosaveHeld(async () => {
      // More typing and a save by hand, queued behind the save that is on its way.
      fireEvent.change(editor, { target: { value: typedMore } });
      fireEvent.click(within(pageView).getByRole('button', { name: 'Save' }));
      await act(async () => {
        releaseFirstWrite?.();
        await vi.advanceTimersByTimeAsync(0);
      });
    });

    await within(pageView).findByText('Saved');
    expect(await onDisk()).toBe(merged);
    expect(editor.value).toBe(merged);
    expect(writes.length).toBeGreaterThanOrEqual(2);
    for (const write of writes.slice(1)) {
      expect(write.content).toBe(merged);
    }
  });

  it('keeps both when the page is left before the autosave: the flush merges too', async () => {
    const { editor, writes, outsideEdit, onDisk } = await openSource(BASE);
    const outside = `${BASE}- Notatka z telefonu: żółw\n`;

    await withAutosaveHeld(async () => {
      fireEvent.change(editor, { target: { value: TYPED } });
      await outsideEdit(outside);
      await act(async () => {
        await useAppStore.getState().navigate({ destination: 'journal' });
      });
    });
    await screen.findByTestId('journal-view');

    await waitFor(async () => {
      expect(await onDisk()).toBe(`${TYPED}- Notatka z telefonu: żółw\n`);
    });
    expect(writes[0]).toEqual({ pageId: PAGE, content: TYPED, baseContent: BASE, vaultPath });
  });

  it('saves one edit after another with no conflict, each made from the one before', async () => {
    const { pageView, editor, writes, onDisk } = await openSource(BASE);
    const second = `${TYPED}- Trzecia linia: ąćęłńóśźż\n`;

    await typeThenAutosave(editor, TYPED, async () => {});
    await within(pageView).findByText('Saved');
    await typeThenAutosave(editor, second, async () => {});
    await waitFor(async () => {
      expect(await onDisk()).toBe(second);
    });
    await within(pageView).findByText('Saved');

    expect(writes).toEqual([
      { pageId: PAGE, content: TYPED, baseContent: BASE, vaultPath },
      { pageId: PAGE, content: second, baseContent: TYPED, vaultPath },
    ]);
    expect(editor.value).toBe(second);
    expect(toastMessages()).toEqual([]);
  });

  it('saves an empty note without a conflict: an empty base is still a base', async () => {
    const { editor, writes, onDisk } = await openSource('');
    await typeThenAutosave(editor, 'Pierwsze słowa: żółć\n', async () => {});
    await waitFor(async () => {
      expect(await onDisk()).toBe('Pierwsze słowa: żółć\n');
    });
    expect(writes).toEqual([
      { pageId: PAGE, content: 'Pierwsze słowa: żółć\n', baseContent: '', vaultPath },
    ]);
    expect(toastMessages()).toEqual([]);
  });

  it('saves a CRLF note without a conflict, whatever line endings the textarea gives back', async () => {
    const crlfBase = '# Notatka\r\n\r\n- Pierwsza linia\r\n';
    const { editor, writes, onDisk } = await openSource(crlfBase);
    await typeThenAutosave(
      editor,
      '# Notatka\r\n\r\n- Pierwsza linia: gęślą jaźń\r\n',
      async () => {},
    );
    const written = editor.value;
    expect(written).toContain('- Pierwsza linia: gęślą jaźń');
    await waitFor(async () => {
      expect(await onDisk()).toBe(written);
    });
    expect(writes).toEqual([{ pageId: PAGE, content: written, baseContent: crlfBase, vaultPath }]);
    expect(toastMessages()).toEqual([]);
  });
});

describe('PageView note mode: Document (restored from the pre-Rust app)', () => {
  it('opens a document-mode page as a document: no bullets, Document selected', async () => {
    const { pageView } = await openPageInApp('page-books');
    const documentTab = within(pageView).getByRole('tab', { name: 'Document' });
    expect(documentTab).toHaveAttribute('aria-selected', 'true');
    expect(pageView.querySelector('.block-outliner--document')).not.toBeNull();
    expect(pageView.querySelector('.block-bullet-btn')).toBeNull();
  });

  it('switches a document to an outline and back, storing the mode in the note', async () => {
    const { client, pageView } = await openPageInApp('page-books');
    const call = vi.spyOn(client, 'call');

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Outline' }));
    await waitFor(() => {
      expect(call).toHaveBeenCalledWith(
        'editor.command',
        expect.objectContaining({ command: { type: 'setMode', mode: 'outline' } }),
      );
    });
    await waitFor(() => {
      expect(pageView.querySelector('.block-outliner--document')).toBeNull();
    });

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Document' }));
    await waitFor(() => {
      expect(call).toHaveBeenCalledWith(
        'editor.command',
        expect.objectContaining({ command: { type: 'setMode', mode: 'document' } }),
      );
    });
  });

  it('Source and Reading are views and do not change the note mode', async () => {
    const { client, pageView } = await openPageInApp('page-books');
    const call = vi.spyOn(client, 'call');
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));
    await within(pageView).findByTestId('page-reading-view');
    expect(
      call.mock.calls.some(
        ([method, params]) =>
          method === 'editor.command' &&
          (params as { command?: { type?: string } }).command?.type === 'setMode',
      ),
    ).toBe(false);
  });
});

describe('PageView undo/redo error handling and Source Ctrl+S during in-flight title rename', () => {
  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('shows a danger toast when desktop or mobile undo/redo fails instead of rejecting silently', async () => {
    const base = createMockTransport({ language: 'en' });
    let undoCount = 0;
    let redoCount = 0;
    const transport: RpcTransport = {
      ...base,
      call: async (method, params) => {
        if (method === 'editor.command') {
          const cmd = (params as { command?: { type?: string } }).command;
          if (cmd?.type === 'undo') {
            undoCount += 1;
            throw new Error(`Cofnięcie nie powiodło się #${undoCount}: dysk pełny`);
          }
          if (cmd?.type === 'redo') {
            redoCount += 1;
            throw new Error(`Ponowienie nie powiodło się #${redoCount}: dysk pełny`);
          }
        }
        return base.call(method, params);
      },
    };
    const { pageView } = await openPageInApp('page-nocny2', transport);

    fireEvent.click(within(pageView).getByRole('button', { name: 'Undo' }));
    await waitFor(() => {
      expect(useAppStore.getState().toasts).toContainEqual(
        expect.objectContaining({
          tone: 'danger',
          message: 'Cofnięcie nie powiodło się #1: dysk pełny',
        }),
      );
    });

    fireEvent.click(within(pageView).getByRole('button', { name: 'Redo' }));
    await waitFor(() => {
      expect(useAppStore.getState().toasts).toContainEqual(
        expect.objectContaining({
          tone: 'danger',
          message: 'Ponowienie nie powiodło się #1: dysk pełny',
        }),
      );
    });

    // Also check mobile actions menu undo/redo buttons.
    act(() => {
      useAppStore.setState({ toasts: [] });
      Object.defineProperty(window, 'innerWidth', {
        writable: true,
        configurable: true,
        value: 412,
      });
      window.dispatchEvent(new Event('resize'));
    });

    const openMobileMenu = async () => {
      const btn = await screen.findByTestId('page-mobile-actions-btn');
      fireEvent.click(btn);
    };
    await openMobileMenu();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Undo' }));
    await waitFor(() => {
      expect(useAppStore.getState().toasts).toContainEqual(
        expect.objectContaining({
          tone: 'danger',
          message: 'Cofnięcie nie powiodło się #2: dysk pełny',
        }),
      );
    });

    await openMobileMenu();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Redo' }));
    await waitFor(() => {
      expect(useAppStore.getState().toasts).toContainEqual(
        expect.objectContaining({
          tone: 'danger',
          message: 'Ponowienie nie powiodło się #2: dysk pełny',
        }),
      );
    });
  });

  it('waits for an in-flight Home title rename before Ctrl+S saves Source content so it never gets not_found', async () => {
    const base = createMockTransport({ language: 'en' });
    let currentId = 'page-nocny2';
    let currentTitle = 'Nocny 2';
    let releaseRename: (() => void) | null = null;
    const renameGate = new Promise<void>((resolve) => {
      releaseRename = resolve;
    });
    const writeCalls: Array<{ pageId: string; content: string; title?: string }> = [];

    const transport: RpcTransport = {
      ...base,
      call: (async (method: RpcMethodName, params: Record<string, unknown>) => {
        const mapped =
          params && params.pageId === currentId ? { ...params, pageId: 'page-nocny2' } : params;
        if (method === 'page.rename') {
          if (params.pageId !== currentId) {
            throw Object.assign(new Error('Page not found'), { code: 'not_found' });
          }
          const nextTitle = params.title as string;
          // Backend renames file on disk immediately, then response is delayed in flight.
          currentId = `Notatki/${nextTitle}.md`;
          currentTitle = nextTitle;
          const answer = await base.call('page.rename', {
            pageId: 'page-nocny2',
            title: nextTitle,
          });
          await renameGate;
          return { ...answer, id: currentId, title: currentTitle };
        }
        if (method === 'page.write') {
          writeCalls.push({ ...(params as { pageId: string; content: string; title?: string }) });
          if (params.pageId !== currentId) {
            throw Object.assign(new Error('Page not found'), { code: 'not_found' });
          }
          const answer = await base.call('page.write', mapped as never);
          return { ...answer, id: currentId, title: currentTitle };
        }
        const answer = await base.call(method, mapped as never);
        if (method === 'page.read' && params?.pageId === currentId) {
          return { ...(answer as object), id: currentId, title: currentTitle };
        }
        return answer;
      }) as RpcTransport['call'],
    };

    const { client, pageView } = await openPageInApp('page-nocny2', transport);
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = (await within(pageView).findByLabelText(
      'Page Markdown source',
    )) as HTMLTextAreaElement;
    const titleInput = within(pageView).getByLabelText('Page title') as HTMLInputElement;

    // 1. User renames title and triggers Home (saveOpenFields): rename RPC is in flight.
    fireEvent.change(titleInput, { target: { value: 'Zażółć gęślą' } });
    act(() => {
      void saveOpenFields();
    });
    await waitFor(() => {
      expect(currentId).toBe('Notatki/Zażółć gęślą.md');
    });

    // 2. While the rename is still in flight, user edits Source and presses Ctrl+S.
    const nextSource = '# Zażółć gęślą\n\n- Zapisane przez Ctrl+S w trakcie zmiany tytułu\n';
    fireEvent.change(editor, { target: { value: nextSource } });
    fireEvent.keyDown(editor, { key: 's', ctrlKey: true });

    // Must NOT have sent page.write with the stale pre-rename pageId while rename is in flight.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    expect(writeCalls).toEqual([]);

    // 3. Release the in-flight rename.
    await act(async () => {
      releaseRename?.();
      await new Promise((resolve) => setTimeout(resolve, 30));
    });

    await within(pageView).findByText('Saved');
    expect(useAppStore.getState().toasts).toEqual([]);
    expect(editor.value).toBe(nextSource);
    expect(writeCalls).toEqual([
      expect.objectContaining({
        pageId: 'Notatki/Zażółć gęślą.md',
        content: nextSource,
        title: undefined,
      }),
    ]);
    const persisted = await client.call('page.read', { pageId: 'Notatki/Zażółć gęślą.md' });
    expect(persisted.content).toBe(nextSource);
    expect(persisted.title).toBe('Zażółć gęślą');
  });
});
