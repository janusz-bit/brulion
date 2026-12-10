import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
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
