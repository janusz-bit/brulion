import { fireEvent, render, screen } from '@testing-library/react';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import type { EditorBlock, RichTableBlock } from '@/rpc';
import { BlockItem, hasRecurrenceToken, stripRenderedTaskMetadata } from './BlockItem';
import { InlineMarkdown } from './InlineMarkdown';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { MathRenderer } from './MathRenderer';

const TASK_TEXT =
  'Przejrzeć skróty outlinera — zażółć gęślą jaźń 📅 2026-12-10 ⏰! 2026-12-10 18:00 ⏫ #brulion/wasm [[Nocny 2]]';

function taskBlock(overrides: Partial<EditorBlock> = {}): EditorBlock {
  return {
    id: 'blk-task',
    indent: 0,
    text: TASK_TEXT,
    isTask: true,
    done: false,
    tags: ['brulion/wasm'],
    hasChildren: false,
    due: 'today',
    reminder: '18:00',
    reminderAlarm: true,
    priority: 'a',
    ...overrides,
  };
}

describe('MathRenderer limits and scripts', () => {
  it('stacks the limits of a display-mode sum instead of flattening them', () => {
    render(<MathRenderer tex={'\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}'} display />);
    const stack = screen.getByTestId('math-op-stack');
    const [upper, symbol, lower] = Array.from(stack.children);
    expect(upper).toHaveClass('brulion-math__op-limit--upper');
    expect(upper).toHaveTextContent(/^n$/);
    expect(symbol).toHaveClass('math-bigop');
    expect(symbol).toHaveTextContent('∑');
    expect(lower).toHaveClass('brulion-math__op-limit--lower');
    expect(lower).toHaveTextContent(/^i=1$/);

    const root = screen.getByTestId('ofm-math-display');
    expect(root.querySelector('.math-frac__num')).toHaveTextContent('n(n+1)');
    expect(root.querySelector('.math-frac__den')).toHaveTextContent('2');
    expect(root).not.toHaveTextContent('∑i=1ni');
  });

  it('accepts the limits in either order and under \\lim', () => {
    const { unmount } = render(<MathRenderer tex={'\\prod^{n}_{k=1} k'} display />);
    const stack = screen.getByTestId('math-op-stack');
    expect(stack.firstElementChild).toHaveTextContent(/^n$/);
    expect(stack.lastElementChild).toHaveTextContent(/^k=1$/);
    unmount();

    render(<MathRenderer tex={'\\lim_{x \\to 0} f(x)'} display />);
    const lim = screen.getByTestId('math-op-stack');
    expect(lim.firstElementChild).toHaveClass('math-fn');
    expect(lim.lastElementChild).toHaveTextContent('x → 0');
  });

  it('renders inline operators and plain bases with real sub/sup elements', () => {
    const { unmount } = render(<MathRenderer tex={'\\sum_{i=1}^{n} i'} />);
    const inline = screen.getByTestId('ofm-math-inline');
    expect(screen.queryByTestId('math-op-stack')).toBeNull();
    expect(inline.querySelector('sub')).toHaveTextContent(/^i=1$/);
    expect(inline.querySelector('sup')).toHaveTextContent(/^n$/);
    unmount();

    render(<MathRenderer tex={'x_{a}^{2} + y^3'} />);
    const scripts = screen.getByTestId('ofm-math-inline').querySelector('.brulion-math__scripts');
    expect(scripts?.querySelector('sub')).toHaveTextContent(/^a$/);
    expect(scripts?.querySelector('sup')).toHaveTextContent(/^2$/);
    expect(screen.getByTestId('ofm-math-inline').querySelectorAll('sup')).toHaveLength(2);
  });

  it('survives malformed input', () => {
    render(<MathRenderer tex={'\\sum_{i=1 ^ \\int_ ^'} display />);
    expect(screen.getByTestId('ofm-math-display')).toHaveTextContent('∑');
  });
});

