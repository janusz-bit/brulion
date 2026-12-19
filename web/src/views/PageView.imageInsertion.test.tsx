import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

interface RecordedCall {
  method: string;
  params: unknown;
}

function createRecordingClient(language: 'en' | 'pl' | 'de' = 'pl') {
  const calls: RecordedCall[] = [];
  const base = createMockTransport({ language });
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const result = await base.call(method, params);
      calls.push({ method, params });
      return result;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
  return { client: new BrulionClient(transport), calls };
}

async function openDesktopPage(mode: 'document' | 'outline' | 'source' = 'document') {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
  const { client, calls } = createRecordingClient('pl');
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().openPage('page-nocny2');
  });
  const pageView = await screen.findByTestId('page-view');
  if (mode === 'document') {
    await act(async () => {
      await useAppStore.getState().runEditorCommand('page-nocny2', {
        type: 'setMode',
        mode: 'document',
      });
      await useAppStore.getState().runEditorCommand('page-nocny2', {
        type: 'replaceSource',
        source: 'Akapit z polskimi znakami ąćęłńóśźż',
      });
    });
  } else if (mode === 'source') {
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Źródło' }));
    await waitFor(() => {
      expect(pageView.querySelector('textarea.page-source-editor')).not.toBeNull();
    });
  }
  return { client, calls, pageView };
}

