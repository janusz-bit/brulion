import { act, cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ExtensionQuestionFieldDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ShellExtensionQuestion } from './ShellExtensionQuestion';

/** The numbers of an extension's form: typed key by key, sent as numbers or not at all. */

const PRISTINE = useAppStore.getState();
const sent = vi.fn(async () => undefined);

function field(over: Partial<ExtensionQuestionFieldDto>): ExtensionQuestionFieldDto {
  return {
    key: 'weight',
    kind: 'number',
    label: 'Ciężar',
    placeholder: '',
    unit: '',
    textValue: '',
    numberValue: 0,
    step: 1,
    ...over,
  };
}

function ask(fields: ExtensionQuestionFieldDto[]) {
  render(<ShellExtensionQuestion />);
  askNext(fields);
}

/** The form of the next question, in the window that shows or showed the one before. */
function askNext(fields: ExtensionQuestionFieldDto[]) {
  act(() =>
    useAppStore.getState().openExtensionQuestion({
      serial: 1,
      extensionId: 'silownia',
      extensionTitle: 'Siłownia',
      kind: 'form',
      title: 'Nowa seria: Przysiad',
      details: '',
      placeholder: '',
      options: [],
      fields,
    }),
  );
}

const input = (key: string) => screen.getByTestId<HTMLInputElement>(`ext-question-field-${key}`);

async function retype(key: string, text: string) {
  await userEvent.clear(input(key));
  await userEvent.type(input(key), text);
}

const save = () => userEvent.click(screen.getByTestId('ext-question-ok'));

beforeEach(() => {
  sent.mockClear();
  useAppStore.setState({ language: 'pl', answerExtensionQuestion: sent });
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  delete document.documentElement.dataset.mobileShell;
  useAppStore.setState(PRISTINE, true);
});

const SET = [
  field({ numberValue: 100, min: 0, max: 1000, step: 2.5, unit: 'kg' }),
  field({ key: 'reps', label: 'Powtórzenia', numberValue: 5, min: 1, max: 1000 }),
];