describe('InteractiveTableBlock inline Markdown', () => {
  const table: RichTableBlock = {
    index: 0,
    startLine: 0,
    headers: ['**Pozycja**', 'Kwota'],
    alignments: ['left', 'right'],
    rows: [
      ['**Suma**', '=SUM(B2:B2)'],
      ['*kursywa* i `kod` oraz [[Żółw]]', '12'],
    ],
    evaluatedCells: [
      [
        { value: '**Suma**', isFormula: false },
        { value: '12', isFormula: true },
      ],
      [
        { value: '*kursywa* i `kod` oraz [[Żółw]]', isFormula: false },
        { value: '12', isFormula: false },
      ],
    ],
    hasFormulas: true,
  };

  it('renders bold, italic, code and links in cells and edits the raw Markdown', () => {
    const onOpenLink = vi.fn();
    render(<InteractiveTableBlock table={table} pageId="page-x" onOpenLink={onOpenLink} />);

    const bold = screen.getByTestId('itable-cell-0-0');
    expect(bold.querySelector('strong')).toHaveTextContent('Suma');
    expect(bold).not.toHaveTextContent('**');
    expect(screen.getByTestId('itable-header-0').querySelector('strong')).toHaveTextContent(
      'Pozycja',
    );

    const mixed = screen.getByTestId('itable-cell-1-0');
    expect(mixed.querySelector('em')).toHaveTextContent('kursywa');
    expect(mixed.querySelector('code')).toHaveTextContent('kod');
    expect(mixed).not.toHaveTextContent('[[');
    expect(mixed).toHaveTextContent('Żółw');

    fireEvent.click(screen.getByRole('button', { name: 'Żółw' }));
    expect(onOpenLink).toHaveBeenCalledWith('Żółw');
    expect(screen.queryByTestId('itable-cell-input')).toBeNull();

    fireEvent.click(bold);
    fireEvent.keyDown(bold, { key: 'Enter' });
    expect(screen.getByTestId('itable-cell-input')).toHaveValue('**Suma**');
  });
});

describe('stripRenderedTaskMetadata', () => {
  it('drops the tokens shown as chips and keeps tags, links and diacritics', () => {
    expect(stripRenderedTaskMetadata(TASK_TEXT)).toBe(
      'Przejrzeć skróty outlinera — zażółć gęślą jaźń #brulion/wasm [[Nocny 2]]',
    );
    expect(stripRenderedTaskMetadata('Zadzwoń ⏰ 17:30')).toBe('Zadzwoń');
    expect(stripRenderedTaskMetadata('⏳ 2026-12-11 🛫 2026-12-09 plan 🔽')).toBe('plan');
  });

  it('strips only what has a chip', () => {
    expect(stripRenderedTaskMetadata(TASK_TEXT, { due: true })).toBe(
      'Przejrzeć skróty outlinera — zażółć gęślą jaźń ⏰! 2026-12-10 18:00 ⏫ #brulion/wasm [[Nocny 2]]',
    );
    expect(stripRenderedTaskMetadata(TASK_TEXT, {})).toBe(TASK_TEXT);
    const noChip = 'Podlać kwiaty 🔁 every week ✅ 2026-12-01';
    expect(stripRenderedTaskMetadata(noChip)).toBe(noChip);
  });

  it('drops the rule and the done and cancelled dates only when they have chips', () => {
    const text = 'Podlać kwiaty 🔁 every week on Monday, Friday ✅ 2026-12-01 #dom';
    expect(
      stripRenderedTaskMetadata(text, {
        recurrence: ['every week on Monday, Friday', 'co tydzień w poniedziałek, piątek'],
        done: true,
      }),
    ).toBe('Podlać kwiaty #dom');
    // The words of the UI's language, any letter case, blanks between the words.
    expect(
      stripRenderedTaskMetadata('Bieganie 🔁  Co  Tydzień ❌ 2026-12-01', {
        recurrence: ['every week', 'co tydzień'],
        cancelled: true,
      }),
    ).toBe('Bieganie');
    // Not the start of a longer word, not inside code, and never a rule the text does not write.
    expect(hasRecurrenceToken('🔁 every weekday', ['every week'])).toBe(false);
    expect(hasRecurrenceToken('`🔁 every week`', ['every week'])).toBe(false);
    expect(hasRecurrenceToken('🔁 co 2 tygodnie', ['every 2 weeks', ''])).toBe(false);
    expect(hasRecurrenceToken('🔁 every 2 weeks', ['every 2 weeks', ''])).toBe(true);
    expect(stripRenderedTaskMetadata('🔁 every weekday', { recurrence: ['every week'] })).toBe(
      '🔁 every weekday',
    );
  });

  it('leaves inline code, bare emoji and untouched text byte-for-byte', () => {
    const code = 'Składnia: `📅 2026-12-10` i  dwie spacje';
    expect(stripRenderedTaskMetadata(code)).toBe(code);
    expect(stripRenderedTaskMetadata('Budzik ⏰ bez daty, 📅 jutro')).toBe(
      'Budzik ⏰ bez daty, 📅 jutro',
    );
    expect(stripRenderedTaskMetadata('')).toBe('');
  });
});