describe('PageView and JournalView desktop image insertion', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('Document mode: toolbar button opens file picker, saves image with Polish filename, inserts embed, and renders preview', async () => {
    const clickSpy = vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
    const { calls, pageView } = await openDesktopPage('document');

    const insertBtn = within(pageView).getByTestId('editor-insert-image-btn');
    fireEvent.click(insertBtn);
    expect(clickSpy).toHaveBeenCalledTimes(1);

    const fileInput = within(pageView).getByTestId('document-image-file-input') as HTMLInputElement;
    expect(fileInput).toHaveAttribute('accept', 'image/*');
    expect(fileInput).toHaveAttribute('multiple');

    const file = new File(['img-doc'], 'zdjęcie-żółć.png', { type: 'image/png' });
    fireEvent.change(fileInput, { target: { files: [file] } });

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.content).toContain('![[assets/zdjęcie-żółć.png]]');
    });
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(1);

    await waitFor(() => {
      const img = pageView.querySelector<HTMLImageElement>('img.met-img__el');
      expect(img).not.toBeNull();
      expect(img?.getAttribute('src')).toContain('assets/zdjęcie-żółć.png');
    });
  });

  it('Document mode: supports clipboard paste and drag-and-drop of images', async () => {
    const { calls, pageView } = await openDesktopPage('document');

    // Paste into focused paragraph block
    fireEvent.click(pageView.querySelector<HTMLElement>('.block-content--clickable')!);
    const textarea = (await waitFor(() =>
      pageView.querySelector<HTMLTextAreaElement>('textarea.block-input:not(.block-input--append)'),
    ))!;
    textarea.setSelectionRange(textarea.value.length, textarea.value.length);

    const pasted = new File(['paste-bytes'], 'zrzut-ekranu-żółć.png', { type: 'image/png' });
    const pasteEv = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(pasteEv, 'clipboardData', {
      value: { files: [pasted], items: [], types: ['Files'] },
    });
    act(() => {
      textarea.dispatchEvent(pasteEv);
    });
    expect(pasteEv.defaultPrevented).toBe(true);

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.content).toContain(
        '![[assets/zrzut-ekranu-żółć.png]]',
      );
    });

    // Drop onto document block outliner
    const dropped = new File(['drop-bytes'], 'schemat-łąka.webp', { type: 'image/webp' });
    const outliner = pageView.querySelector<HTMLElement>('.block-outliner')!;
    fireEvent.drop(outliner, {
      dataTransfer: { types: ['Files'], files: [dropped] },
    });

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.content).toContain('![[assets/schemat-łąka.webp]]');
    });
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(2);
  });

  it('Source mode: toolbar picker, image paste at cursor, and image drop insert embeds without breaking plain-text paste', async () => {
    const clickSpy = vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
    const { calls, pageView } = await openDesktopPage('source');

    const sourceEditor = pageView.querySelector<HTMLTextAreaElement>('textarea.page-source-editor')!;
    fireEvent.change(sourceEditor, { target: { value: 'Wstęp i zakończenie' } });
    sourceEditor.setSelectionRange(6, 6);

    // Plain-text paste is not intercepted
    const plainPaste = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(plainPaste, 'clipboardData', {
      value: { files: [], items: [], types: ['text/plain'] },
    });
    act(() => {
      sourceEditor.dispatchEvent(plainPaste);
    });
    expect(plainPaste.defaultPrevented).toBe(false);

    // Paste image at cursor offset 6
    const pasted = new File(['src-paste'], 'zdjęcie-żółć.png', { type: 'image/png' });
    const imgPaste = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(imgPaste, 'clipboardData', {
      value: { files: [pasted], items: [], types: ['Files'] },
    });
    act(() => {
      sourceEditor.dispatchEvent(imgPaste);
    });
    expect(imgPaste.defaultPrevented).toBe(true);

    await waitFor(() => {
      expect(sourceEditor.value).toBe('Wstęp ![[assets/zdjęcie-żółć.png]] i zakończenie');
    });

    // Toolbar insert button in Source mode
    sourceEditor.setSelectionRange(sourceEditor.value.length, sourceEditor.value.length);
    fireEvent.click(within(pageView).getByTestId('editor-insert-image-btn'));
    expect(clickSpy).toHaveBeenCalledTimes(1);

    const picker = within(pageView).getByTestId('document-image-file-input');
    const picked = new File(['src-pick'], 'mapa-gdańsk.jpg', { type: 'image/jpeg' });
    fireEvent.change(picker, { target: { files: [picked] } });

    await waitFor(() => {
      expect(sourceEditor.value).toContain('![[assets/mapa-gdańsk.jpg]]');
    });

    // Drop image onto Source editor
    const dropped = new File(['src-drop'], 'diagram-łódź.svg', { type: 'image/svg+xml' });
    fireEvent.drop(sourceEditor, {
      dataTransfer: { types: ['Files'], files: [dropped] },
    });

    await waitFor(() => {
      expect(sourceEditor.value).toContain('![[assets/diagram-łódź.svg]]');
    });
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(3);
  });

  it('JournalView: inserts images into today via header button and drag-and-drop', async () => {
    const clickSpy = vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
    Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
    window.dispatchEvent(new Event('resize'));
    const { client, calls } = createRecordingClient('pl');
    render(<App client={client} />);
    const journalView = await screen.findByTestId('journal-view');
    const todaySection = within(journalView).getByTestId('journal-day-today');

    // Click insert image button in today's journal header
    fireEvent.click(within(todaySection).getByTestId('journal-today-insert-image-btn'));
    expect(clickSpy).toHaveBeenCalledTimes(1);

    const picker = within(todaySection).getByTestId('outliner-image-file-input');
    const file = new File(['journal-img'], 'dziennik-żółć.png', { type: 'image/png' });
    fireEvent.change(picker, { target: { files: [file] } });

    await waitFor(() => {
      const today = useAppStore.getState().journalDays.find((d) => d.isToday);
      expect(today?.blocks.some((b) => b.text.includes('![[assets/dziennik-żółć.png]]'))).toBe(
        true,
      );
    });

    // Drag-and-drop onto today's journal outliner
    const dropped = new File(['journal-drop'], 'spacer-łąka.jpg', { type: 'image/jpeg' });
    const outliner = todaySection.querySelector<HTMLElement>('.block-outliner')!;
    fireEvent.drop(outliner, {
      dataTransfer: { types: ['Files'], files: [dropped] },
    });

    await waitFor(() => {
      const today = useAppStore.getState().journalDays.find((d) => d.isToday);
      expect(today?.blocks.some((b) => b.text.includes('![[assets/spacer-łąka.jpg]]'))).toBe(true);
    });

    // Clipboard image paste inside today's journal block
    fireEvent.click(todaySection.querySelector<HTMLElement>('.block-content--clickable')!);
    const textarea = (await waitFor(() =>
      todaySection.querySelector<HTMLTextAreaElement>(
        'textarea.block-input:not(.block-input--append)',
      ),
    ))!;
    textarea.setSelectionRange(textarea.value.length, textarea.value.length);
    const pasted = new File(['journal-paste'], 'kawa-żółć.webp', { type: 'image/webp' });
    const pasteEv = new Event('paste', { bubbles: true, cancelable: true });
    Object.defineProperty(pasteEv, 'clipboardData', {
      value: { files: [pasted], items: [], types: ['Files'] },
    });
    act(() => {
      textarea.dispatchEvent(pasteEv);
    });
    expect(pasteEv.defaultPrevented).toBe(true);

    await waitFor(() => {
      const today = useAppStore.getState().journalDays.find((d) => d.isToday);
      expect(today?.blocks.some((b) => b.text.includes('![[assets/kawa-żółć.webp]]'))).toBe(true);
    });
    expect(calls.filter((c) => c.method === 'page.saveAttachment')).toHaveLength(3);
  });

  it('hides editor-insert-image-btn in Reading mode and keeps More menu insert action available in edit modes', async () => {
    const { pageView } = await openDesktopPage('document');
    expect(within(pageView).getByTestId('editor-insert-image-btn')).toBeInTheDocument();

    fireEvent.click(within(pageView).getByTestId('page-desktop-more-btn'));
    expect(
      within(within(pageView).getByTestId('page-desktop-more-menu')).getByTestId(
        'page-insert-image-btn',
      ),
    ).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Czytanie' }));
    await within(pageView).findByTestId('page-reading-view');
    expect(within(pageView).queryByTestId('editor-insert-image-btn')).not.toBeInTheDocument();
  });
});

