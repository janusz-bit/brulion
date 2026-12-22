import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { flushActiveEdits, settleWithin } from '@/shell/draftFlush';
import { useAppStore } from '@/store/appStore';

/**
 * Whoever needs what is typed in its file now (`flushActiveEdits`: a replace in the whole notebook
 * or its undo, the app quitting) gets it from the Source editors too, not only from the blocks:
 * without that the text waits for the autosave and the file is changed under it.
 */

async function startApp(): Promise<BrulionClient> {
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().updateSettings({ editorSourceMode: true });
  });
  return client;
}

async function flushNow() {
  await act(async () => {
    const saves = flushActiveEdits();
    expect(saves.length).toBeGreaterThan(0);
    await settleWithin(saves, 1000);
  });
}

const contentOf = async (client: BrulionClient, pageId: string) =>
  (await client.call('page.read', { pageId })).content;

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
});

afterEach(() => {
  useAppStore.getState().dispose();
});

describe('flushActiveEdits and the Source editors', () => {
  it('writes the text of an open page at once', async () => {
    const client = await startApp();
    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    const source = (await screen.findByLabelText('Page Markdown source')) as HTMLTextAreaElement;
    const typed = `${source.value}\nDopisane: źdźbło`;
    fireEvent.change(source, { target: { value: typed } });
    expect(await contentOf(client, 'page-nocny2')).not.toContain('Dopisane: źdźbło');
    await flushNow();
    expect(await contentOf(client, 'page-nocny2')).toContain('Dopisane: źdźbło');
  });

  it('writes the text of a day in the journal at once', async () => {
    const client = await startApp();
    const day = (await waitFor(() => {
      const field = document.querySelector('.journal-day__source') as HTMLTextAreaElement | null;
      expect(field).not.toBeNull();
      expect(field).toBeEnabled();
      return field!;
    }))!;
    const pageId = day.dataset.testid!.replace('journal-day-source-', '');
    fireEvent.change(day, { target: { value: `${day.value}\nDopisane: źdźbło` } });
    await flushNow();
    expect(await contentOf(client, pageId)).toContain('Dopisane: źdźbło');
  });
});
