import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { en } from '@/i18n/en';
import {
  BrulionClient,
  createMockTransport,
  type FlashcardsSettingsDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
} from '@/rpc';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { useAppStore } from '@/store/appStore';
import { SettingsFlashcardsCard } from './SettingsFlashcardsCard';

// The card's cloze switches must redraw the open deck notes at once: the editor's
// `InlineMarkdown` reads the cloze kinds from `useAppStore`'s `flashcardsSettings`, so every
// change the card makes has to land in the store, not only in the card's own state.

const DECK_LINE = '**Zażółć gęślą jaźń** i ==Wisła== i {{Kraków}}';

function clozeKinds(): string[] {
  return Array.from(
    document.querySelectorAll<HTMLElement>('[data-testid="deck-note"] [data-testid="inline-cloze"]'),
  ).map((c) => c.dataset.clozeKind ?? '');
}

function boldText(): string | null {
  return document.querySelector('[data-testid="deck-note"] strong.inline-bold')?.textContent ?? null;
}

function readSaveStatus(): 'idle' | 'saving' | 'saved' | 'error' {
  const el = screen.getByTestId('settings-flashcards-status');
  if (el.classList.contains('sp-save-status--saved')) return 'saved';
  if (el.classList.contains('sp-save-status--error')) return 'error';
  return el.textContent === en.settingsSaving ? 'saving' : 'idle';
}

function renderCardAndDeckNote() {
  return render(
    <>
      <SettingsFlashcardsCard />
      <div data-testid="deck-note">
        <InlineMarkdown text={DECK_LINE} flashcardDeck />
      </div>
    </>,
  );
}

let failSaves: boolean;
let saveCalls: number;
let fittedSettings: Partial<FlashcardsSettingsDto> | null;

beforeEach(() => {
  failSaves = false;
  saveCalls = 0;
  fittedSettings = null;
  const mock = createMockTransport({ language: 'en' });
  const client = new BrulionClient({
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'flashcards.saveSettings') {
        saveCalls += 1;
        if (failSaves) throw new Error('błąd zapisu ustawień fiszek');
      }
      if (method === 'flashcards.stats') {
        // Enough reviews logged for the fit button to be enabled.
        const stats = await mock.call('flashcards.stats', {});
        return { ...stats, loggedReviews: stats.minReviewsForFit + 10 } as RpcResult<M>;
      }
      if (method === 'flashcards.getSettings' && fittedSettings) {
        const base = await mock.call('flashcards.getSettings', {});
        return { ...base, ...fittedSettings } as RpcResult<M>;
      }
      return mock.call(method, params);
    },
    subscribe: (l) => mock.subscribe(l),
  });
  useAppStore.setState({
    client,
    vaultPath: '/vault/fiszki',
    language: 'en',
    flashcardsSettings: null,
  });
});

afterEach(() => {
  cleanup();
  act(() => useAppStore.setState({ client: null, flashcardsSettings: null }));
});

