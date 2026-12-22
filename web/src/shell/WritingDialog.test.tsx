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
});
