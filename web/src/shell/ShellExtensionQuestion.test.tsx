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
});
