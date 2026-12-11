import { act, fireEvent, screen, within } from '@testing-library/react';
import { flushSync } from 'react-dom';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ExtensionSourceModal } from './SettingsM7Dialogs';

const SOURCE = '-- Nawyki\nreturn { name = "Nawyki", żółw = true }';

function dialogProps(over: Partial<Parameters<typeof ExtensionSourceModal>[0]> = {}) {
  return {
    open: true,
    extensionId: 'ext-habits',
    name: 'Nawyki',
    builtIn: true,
    customized: false,
    initialSource: SOURCE,
    error: null,
    saving: false,
    onSave: vi.fn(async () => true),
    onRestore: vi.fn(async () => undefined),
    onClose: vi.fn(),
    ...over,
  };
}

describe('the extension source dialog', () => {
  let root: Root | null = null;
  let host: HTMLElement | null = null;

  afterEach(() => {
    act(() => root?.unmount());
    host?.remove();
    root = null;
    host = null;
  });

  function mount(node: React.ReactNode) {
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
    act(() => root!.render(node));
  }

  it('keeps an edit made the moment it opened', () => {
    const closed = dialogProps({ open: false, initialSource: '' });
    mount(<ExtensionSourceModal {...closed} />);

    // The dialog opens with the source it was given. Nothing here gives React a turn to run
    // its effects before the first edit: a user (or a test) may be that quick.
    const opened = dialogProps();
    flushSync(() => root!.render(<ExtensionSourceModal {...opened} />));
    const dialog = screen.getByTestId('extension-source-modal');
    const textarea = within(dialog).getByTestId('extension-source-textarea') as HTMLTextAreaElement;
    expect(textarea.value).toBe(SOURCE);

    fireEvent.change(textarea, { target: { value: `${SOURCE}\n-- zmienione` } });
    expect(textarea.value).toBe(`${SOURCE}\n-- zmienione`);

    // Closing with that edit asks before it throws it away.
    fireEvent.click(within(dialog).getByRole('button', { name: /close|zamknij/i }));
    expect(within(dialog).getByTestId('extension-source-discard')).toBeInTheDocument();
    expect(opened.onClose).not.toHaveBeenCalled();
  });

  it('takes a new source from outside, and forgets a question it was asking', () => {
    const first = dialogProps();
    mount(<ExtensionSourceModal {...first} />);
    const dialog = screen.getByTestId('extension-source-modal');
    const textarea = within(dialog).getByTestId('extension-source-textarea') as HTMLTextAreaElement;
    fireEvent.change(textarea, { target: { value: 'własna wersja' } });
    fireEvent.click(within(dialog).getByRole('button', { name: /close|zamknij/i }));
    expect(within(dialog).getByTestId('extension-source-discard')).toBeInTheDocument();

    // "Restore built-in" from the list replaces the source under the open dialog.
    act(() => root!.render(<ExtensionSourceModal {...dialogProps({ initialSource: '-- wbudowane' })} />));
    expect(textarea.value).toBe('-- wbudowane');
    expect(within(dialog).queryByTestId('extension-source-discard')).not.toBeInTheDocument();
    expect(within(dialog).getByTestId('extension-source-save')).toBeDisabled();
  });
});
