import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ShortcutsModal } from './ShortcutsModal';

/** The Bases table's rows of the shortcuts list: the key caps of each row, in order. They are the
 * keys `BasesView.tsx` (`handleGridKeyDown`, the cell editor, the clipboard events) answers. */
const BASES_TABLE_KEYS: string[][] = [
  ['↑ ↓ ← →'],
  ['Tab'],
  ['Home / End'],
  ['Ctrl', 'Home / End'],
  ['Shift', '↑ ↓ ← →'],
  ['Ctrl', 'A'],
  ['Enter / F2'],
  ['Space'],
  ['Esc'],
  ['Delete / Backspace'],
  ['Ctrl', 'C'],
  ['Ctrl', 'X'],
  ['Ctrl', 'V'],
  ['Ctrl', 'Z'],
  ['Ctrl', 'Y'],
];

const BASES_TABLE_TEXT: Record<UiLanguage, { title: string; labels: string[] }> = {
  en: {
    title: 'Bases table',
    labels: [
      'Move between cells',
      'Next cell, then the next row (with Shift: back)',
      'First / last cell of the row',
      'First / last cell of the table',
      'Select a range of cells',
      'Select all cells',
      'Edit the cell (Enter also opens the row’s note or toggles a checkbox)',
      'Tick or untick a checkbox',
      'Cancel the edit; shrink the selection to one cell',
      'Clear the selected cells',
      'Copy the selected cells',
      'Cut the selected cells',
      'Paste from the selection’s first cell',
      'Undo the last change of cells',
      'Redo (also Ctrl+Shift+Z)',
    ],
  },
  pl: {
    title: 'Tabela bazy (Bases)',
    labels: [
      'Przejdź między komórkami',
      'Następna komórka, potem następny wiersz (z Shift: wstecz)',
      'Pierwsza / ostatnia komórka wiersza',
      'Pierwsza / ostatnia komórka tabeli',
      'Zaznacz zakres komórek',
      'Zaznacz wszystkie komórki',
      'Edytuj komórkę (Enter otwiera też notatkę wiersza albo przełącza pole wyboru)',
      'Zaznacz albo odznacz pole wyboru',
      'Anuluj edycję; zwiń zaznaczenie do jednej komórki',
      'Wyczyść zaznaczone komórki',
      'Kopiuj zaznaczone komórki',
      'Wytnij zaznaczone komórki',
      'Wklej od pierwszej komórki zaznaczenia',
      'Cofnij ostatnią zmianę komórek',
      'Ponów (także Ctrl+Shift+Z)',
    ],
  },
  de: {
    title: 'Bases-Tabelle',
    labels: [
      'Zwischen Zellen wechseln',
      'Nächste Zelle, dann nächste Zeile (mit Shift: zurück)',
      'Erste / letzte Zelle der Zeile',
      'Erste / letzte Zelle der Tabelle',
      'Zellbereich auswählen',
      'Alle Zellen auswählen',
      'Zelle bearbeiten (Enter öffnet auch die Notiz der Zeile oder schaltet ein Kontrollkästchen um)',
      'Kontrollkästchen aktivieren oder deaktivieren',
      'Bearbeitung abbrechen; Auswahl auf eine Zelle verkleinern',
      'Ausgewählte Zellen leeren',
      'Ausgewählte Zellen kopieren',
      'Ausgewählte Zellen ausschneiden',
      'Ab der ersten Zelle der Auswahl einfügen',
      'Letzte Zellenänderung rückgängig machen',
      'Wiederholen (auch Ctrl+Shift+Z)',
    ],
  },
};

function openModal(language: UiLanguage) {
  useAppStore.setState({ language, shortcutsOpen: true });
  render(<ShortcutsModal />);
  return screen.getByTestId('shortcuts-modal');
}

function basesSection(modal: HTMLElement, title: string): HTMLElement {
  const heading = within(modal).getByRole('heading', { level: 3, name: title });
  const section = heading.closest('section');
  if (!section) throw new Error(`no section for "${title}"`);
  return section;
}

function rowsOf(section: HTMLElement) {
  return Array.from(section.querySelectorAll<HTMLElement>('.shortcuts-row')).map((row) => ({
    label: row.querySelector('.shortcuts-row__label')?.textContent ?? '',
    keys: Array.from(row.querySelectorAll('kbd')).map((cap) => cap.textContent ?? ''),
  }));
}

describe('ShortcutsModal: the Bases table keyboard grid', () => {
  it.each(['en', 'pl', 'de'] as const)('lists the grid keys with their labels in %s', (language) => {
    const { title, labels } = BASES_TABLE_TEXT[language];
    const modal = openModal(language);

    const rows = rowsOf(basesSection(modal, title));
    expect(rows).toEqual(
      BASES_TABLE_KEYS.map((keys, idx) => ({ label: labels[idx], keys })),
    );
  });

  it('finds the Bases table rows by the group’s name and by a key (Polish, with diacritics)', () => {
    const modal = openModal('pl');
    const filter = within(modal).getByLabelText('Filtruj skróty…');

    act(() => {
      fireEvent.change(filter, { target: { value: 'tabela bazy' } });
    });
    expect(within(modal).getAllByRole('heading', { level: 3 }).map((h) => h.textContent)).toEqual([
      'Tabela bazy (Bases)',
    ]);
    expect(rowsOf(basesSection(modal, 'Tabela bazy (Bases)'))).toHaveLength(BASES_TABLE_KEYS.length);

    // Folded search: "komorke" finds "komórkę".
    act(() => {
      fireEvent.change(filter, { target: { value: 'edytuj komorke' } });
    });
    expect(rowsOf(basesSection(modal, 'Tabela bazy (Bases)'))).toEqual([
      {
        label: 'Edytuj komórkę (Enter otwiera też notatkę wiersza albo przełącza pole wyboru)',
        keys: ['Enter / F2'],
      },
    ]);

    act(() => {
      fireEvent.change(filter, { target: { value: 'zzz-nie-ma-takiego' } });
    });
    expect(within(modal).queryByRole('heading', { level: 3 })).toBeNull();
    expect(within(modal).getByText('Brak pasujących skrótów')).toBeInTheDocument();
  });
});
