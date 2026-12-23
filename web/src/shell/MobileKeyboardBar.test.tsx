import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type EditorBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';
import { detectAutocompleteTrigger } from './EditorAutocomplete';
import { MobileKeyboardBar } from './MobileKeyboardBar';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

interface Recorded {
  method: string;
  params: unknown;
  result: unknown;
}

/**
 * The mock notebook, answering `editor.command` as the Rust shell does where it matters here:
 * each block names the source line it starts on (the mock's source has one block per line).
 */
function recordingTransport(calls: Recorded[]): RpcTransport {
  const base = createMockTransport({ language: 'en' });
  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      let result = await base.call(method, params);
      if (method === 'editor.command') {
        const state = result as RpcResult<'editor.command'>;
        const lines = state.source
          .split('\n')
          .flatMap((text, line) => (text.trim() ? [line] : []));
        result = {
          ...state,
          blocks: state.blocks.map((block: EditorBlock, index) => ({
            ...block,
            line: lines[index],
          })),
        } as RpcResult<M>;
      }
      calls.push({ method, params, result });
      return result;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function lastSource(calls: Recorded[]): string {
  const call = calls.filter((c) => c.method === 'editor.command').at(-1);
  return (call!.result as RpcResult<'editor.command'>).source;
}

function blockInput(): HTMLTextAreaElement {
  const el = document.querySelector<HTMLTextAreaElement>(
    'textarea.block-input:not(.block-input--append)',
  );
  expect(el).not.toBeNull();
  return el!;
}

/** The app on a phone, the first block of today's journal being edited and holding `text`. */
async function editFirstBlock(text: string, calls: Recorded[]) {
  setViewportWidth(390);
  const client = new BrulionClient(recordingTransport(calls));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  fireEvent.click(document.querySelector<HTMLElement>('.block-content--clickable')!);
  const input = await waitFor(() => blockInput());
  act(() => {
    input.focus();
  });
  fireEvent.focusIn(input);
  fireEvent.change(input, { target: { value: text } });
  const bar = await screen.findByTestId('mobile-keyboard-bar');
  return { client, input, bar };
}

describe('MobileKeyboardBar', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    setViewportWidth(1024);
  });

  describe('reminder button', () => {
    function tapReminderAt(now: Date, text: string): string {
      vi.useFakeTimers({ toFake: ['Date'] });
      vi.setSystemTime(now);
      setViewportWidth(390);
      render(
        <div>
          <textarea className="block-input" defaultValue={text} />
          <MobileKeyboardBar />
        </div>,
      );
      const input = document.querySelector<HTMLTextAreaElement>('textarea.block-input')!;
      act(() => {
        input.focus();
      });
      fireEvent.focusIn(input);
      input.setSelectionRange(text.length, text.length);
      fireEvent.click(screen.getByTestId('mkb-reminder'));
      return input.value;
    }

    it('dates the reminder today while 09:00 is still ahead', () => {
      expect(tapReminderAt(new Date(2026, 11, 17, 7, 30), 'Kupić żółty ser ąę')).toBe(
        'Kupić żółty ser ąę ⏰ 2026-12-17 09:00 ',
      );
    });

    it('dates the reminder tomorrow once 09:00 has passed', () => {
      expect(tapReminderAt(new Date(2026, 11, 17, 21, 15), 'Kupić żółty ser ąę')).toBe(
        'Kupić żółty ser ąę ⏰ 2026-12-18 09:00 ',
      );
    });

    it('takes 09:00 sharp as passed and rolls over the year', () => {
      expect(tapReminderAt(new Date(2026, 11, 31, 9, 0), 'Zażółć gęślą jaźń ')).toBe(
        'Zażółć gęślą jaźń ⏰ 2027-01-01 09:00 ',
      );
    });
  });

  describe('bullet button', () => {
    it('cycles a journal bullet between bulleted and numbered without doubling the prefix', async () => {
      const calls: Recorded[] = [];
      const { bar } = await editFirstBlock('Kupić żółty ser ąę', calls);
      const bullet = within(bar).getByTestId('mkb-bullet');
      const line = () =>
        lastSource(calls)
          .split('\n')
          .find((l) => l.includes('Kupić żółty ser ąę'));

      for (const expected of ['1. ', '- ', '1. ', '- ']) {
        fireEvent.click(bullet);
        // The marker is the line's, never the block text's (`- - Kupić` in the note).
        expect(blockInput().value).toBe('Kupić żółty ser ąę');
        await waitFor(() => expect(line()).toMatch(new RegExp(`^${expected}Kupić`)));
        expect(bar.isConnected).toBe(true); // not drawn anew under the finger
        expect(blockInput().value).toBe('Kupić żółty ser ąę');
        expect(lastSource(calls)).not.toContain('- - ');
        expect(lastSource(calls)).not.toContain('- 1. ');
      }
    });

    it('takes over a list marker already typed into the block text', async () => {
      const calls: Recorded[] = [];
      const { bar } = await editFirstBlock('- Kupić żółty ser ąę', calls);
      fireEvent.click(within(bar).getByTestId('mkb-bullet'));
      await waitFor(() =>
        expect(lastSource(calls)).toMatch(/^1\. Kupić żółty ser ąę$/m),
      );
      await waitFor(() => expect(blockInput().value).toBe('Kupić żółty ser ąę'));
    });

    it('gives a document-mode paragraph one marker and takes it away again', async () => {
      const calls: Recorded[] = [];
      setViewportWidth(390);
      const client = new BrulionClient(recordingTransport(calls));
      render(<App client={client} />);
      await screen.findByTestId('journal-view');
      await act(async () => {
        await useAppStore.getState().openPage('page-nocny2');
      });
      await act(async () => {
        await useAppStore.getState().runEditorCommand('page-nocny2', {
          type: 'setMode',
          mode: 'document',
        });
        await useAppStore.getState().runEditorCommand('page-nocny2', {
          type: 'replaceSource',
          source: 'Zażółć gęślą jaźń',
        });
      });
      const pageView = await screen.findByTestId('page-view');
      fireEvent.click(pageView.querySelector<HTMLElement>('.block-content--clickable')!);
      const input = await waitFor(() => blockInput());
      act(() => {
        input.focus();
      });
      fireEvent.focusIn(input);
      const bar = await screen.findByTestId('mobile-keyboard-bar');

      for (const expected of [
        '- Zażółć gęślą jaźń',
        '1. Zażółć gęślą jaźń',
        'Zażółć gęślą jaźń',
        '- Zażółć gęślą jaźń',
      ]) {
        fireEvent.click(within(bar).getByTestId('mkb-bullet'));
        await waitFor(() => expect(lastSource(calls)).toBe(expected));
        await waitFor(() => expect(blockInput().value).toBe('Zażółć gęślą jaźń'));
      }
    });

    it('toggles only the caret line of the Markdown source editor', () => {
      setViewportWidth(390);
      render(
        <div>
          <textarea
            className="page-source-editor"
            defaultValue={'# Zakupy\n- [ ] Kupić żółty ser ąę\nmleko'}
          />
          <MobileKeyboardBar />
        </div>,
      );
      const source = document.querySelector<HTMLTextAreaElement>('textarea.page-source-editor')!;
      act(() => {
        source.focus();
      });
      fireEvent.focusIn(source);
      const bullet = screen.getByTestId('mkb-bullet');
      const caret = source.value.indexOf('żółty');
      source.setSelectionRange(caret, caret);

      fireEvent.click(bullet);
      expect(source.value).toBe('# Zakupy\n1. [ ] Kupić żółty ser ąę\nmleko');
      expect(source.value.slice(source.selectionStart!)).toMatch(/^żółty/);
      fireEvent.click(bullet);
      expect(source.value).toBe('# Zakupy\n- [ ] Kupić żółty ser ąę\nmleko');

      source.setSelectionRange(source.value.length, source.value.length);
      fireEvent.click(bullet);
      expect(source.value).toBe('# Zakupy\n- [ ] Kupić żółty ser ąę\n- mleko');
      fireEvent.click(bullet);
      expect(source.value).toBe('# Zakupy\n- [ ] Kupić żółty ser ąę\n1. mleko');
      fireEvent.click(bullet);
      expect(source.value).toBe('# Zakupy\n- [ ] Kupić żółty ser ąę\nmleko');
    });
  });

  describe('slash and tag buttons (BUG-M4)', () => {
    /** Taps the button with the caret at the end of `text`, as a phone user would after typing. */
    function tapAtEnd(testId: 'mkb-slash' | 'mkb-tag', text: string): HTMLTextAreaElement {
      setViewportWidth(390);
      render(
        <div>
          <textarea className="block-input" defaultValue={text} />
          <MobileKeyboardBar />
        </div>,
      );
      const input = document.querySelector<HTMLTextAreaElement>('textarea.block-input')!;
      act(() => {
        input.focus();
      });
      fireEvent.focusIn(input);
      input.setSelectionRange(text.length, text.length);
      fireEvent.click(screen.getByTestId(testId));
      return input;
    }

    it.each([
      ['mkb-slash', '/', 'slash'],
      ['mkb-tag', '#', 'tag'],
    ] as const)(
      '%s opens its menu after a word or a closing bracket by putting a space first',
      (testId, char, kind) => {
        const input = tapAtEnd(testId, 'Spacer (ąćęłńóśźż)');
        expect(input.value).toBe(`Spacer (ąćęłńóśźż) ${char}`);
        expect(detectAutocompleteTrigger(input.value, input.selectionStart!)?.kind).toBe(kind);
      },
    );

    it.each([
      ['mkb-slash', '/', 'slash'],
      ['mkb-tag', '#', 'tag'],
    ] as const)(
      '%s adds no space at the start, after a space or after a line break',
      (testId, char, kind) => {
        for (const text of ['', 'Zażółć gęślą ', 'pierwsza linia\n']) {
          const input = tapAtEnd(testId, text);
          expect(input.value).toBe(`${text}${char}`);
          expect(detectAutocompleteTrigger(input.value, input.selectionStart!)?.kind).toBe(kind);
          cleanup();
        }
      },
    );

    it('puts the space before the caret after a word and leaves the text behind the caret alone', () => {
      setViewportWidth(390);
      render(
        <div>
          <textarea className="block-input" defaultValue="łódź żółw" />
          <MobileKeyboardBar />
        </div>,
      );
      const input = document.querySelector<HTMLTextAreaElement>('textarea.block-input')!;
      act(() => {
        input.focus();
      });
      fireEvent.focusIn(input);
      input.setSelectionRange(4, 4);
      fireEvent.click(screen.getByTestId('mkb-tag'));
      expect(input.value).toBe('łódź # żółw');
      expect(input.selectionStart).toBe('łódź #'.length);
    });

    it('keeps every button of the bar at least 44px square on touch', () => {
      const css = readStylesheet('android-mobile.css');
      const tokens = readStylesheet('tokens.css');
      expect(tokens).toMatch(/--brulion-touch-target:\s*44px/);
      const rule = css.match(/\.mobile-keyboard-bar__icon-btn\s*\{([^}]*)\}/);
      expect(rule?.[1]).toMatch(/width:\s*(?:44px|var\(--brulion-touch-target\))/);
      expect(rule?.[1]).toMatch(/height:\s*(?:44px|var\(--brulion-touch-target\))/);
    });
  });

  describe('image button', () => {
    const picture = () => new File(['żółć'], 'Zdjęcie żółć.png', { type: 'image/png' });
    const embed = '![[assets/Zdjęcie żółć.png]]';

    function choose(files: File[]) {
      fireEvent.change(screen.getByTestId('mkb-image-input'), { target: { files } });
    }

    it('opens a picture picker and puts the chosen picture into the block', async () => {
      const calls: Recorded[] = [];
      const open = vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
      const { input, bar } = await editFirstBlock('Kupić żółty ser ąę', calls);
      input.setSelectionRange(input.value.length, input.value.length);

      fireEvent.click(within(bar).getByTestId('mkb-image'));
      expect(open).toHaveBeenCalledTimes(1);
      const picker = screen.getByTestId('mkb-image-input');
      expect(picker).toHaveAttribute('accept', 'image/*');
      expect(picker).not.toHaveAttribute('capture');

      choose([picture()]);
      await waitFor(() => expect(blockInput().value).toBe(`Kupić żółty ser ąę ${embed}`));
      const saved = calls.find((c) => c.method === 'page.saveAttachment')!
        .params as RpcParams<'page.saveAttachment'>;
      expect(saved.filename).toBe('Zdjęcie żółć.png');
      expect(saved.base64Data).toBe(Buffer.from('żółć').toString('base64'));
      expect(saved.pageId).toBeUndefined();
      expect(useAppStore.getState().activeDestination).not.toBe('attachments');
    });

    it('keeps the block editor while the picker has the focus', async () => {
      const calls: Recorded[] = [];
      vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
      const { input, bar } = await editFirstBlock('Kupić żółty ser ąę', calls);
      input.setSelectionRange(0, 0);

      fireEvent.click(within(bar).getByTestId('mkb-image'));
      await act(async () => {
        fireEvent.blur(input);
      });
      expect(input.isConnected).toBe(true);

      choose([picture()]);
      await waitFor(() => expect(blockInput().value).toBe(`${embed} Kupić żółty ser ąę`));
    });

    it('keeps the add-a-block row and its text while the picker has the focus', async () => {
      const calls: Recorded[] = [];
      vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
      await editFirstBlock('Kupić żółty ser ąę', calls);
      fireEvent.click(screen.getAllByTestId('outliner-append-trigger')[0]!);
      const row = await screen.findByTestId<HTMLTextAreaElement>('outliner-append-input');
      act(() => {
        row.focus();
      });
      fireEvent.focusIn(row);
      fireEvent.change(row, { target: { value: '- Zapłacić rachunek' } });

      fireEvent.click(screen.getByTestId('mkb-bullet'));
      expect(row.value).toBe('Zapłacić rachunek');

      row.setSelectionRange(row.value.length, row.value.length);
      fireEvent.click(screen.getByTestId('mkb-image'));
      await act(async () => {
        fireEvent.blur(row);
      });
      expect(row.isConnected).toBe(true);
      choose([picture()]);
      await waitFor(() => expect(row.value).toBe(`Zapłacić rachunek ${embed}`));
    });

    it('still puts the picture into the block when its editor was closed meanwhile', async () => {
      const calls: Recorded[] = [];
      vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {});
      const { input, bar } = await editFirstBlock('Kupić żółty ser ąę', calls);
      input.setSelectionRange(input.value.length, input.value.length);

      fireEvent.click(within(bar).getByTestId('mkb-image'));
      // Another block is tapped: the first one's editor goes away.
      fireEvent.click(document.querySelector<HTMLElement>('.block-content--clickable')!);
      await waitFor(() => expect(input.isConnected).toBe(false));

      choose([picture()]);
      await waitFor(() =>
        expect(lastSource(calls)).toContain(`Kupić żółty ser ąę ${embed}`),
      );
      expect(lastSource(calls).split(embed)).toHaveLength(2);
    });
  });

  describe('a field that leaves the page without a focusout', () => {
    // jsdom, like some engines, sends no `focusout` when the focused element is removed.
    function renderWithField(className: string) {
      setViewportWidth(390);
      render(<MobileKeyboardBar />);
      const field = document.createElement('textarea');
      field.className = className;
      field.value = 'Zażółć gęślą jaźń';
      document.body.append(field);
      act(() => {
        field.focus();
      });
      return field;
    }

    const pillHidden = () => document.documentElement.classList.contains('mobile-keyboard-open');

    it('drops the bar and brings the pill back once the block editor is removed', async () => {
      const field = renderWithField('block-input');
      expect(screen.getByTestId('mobile-keyboard-bar')).toBeInTheDocument();
      expect(pillHidden()).toBe(true);

      field.remove();

      await waitFor(() =>
        expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument(),
      );
      expect(pillHidden()).toBe(false);
    });

    it('does so while the focus is on a button of the bar, and while the window has lost it', async () => {
      const field = renderWithField('block-input');
      act(() => {
        screen.getByTestId('mkb-task').focus();
      });
      expect(screen.getByTestId('mobile-keyboard-bar')).toBeInTheDocument();
      fireEvent.blur(window);

      field.remove();

      await waitFor(() =>
        expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument(),
      );
      expect(pillHidden()).toBe(false);
    });

    describe('while the bar waits for the focus to come back', () => {
      beforeEach(() => {
        vi.useFakeTimers({
          toFake: [
            'setTimeout',
            'clearTimeout',
            'requestAnimationFrame',
            'cancelAnimationFrame',
          ],
        });
      });
      afterEach(() => {
        vi.useRealTimers();
      });
      /** Lets the observer see the last change, then `ms` pass. */
      const pass = (ms: number) =>
        act(async () => {
          await Promise.resolve();
          await vi.advanceTimersByTimeAsync(ms);
        });

      it('its buttons do nothing with the field that is gone', async () => {
        const openPicker = vi.spyOn(HTMLInputElement.prototype, 'click');
        const field = renderWithField('block-input');
        field.remove();
        await pass(40);
        const bar = screen.getByTestId('mobile-keyboard-bar');

        fireEvent.click(within(bar).getByTestId('mkb-ai'));
        fireEvent.click(within(bar).getByTestId('mkb-image'));
        fireEvent.click(within(bar).getByTestId('mkb-tag'));

        expect(useAppStore.getState().writingDialog).toBeNull();
        expect(openPicker).not.toHaveBeenCalled();
        expect(field.value).toBe('Zażółć gęślą jaźń');
        await pass(100);
        expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
      });

      it('goes all the same when a button of it takes the focus, or the window changes, meanwhile', async () => {
        const field = renderWithField('block-input');
        field.remove();
        await pass(40);
        act(() => screen.getByTestId('mkb-task').focus());
        act(() => void window.dispatchEvent(new Event('resize')));
        await pass(200);
        expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
        expect(pillHidden()).toBe(false);
      });

      it('a second field drawn anew gets the whole time, not the rest of the first one’s', async () => {
        const first = renderWithField('block-input');
        const bar = screen.getByTestId('mobile-keyboard-bar');
        const drawAnew = (old: HTMLTextAreaElement) => {
          const next = old.cloneNode() as HTMLTextAreaElement;
          old.remove();
          document.body.append(next);
          return next;
        };
        const second = drawAnew(first);
        await pass(40);
        act(() => second.focus());
        await pass(60);
        const third = drawAnew(second);
        await pass(40);
        expect(bar.isConnected).toBe(true);
        act(() => third.focus());
        await pass(200);
        expect(bar.isConnected).toBe(true);
        third.remove();
        await pass(200);
        expect(bar.isConnected).toBe(false);
      });
    });

    it('brings the pill back once a composer of another view is removed', async () => {
      const field = renderWithField('agents-composer__input');
      expect(pillHidden()).toBe(true);

      field.remove();

      await waitFor(() => expect(pillHidden()).toBe(false));
    });

    it('brings the pill back when another view replaces the edited page', async () => {
      const calls: Recorded[] = [];
      const { input } = await editFirstBlock('Kupić żółty ser ąę', calls);
      expect(pillHidden()).toBe(true);

      await act(async () => {
        await useAppStore.getState().navigate({ destination: 'tasks' });
      });
      await screen.findByTestId('tasks-view');

      expect(input.isConnected).toBe(false);
      await waitFor(() =>
        expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument(),
      );
      expect(pillHidden()).toBe(false);
    });
  });

  describe('select blocks button', () => {
    it('is pressed only while the outliner is selecting: Escape releases it', async () => {
      const calls: Recorded[] = [];
      const { input, bar } = await editFirstBlock('Kupić żółty ser ąę', calls);
      const outliner = input.closest<HTMLElement>('.block-outliner')!;

      fireEvent.click(within(bar).getByTestId('mkb-select'));
      expect(outliner).toHaveClass('block-outliner--selection-mode');
      expect(within(bar).getByTestId('mkb-select')).toHaveAttribute('aria-pressed', 'true');

      // Escape in the field selects the block, a second one on the list ends the selection
      // and puts the caret back.
      fireEvent.keyDown(input, { key: 'Escape' });
      const list = await waitFor(() => {
        const el = outliner.querySelector<HTMLElement>('.block-list');
        expect(el).toHaveFocus();
        return el!;
      });
      fireEvent.keyDown(list, { key: 'Escape' });

      const again = await screen.findByTestId('mobile-keyboard-bar');
      expect(outliner).not.toHaveClass('block-outliner--selection-mode');
      expect(within(again).getByTestId('mkb-select')).toHaveAttribute('aria-pressed', 'false');

      // One press turns it on again.
      fireEvent.click(within(again).getByTestId('mkb-select'));
      expect(outliner).toHaveClass('block-outliner--selection-mode');
      expect(within(again).getByTestId('mkb-select')).toHaveAttribute('aria-pressed', 'true');
    });
  });
});
