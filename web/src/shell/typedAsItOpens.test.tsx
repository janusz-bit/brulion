import { act, fireEvent, waitFor } from '@testing-library/react';
import { lazy, Suspense, useState, type ComponentType } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { CommandPalette } from './CommandPalette';
import { ShortcutsModal } from './ShortcutsModal';
import { TaskDependencyDialog } from './TaskDependencyDialog';

/**
 * A window with a text field opens empty with the keyboard in it, and what is typed the moment it
 * is there stays. The windows here can appear outside an event (their chunk came, the task's page
 * was read): React then runs a `useEffect` later, and a reset in it erased the text typed until
 * then; a focus moved in the next frame lets the keys before it go elsewhere.
 *
 * Rendered outside `act`, which runs every effect at once and hides the difference.
 */

const scope = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
const noop = () => {};

let host: HTMLElement;
let root: Root;
let actBefore: boolean | undefined;

beforeEach(() => {
  actBefore = scope.IS_REACT_ACT_ENVIRONMENT;
  scope.IS_REACT_ACT_ENVIRONMENT = false;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  scope.IS_REACT_ACT_ENVIRONMENT = actBefore;
  act(() => {
    root.unmount();
    useAppStore.setState({ paletteOpen: false, shortcutsOpen: false });
  });
  host.remove();
});

const fieldOf = (selector: string) => document.querySelector<HTMLInputElement>(selector);

/**
 * Waits for the field, types `text` at the moment it appears — into what has the focus, as a
 * keyboard does — and lets React finish.
 */
async function typeAsItAppears(selector: string, text: string, open: () => void): Promise<void> {
  let typed = false;
  const observer = new MutationObserver(() => {
    if (!fieldOf(selector) || typed) return;
    typed = true;
    const focused = document.activeElement;
    if (focused instanceof HTMLInputElement) fireEvent.input(focused, { target: { value: text } });
  });
  observer.observe(document.body, { childList: true, subtree: true });
  try {
    open();
    await waitFor(() => expect(typed).toBe(true));
    await new Promise<void>((resolve) => setTimeout(resolve, 50));
  } finally {
    observer.disconnect();
  }
}

describe('text typed the moment a window appears', () => {
  it.each<[string, ComponentType, 'paletteOpen' | 'shortcutsOpen', string]>([
    ['the command palette', CommandPalette, 'paletteOpen', '.b-modal--palette .palette-input'],
    ['the keyboard shortcuts', ShortcutsModal, 'shortcutsOpen', '.palette-input'],
  ])('stays in %s, whose chunk came after the shortcut; it opens empty again', async (_, Window, flag, field) => {
    const LazyWindow = lazy(async () => {
      await new Promise<void>((resolve) => setTimeout(resolve, 5));
      return { default: Window };
    });
    useAppStore.setState({ [flag]: true });
    await typeAsItAppears(field, 'dziennik zdarzeń', () => {
      root.render(
        <Suspense fallback={null}>
          <LazyWindow />
        </Suspense>,
      );
    });
    expect(fieldOf(field)?.value).toBe('dziennik zdarzeń');

    useAppStore.setState({ [flag]: false });
    await waitFor(() => expect(fieldOf(field)).toBeNull());
    useAppStore.setState({ [flag]: true });
    await waitFor(() => expect(fieldOf(field)?.value).toBe(''));
  });

  it('stays in the dependencies dialog opened after a read; it opens empty again', async () => {
    const field = '[data-testid="task-deps-search"]';
    let setOpen: (open: boolean) => void = noop;
    function View() {
      const [open, set] = useState(false);
      setOpen = set;
      return (
        <TaskDependencyDialog
          open={open}
          subjectTitle="Zażółcić gęślą jaźń"
          subjectBlockId="b1"
          currentBlockerIds={[]}
          candidates={[]}
          onAddBlocker={noop}
          onRemoveBlocker={noop}
          onClose={noop}
        />
      );
    }
    root.render(<View />);
    await waitFor(() => expect(setOpen).not.toBe(noop));
    await typeAsItAppears(field, 'żółw', () => setOpen(true));
    expect(fieldOf(field)?.value).toBe('żółw');

    setOpen(false);
    await waitFor(() => expect(fieldOf(field)).toBeNull());
    setOpen(true);
    await waitFor(() => expect(fieldOf(field)?.value).toBe(''));
  });
});
