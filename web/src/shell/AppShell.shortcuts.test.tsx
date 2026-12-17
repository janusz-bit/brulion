import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

async function startApp() {
  setDesktopViewport();
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  return client;
}

describe('AppShell core keyboard shortcuts (M9)', () => {
  it('Ctrl+, opens Settings', async () => {
    await startApp();
    fireEvent.keyDown(window, { key: ',', code: 'Comma', ctrlKey: true });
    await waitFor(() => expect(useAppStore.getState().activeDestination).toBe('settings'));
  });

  it('Ctrl+/ toggles the keyboard shortcuts sheet, also when the layout reports another key', async () => {
    await startApp();
    expect(screen.queryByTestId('shortcuts-modal')).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: '/', code: 'Slash', ctrlKey: true });
    const modal = await screen.findByTestId('shortcuts-modal');
    // The sheet lists the shortcuts this test covers, and no "Go to Tasks" on Ctrl+T.
    expect(modal).toHaveTextContent('Settings');
    expect(modal).toHaveTextContent('Source mode');
    expect(modal).not.toHaveTextContent('Go to Tasks');

    fireEvent.keyDown(window, { key: '/', code: 'Slash', ctrlKey: true });
    await waitFor(() => expect(screen.queryByTestId('shortcuts-modal')).not.toBeInTheDocument());

    // A layout where the physical slash key yields another character (e.g. `-` or `÷`).
    fireEvent.keyDown(window, { key: '÷', code: 'Slash', ctrlKey: true });
    await screen.findByTestId('shortcuts-modal');
  });

  it('Ctrl+E toggles Markdown source mode and Ctrl+Shift+E toggles Reading mode, keeping Source edits', async () => {
    const client = await startApp();
    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    const pageView = await screen.findByTestId('page-view');
    expect(within(pageView).queryByLabelText('Page Markdown source')).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'e', code: 'KeyE', ctrlKey: true });
    const editor = await within(pageView).findByLabelText('Page Markdown source');

    const polishContent = '- Zażółć gęślą jaźń ąćęłńóśźż\n- Druga linia';
    fireEvent.change(editor, { target: { value: polishContent } });

    // Back to the outline with the same key: the unsaved Source edit is flushed first.
    fireEvent.keyDown(window, { key: 'e', code: 'KeyE', ctrlKey: true });
    await waitFor(() => {
      expect(within(pageView).queryByLabelText('Page Markdown source')).not.toBeInTheDocument();
      expect(within(pageView).getByText(/Zażółć gęślą jaźń ąćęłńóśźż/)).toBeInTheDocument();
    });
    expect((await client.call('page.read', { pageId: 'page-nocny2' })).content).toBe(polishContent);

    fireEvent.keyDown(window, { key: 'E', code: 'KeyE', ctrlKey: true, shiftKey: true });
    await within(pageView).findByTestId('page-reading-view');
    fireEvent.keyDown(window, { key: 'E', code: 'KeyE', ctrlKey: true, shiftKey: true });
    await waitFor(() =>
      expect(within(pageView).queryByTestId('page-reading-view')).not.toBeInTheDocument(),
    );
  });

  it('Ctrl+T opens a new tab instead of going to Tasks', async () => {
    await startApp();
    const before = useAppStore.getState().tabs.length;

    fireEvent.keyDown(window, { key: 't', code: 'KeyT', ctrlKey: true });

    await waitFor(() => expect(useAppStore.getState().tabs.length).toBe(before + 1));
    const state = useAppStore.getState();
    expect(state.activeDestination).not.toBe('tasks');
    expect(state.tabs.find((tab) => tab.id === state.activeTabId)?.target.destination).toBe(
      'allPages',
    );
  });

  it('Ctrl+N creates a page and focuses its title with the text selected', async () => {
    await startApp();
    const pagesBefore = useAppStore.getState().activePageId;

    fireEvent.keyDown(window, { key: 'n', code: 'KeyN', ctrlKey: true });

    const pageView = await screen.findByTestId('page-view');
    const title = (await within(pageView).findByLabelText('Page title')) as HTMLInputElement;
    await waitFor(() => expect(document.activeElement).toBe(title));
    expect(useAppStore.getState().activePageId).not.toBe(pagesBefore);
    expect(title.value.length).toBeGreaterThan(0);
    expect(title.selectionStart).toBe(0);
    expect(title.selectionEnd).toBe(title.value.length);

    // Typing replaces the placeholder title, Polish letters included.
    fireEvent.change(title, { target: { value: 'Źródła żółci' } });
    fireEvent.blur(title);
    await waitFor(() => expect(useAppStore.getState().activePage?.title).toBe('Źródła żółci'));
  });

  it('Ctrl+N from another page moves the focus to the new page title, not the old one', async () => {
    await startApp();
    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    await screen.findByTestId('page-view');
    const oldId = useAppStore.getState().activePageId;

    fireEvent.keyDown(window, { key: 'n', code: 'KeyN', ctrlKey: true });

    await waitFor(() => expect(useAppStore.getState().activePageId).not.toBe(oldId));
    const title = (await screen.findByLabelText('Page title')) as HTMLInputElement;
    await waitFor(() => {
      expect(document.activeElement).toBe(title);
      expect(title.value).toBe(useAppStore.getState().activePage?.title);
      expect(title.selectionEnd).toBe(title.value.length);
    });
  });

  it('F2 on an open page focuses and selects its title, also exiting Reading mode', async () => {
    await startApp();
    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    const pageView = await screen.findByTestId('page-view');
    const initialTitle = (await within(pageView).findByLabelText('Page title')) as HTMLInputElement;
    expect(document.activeElement).not.toBe(initialTitle);

    // Pressing F2 in outline mode focuses and selects the title input.
    fireEvent.keyDown(window, { key: 'F2', code: 'F2' });
    await waitFor(() => {
      expect(document.activeElement).toBe(initialTitle);
      expect(initialTitle.selectionStart).toBe(0);
      expect(initialTitle.selectionEnd).toBe(initialTitle.value.length);
    });

    // Blur, enter Reading mode, and press F2 again: it must leave Reading mode and focus+select title.
    initialTitle.blur();
    fireEvent.keyDown(window, { key: 'E', code: 'KeyE', ctrlKey: true, shiftKey: true });
    await within(pageView).findByTestId('page-reading-view');
    expect(within(pageView).queryByLabelText('Page title')).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'F2', code: 'F2' });
    await waitFor(() => {
      expect(within(pageView).queryByTestId('page-reading-view')).not.toBeInTheDocument();
    });
    const titleAfterReading = (await within(pageView).findByLabelText(
      'Page title',
    )) as HTMLInputElement;
    await waitFor(() => {
      expect(document.activeElement).toBe(titleAfterReading);
      expect(titleAfterReading.selectionStart).toBe(0);
      expect(titleAfterReading.selectionEnd).toBe(titleAfterReading.value.length);
    });

    // Typing a Polish title renames the page cleanly.
    fireEvent.change(titleAfterReading, { target: { value: 'Zażółć gęślą jaźń ąćęłńóśźż' } });
    fireEvent.blur(titleAfterReading);
    await waitFor(() =>
      expect(useAppStore.getState().activePage?.title).toBe('Zażółć gęślą jaźń ąćęłńóśźż'),
    );
  });
});
