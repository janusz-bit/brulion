import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { ShellMacroDialog } from './ShellMacroDialog';

/**
 * The fields of a built-in macro are the macro itself (it cannot be edited), so they follow the
 * list when its text changes — after a change of the interface language that reaches the store
 * while the Macros window is open or has only just opened.
 */

const PRISTINE = useAppStore.getState();

function builtIn(name: string, description: string) {
  return {
    id: 'builtin-today',
    name,
    trigger: 'today',
    description,
    body: '{{date}}',
    builtIn: true,
    updatedAtMs: 0,
  };
}

afterEach(() => {
  cleanup();
  useAppStore.setState(PRISTINE, true);
});

describe('Macros window and the interface language', () => {
  it('shows a built-in macro in the language of the list it receives later', () => {
    useAppStore.setState({
      language: 'en',
      macroDialog: { mode: 'manage', initialMacroId: 'builtin-today' },
      userMacros: [builtIn("Today's date", 'Inserts the current ISO date')],
    });
    render(<ShellMacroDialog />);
    expect(screen.getByTestId('macro-name')).toHaveValue("Today's date");
    expect(screen.getByTestId('macro-description')).toHaveValue('Inserts the current ISO date');

    act(() =>
      useAppStore.setState({
        language: 'pl',
        userMacros: [builtIn('Dzisiejsza data', 'Wstawia bieżącą datę ISO')],
      }),
    );
    expect(screen.getByTestId('macro-name')).toHaveValue('Dzisiejsza data');
    expect(screen.getByTestId('macro-description')).toHaveValue('Wstawia bieżącą datę ISO');
  });

  it('does not touch what is typed into a macro of the user', () => {
    useAppStore.setState({
      language: 'en',
      macroDialog: { mode: 'manage', initialMacroId: 'mine' },
      userMacros: [
        { ...builtIn('Mine', 'Own'), id: 'mine', trigger: 'mine', builtIn: false },
        builtIn("Today's date", 'Inserts the current ISO date'),
      ],
    });
    render(<ShellMacroDialog />);
    fireEvent.change(screen.getByTestId('macro-description'), { target: { value: 'Draft text' } });
    act(() =>
      useAppStore.setState({
        userMacros: [
          { ...builtIn('Mine', 'Own'), id: 'mine', trigger: 'mine', builtIn: false },
          builtIn('Dzisiejsza data', 'Wstawia bieżącą datę ISO'),
        ],
      }),
    );
    expect(screen.getByTestId('macro-description')).toHaveValue('Draft text');
  });
});
