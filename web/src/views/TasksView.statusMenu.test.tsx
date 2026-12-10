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
    expect(checkbox).toHaveAttribute('aria-haspopup', 'menu');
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
});
