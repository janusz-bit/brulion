import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AiWritingArgs, AiWritingResultDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { loadLanguage } from '@/i18n';
import { readStylesheet } from '@/test/stylesheets';
import { WritingDialog } from './WritingDialog';

const CONFIG = {
  provider: 'openai' as const,
  model: 'gpt-4o-mini',
  effectiveModel: 'gpt-4o-mini',
  baseUrl: '',
  hasApiKey: true,
  systemPrompt: '',
};

/** An answer: `replacement` is what Rust worked out for "Replace" (the dialog only writes it). */
function ok(result: string, replacement: string = result): AiWritingResultDto {
  return {
    ok: true,
    configured: true,
    result,
    replacement,
    diff: [{ kind: 'added', text: result }],
    model: 'gpt-4o-mini',
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

function openDialog(
  runWritingAssistant: (p: AiWritingArgs, o?: { signal?: AbortSignal }) => Promise<AiWritingResultDto>,
  sourceText = 'Zażółć gęślą jaźń',
) {
  const closeWritingDialog = vi.fn(() => useAppStore.setState({ writingDialog: null }));
  useAppStore.setState({
    language: 'pl',
    aiConfig: CONFIG,
    aiConfigHydrated: true,
    aiConfigLoading: false,
    runWritingAssistant: vi.fn(runWritingAssistant),
    closeWritingDialog,
    writingDialog: {
      open: true,
      sourceText,
      scope: 'block',
      onApplyReplace: vi.fn(),
      onApplyInsertBelow: vi.fn(),
    },
  });
  render(<WritingDialog />);
  return { closeWritingDialog, run: useAppStore.getState().runWritingAssistant as ReturnType<typeof vi.fn> };
}

const press = (key: string) => fireEvent.keyDown(document, { key });

describe('WritingDialog', () => {
  beforeEach(() => {
    useAppStore.setState({ writingDialog: null });
  });
  afterEach(() => {
    useAppStore.setState({ writingDialog: null, language: 'en' });
  });

  describe('preset row', () => {
    it('wraps and never scrolls, fades or hides a chip behind a scrollbar', () => {
      const css = readStylesheet('editor-outliner.css').replace(/\/\*[\s\S]*?\*\//g, '');
      const rule = css.match(/\.writing-dialog__presets\s*\{([^}]*)\}/);
      expect(rule, 'rule of .writing-dialog__presets').not.toBeNull();
      const body = rule![1]!;
      expect(body).toMatch(/flex-wrap:\s*wrap/);
      expect(body).not.toMatch(/overflow/);
      expect(body).not.toMatch(/mask-image/);
      expect(body).not.toMatch(/nowrap/);
    });

    it('offers all six presets as buttons', () => {
      openDialog(async () => ok('x'));
      for (const id of ['shorter', 'clearer', 'grammar', 'formal', 'casual', 'translate']) {
        expect(screen.getByTestId(`writing-preset-${id}`).tagName).toBe('BUTTON');
      }
    });
  });

  describe('what is sent', () => {
    it('sends the preset, the target language and the instruction together', async () => {
      const { run } = openDialog(async () => ok('Gut.'));
      fireEvent.click(screen.getByTestId('writing-preset-translate'));
      fireEvent.change(screen.getByTestId('writing-translate-lang'), {
        target: { value: 'German' },
      });
      fireEvent.change(screen.getByTestId('writing-instruction'), {
        target: { value: ' Użyj oficjalnego rejestru ' },
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      expect(run).toHaveBeenCalledTimes(1);
      expect(run.mock.calls[0]![0]).toMatchObject({
        action: 'rewrite',
        preset: 'translate',
        targetLanguage: 'German',
        instruction: 'Użyj oficjalnego rejestru',
        text: 'Zażółć gęślą jaźń',
      });
    });

    it('sends a preset that runs at once together with the typed instruction', async () => {
      const { run } = openDialog(async () => ok('Krótko.'));
      fireEvent.change(screen.getByTestId('writing-instruction'), {
        target: { value: 'zachowaj nazwy' },
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      expect(run.mock.calls[0]![0]).toMatchObject({
        preset: 'shorter',
        instruction: 'zachowaj nazwy',
      });
      expect(run.mock.calls[0]![0].targetLanguage).toBeUndefined();
    });
  });

  describe('focus after an error', () => {
    it('moves to the retry button once it is enabled, and Enter tries again', async () => {
      const answers = [
        Promise.resolve<AiWritingResultDto>({
          ok: false,
          configured: true,
          result: '',
          replacement: '',
          diff: [],
          model: '',
          error: 'the provider had an error (HTTP 500)',
        }),
        Promise.resolve(ok('Działa.')),
      ];
      const { run } = openDialog(() => answers.shift()!);
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      expect(screen.getByTestId('writing-error')).toBeInTheDocument();
      const retry = screen.getByTestId('writing-retry');
      expect(retry).not.toBeDisabled();
      expect(document.activeElement).toBe(retry);

      await act(async () => {
        fireEvent.click(document.activeElement as HTMLElement);
      });
      expect(run).toHaveBeenCalledTimes(2);
      expect(screen.queryByTestId('writing-error')).toBeNull();
    });

    it('also focuses retry when the call throws', async () => {
      openDialog(() => Promise.reject(new Error('socket closed')));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      expect(document.activeElement).toBe(screen.getByTestId('writing-retry'));
    });
  });

  describe('leaving with work in the dialog', () => {
    const ways: Array<[string, () => void]> = [
      ['Esc', () => press('Escape')],
      ['the scrim', () => fireEvent.mouseDown(document.querySelector('.b-modal-backdrop')!)],
      ['the close button', () => fireEvent.click(screen.getByTestId('writing-close'))],
      ['Cancel', () => fireEvent.click(screen.getByTestId('writing-cancel'))],
    ];

    it.each(ways)('asks before %s throws away a typed instruction', (_name, leave) => {
      const { closeWritingDialog } = openDialog(async () => ok('x'));
      fireEvent.change(screen.getByTestId('writing-instruction'), {
        target: { value: 'krócej' },
      });
      act(() => leave());
      expect(closeWritingDialog).not.toHaveBeenCalled();
      expect(screen.getByTestId('writing-discard-confirm')).toHaveTextContent('Odrzucić instrukcję?');
    });

    it.each(ways)('asks before %s throws away a suggestion not yet used', async (_name, leave) => {
      const { closeWritingDialog } = openDialog(async () => ok('Krótko.'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      expect(screen.getByTestId('writing-replace')).not.toBeDisabled();
      act(() => leave());
      expect(closeWritingDialog).not.toHaveBeenCalled();
      expect(screen.getByTestId('writing-discard-confirm')).toHaveTextContent('Odrzucić propozycję?');
    });

    it('names both when both would be lost', async () => {
      openDialog(async () => ok('Krótko.'));
      fireEvent.change(screen.getByTestId('writing-instruction'), { target: { value: 'a' } });
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      act(() => press('Escape'));
      expect(screen.getByTestId('writing-discard-confirm')).toHaveTextContent(
        'Odrzucić instrukcję i propozycję?',
      );
    });

    it('goes back to the work on Esc in the question, then discards on the button', () => {
      const { closeWritingDialog } = openDialog(async () => ok('x'));
      fireEvent.change(screen.getByTestId('writing-instruction'), { target: { value: 'a' } });
      act(() => press('Escape'));
      expect(screen.getByTestId('writing-discard-confirm')).toBeInTheDocument();

      act(() => press('Escape'));
      expect(screen.queryByTestId('writing-discard-confirm')).toBeNull();
      expect(closeWritingDialog).not.toHaveBeenCalled();
      expect(screen.getByTestId('writing-instruction')).toHaveValue('a');

      act(() => press('Escape'));
      fireEvent.click(screen.getByTestId('writing-keep-editing'));
      expect(screen.queryByTestId('writing-discard-confirm')).toBeNull();
      expect(closeWritingDialog).not.toHaveBeenCalled();

      act(() => press('Escape'));
      fireEvent.click(screen.getByTestId('writing-discard'));
      expect(closeWritingDialog).toHaveBeenCalledTimes(1);
    });

    it.each(ways)('closes at once on %s when nothing was typed or generated', (_name, leave) => {
      const { closeWritingDialog } = openDialog(async () => ok('x'));
      act(() => leave());
      expect(closeWritingDialog).toHaveBeenCalledTimes(1);
      expect(screen.queryByTestId('writing-discard-confirm')).toBeNull();
    });

    it('treats a blank instruction as nothing typed', () => {
      const { closeWritingDialog } = openDialog(async () => ok('x'));
      fireEvent.change(screen.getByTestId('writing-instruction'), { target: { value: '  \n ' } });
      act(() => press('Escape'));
      expect(closeWritingDialog).toHaveBeenCalledTimes(1);
    });

    it('closes without a question after Replace uses the suggestion', async () => {
      const { closeWritingDialog } = openDialog(async () => ok('Krótko.'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      fireEvent.click(screen.getByTestId('writing-replace'));
      expect(closeWritingDialog).toHaveBeenCalledTimes(1);
      expect(screen.queryByTestId('writing-discard-confirm')).toBeNull();
    });

    it('stops a streaming answer on Esc first, without a question', async () => {
      const pending = deferred<AiWritingResultDto>();
      const { closeWritingDialog } = openDialog(() => pending.promise);
      fireEvent.change(screen.getByTestId('writing-instruction'), { target: { value: 'a' } });
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      expect(screen.getByTestId('writing-cancel')).toHaveTextContent('Zatrzymaj');
      act(() => press('Escape'));
      expect(closeWritingDialog).not.toHaveBeenCalled();
      expect(screen.queryByTestId('writing-discard-confirm')).toBeNull();
      // The typed instruction is still work: the next Esc asks.
      act(() => press('Escape'));
      expect(screen.getByTestId('writing-discard-confirm')).toBeInTheDocument();
    });
  });

  describe('the question cannot be got past, and a stream is stopped first', () => {
    it('a second press of the close button with the question open does not close the dialog', () => {
      const { closeWritingDialog } = openDialog(async () => ok('x'));
      fireEvent.change(screen.getByTestId('writing-instruction'), { target: { value: 'a' } });
      act(() => fireEvent.click(screen.getByTestId('writing-close')));
      expect(screen.getByTestId('writing-discard-confirm')).toBeInTheDocument();
      // The question is in the footer, so Cancel is not there; the close button is, and presses
      // nothing past the question.
      expect(screen.queryByTestId('writing-cancel')).toBeNull();
      act(() => fireEvent.click(screen.getByTestId('writing-close')));
      act(() => fireEvent.click(screen.getByTestId('writing-close')));
      expect(closeWritingDialog).not.toHaveBeenCalled();
      expect(screen.getByTestId('writing-discard-confirm')).toBeInTheDocument();
      expect(screen.getByTestId('writing-instruction')).toHaveValue('a');
    });

    it('a press on the scrim with the question open goes back to the work, never out', () => {
      const { closeWritingDialog } = openDialog(async () => ok('x'));
      fireEvent.change(screen.getByTestId('writing-instruction'), { target: { value: 'a' } });
      act(() => fireEvent.click(screen.getByTestId('writing-close')));
      act(() => fireEvent.mouseDown(document.querySelector('.b-modal-backdrop')!));
      expect(closeWritingDialog).not.toHaveBeenCalled();
      expect(screen.queryByTestId('writing-discard-confirm')).toBeNull();
      expect(screen.getByTestId('writing-instruction')).toHaveValue('a');
    });

    it('the close button stops an answer that is coming, asks nothing and closes nothing', async () => {
      const pending = deferred<AiWritingResultDto>();
      const { closeWritingDialog } = openDialog(() => pending.promise);
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      expect(screen.getByTestId('writing-cancel')).toHaveTextContent('Zatrzymaj');
      act(() => fireEvent.click(screen.getByTestId('writing-close')));
      expect(screen.getByTestId('writing-cancel')).toHaveTextContent('Anuluj');
      expect(screen.queryByTestId('writing-discard-confirm')).toBeNull();
      expect(closeWritingDialog).not.toHaveBeenCalled();
      // The answer that was stopped is dropped when it arrives.
      await act(async () => {
        pending.resolve(ok('Za późno.'));
        await pending.promise;
      });
      expect(screen.getByTestId('writing-replace')).toBeDisabled();
      // Nothing is in the window: the next close is a close.
      act(() => fireEvent.click(screen.getByTestId('writing-close')));
      expect(closeWritingDialog).toHaveBeenCalledTimes(1);
    });

    it('the scrim and Back stop an answer that is coming too', async () => {
      const pending = deferred<AiWritingResultDto>();
      const { closeWritingDialog } = openDialog(() => pending.promise);
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      act(() => fireEvent.mouseDown(document.querySelector('.b-modal-backdrop')!));
      expect(screen.getByTestId('writing-cancel')).toHaveTextContent('Anuluj');
      expect(closeWritingDialog).not.toHaveBeenCalled();
    });

    it('a suggestion not yet used is still work when a later run fails, and can still be used', async () => {
      const answers = [
        Promise.resolve(ok('Pierwsza propozycja.')),
        Promise.resolve<AiWritingResultDto>({
          ok: false,
          configured: true,
          result: '',
          replacement: '',
          diff: [],
          model: '',
          error: 'the provider had an error (HTTP 500)',
        }),
      ];
      const { closeWritingDialog } = openDialog(() => answers.shift()!);
      const onApply = useAppStore.getState().writingDialog!.onApplyReplace as ReturnType<typeof vi.fn>;
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-retry'));
      });
      expect(screen.getByTestId('writing-error')).toBeInTheDocument();
      expect(screen.getByTestId('writing-earlier-result')).toHaveTextContent('Pierwsza propozycja.');

      act(() => press('Escape'));
      expect(closeWritingDialog).not.toHaveBeenCalled();
      expect(screen.getByTestId('writing-discard-confirm')).toHaveTextContent('Odrzucić propozycję?');
      act(() => press('Escape'));

      fireEvent.click(screen.getByTestId('writing-replace'));
      expect(onApply).toHaveBeenCalledWith('Pierwsza propozycja.');
      expect(closeWritingDialog).toHaveBeenCalledTimes(1);
    });

    it('a stopped run keeps the suggestion before it', async () => {
      const first = Promise.resolve(ok('Pierwsza propozycja.'));
      const second = deferred<AiWritingResultDto>();
      const answers = [first, second.promise];
      openDialog(() => answers.shift()!);
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-retry'));
      });
      act(() => press('Escape'));
      expect(screen.getByTestId('writing-replace')).not.toBeDisabled();
      act(() => press('Escape'));
      expect(screen.getByTestId('writing-discard-confirm')).toHaveTextContent('Odrzucić propozycję?');
    });
  });

  describe('focus after a stop', () => {
    it.each([
      ['Esc', () => press('Escape')],
      ['Stop', () => fireEvent.click(screen.getByTestId('writing-cancel'))],
    ] as Array<[string, () => void]>)('goes to the instruction field after %s when it fell out of the dialog', async (_n, stop) => {
      const pending = deferred<AiWritingResultDto>();
      openDialog(() => pending.promise);
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      // What was pressed is disabled or gone: the focus is on <body>.
      (document.activeElement as HTMLElement | null)?.blur();
      expect(document.activeElement).toBe(document.body);
      await act(async () => {
        stop();
        await new Promise((resolve) => window.requestAnimationFrame(() => resolve(null)));
      });
      expect(document.activeElement).toBe(screen.getByTestId('writing-instruction'));
    });

    it('leaves the focus where it is when it is still inside the dialog', async () => {
      const pending = deferred<AiWritingResultDto>();
      openDialog(() => pending.promise);
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      screen.getByTestId('writing-cancel').focus();
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-cancel'));
        await new Promise((resolve) => window.requestAnimationFrame(() => resolve(null)));
      });
      expect(document.activeElement).toBe(screen.getByTestId('writing-cancel'));
    });
  });

  describe('the dialog fits a short window', () => {
    it('is a flex column part of the modal, so the body scrolls and the footer stays', () => {
      const css = readStylesheet('editor-outliner.css').replace(/\/\*[\s\S]*?\*\//g, '');
      const rule = (selector: string) => {
        const escaped = selector.replace(/[.>*+?^${}()|[\]\\]/g, '\\$&');
        const m = css.match(new RegExp(`(?:^|\\})\\s*${escaped}\\s*\\{([^}]*)\\}`));
        expect(m, `rule of ${selector}`).not.toBeNull();
        return m![1]!;
      };
      const wrapper = rule('.writing-dialog');
      expect(wrapper).toMatch(/display:\s*flex/);
      expect(wrapper).toMatch(/flex-direction:\s*column/);
      expect(wrapper).toMatch(/min-height:\s*0/);
      const body = rule('.writing-dialog__body');
      expect(body).toMatch(/overflow-y:\s*auto/);
      expect(body).toMatch(/min-height:\s*0/);
      expect(body).toMatch(/flex:\s*1 1 auto/);
    });

    it('puts the wrapper class on the element between the modal and its parts', () => {
      openDialog(async () => ok('x'));
      const wrapper = screen.getByTestId('writing-dialog');
      expect(wrapper).toHaveClass('writing-dialog');
      expect(wrapper.parentElement).toHaveClass('b-modal--writing');
      expect(wrapper.querySelector(':scope > .writing-dialog__body')).not.toBeNull();
      expect(wrapper.querySelector(':scope > .writing-dialog__footer')).not.toBeNull();
    });
  });

  describe('a suggestion belongs to the action that made it', () => {
    // Taken while the dialog is open: it clears its state when it closes.
    let applied = { replace: vi.fn(), insert: vi.fn() };
    const capture = () => {
      const dialog = useAppStore.getState().writingDialog!;
      applied = {
        replace: dialog.onApplyReplace as ReturnType<typeof vi.fn>,
        insert: dialog.onApplyInsertBelow as ReturnType<typeof vi.fn>,
      };
    };
    const TEXT = 'Ala ma kota';

    // What Rust works out for "Replace" (`brulion_writing::replacement`, its own table of cases) is
    // written exactly as it comes: the dialog joins nothing by hand.
    it('"Replace" of a continuation writes what Rust joined, as it is', async () => {
      const { closeWritingDialog } = openDialog(async () => ok('i psa.', 'Ala ma kota i psa.'), TEXT);
      capture();
      fireEvent.click(screen.getByTestId('writing-action-continue'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      expect(screen.getByTestId('writing-diff-same')).toHaveTextContent(TEXT);
      expect(screen.getByTestId('writing-diff-add')).toHaveTextContent('i psa.');
      fireEvent.click(screen.getByTestId('writing-replace'));
      expect(applied.replace).toHaveBeenCalledWith('Ala ma kota i psa.');
      expect(closeWritingDialog).toHaveBeenCalledTimes(1);
    });

    it.each([
      ['a list item on its own line', '- Buy milk', '- Buy eggs', '- Buy milk\n- Buy eggs'],
      ['punctuation without a blank', 'Ala ma kota', ', który śpi.', 'Ala ma kota, który śpi.'],
      ['a word after a blank', 'Ala ma kota', 'i psa.', 'Ala ma kota i psa.'],
      ['a selection\'s trailing blank behind the fragment', 'foo ', 'baz', 'foo baz '],
      ['a list item before a selection\'s trailing blank', 'foo ', '- baz', 'foo\n- baz '],
    ])('shows and writes the join of Rust for %s, never one of its own', async (_name, text, fragment, joined) => {
      openDialog(async () => ok(fragment, joined), text);
      capture();
      fireEvent.click(screen.getByTestId('writing-action-continue'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      // The preview is the very text "Replace" writes, the blank or line break of the join included.
      expect(screen.getByTestId('writing-diff-same').parentElement?.textContent).toBe(joined);
      expect(screen.getByTestId('writing-diff-add').textContent).toContain(fragment);
      fireEvent.click(screen.getByTestId('writing-replace'));
      expect(applied.replace).toHaveBeenCalledWith(joined);
    });

    it('"Insert below" of a continuation inserts the fragment alone', async () => {
      openDialog(async () => ok('i psa.', 'Ala ma kota i psa.'), TEXT);
      capture();
      fireEvent.click(screen.getByTestId('writing-action-continue'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      fireEvent.click(screen.getByTestId('writing-insert-below'));
      expect(applied.insert).toHaveBeenCalledWith('i psa.');
      expect(applied.replace).not.toHaveBeenCalled();
    });

    it('a summary can replace the text it sums up, or be inserted', async () => {
      for (const [button, wanted] of [
        ['writing-replace', 'replace'],
        ['writing-insert-below', 'insert'],
      ] as const) {
        openDialog(async () => ok('Krótko o Ali.'), TEXT);
        capture();
        fireEvent.click(screen.getByTestId('writing-action-summarize'));
        await act(async () => {
          fireEvent.click(screen.getByTestId('writing-generate'));
        });
        expect(screen.getByTestId('writing-replace')).not.toBeDisabled();
        fireEvent.click(screen.getByTestId(button));
        expect(applied[wanted]).toHaveBeenCalledWith('Krótko o Ali.');
        cleanup();
      }
    });

    it('a continuation that had nothing to add is said, with nothing to press', async () => {
      const { closeWritingDialog } = openDialog(async () => ok('', TEXT), TEXT);
      capture();
      fireEvent.click(screen.getByTestId('writing-action-continue'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      expect(screen.getByTestId('writing-nothing-to-add')).toHaveTextContent('nic do dodania');
      expect(screen.queryByTestId('writing-error')).toBeNull();
      expect(screen.getByTestId('writing-replace')).toBeDisabled();
      expect(screen.getByTestId('writing-insert-below')).toBeDisabled();
      expect(applied.replace).not.toHaveBeenCalled();
      expect(closeWritingDialog).not.toHaveBeenCalled();
      // Nothing was made: closing asks nothing about it.
      act(() => press('Escape'));
      expect(closeWritingDialog).toHaveBeenCalledTimes(1);
    });

    it('a rewrite or a summary with nothing in it is an error, not "nothing to add"', async () => {
      for (const action of ['writing-action-rewrite', 'writing-action-summarize']) {
        openDialog(async () => ok('  ', ''), TEXT);
        fireEvent.click(screen.getByTestId(action));
        await act(async () => {
          fireEvent.click(screen.getByTestId('writing-instruction'));
          fireEvent.change(screen.getByTestId('writing-instruction'), { target: { value: 'x' } });
          fireEvent.click(screen.getByTestId('writing-generate'));
        });
        expect(screen.getByTestId('writing-error')).toHaveTextContent('dostawca AI zwrócił pustą odpowiedź');
        expect(screen.queryByTestId('writing-nothing-to-add')).toBeNull();
        cleanup();
      }
    });

    it('a request that was stopped on a current ticket ends quietly, not as a red error', async () => {
      const answers = [
        Promise.resolve(ok('Pierwsza propozycja.')),
        Promise.resolve<AiWritingResultDto>({
          ok: false,
          configured: true,
          result: '',
          replacement: '',
          diff: [],
          model: '',
          error: 'aborted',
        }),
      ];
      openDialog(() => answers.shift()!, TEXT);
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-retry'));
      });
      expect(screen.queryByTestId('writing-error')).toBeNull();
      // What was there before stays and can be used.
      expect(screen.getByTestId('writing-replace')).not.toBeDisabled();
      expect(screen.getByTestId('writing-cancel')).toHaveTextContent('Anuluj');
    });

    it('without an earlier suggestion a stopped request leaves the window as it was', async () => {
      openDialog(
        async () => ({ ok: false, configured: true, result: '', replacement: '', diff: [], model: '', error: 'aborted' }),
        TEXT,
      );
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      expect(screen.queryByTestId('writing-error')).toBeNull();
      expect(screen.getByTestId('writing-replace')).toBeDisabled();
      expect(screen.getByTestId('writing-cancel')).toHaveTextContent('Anuluj');
    });

    it('the continuation kept beside the error of a failed rewrite is still a continuation', async () => {
      const answers = [
        Promise.resolve(ok('i psa.', 'Ala ma kota i psa.')),
        Promise.resolve<AiWritingResultDto>({
          ok: false,
          configured: true,
          result: '',
          replacement: '',
          diff: [],
          model: '',
          error: 'the provider had an error (HTTP 500)',
        }),
      ];
      const { closeWritingDialog } = openDialog(() => answers.shift()!, TEXT);
      capture();
      fireEvent.click(screen.getByTestId('writing-action-continue'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      fireEvent.click(screen.getByTestId('writing-action-rewrite'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      expect(screen.getByTestId('writing-error')).toBeInTheDocument();
      expect(screen.getByTestId('writing-earlier-result')).toHaveTextContent('i psa.');
      expect(screen.getByTestId('writing-replace')).not.toBeDisabled();
      fireEvent.click(screen.getByTestId('writing-replace'));
      // What Rust joined for the continuation, never the fragment in the text's place.
      expect(applied.replace).toHaveBeenCalledWith('Ala ma kota i psa.');
      expect(closeWritingDialog).toHaveBeenCalledTimes(1);
    });

    it('a rewrite kept beside the error of a failed continuation replaces as a rewrite', async () => {
      const answers = [
        Promise.resolve(ok('Ala ma psa.')),
        Promise.resolve<AiWritingResultDto>({
          ok: false,
          configured: true,
          result: '',
          replacement: '',
          diff: [],
          model: '',
          error: 'x',
        }),
      ];
      openDialog(() => answers.shift()!, TEXT);
      capture();
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      fireEvent.click(screen.getByTestId('writing-action-continue'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      fireEvent.click(screen.getByTestId('writing-replace'));
      expect(applied.replace).toHaveBeenCalledWith('Ala ma psa.');
    });
  });

  describe('another opening of the dialog starts from nothing', () => {
    it('does not carry a suggestion, an instruction or a running answer to another block with the same text', async () => {
      const pending = deferred<AiWritingResultDto>();
      const answers = [Promise.resolve(ok('Pierwsza.')), pending.promise];
      const { run } = openDialog(() => answers.shift()!);
      fireEvent.change(screen.getByTestId('writing-instruction'), { target: { value: 'krócej' } });
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-generate'));
      });
      expect(screen.getByTestId('writing-replace')).not.toBeDisabled();
      // A run is going when another block's dialog opens, with the very same text.
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-retry'));
      });
      const first = run.mock.calls[1]![1]!.signal as AbortSignal;
      expect(first.aborted).toBe(false);
      const replaceOfOther = vi.fn();
      await act(async () => {
        useAppStore.setState({
          writingDialog: {
            open: true,
            blockId: 'b-2',
            sourceText: 'Zażółć gęślą jaźń',
            scope: 'block',
            onApplyReplace: replaceOfOther,
          },
        });
      });
      expect(first.aborted).toBe(true);
      expect(screen.getByTestId('writing-instruction')).toHaveValue('');
      expect(screen.getByTestId('writing-replace')).toBeDisabled();
      expect(screen.getByTestId('writing-cancel')).toHaveTextContent('Anuluj');
      // The answer of the first block's run arrives late: nothing of it is shown.
      await act(async () => {
        pending.resolve(ok('Spóźniona odpowiedź.'));
        await pending.promise;
      });
      expect(screen.getByTestId('writing-replace')).toBeDisabled();
      expect(screen.queryByText('Spóźniona odpowiedź.')).toBeNull();
      expect(replaceOfOther).not.toHaveBeenCalled();
    });
  });

  describe('the request ends when the work does', () => {
    const signalOf = (run: ReturnType<typeof vi.fn>, call = 0) =>
      run.mock.calls[call]![1]!.signal as AbortSignal;

    it('"Stop", Esc and closing abort the request in flight', async () => {
      for (const stop of [
        () => fireEvent.click(screen.getByTestId('writing-cancel')),
        () => press('Escape'),
        () => fireEvent.click(screen.getByTestId('writing-close')),
      ]) {
        const pending = deferred<AiWritingResultDto>();
        const { run } = openDialog(() => pending.promise);
        await act(async () => {
          fireEvent.click(screen.getByTestId('writing-preset-shorter'));
        });
        expect(signalOf(run).aborted).toBe(false);
        act(() => stop());
        expect(signalOf(run).aborted).toBe(true);
        cleanup();
      }
    });

    it('a new run ends the one before it, and closing the dialog ends the last', async () => {
      const answers = [Promise.resolve(ok('x')), deferred<AiWritingResultDto>().promise];
      const { run } = openDialog(() => answers.shift()!);
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-retry'));
      });
      expect(signalOf(run, 0).aborted).toBe(true);
      expect(signalOf(run, 1).aborted).toBe(false);
      act(() => useAppStore.setState({ writingDialog: null }));
      expect(signalOf(run, 1).aborted).toBe(true);
    });
  });

  describe('what the window says about a failure', () => {
    const failing = (error: string): AiWritingResultDto => ({
      ok: false,
      configured: true,
      result: '',
      replacement: '',
      diff: [],
      model: '',
      error,
    });

    it.each([
      ['pl', 'not_available', 'pomoc w pisaniu nie jest tu dostępna'],
      ['pl', 'refused', 'model odmówił odpowiedzi'],
      ['pl', 'timeout', 'dostawca AI nie odpowiedział w czasie'],
      ['pl', 'empty_answer', 'dostawca AI zwrócił pustą odpowiedź'],
      ['pl', 'notebook_not_open', 'notatnik nie jest jeszcze otwarty'],
      ['pl', 'provider_no_answer', 'dostawca AI nie odpowiedział'],
      ['de', 'refused', 'das Modell hat die Antwort verweigert'],
      ['de', 'not_available', 'die Schreibhilfe ist hier nicht verfügbar'],
      ['en', 'refused', 'the model declined to answer'],
    ] as const)('words the code %s/%s in the interface language', async (language, code, text) => {
      await loadLanguage(language);
      openDialog(async () => failing(code));
      await act(async () => {
        useAppStore.setState({ language });
      });
      await act(async () => {
        fireEvent.click(screen.getByTestId(`writing-preset-shorter`));
      });
      const message = screen.getByTestId('writing-error').textContent ?? '';
      expect(message).toContain(text);
      // No code and no English sentence of the code's own is shown in the other languages.
      expect(message).not.toContain(code);
    });

    it('shows the provider\'s own message as it is', async () => {
      openDialog(async () => failing('AI endpoint HTTP 429: za dużo zapytań'));
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      expect(screen.getByTestId('writing-error')).toHaveTextContent('AI endpoint HTTP 429: za dużo zapytań');
    });

    it('notes an answer the model cut off, and only that one', async () => {
      const answers = [
        Promise.resolve({ ...ok('Urwane'), cutOff: true }),
        Promise.resolve(ok('Całe.')),
      ];
      openDialog(() => answers.shift()!);
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-preset-shorter'));
      });
      expect(screen.getByTestId('writing-cut-off')).toHaveTextContent('limicie długości modelu');
      await act(async () => {
        fireEvent.click(screen.getByTestId('writing-retry'));
      });
      expect(screen.queryByTestId('writing-cut-off')).toBeNull();
    });
  });
});
