import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AiWritingArgs, AiWritingResultDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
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

function ok(result: string): AiWritingResultDto {
  return {
    ok: true,
    configured: true,
    result,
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

function openDialog(runWritingAssistant: (p: AiWritingArgs) => Promise<AiWritingResultDto>) {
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
      sourceText: 'Zażółć gęślą jaźń',
      scope: 'block',
      onApplyReplace: vi.fn(),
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
});
