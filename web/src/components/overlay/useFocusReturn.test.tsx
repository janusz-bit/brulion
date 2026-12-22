import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Modal } from '@/components';
import { BlockMenu } from '@/shell/BlockMenu';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { SpellPopover } from '@/shell/SpellPopover';

/**
 * A block row like the outliner's: its text cannot take the focus, its editor is there only while it
 * is edited and closes when it loses the focus. The menu is opened from it with the right button.
 */
function Row({ surface, editing = false }: { surface: 'block' | 'spell'; editing?: boolean }) {
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  const [edited, setEdited] = useState(editing);
  const close = () => setAt(null);
  return (
    <>
      <div
        className="block-row"
        role="presentation"
        onContextMenu={(e) => setAt({ x: e.clientX, y: e.clientY })}
      >
        <button type="button" className="block-bullet-btn" data-testid="bullet" aria-label="Przybliż" />
        {edited ? (
          <textarea data-testid="editor" defaultValue="Napisałem bląd" onBlur={() => setEdited(false)} />
        ) : (
          <span data-testid="text">Napisałem bląd</span>
        )}
      </div>
      <BlockMenu
        open={surface === 'block' && at !== null}
        anchor={at}
        blockPreview="Napisałem bląd"
        hasExplicitId={false}
        isHeading={false}
        selectedCount={0}
        canMoveUp
        canMoveDown
        canIndent
        canOutdent
        onAction={vi.fn()}
        onClose={close}
      />
      <SpellPopover
        open={surface === 'spell' && at !== null}
        anchor={at}
        word="bląd"
        loadSuggestions={() => new Promise(() => {})}
        onApplySuggestion={vi.fn()}
        onAddToDictionary={vi.fn()}
        onIgnore={vi.fn()}
        onMoreBlockActions={vi.fn()}
        onClose={close}
      />
    </>
  );
}

const TEST_ID = { block: 'block-menu', spell: 'spell-popover' } as const;

describe('useFocusReturn after a menu opened with the right button', () => {
  beforeEach(resetOverlayStackForTests);
  afterEach(() => {
    cleanup();
    resetOverlayStackForTests();
  });

  for (const surface of ['block', 'spell'] as const) {
    it(`${surface}: with the focus nowhere, Escape puts it in the row that was pressed`, () => {
      render(<Row surface={surface} />);
      expect(document.body).toHaveFocus();
      fireEvent.contextMenu(screen.getByTestId('text'));
      const menu = screen.getByTestId(TEST_ID[surface]);
      expect(menu.contains(document.activeElement)).toBe(true);
      fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
      expect(screen.queryByTestId(TEST_ID[surface])).toBeNull();
      expect(screen.getByTestId('bullet')).toHaveFocus();
    });

    it(`${surface}: the row's editor closes as the menu takes the focus, and Escape keeps the row`, () => {
      render(<Row surface={surface} editing />);
      const editor = screen.getByTestId('editor');
      editor.focus();
      fireEvent.contextMenu(editor);
      expect(editor.isConnected).toBe(false);
      fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
      expect(screen.getByTestId('bullet')).toHaveFocus();
    });
  }

  it('an overlay opened by another one gives the focus back to what that one could not', () => {
    // The start screen makes the page under it inert as the switcher that opened it closes; jsdom
    // knows no `inert`, a disabled button refuses the focus the same way.
    const page = (open: 'switcher' | 'start' | null) => (
      <>
        <button type="button" data-testid="opener" disabled={open === 'start'}>
          Notatnik
        </button>
        <Modal open={open === 'switcher'} onClose={vi.fn()} ariaLabel="Notatniki">
          <button type="button">Ekran startowy</button>
        </Modal>
        <Modal open={open === 'start'} onClose={vi.fn()} ariaLabel="Ekran startowy">
          <button type="button">Zamknij</button>
        </Modal>
      </>
    );
    const { rerender } = render(page(null));
    screen.getByTestId('opener').focus();
    rerender(page('switcher'));
    const go = screen.getByRole('button', { name: 'Ekran startowy' });
    fireEvent.pointerDown(go);
    go.focus();
    rerender(page('start'));
    rerender(page(null));
    expect(screen.getByTestId('opener')).toHaveFocus();
  });

  it('takes no old press for the opener of what a key opened', () => {
    render(<Row surface="block" />);
    fireEvent.pointerDown(screen.getByTestId('bullet'));
    fireEvent.keyDown(document.body, { key: 'k', ctrlKey: true });
    // A menu that opens now was not opened by that press.
    const { rerender } = render(<SpellPopoverFrom open={false} />);
    rerender(<SpellPopoverFrom open />);
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    rerender(<SpellPopoverFrom open={false} />);
    expect(document.body).toHaveFocus();
  });
});

function SpellPopoverFrom({ open }: { open: boolean }) {
  return (
    <SpellPopover
      open={open}
      anchor={{ x: 10, y: 10 }}
      word="bląd"
      loadSuggestions={() => new Promise(() => {})}
      onApplySuggestion={vi.fn()}
      onAddToDictionary={vi.fn()}
      onIgnore={vi.fn()}
      onMoreBlockActions={vi.fn()}
      onClose={vi.fn()}
    />
  );
}