describe('SettingsFlashcardsCard keeps the store’s flashcard settings in step', () => {
  it('puts the loaded settings into the store', async () => {
    // The card alone: no deck note that would load the settings into the store itself.
    render(<SettingsFlashcardsCard />);
    await screen.findByTestId('settings-flashcards-card');
    await waitFor(() => expect(useAppStore.getState().flashcardsSettings).not.toBeNull());
    expect(useAppStore.getState().flashcardsSettings?.clozeBold).toBe(false);
  });

  it('redraws bold in an open deck note as a cloze at once, and back to bold when turned off', async () => {
    renderCardAndDeckNote();
    await screen.findByTestId('settings-flashcards-card');
    // The mock notebook's defaults: highlights on, bold and curly off.
    await waitFor(() => expect(clozeKinds()).toEqual(['highlight']));
    expect(boldText()).toBe('Zażółć gęślą jaźń');

    fireEvent.click(screen.getByTestId('settings-flashcards-clozeBold'));
    await waitFor(() => expect(clozeKinds()).toEqual(['bold', 'highlight']));
    expect(boldText()).toBeNull();
    const bold = document.querySelector<HTMLElement>(
      '[data-testid="deck-note"] [data-cloze-kind="bold"] .inline-cloze__answer',
    );
    expect(bold?.textContent).toBe('Zażółć gęślą jaźń');
    expect(useAppStore.getState().flashcardsSettings?.clozeBold).toBe(true);
    await waitFor(() => expect(readSaveStatus()).toBe('saved'));

    fireEvent.click(screen.getByTestId('settings-flashcards-clozeBold'));
    await waitFor(() => expect(clozeKinds()).toEqual(['highlight']));
    expect(boldText()).toBe('Zażółć gęślą jaźń');
  });

  it('redraws curly and highlight clozes at once when they are switched', async () => {
    renderCardAndDeckNote();
    await screen.findByTestId('settings-flashcards-card');
    await waitFor(() => expect(clozeKinds()).toEqual(['highlight']));

    fireEvent.click(screen.getByTestId('settings-flashcards-clozeCurly'));
    await waitFor(() => expect(clozeKinds()).toEqual(['highlight', 'curly']));

    fireEvent.click(screen.getByTestId('settings-flashcards-clozeHighlights'));
    await waitFor(() => expect(clozeKinds()).toEqual(['curly']));
    expect(useAppStore.getState().flashcardsSettings).toMatchObject({
      clozeHighlights: false,
      clozeCurly: true,
    });
  });

  it('keeps the note and the store as they were when the save fails, and retries the patch', async () => {
    renderCardAndDeckNote();
    await screen.findByTestId('settings-flashcards-card');
    await waitFor(() => expect(clozeKinds()).toEqual(['highlight']));

    failSaves = true;
    fireEvent.click(screen.getByTestId('settings-flashcards-clozeBold'));
    await waitFor(() => expect(readSaveStatus()).toBe('error'));
    expect(saveCalls).toBe(1);
    expect(clozeKinds()).toEqual(['highlight']);
    expect(boldText()).toBe('Zażółć gęślą jaźń');
    expect(useAppStore.getState().flashcardsSettings?.clozeBold).toBe(false);
    expect(screen.getByTestId('settings-flashcards-clozeBold')).toHaveAttribute(
      'aria-checked',
      'false',
    );

    failSaves = false;
    fireEvent.click(
      within(screen.getByTestId('settings-flashcards-status')).getByRole('button', {
        name: en.commonRetry,
      }),
    );
    await waitFor(() => expect(clozeKinds()).toEqual(['bold', 'highlight']));
    expect(saveCalls).toBe(2);
    expect(useAppStore.getState().flashcardsSettings?.clozeBold).toBe(true);
    await waitFor(() => expect(readSaveStatus()).toBe('saved'));
  });

  it('follows settings changed elsewhere in the store', async () => {
    renderCardAndDeckNote();
    await screen.findByTestId('settings-flashcards-card');
    await waitFor(() => expect(useAppStore.getState().flashcardsSettings).not.toBeNull());
    expect(screen.getByTestId('settings-flashcards-clozeBold')).toHaveAttribute(
      'aria-checked',
      'false',
    );

    act(() =>
      useAppStore.setState((s) => ({
        flashcardsSettings: { ...s.flashcardsSettings!, clozeBold: true },
      })),
    );
    expect(screen.getByTestId('settings-flashcards-clozeBold')).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(clozeKinds()).toEqual(['bold', 'highlight']);
  });

  it('puts the settings refreshed after fitting FSRS into the store', async () => {
    renderCardAndDeckNote();
    await screen.findByTestId('settings-flashcards-card');
    await waitFor(() => expect(useAppStore.getState().flashcardsSettings).not.toBeNull());
    expect(useAppStore.getState().flashcardsSettings?.usingCustomWeights).toBe(false);

    fittedSettings = { usingCustomWeights: true, clozeBold: true };
    fireEvent.click(screen.getByTestId('settings-flashcards-fit-btn'));
    await waitFor(() =>
      expect(useAppStore.getState().flashcardsSettings?.usingCustomWeights).toBe(true),
    );
    await waitFor(() => expect(clozeKinds()).toEqual(['bold', 'highlight']));
  });
});