describe('BlockItem display text', () => {
  it('shows task chips once, without the raw tokens beside them', () => {
    render(<BlockItem block={taskBlock()} editable />);
    const text = document.querySelector('.block-text')!;
    expect(text).toHaveTextContent('zażółć gęślą jaźń');
    expect(text).toHaveTextContent('#brulion/wasm');
    expect(text).not.toHaveTextContent('📅');
    expect(text).not.toHaveTextContent('⏰');
    expect(text).not.toHaveTextContent('⏫');
    expect(text).not.toHaveTextContent('2026-12-10');

    // The chips draw their icons: the note's own emoji are never the interface's (DESIGN.md).
    const due = screen.getByTestId('date-chip-due-blk-task');
    expect(due).toHaveTextContent(/^today$/);
    expect(due.querySelector('svg')).not.toBeNull();
    const alarm = screen.getByTestId('date-chip-alarm-blk-task');
    expect(alarm).toHaveTextContent(/^18:00$/);
    expect(alarm.querySelector('svg')).not.toBeNull();
    const priority = screen.getByTestId('task-priority-blk-task');
    expect(priority).toHaveAccessibleName('Priorytet Wysoki');
    expect(priority).toHaveTextContent(/^$/);
    expect(priority.querySelector('svg')).not.toBeNull();
  });

  it('draws the rule and the done date as chips where the shell names them', () => {
    const recurring = taskBlock({
      id: 'blk-rule',
      text: 'Opłacić czynsz 📅 2026-12-20 🔁 every month on the 10th #dom',
      due: 'nd 20 gru',
      reminder: undefined,
      reminderAlarm: undefined,
      priority: undefined,
      recurrence: 'every month on the 10th',
      recurrenceLabel: 'co miesiąc 10.',
      tags: ['dom'],
    });
    const { unmount } = render(<BlockItem block={recurring} editable />);
    const text = document.querySelector('.block-text')!;
    expect(text).toHaveTextContent(/^Opłacić czynsz #dom$/);
    const rule = screen.getByTestId('recurrence-chip-blk-rule');
    expect(rule).toHaveTextContent(/^co miesiąc 10\.$/);
    expect(rule.querySelector('svg')).not.toBeNull();
    expect(rule).toHaveAccessibleName('Powtarzanie: co miesiąc 10.. Zmień');
    unmount();

    const done = taskBlock({
      id: 'blk-done',
      text: 'Zrobić zakupy na święta ✅ 2026-12-12',
      done: true,
      taskStatus: 'done',
      due: undefined,
      reminder: undefined,
      reminderAlarm: undefined,
      priority: undefined,
      tags: undefined,
      doneLabel: 'wczoraj',
    });
    const view = render(<BlockItem block={done} editable />);
    expect(document.querySelector('.block-text')).toHaveTextContent(/^Zrobić zakupy na święta$/);
    const doneChip = screen.getByTestId('done-chip-blk-done');
    expect(doneChip).toHaveTextContent(/^wczoraj$/);
    expect(doneChip).toHaveAttribute('title', 'Zrobione: wczoraj');
    // The source keeps every token.
    view.rerender(<BlockItem block={done} editable isFocused />);
    expect(document.querySelector('textarea')).toHaveValue(done.text);
    view.unmount();

    const cancelled = taskBlock({
      id: 'blk-cancelled',
      text: 'Kupić okap wyspowy ❌ 2026-12-01',
      taskStatus: 'cancelled',
      due: undefined,
      reminder: undefined,
      reminderAlarm: undefined,
      priority: undefined,
      tags: undefined,
      cancelledLabel: 'wt 1 gru',
    });
    render(<BlockItem block={cancelled} editable />);
    expect(screen.getByTestId('cancelled-chip-blk-cancelled')).toHaveTextContent(/^wt 1 gru$/);
    expect(screen.getByTestId('task-state-badge-blk-cancelled')).toHaveTextContent(/^Anulowane$/);
  });

  it('leaves a rule written in other words as typed, with no chip', () => {
    // The parser reads "co tydzień" out of the line; where its rule ends only the parser knows.
    const block = taskBlock({
      id: 'blk-own-words',
      text: 'Podlać kwiaty 🔁 co tydzień kupić nawóz',
      due: undefined,
      reminder: undefined,
      reminderAlarm: undefined,
      priority: undefined,
      tags: undefined,
      recurrence: 'every week',
      recurrenceLabel: 'every week',
    });
    render(<BlockItem block={block} editable />);
    expect(document.querySelector('.block-text')).toHaveTextContent(
      'Podlać kwiaty 🔁 co tydzień kupić nawóz',
    );
    expect(screen.queryByTestId('recurrence-chip-blk-own-words')).toBeNull();
  });

  it('keeps a token whose chip is not rendered', () => {
    render(<BlockItem block={taskBlock({ due: undefined, priority: undefined })} editable />);
    const text = document.querySelector('.block-text')!;
    expect(text).toHaveTextContent('📅 2026-12-10');
    expect(text).toHaveTextContent('⏫');
    expect(text).not.toHaveTextContent('⏰');
  });

  it('keeps the raw Markdown in edit mode', () => {
    render(<BlockItem block={taskBlock()} editable isFocused />);
    expect(document.querySelector('textarea')).toHaveValue(TASK_TEXT);
  });

  it('evaluates an inline calculation in display mode only', () => {
    const block: EditorBlock = {
      id: 'blk-calc',
      indent: 0,
      text: 'Tygodni w roku: `= 52 * 7` dni, a `kod` zostaje',
      hasChildren: false,
    };
    const inlineCalcs = [{ line: 0, token: '`= 52 * 7`', expression: '52 * 7', result: '364' }];
    const { unmount } = render(<BlockItem block={block} editable inlineCalcs={inlineCalcs} />);
    const pill = screen.getByTestId('inline-calc');
    expect(pill).toHaveTextContent(/^364$/);
    expect(pill).toHaveAttribute('title', '52 * 7 = 364');
    const text = document.querySelector('.block-text')!;
    expect(text).not.toHaveTextContent('52 * 7');
    expect(text.querySelector('code')).toHaveTextContent('kod');
    unmount();

    render(<BlockItem block={block} editable isFocused inlineCalcs={inlineCalcs} />);
    expect(screen.queryByTestId('inline-calc')).toBeNull();
    expect(document.querySelector('textarea')).toHaveValue(block.text);
  });

  it('leaves a calculation without a result as typed', () => {
    render(
      <InlineMarkdown
        text={'`= 1 / 0` oraz {= 2 + 2} i {= x}'}
        inlineCalcs={[
          { token: '`= 1 / 0`', expression: '1 / 0' },
          { token: '{= 2 + 2}', expression: '2 + 2', result: '4' },
        ]}
      />,
    );
    expect(document.querySelector('code')).toHaveTextContent('= 1 / 0');
    expect(screen.getByTestId('inline-calc')).toHaveTextContent('4');
    expect(document.body).toHaveTextContent('{= x}');
  });

  it('strips duplicate [#A]/[#B]/[#C] priority tokens when priority badge is rendered, preserving edit mode and inline code', () => {
    expect(stripRenderedTaskMetadata('[#A] Zamówić farbę do salonu', { priority: true })).toBe(
      'Zamówić farbę do salonu',
    );
    expect(stripRenderedTaskMetadata('[#B] Porównać oferty wykonawców', { priority: true })).toBe(
      'Porównać oferty wykonawców',
    );
    expect(stripRenderedTaskMetadata('[#C] Przykładowy `[#A]` kod', { priority: true })).toBe(
      'Przykładowy `[#A]` kod',
    );
    expect(stripRenderedTaskMetadata('[#A] Bez odznaki', { priority: false })).toBe(
      '[#A] Bez odznaki',
    );

    const logseqTask = taskBlock({
      id: 'blk-prio-logseq',
      text: '[#B] Porównać oferty wykonawców',
      taskStatus: 'doing',
      priority: 'b',
      due: undefined,
      reminder: undefined,
    });
    const { rerender } = render(<BlockItem block={logseqTask} editable />);
    // The state in the UI's words, sentence case; the priority an arrow with its name.
    expect(screen.getByTestId('task-state-badge-blk-prio-logseq')).toHaveTextContent(/^W trakcie$/);
    expect(screen.getByTestId('task-priority-blk-prio-logseq')).toHaveAccessibleName(
      'Priorytet Średni',
    );
    const textEl = document.querySelector('.block-text')!;
    expect(textEl).toHaveTextContent('Porównać oferty wykonawców');
    expect(textEl).not.toHaveTextContent('[#B]');

    // Underlying Markdown remains untouched in edit mode
    rerender(<BlockItem block={logseqTask} editable isFocused />);
    expect(document.querySelector('textarea')).toHaveValue('[#B] Porównać oferty wykonawców');
  });

  it('renders [^1]: footnote definitions cleanly with ↩ back-scroll and keeps raw Markdown on edit', () => {
    const scrollIntoView = vi.fn();
    const refEl = document.createElement('sup');
    refEl.setAttribute('data-footnote-ref', '1');
    refEl.scrollIntoView = scrollIntoView;
    document.body.appendChild(refEl);

    const onFocusBlock = vi.fn();
    const fnBlock: EditorBlock = {
      id: 'blk-fn-1',
      indent: 0,
      text: '[^1]: Ceny **brutto** z hurtowni budowlanej w Łodzi (grudzień 2026).',
      isTask: false,
      done: false,
      tags: [],
      hasChildren: false,
    };

    try {
      const { rerender } = render(
        <BlockItem block={fnBlock} documentMode editable onFocusBlock={onFocusBlock} />,
      );

      const fnDef = screen.getByTestId('footnote-def-1');
      expect(fnDef).toHaveClass('b-footnote-def');
      expect(fnDef).toHaveTextContent('1.');
      expect(fnDef).toHaveTextContent('Ceny brutto z hurtowni budowlanej w Łodzi (grudzień 2026).');
      expect(fnDef).not.toHaveTextContent('[^1]:');
      expect(fnDef.querySelector('strong')).toHaveTextContent('brutto');

      // Clicking ↩ scrolls smoothly to citation without entering edit mode
      const backBtn = screen.getByTestId('footnote-back-1');
      expect(backBtn).toHaveTextContent('↩');
      fireEvent.click(backBtn);
      expect(scrollIntoView).toHaveBeenCalledWith({ behavior: 'smooth', block: 'center' });
      expect(onFocusBlock).not.toHaveBeenCalled();

      // Clicking the footnote text enters edit mode with exact raw Markdown intact
      fireEvent.click(fnDef);
      expect(onFocusBlock).toHaveBeenCalledWith('blk-fn-1');
      rerender(
        <BlockItem block={fnBlock} documentMode editable isFocused onFocusBlock={onFocusBlock} />,
      );
      expect(document.querySelector('textarea')).toHaveValue(fnBlock.text);
    } finally {
      refEl.remove();
    }
  });
});

describe('slash menu width', () => {
  it('is wide enough for titles and descriptions and stays inside the viewport', () => {
    const css = readFileSync(resolve(__dirname, '../styles/editor-outliner.css'), 'utf8');
    const rule = /\.editor-autocomplete\.slash-menu\s*\{([^}]*)\}/.exec(css)?.[1] ?? '';
    expect(rule).toContain('width: min(400px, calc(100vw - 24px))');
    expect(css).toMatch(/\.slash-menu \.editor-autocomplete__text\s*\{[^}]*flex-direction: column/);
  });
});
