import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { longPress, rightClick, setViewport, useLongPressTimers } from '@/test/contextMenuUtils';
import { AgentsView } from './AgentsView';

function firstThreadRow(): HTMLElement {
  const row = screen.getAllByTestId(/^agents-thread-row-/)[0];
  if (!row) throw new Error('no thread row');
  return row;
}

function threadOf(row: HTMLElement) {
  const id = row.dataset.testid?.replace('agents-thread-row-', '') ?? row.getAttribute('data-testid')!.replace('agents-thread-row-', '');
  const thread = useAppStore.getState().agentThreads.find((th) => th.id === id);
  if (!thread) throw new Error(`no thread ${id}`);
  return thread;
}

describe('Agents thread context menu', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    delete document.documentElement.dataset.mobileShell;
    resetOverlayStackForTests();
    setViewport(1280, 900);
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'en' })));
  });
  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    resetOverlayStackForTests();
    useAppStore.getState().dispose();
  });

  it('opens on a right-click with Open, Rename thread and Delete thread', async () => {
    render(<AgentsView />);
    const row = firstThreadRow();
    const thread = threadOf(row);

    const event = rightClick(row, 160, 180);

    expect(event.defaultPrevented).toBe(true);
    const menu = screen.getByTestId('agents-thread-context-menu');
    expect(menu.getAttribute('aria-label')).toBe(`Actions for thread “${thread.title}”`);
    expect(['open', 'rename', 'delete'].map((id) => screen.getByTestId(`agents-thread-ctx-${id}`).textContent)).toEqual([
      'Open',
      'Rename thread',
      'Delete thread',
    ]);
  });

  it('Rename puts the row in its inline rename with the title, as the pencil button does', async () => {
    render(<AgentsView />);
    const row = firstThreadRow();
    const thread = threadOf(row);
    rightClick(row);

    fireEvent.click(screen.getByTestId('agents-thread-ctx-rename'));

    const input = (await screen.findByTestId('thread-rename-input')) as HTMLInputElement;
    expect(input.value).toBe(thread.title);
    expect(screen.queryByTestId('agents-thread-context-menu')).toBeNull();
  });

  it('Delete asks the row’s own confirmation and deletes nothing yet', async () => {
    render(<AgentsView />);
    const row = firstThreadRow();
    const thread = threadOf(row);
    const before = useAppStore.getState().agentThreads.length;
    rightClick(row);

    fireEvent.click(screen.getByTestId('agents-thread-ctx-delete'));

    expect(await screen.findByTestId('thread-delete-confirm')).toBeInTheDocument();
    expect(useAppStore.getState().agentThreads).toHaveLength(before);
    expect(useAppStore.getState().agentThreads.some((th) => th.id === thread.id)).toBe(true);
  });

  it('Open selects the thread like a click on the row', async () => {
    render(<AgentsView />);
    const rows = screen.getAllByTestId(/^agents-thread-row-/);
    const other = rows.find((row) => !row.hasAttribute('aria-current'))!;
    rightClick(other);

    fireEvent.click(screen.getByTestId('agents-thread-ctx-open'));

    await waitFor(() => expect(screen.getByTestId(other.getAttribute('data-testid')!)).toHaveAttribute('aria-current', 'true'));
  });

  it('gives a row in rename mode no menu: its field keeps the system menu', async () => {
    render(<AgentsView />);
    const row = firstThreadRow();
    fireEvent.click(within(row).getByTestId('thread-rename'));
    const input = await screen.findByTestId('thread-rename-input');

    const event = rightClick(input);

    expect(event.defaultPrevented).toBe(false);
    expect(screen.queryByTestId('agents-thread-context-menu')).toBeNull();
  });

  it('opens from the keyboard (Shift+F10) and the focus returns to the row on Escape', async () => {
    render(<AgentsView />);
    const row = firstThreadRow();
    row.focus();

    fireEvent.keyDown(row, { key: 'F10', shiftKey: true });
    expect(screen.getByTestId('agents-thread-context-menu')).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId('agents-thread-ctx-open'), { key: 'Escape' });

    expect(screen.queryByTestId('agents-thread-context-menu')).toBeNull();
    expect(row).toHaveFocus();
  });

  it('opens on a long press as a sheet on the phone, and the release click does not open the thread', async () => {
    setViewport(390, 844);
    render(<AgentsView compact />);
    fireEvent.click(await screen.findByTestId('agents-mobile-threads-btn'));
    const sheet = await screen.findByTestId('agents-mobile-threads-sheet');
    const row = within(sheet).getAllByTestId(/^agents-thread-row-/)[0]!;
    // Only after the awaits: `findBy` hangs while the timers are faked.
    useLongPressTimers();

    longPress(row);
    fireEvent.click(row);

    expect(screen.getByTestId('agents-thread-context-menu')).toHaveAttribute('data-placement', 'sheet');
    // The threads sheet stays open: the click that ended the long press was swallowed.
    expect(screen.getByTestId('agents-mobile-threads-sheet')).toBeInTheDocument();
  });
});
