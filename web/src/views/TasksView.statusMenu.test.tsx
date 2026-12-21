import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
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

describe('TasksView task status menu', () => {
  it('opens TaskStatusMenu on right-click of a task checkbox and applies the chosen state', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().addTask('Zadzwonić do księgowej — żółć ąćęłńóśźż');
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    const tasksView = await screen.findByTestId('tasks-view');

    const checkbox = await within(tasksView).findByRole('checkbox', {
      name: /Zadzwonić do księgowej/,
    });
    // A checkbox has no popup: the menu belongs to the context-menu gesture, not to the role.
    expect(checkbox).not.toHaveAttribute('aria-haspopup');
    expect(checkbox).toHaveAttribute('data-task-status', 'todo');
    expect(screen.queryByTestId('task-status-menu')).not.toBeInTheDocument();

    fireEvent.contextMenu(checkbox, { clientX: 120, clientY: 160 });
    const menu = await screen.findByTestId('task-status-menu');
    expect(within(menu).getByTestId('task-status-dependencies')).toBeInTheDocument();

    fireEvent.click(within(menu).getByTestId('task-status-doing'));
    await waitFor(() => expect(screen.queryByTestId('task-status-menu')).not.toBeInTheDocument());
    await waitFor(() =>
      expect(
        within(tasksView).getByRole('checkbox', { name: /Zadzwonić do księgowej/ }),
      ).toHaveAttribute('data-task-status', 'doing'),
    );

    // The right-click did not toggle the task.
    expect(
      within(tasksView).getByRole('checkbox', { name: /Zadzwonić do księgowej/ }),
    ).toHaveAttribute('aria-checked', 'false');
  });

  it('opens the menu on a touch held on the checkbox, without ticking the task', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    const callSpy = vi.spyOn(client, 'call');
    render(<App client={client} />);
    await screen.findByTestId('journal-view');
    await act(async () => {
      await useAppStore.getState().addTask('Podlać paprotkę — źdźbło ąćęłńóśźż');
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    const tasksView = await screen.findByTestId('tasks-view');
    const checkbox = await within(tasksView).findByRole('checkbox', { name: /Podlać paprotkę/ });

    const touch = (type: string) => {
      const event = new MouseEvent(type, { bubbles: true, cancelable: true, clientX: 90, clientY: 120 });
      Object.defineProperty(event, 'pointerId', { value: 3 });
      Object.defineProperty(event, 'pointerType', { value: 'touch' });
      fireEvent(checkbox, event);
    };
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
    try {
      touch('pointerdown');
      act(() => {
        vi.advanceTimersByTime(500);
      });
      touch('pointerup');
      // The release's click is swallowed: the long press only opened the menu.
      fireEvent.click(checkbox);
    } finally {
      vi.useRealTimers();
    }
    expect(screen.getByTestId('task-status-menu')).toBeInTheDocument();
    await act(async () => {});
    expect(callSpy).not.toHaveBeenCalledWith('tasks.toggle', expect.anything());
    expect(checkbox).toHaveAttribute('aria-checked', 'false');
    expect(checkbox).toHaveAttribute('data-task-status', 'todo');
  });
});