describe('the form of an extension', () => {
  it('takes a number as it is typed, with a decimal comma or point and a minus', async () => {
    ask([
      ...SET,
      field({ key: 'added', label: 'Dodatkowy ciężar', min: -500, max: 500 }),
      field({ key: 'note', kind: 'text', label: 'Uwaga', textValue: 'żółw' }),
    ]);
    await retype('weight', '82,5');
    expect(input('weight').value).toBe('82,5');
    await retype('reps', '7.0');
    await retype('added', '-20');
    await save();
    expect(sent).toHaveBeenCalledExactlyOnceWith({
      formValues: { weight: 82.5, reps: 7, added: -20, note: 'żółw' },
    });
  });

  it('steps from what was typed', async () => {
    ask(SET);
    await retype('weight', '82,5');
    await userEvent.click(screen.getByTestId('ext-question-inc-weight'));
    expect(input('weight').value).toBe('85');
    await retype('weight', '7,25');
    await userEvent.keyboard('{ArrowDown}');
    expect(input('weight').value).toBe('4.75');
    // Nothing yet: from zero, within the bounds.
    await userEvent.clear(input('reps'));
    await userEvent.click(screen.getByTestId('ext-question-dec-reps'));
    expect(input('reps').value).toBe('1');
  });

  it('keeps a form whose number cannot be sent, and says what is wrong until it is right', async () => {
    ask([...SET, field({ key: 'any', label: 'Dowolna' }), field({ key: 'few', max: 3 })]);
    await retype('few', '4');
    await retype('any', '1,2,3');
    await userEvent.clear(input('reps'));
    expect(screen.queryByRole('alert')).toBeNull();
    await save();
    expect(sent).not.toHaveBeenCalled();
    expect(input('reps')).toHaveFocus();
    expect(input('reps')).toHaveAccessibleDescription('To nie jest liczba');
    expect(input('reps')).toHaveAttribute('aria-invalid', 'true');
    expect(input('any')).toHaveAccessibleDescription('To nie jest liczba');
    expect(input('few')).toHaveAccessibleDescription('Najwyżej 3');
    expect(input('weight')).not.toHaveAttribute('aria-invalid');

    await retype('reps', '0');
    expect(input('reps')).toHaveAccessibleDescription('Od 1 do 1000');
    await save();
    expect(sent).not.toHaveBeenCalled();
    await retype('reps', '8');
    expect(input('reps')).not.toHaveAttribute('aria-invalid');
    await retype('any', '1');
    await retype('few', '3');
    expect(screen.queryByRole('alert')).toBeNull();
    await save();
    expect(sent).toHaveBeenCalledExactlyOnceWith({
      formValues: { weight: 100, reps: 8, any: 1, few: 3 },
    });
  });

  it('focuses the first field when a form opens or replaces a choice', async () => {
    ask(SET);
    expect(input('weight')).toHaveFocus();
    cleanup();

    render(<ShellExtensionQuestion />);
    act(() =>
      useAppStore.getState().openExtensionQuestion({
        serial: 1,
        extensionId: 'silownia',
        extensionTitle: 'Siłownia',
        kind: 'choose',
        title: 'Wybierz ćwiczenie',
        details: '',
        placeholder: '',
        options: ['Deska', 'Przysiad'],
        fields: [],
      }),
    );
    expect(screen.getByTestId('ext-question-option-0')).toHaveFocus();

    act(() =>
      useAppStore.getState().openExtensionQuestion({
        serial: 2,
        extensionId: 'silownia',
        extensionTitle: 'Siłownia',
        kind: 'form',
        title: 'Nowa seria: Deska',
        details: '',
        placeholder: '',
        options: [],
        fields: [field({ key: 'hold', label: 'Czas', numberValue: 60, min: 1, max: 86400, step: 5, unit: 's' })],
      }),
    );
    expect(input('hold')).toHaveFocus();
    cleanup();

    ask([field({ key: 'note', kind: 'text', label: 'Uwaga', textValue: '' })]);
    expect(input('note')).toHaveFocus();
  });

  it('leaves the focus in a field gone on to at once, and takes it back from outside', () => {
    vi.useFakeTimers();
    try {
      ask(SET);
      input('reps').focus();
      vi.advanceTimersByTime(100);
      expect(input('reps')).toHaveFocus();
      cleanup();

      ask(SET);
      input('weight').blur();
      vi.advanceTimersByTime(100);
      expect(input('weight')).toHaveFocus();
    } finally {
      vi.useRealTimers();
    }
  });

  it('types over the number of the first field, also when the form before had another there', async () => {
    ask(SET);
    await userEvent.keyboard('82,5');
    expect(input('weight').value).toBe('82,5');

    askNext([field({ numberValue: 40 }), field({ key: 'reps', numberValue: 5 })]);
    expect(input('weight').value).toBe('40');
    await userEvent.keyboard('45');
    expect(input('weight').value).toBe('45');
  });

  it.each([
    ['a touch screen', () => vi.stubGlobal('matchMedia', () => ({ matches: true }))],
    ['the phone’s shell', () => (document.documentElement.dataset.mobileShell = 'true')],
  ])('opens on %s without the focus, and the keyboard, in a field', (_, on) => {
    vi.useFakeTimers();
    try {
      on();
      ask(SET);
      vi.advanceTimersByTime(100);
      expect(screen.getByTestId('ext-question')).toHaveFocus();
    } finally {
      vi.useRealTimers();
    }
  });

  it.each([
    ['pl', 'Podaj liczbę całkowitą', 'To nie jest liczba'],
    ['en', 'Use a whole number', 'Not a number'],
    ['de', 'Ganze Zahl eingeben', 'Keine Zahl'],
  ] as const)('asks for a whole number where 5,5 is typed (%s)', async (language, whole, none) => {
    useAppStore.setState({ language });
    ask(SET);
    await retype('reps', '5,5');
    await save();
    expect(sent).not.toHaveBeenCalled();
    expect(input('reps')).toHaveAccessibleDescription(whole);
    await retype('reps', 'pięć');
    expect(input('reps')).toHaveAccessibleDescription(none);
  });

  it('refuses fractional values on whole-number Gym fields while allowing decimals on weight and distance', async () => {
    ask([
      field({ key: 'weight', numberValue: 61.25, min: 0, max: 1000, step: 2.5, unit: 'kg' }),
      field({ key: 'reps', label: 'Powtórzenia', numberValue: 5, min: 1, max: 1000, step: 1 }),
      field({ key: 'hold', label: 'Czas', numberValue: 60, min: 1, max: 86400, step: 5, unit: 's' }),
      field({ key: 'distance', label: 'Dystans', numberValue: 5.25, min: 0.1, max: 1000, step: 0.5, unit: 'km' }),
      field({ key: 'minutes', label: 'Minuty', numberValue: 27, min: 0, max: 1440, step: 1, unit: 'min' }),
      field({ key: 'seconds', label: 'Sekundy', numberValue: 30, min: 0, max: 59, step: 5, unit: 's' }),
    ]);

    expect(input('weight')).toHaveAttribute('inputmode', 'decimal');
    expect(input('distance')).toHaveAttribute('inputmode', 'decimal');
    expect(input('reps')).toHaveAttribute('inputmode', 'numeric');
    expect(input('hold')).toHaveAttribute('inputmode', 'numeric');
    expect(input('minutes')).toHaveAttribute('inputmode', 'numeric');
    expect(input('seconds')).toHaveAttribute('inputmode', 'numeric');

    await retype('reps', '5,5');
    await retype('hold', '60,5');
    await retype('minutes', '27,5');
    await retype('seconds', '30,5');
    await save();
    expect(sent).not.toHaveBeenCalled();
    expect(input('reps')).toHaveFocus();
    expect(input('reps')).toHaveAttribute('aria-invalid', 'true');
    expect(input('hold')).toHaveAttribute('aria-invalid', 'true');
    expect(input('minutes')).toHaveAttribute('aria-invalid', 'true');
    expect(input('seconds')).toHaveAttribute('aria-invalid', 'true');
    expect(input('weight')).not.toHaveAttribute('aria-invalid');
    expect(input('distance')).not.toHaveAttribute('aria-invalid');

    await retype('reps', '6');
    await retype('hold', '60');
    await retype('minutes', '27');
    await retype('seconds', '30');
    await save();
    expect(sent).toHaveBeenCalledExactlyOnceWith({
      formValues: { weight: 61.25, reps: 6, hold: 60, distance: 5.25, minutes: 27, seconds: 30 },
    });
  });
});
