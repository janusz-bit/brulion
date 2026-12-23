import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AiWritingResultDto, ReplacePreviewResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { GlobalReplaceModal } from './GlobalReplaceModal';
import { WritingDialog } from './WritingDialog';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe('latest-wins component races', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('GlobalReplaceModal drops a stale preview response and stale rejection when the query changes', async () => {
    const first = deferred<ReplacePreviewResult>();
    const second = deferred<ReplacePreviewResult>();
    const previewReplace = vi
      .fn()
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);

    useAppStore.setState({
      globalReplaceOpen: true,
      previewReplace,
      language: 'pl',
    });

    render(<GlobalReplaceModal />);
    const findInput = screen.getAllByRole('textbox')[0]!;

    fireEvent.change(findInput, { target: { value: 'stare' } });
    await act(async () => {
      vi.advanceTimersByTime(120);
    });
    expect(previewReplace).toHaveBeenCalledTimes(1);

    fireEvent.change(findInput, { target: { value: 'nowe' } });
    await act(async () => {
      vi.advanceTimersByTime(120);
    });
    expect(previewReplace).toHaveBeenCalledTimes(2);

    await act(async () => {
      second.resolve({
        totalMatches: 2,
        files: [
          {
            pageId: 'nowa.md',
            pageTitle: 'Nowa notatka: zażółć gęślą jaźń',
            count: 2,
            hash: 'h',
            samples: [],
          },
        ],
      });
      await Promise.resolve();
    });
    expect(screen.getByText('Nowa notatka: zażółć gęślą jaźń')).toBeTruthy();

    await act(async () => {
      first.resolve({
        totalMatches: 9,
        files: [
          {
            pageId: 'stara.md',
            pageTitle: 'Stary wynik nie może nadpisać',
            count: 9,
            hash: 'h',
            samples: [],
          },
        ],
      });
      await Promise.resolve();
    });
    expect(screen.getByText('Nowa notatka: zażółć gęślą jaźń')).toBeTruthy();
    expect(screen.queryByText('Stary wynik nie może nadpisać')).toBeNull();

    // Clearing the query invalidates any in-flight rejection so no stale error banner appears.
    const third = deferred<ReplacePreviewResult>();
    previewReplace.mockReturnValueOnce(third.promise);
    fireEvent.change(findInput, { target: { value: 'błędne' } });
    await act(async () => {
      vi.advanceTimersByTime(120);
    });
    fireEvent.change(findInput, { target: { value: '' } });

    await act(async () => {
      third.reject(new Error('Stary błąd zapytania'));
      await Promise.resolve();
    });
    expect(screen.queryByTestId('replace-error')).toBeNull();
  });

  it('WritingDialog drops a superseded generation response after Stop is clicked', async () => {
    const first = deferred<AiWritingResultDto>();
    const second = deferred<AiWritingResultDto>();
    const runWritingAssistant = vi
      .fn()
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);

    useAppStore.setState({
      language: 'pl',
      aiConfig: {
        provider: 'openai',
        model: 'gpt-4o-mini',
        effectiveModel: 'gpt-4o-mini',
        baseUrl: '',
        hasApiKey: true,
        systemPrompt: '',
      },
      aiConfigHydrated: true,
      aiConfigLoading: false,
      runWritingAssistant,
      writingDialog: {
        open: true,
        sourceText: 'Zażółć gęślą jaźń',
        scope: 'block',
        onApplyReplace: vi.fn(),
      },
    });

    render(<WritingDialog />);

    fireEvent.click(screen.getByTestId('writing-preset-shorter'));
    expect(runWritingAssistant).toHaveBeenCalledTimes(1);

    // Stop invalidates the in-flight generation; clicking another preset begins a fresh ticket.
    fireEvent.click(screen.getByTestId('writing-cancel'));
    fireEvent.click(screen.getByTestId('writing-preset-clearer'));
    expect(runWritingAssistant).toHaveBeenCalledTimes(2);

    await act(async () => {
      second.resolve({
        ok: true,
        configured: true,
        model: 'gpt-4o-mini',
        result: 'Nowszy wynik: łąka',
        replacement: 'Nowszy wynik: łąka',
        diff: [],
      });
      await Promise.resolve();
    });
    fireEvent.click(screen.getByTestId('writing-diff-toggle-result'));
    expect(screen.getByText(/Nowszy wynik: łąka/)).toBeTruthy();

    await act(async () => {
      first.resolve({
        ok: true,
        configured: true,
        model: 'gpt-4o-mini',
        result: 'Stary wynik nie może wrócić',
        replacement: 'Stary wynik nie może wrócić',
        diff: [],
      });
      await Promise.resolve();
    });
    expect(screen.getByText(/Nowszy wynik: łąka/)).toBeTruthy();
    expect(screen.queryByText(/Stary wynik nie może wrócić/)).toBeNull();
  });
});
