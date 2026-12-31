import { act, cleanup, fireEvent, render, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock } from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock/theme';
import { useAppStore } from '@/store/appStore';

const offlineArchiveUrlMock = vi.fn();

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    offlineArchiveUrl: (...args: unknown[]) => offlineArchiveUrlMock(...args),
  };
});

import { BlockItem } from './BlockItem';

const initialState = useAppStore.getState();

function makeBlock(text = ''): EditorBlock {
  return { id: 'blk-1', indent: 0, text, hasChildren: false };
}

function makeClipboard(text: string): DataTransfer {
  return {
    getData: (type: string) => (type === 'text/plain' ? text : ''),
    types: ['text/plain'],
    items: [],
    files: [],
  } as unknown as DataTransfer;
}

describe('BlockItem paste auto-archive', () => {
  beforeEach(() => {
    offlineArchiveUrlMock.mockReset();
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoSaveLinksOffline: false }),
      toasts: [],
    });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState({
      settings: initialState.settings,
      toasts: [],
    });
  });

  it('does not archive pasted URL when autoSaveLinksOffline is off', () => {
    const onPasteMarkdown = vi.fn(async () => 'archived');
    const { container } = render(
      <BlockItem
        block={makeBlock('')}
        isFocused
        editable
        activePageId="Notes.md"
        onCommitText={vi.fn(async () => {})}
        onPasteMarkdown={onPasteMarkdown}
      />,
    );
    const input = container.querySelector('textarea[data-block-input="blk-1"]')!;
    fireEvent.paste(input, { clipboardData: makeClipboard('https://x.com/rustlang/status/123456') });
    expect(offlineArchiveUrlMock).not.toHaveBeenCalled();
  });

  it('archives standalone pasted URL when autoSaveLinksOffline is on and replaces the block on success', async () => {
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoSaveLinksOffline: true }),
    });
    const archivedMarkdown = '<blockquote class="twitter-tweet"><p>Hello Rust</p></blockquote>';
    offlineArchiveUrlMock.mockResolvedValue({
      ok: true,
      kind: 'x_post',
      url: 'https://x.com/rustlang/status/123456',
      markdown: archivedMarkdown,
      savedImages: 0,
    });
    const onPasteMarkdown = vi.fn(async (_id, _t, _f, _to, md) => md);
    const { container } = render(
      <BlockItem
        block={makeBlock('')}
        isFocused
        editable
        activePageId="Notes.md"
        onCommitText={vi.fn(async () => {})}
        onPasteMarkdown={onPasteMarkdown}
      />,
    );
    const input = container.querySelector('textarea[data-block-input="blk-1"]') as HTMLTextAreaElement;
    fireEvent.paste(input, { clipboardData: makeClipboard('https://x.com/rustlang/status/123456') });

    expect(input.value).toBe('https://x.com/rustlang/status/123456');
    await waitFor(() => {
      expect(offlineArchiveUrlMock).toHaveBeenCalledWith('https://x.com/rustlang/status/123456', {
        isAuto: true,
        pagePath: 'Notes.md',
      });
    });
    await waitFor(() => {
      expect(onPasteMarkdown).toHaveBeenCalledWith(
        'blk-1',
        '',
        0,
        0,
        archivedMarkdown,
        true,
      );
    });
    expect(input.value).toBe(archivedMarkdown);
  });

  it('keeps the pasted URL intact and shows a warning toast when archiving fails', async () => {
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoSaveLinksOffline: true }),
    });
    offlineArchiveUrlMock.mockResolvedValue({
      ok: false,
      error: 'Network timeout',
      errorCode: 'fetch_failed',
      savedImages: 0,
    });
    const onPasteMarkdown = vi.fn(async (_id, _t, _f, _to, md) => md);
    const { container } = render(
      <BlockItem
        block={makeBlock('')}
        isFocused
        editable
        activePageId="Notes.md"
        onCommitText={vi.fn(async () => {})}
        onPasteMarkdown={onPasteMarkdown}
      />,
    );
    const input = container.querySelector('textarea[data-block-input="blk-1"]') as HTMLTextAreaElement;
    fireEvent.paste(input, { clipboardData: makeClipboard('https://example.org/offline-fail') });

    await waitFor(() => {
      expect(offlineArchiveUrlMock).toHaveBeenCalledTimes(1);
    });
    await act(async () => {
      await Promise.resolve();
    });
    expect(onPasteMarkdown).not.toHaveBeenCalled();
    expect(input.value).toBe('https://example.org/offline-fail');
    expect(useAppStore.getState().toasts.some((toast) => toast.tone === 'warning')).toBe(true);
  });

  it('skips auto-archiving on Ctrl+Shift+V plain paste', () => {
    useAppStore.setState({
      settings: mockAppSettings({ language: 'en', autoSaveLinksOffline: true }),
    });
    const { container } = render(
      <BlockItem
        block={makeBlock('')}
        isFocused
        editable
        activePageId="Notes.md"
        onCommitText={vi.fn(async () => {})}
        onPasteMarkdown={vi.fn(async () => 'archived')}
      />,
    );
    const input = container.querySelector('textarea[data-block-input="blk-1"]')!;
    fireEvent.keyDown(input, { key: 'v', ctrlKey: true, shiftKey: true });
    fireEvent.paste(input, { clipboardData: makeClipboard('https://x.com/rustlang/status/123456') });
    expect(offlineArchiveUrlMock).not.toHaveBeenCalled();
  });
});
