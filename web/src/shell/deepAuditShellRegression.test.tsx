import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Modal } from '@/components/Modal';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AppShell } from './AppShell';
import { BlockOutliner } from './BlockOutliner';
import { Inspector } from './Inspector';
import { splitMarkdownSlides } from './SlidesModal';
import { TrayCalendarBody } from './TrayCalendarPopup';

describe('Deep Audit Shell & Editor Regressions', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('BlockItem skipBlurCommitRef: no-op ArrowUp at block 0 does NOT lose typed text on blur', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    const pageId = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    await useAppStore.getState().openPage(pageId);
    const page = useAppStore.getState().activePage!;

    const { container } = render(
      <BlockOutliner pageId={page.id} pageTitle={page.title} blocks={page.blocks} />,
    );

    const firstClickable = container.querySelector<HTMLElement>('.block-content--clickable')!;
    fireEvent.click(firstClickable);
    const textarea = await waitFor(() => {
      const el = container.querySelector<HTMLTextAreaElement>('textarea.block-input');
      expect(el).not.toBeNull();
      return el!;
    });

    // Put caret at offset 0 and press ArrowUp at block 0 (a no-op boundary navigation)
    textarea.setSelectionRange(0, 0);
    fireEvent.keyDown(textarea, { key: 'ArrowUp' });

    // Type new content and blur — edit MUST be committed, not silently dropped!
    fireEvent.change(textarea, { target: { value: 'Preserved after ArrowUp boundary' } });
    fireEvent.blur(textarea);

    await waitFor(() => {
      const updated = useAppStore.getState().activePage?.blocks[0]?.text;
      expect(updated).toBe('Preserved after ArrowUp boundary');
    });
  });

  it('BlockOutliner Ctrl+Z: Escape blurs block and selects it so Ctrl+Z immediately undoes', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    const pageId = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    await useAppStore.getState().openPage(pageId);
    const initialText = useAppStore.getState().activePage!.blocks[0]!.text;

    function StatefulOutliner() {
      const page = useAppStore((s) => s.activePage)!;
      return <BlockOutliner pageId={page.id} pageTitle={page.title} blocks={page.blocks} />;
    }

    const { container } = render(<StatefulOutliner />);
    fireEvent.click(container.querySelector<HTMLElement>('.block-content--clickable')!);

    const textarea = await waitFor(() => {
      const el = container.querySelector<HTMLTextAreaElement>('textarea.block-input');
      expect(el).not.toBeNull();
      return el!;
    });

    fireEvent.change(textarea, { target: { value: 'Edited before Escape' } });
    fireEvent.keyDown(textarea, { key: 'Escape' });

    // Wait for commit after Escape blur
    await waitFor(() => {
      expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe('Edited before Escape');
    });

    // Now press Ctrl+Z at outliner/window level — must undo back to initialText!
    fireEvent.keyDown(window, { key: 'z', ctrlKey: true });

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.blocks[0]?.text).toBe(initialText);
    });
  });

  it('Modal moves focus inside on open and preserves focus restoration across inline onClose re-renders', () => {
    function Harness() {
      const [open, setOpen] = useState(false);
      const [tick, setTick] = useState(0);
      return (
        <div>
          <button type="button" data-testid="trigger-btn" onClick={() => setOpen(true)}>
            Open
          </button>
          <Modal
            open={open}
            onClose={() => setOpen(false)}
            onEscape={() => false}
            ariaLabel="Test dialog"
          >
            <button type="button" data-testid="bump-btn" onClick={() => setTick((n) => n + 1)}>
              Bump {tick}
            </button>
            <button type="button" data-testid="close-btn" onClick={() => setOpen(false)}>
              Close
            </button>
          </Modal>
        </div>
      );
    }

    render(<Harness />);
    const trigger = screen.getByTestId('trigger-btn');
    trigger.focus();
    expect(document.activeElement).toBe(trigger);

    fireEvent.click(trigger);
    const dialog = screen.getByRole('dialog');
    expect(dialog.contains(document.activeElement)).toBe(true);

    // Re-render Modal while open with fresh inline onClose/onEscape arrows
    const bumpBtn = screen.getByTestId('bump-btn');
    bumpBtn.focus();
    fireEvent.click(bumpBtn);
    expect(screen.getByTestId('bump-btn')).toHaveTextContent('Bump 1');

    // Closing Modal must restore focus to the original trigger button!
    fireEvent.click(screen.getByTestId('close-btn'));
    expect(document.activeElement).toBe(trigger);
  });

  it('Inspector groups overdue tasks under Overdue (never Tomorrow) and shows empty state for empty local graph', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    const pageId = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
    await useAppStore.getState().openPage(pageId);

    // Force an overdue task into the 'tomorrow' section to ensure Inspector never mislabels it as Tomorrow
    useAppStore.setState({
      inspectorTab: 'day',
      calendarToday: '2026-12-12',
      todaySummary: {
        date: '2026-12-12',
        nextAlarm: null,
        overdueCount: 1,
        waitingAgentsCount: 0,
      },
      taskSections: [
        {
          key: 'tomorrow',
          items: [
            {
              id: 't-overdue',
              text: 'Overdue tax filing',
              done: false,
              overdue: true,
              dueDate: '2026-12-10',
              dueLabel: '2026-12-10',
              pageId,
              pageTitle: 'Tasks',
              section: 'tomorrow',
              status: 'todo',
              tags: [],
            },
            {
              id: 't-real-tomorrow',
              text: 'Tomorrow standup',
              done: false,
              overdue: false,
              dueDate: '2026-12-13',
              dueLabel: '2026-12-13',
              pageId,
              pageTitle: 'Tasks',
              section: 'tomorrow',
              status: 'todo',
              tags: [],
            },
          ],
        },
      ],
    });

    render(<Inspector />);
    const overdueBox = screen.getByTestId('inspector-day-overdue');
    const tomorrowBox = screen.getByTestId('inspector-day-tomorrow');
    expect(within(overdueBox).getByText('Overdue tax filing')).toBeInTheDocument();
    expect(within(tomorrowBox).queryByText('Overdue tax filing')).not.toBeInTheDocument();
    expect(within(tomorrowBox).getByText('Tomorrow standup')).toBeInTheDocument();

    // Switch to Local Graph with empty graph.data response: must NOT fall back to global graph
    const globalNodes = useAppStore.getState().graph.nodes;
    expect(globalNodes.length).toBeGreaterThan(0);

    const callSpy = vi.spyOn(client, 'call').mockImplementation((method, params) => {
      if (method === 'graph.data') {
        return Promise.resolve({ nodes: [], edges: [] }) as never;
      }
      return BrulionClient.prototype.call.call(client, method, params);
    });

    act(() => {
      useAppStore.getState().setInspectorTab('graph');
    });

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'graph.data',
        expect.objectContaining({ centerPageId: pageId }),
      );
      expect(screen.queryByTestId('inspector-local-graph-svg')).not.toBeInTheDocument();
    });
  });

  it('TrayCalendarBody syncs selectedDate when ready transitions to true and keeps independent task undo timers', async () => {
    vi.useFakeTimers();
    const toggleTask = vi.fn().mockResolvedValue(undefined);
    const loadCalendar = vi.fn().mockResolvedValue(undefined);

    useAppStore.setState({
      ready: false,
      calendarToday: '2026-12-07',
      calendarItems: [],
      taskSections: [
        {
          key: 'today',
          items: [
            {
              id: 'task-1',
              text: 'First task',
              done: false,
              dueDate: '2026-12-12',
              pageId: 'p1',
              pageTitle: 'P1',
              section: 'today',
              status: 'todo',
              tags: [],
            },
            {
              id: 'task-2',
              text: 'Second task',
              done: false,
              dueDate: '2026-12-12',
              pageId: 'p1',
              pageTitle: 'P1',
              section: 'today',
              status: 'todo',
              tags: [],
            },
          ],
        },
      ],
      toggleTask,
      loadCalendar,
    } as never);

    const { rerender } = render(<TrayCalendarBody host="modal" />);

    // Transition to ready with real today = 2026-12-12
    act(() => {
      useAppStore.setState({ ready: true, calendarToday: '2026-12-12' });
    });
    rerender(<TrayCalendarBody host="modal" />);

    expect(screen.getByTestId('tray-day-2026-12-12')).toHaveAttribute('aria-selected', 'true');

    // Check task-1, then 500ms later check task-2: task-1's 2000ms timer must NOT be cancelled!
    fireEvent.click(screen.getByTestId('tray-task-toggle-task-1'));
    expect(screen.getByTestId('tray-task-undo-task-1')).toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(500);
    });
    fireEvent.click(screen.getByTestId('tray-task-toggle-task-2'));
    expect(screen.getByTestId('tray-task-undo-task-2')).toBeInTheDocument();

    // Advance 1600ms (total 2100ms for task-1, 1600ms for task-2) -> task-1 hides, task-2 still visible
    act(() => {
      vi.advanceTimersByTime(1600);
    });
    expect(screen.queryByTestId('tray-task-task-1')).not.toBeInTheDocument();
    expect(screen.getByTestId('tray-task-task-2')).toBeInTheDocument();

    // Advance another 500ms -> task-2 hides too
    act(() => {
      vi.advanceTimersByTime(500);
    });
    expect(screen.queryByTestId('tray-task-task-2')).not.toBeInTheDocument();
  });

  it('AppShell Focus Mode Escape ignores open dialogs/inputs and Ctrl+W refuses to close pinned tabs', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);

    const closeTabSpy = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({
      focusMode: true,
      tabs: [
        { id: 'tab-pinned', title: 'Pinned', target: { destination: 'journal' }, pinned: true },
        { id: 'tab-other', title: 'Other', target: { destination: 'tasks' }, pinned: false },
      ],
      activeTabId: 'tab-pinned',
      closeTab: closeTabSpy,
    } as never);

    const { rerender } = render(
      <>
        <AppShell />
        <input data-testid="editor-field" />
        <div role="dialog" data-testid="open-dialog" />
      </>,
    );

    // 1. Escape while a dialog is present in DOM must NOT exit Focus Mode
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useAppStore.getState().focusMode).toBe(true);

    // 2. Unmount dialog via React rerender, focus editable input -> Escape must NOT exit Focus Mode
    rerender(
      <>
        <AppShell />
        <input data-testid="editor-field" />
      </>,
    );
    const input = screen.getByTestId('editor-field');
    input.focus();
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(useAppStore.getState().focusMode).toBe(true);

    // 3. Blur input and press Escape -> NOW Focus Mode exits cleanly
    input.blur();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(useAppStore.getState().focusMode).toBe(false);

    // 4. Ctrl+W on a pinned active tab must NOT call closeTab
    fireEvent.keyDown(window, { key: 'w', ctrlKey: true });
    expect(closeTabSpy).not.toHaveBeenCalled();

    // 5. Switch active tab to unpinned -> Ctrl+W closes it
    act(() => {
      useAppStore.setState({ activeTabId: 'tab-other' });
    });
    fireEvent.keyDown(window, { key: 'w', ctrlKey: true });
    expect(closeTabSpy).toHaveBeenCalledWith('tab-other');
  });

  it('SlidesModal splitMarkdownSlides ignores --- and -- dividers inside fenced code blocks', () => {
    const md = [
      '# Slide 1',
      '```yaml',
      '---',
      'key: value',
      '---',
      '```',
      '',
      '---',
      '',
      '# Slide 2',
      '~~~sql',
      '--',
      'SELECT 1;',
      '~~~',
    ].join('\n');

    const slides = splitMarkdownSlides(md);
    expect(slides).toHaveLength(2);
    expect(slides[0]).toContain('key: value');
    expect(slides[1]).toContain('SELECT 1;');
  });
});
