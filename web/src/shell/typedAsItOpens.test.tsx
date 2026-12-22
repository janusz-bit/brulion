import { act, fireEvent, waitFor } from '@testing-library/react';
import { lazy, Suspense, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { CommandPalette } from './CommandPalette';
import { TaskDependencyDialog } from './TaskDependencyDialog';

/**
 * A window with a text field opens empty, and what is typed the moment it is there stays. Both
 * windows here can appear outside an event (the palette's chunk came, the task's page was read):
 * React then runs a `useEffect` later, and a reset in it erased the text typed until then.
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
    useAppStore.setState({ paletteOpen: false });
  });
  host.remove();
});

const fieldOf = (selector: string) => document.querySelector<HTMLInputElement>(selector);

/** Waits for the field, types `text` into it at the moment it appears, and lets React finish. */
async function typeAsItAppears(selector: string, text: string, open: () => void): Promise<void> {
  let typed = false;
  const observer = new MutationObserver(() => {
    const input = fieldOf(selector);
    if (!input || typed) return;
    typed = true;
    fireEvent.input(input, { target: { value: text } });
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
  it('stays in the command palette, whose chunk came after the shortcut; it opens empty again', async () => {
    const Palette = lazy(async () => {
      await new Promise<void>((resolve) => setTimeout(resolve, 5));
      return { default: CommandPalette };
    });
    useAppStore.setState({ paletteOpen: true });
    await typeAsItAppears('.palette-input', 'dziennik zdarzeń', () => {
      root.render(
        <Suspense fallback={null}>
          <Palette />
        </Suspense>,
      );
    });
    expect(fieldOf('.palette-input')?.value).toBe('dziennik zdarzeń');

    useAppStore.setState({ paletteOpen: false });
    await waitFor(() => expect(fieldOf('.palette-input')).toBeNull());
    useAppStore.setState({ paletteOpen: true });
    await waitFor(() => expect(fieldOf('.palette-input')?.value).toBe(''));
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
