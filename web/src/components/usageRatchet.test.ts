import { readdirSync, readFileSync } from 'node:fs';
import { dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { ratchetProblems, readBaseline, type Counts } from '@/test/ratchet';

const COMPONENTS_DIR = dirname(fileURLToPath(import.meta.url));
const SRC_ROOT = resolve(COMPONENTS_DIR, '..');
const BASELINE_PATH = resolve(COMPONENTS_DIR, 'usageRatchet.baseline.json');
const BASELINE_NAME = 'web/src/components/usageRatchet.baseline.json';
const METRICS = [
  'buttons',
  'dialogs',
  'menus',
  'listboxes',
  'switches',
  'tooltips',
  'titles',
  'fieldClasses',
] as const;

const BUTTON_RE = /<button(?=[\s>/])/g;

/** `role="<name>"`, `role='<name>'` or a `role={…}` expression naming it (not `aria-role`, not `data-role`). */
function roleRe(names: string): RegExp {
  return new RegExp(
    `(?<![[\\w-])role=(?:"(?:${names})"|'(?:${names})'|\\{[^{}]*['"](?:${names})['"][^{}]*\\})`,
    'g',
  );
}

const DIALOG_ROLE_RE = roleRe('(?:alert)?dialog');
const ROLE_METRICS = {
  menus: roleRe('menu'),
  listboxes: roleRe('listbox'),
  switches: roleRe('switch'),
  tooltips: roleRe('tooltip'),
} as const;
/** A `title=` attribute (not `data-title=`, not `aria-title=`, not `props.title=`). */
const TITLE_RE = /(?<![\w.-])title=/g;
/** The `.b-field` class token (not `b-field--capsule`, not `b-field-group`). */
const FIELD_CLASS_RE = /(?<![\w-])b-field(?![\w-])/g;
/** The shared components whose own `role` prop is not a hand-written overlay. */
const SHARED_OWNERS = new Set(['Menu', 'Popover', 'Tooltip', 'Switch', 'Field', 'Modal']);

function ownerTag(source: string, pos: number): string | null {
  let depth = 0;
  for (let i = pos - 1; i >= 0; i -= 1) {
    const ch = source[i]!;
    if (ch === '}') {
      depth += 1;
    } else if (ch === '{') {
      if (depth === 0) return null;
      depth -= 1;
    } else if (ch === '<' && depth === 0) {
      const match = /^<([A-Za-z][\w.]*)/.exec(source.slice(i));
      if (match) return match[1]!;
    } else if (ch === '>' && depth === 0 && source[i - 1] !== '=') {
      return null;
    }
  }
  return null;
}

export function countUsageInTsx(source: string): Counts {
  const buttons = [...source.matchAll(BUTTON_RE)].length;
  let dialogs = 0;
  for (const match of source.matchAll(DIALOG_ROLE_RE)) {
    const pos = match.index ?? 0;
    if (ownerTag(source, pos) !== 'Modal') {
      dialogs += 1;
    }
  }
  const roles: Record<keyof typeof ROLE_METRICS, number> = {
    menus: 0,
    listboxes: 0,
    switches: 0,
    tooltips: 0,
  };
  for (const [metric, re] of Object.entries(ROLE_METRICS) as Array<[keyof typeof ROLE_METRICS, RegExp]>) {
    for (const match of source.matchAll(re)) {
      const owner = ownerTag(source, match.index ?? 0);
      if (owner === null || !SHARED_OWNERS.has(owner)) roles[metric] += 1;
    }
  }
  let titles = 0;
  for (const match of source.matchAll(TITLE_RE)) {
    const owner = ownerTag(source, match.index ?? 0);
    if (owner && /^[a-z]/.test(owner)) titles += 1;
  }
  const fieldClasses = [...source.matchAll(FIELD_CLASS_RE)].length;
  return { buttons, dialogs, ...roles, titles, fieldClasses };
}

function listTsxOutsideComponents(dir: string): string[] {
  const results: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = resolve(dir, entry.name);
    if (entry.isDirectory()) {
      if (dir === SRC_ROOT && entry.name === 'components') continue;
      results.push(...listTsxOutsideComponents(full));
    } else if (entry.name.endsWith('.tsx') && !entry.name.endsWith('.test.tsx')) {
      results.push(full);
    }
  }
  return results.sort();
}

function measureAllTsx(): Record<string, Counts> {
  const measured: Record<string, Counts> = {};
  for (const file of listTsxOutsideComponents(SRC_ROOT)) {
    const rel = relative(SRC_ROOT, file).replaceAll('\\', '/');
    measured[rel] = countUsageInTsx(readFileSync(file, 'utf8'));
  }
  return measured;
}

describe('Shared component usage ratchets outside web/src/components', () => {
  it('keeps the baseline well-formed and its rule in the header', () => {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    expect(baseline._rule).toContain('never raise');
  });

  it('holds every file outside components at its baseline of raw <button> elements', () => {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    const measured = measureAllTsx();
    const problems = ratchetProblems({
      baselineName: BASELINE_NAME,
      metric: 'buttons',
      what: 'raw <button> elements',
      advice:
        'Use `Button` from `web/src/components` (variant `icon` for an icon button); a raw `<button>` is for what `Button` does not draw.',
      measured,
      baseline: baseline.files,
    });
    expect(problems).toEqual([]);
  });

  it('holds every file outside components at its baseline of dialog roles outside Modal', () => {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    const measured = measureAllTsx();
    const problems = ratchetProblems({
      baselineName: BASELINE_NAME,
      metric: 'dialogs',
      what: 'dialog roles outside Modal',
      advice:
        "Use `Modal` from `web/src/components`: it brings the scrim, the focus trap, Esc, Android's Back and the focus's return.",
      measured,
      baseline: baseline.files,
    });
    expect(problems).toEqual([]);
  });

  function expectAtBaseline(metric: (typeof METRICS)[number], what: string, advice: string) {
    const baseline = readBaseline(BASELINE_PATH, METRICS);
    const problems = ratchetProblems({
      baselineName: BASELINE_NAME,
      metric,
      what,
      advice,
      measured: measureAllTsx(),
      baseline: baseline.files,
    });
    expect(problems).toEqual([]);
  }

  it('holds every file outside components at its baseline of hand-written menus', () => {
    expectAtBaseline(
      'menus',
      'hand-written role="menu" elements',
      "Use `Menu` from `web/src/components` (with `useContextMenu` for a right-click or a long press): it brings the roving focus, Esc, Android's Back, the focus's return and the window clamping.",
    );
  });

  it('holds every file outside components at its baseline of hand-written listboxes', () => {
    expectAtBaseline(
      'listboxes',
      'hand-written role="listbox" elements',
      'Use `Popover role="listbox"` from `web/src/components` for a list of choices; a combobox keeps its own list until a shared Listbox exists.',
    );
  });

  it('holds every file outside components at its baseline of hand-written switches', () => {
    expectAtBaseline(
      'switches',
      'hand-written role="switch" elements',
      'Use `Switch` from `web/src/components` (its type requires a label, an aria-label or an aria-labelledby).',
    );
  });

  it('holds every file outside components at its baseline of hand-written tooltips', () => {
    expectAtBaseline(
      'tooltips',
      'hand-written role="tooltip" elements',
      'Use `Tooltip` (or `TooltipBubble` for a control that coordinates several) from `web/src/components`.',
    );
  });

  it('holds every file outside components at its baseline of native title tooltips', () => {
    expectAtBaseline(
      'titles',
      'title= attributes on HTML elements',
      'Name an interactive control with `Tooltip` (and `aria-label` when the text is its name); keep `title` only for visible text cut short.',
    );
  });

  it('holds every file outside components at its baseline of hand-written b-field classes', () => {
    expectAtBaseline(
      'fieldClasses',
      'b-field class tokens',
      'Use `Field` from `web/src/components`: it wires the label, the hint and the error to the control.',
    );
  });

  it('counts hand-written menus, listboxes, switches, tooltips, titles and b-field classes on fixture TSX', () => {
    const fixture = `
      export function Gęśla({ open }: { open: boolean }) {
        return (
          <div title="Zażółć gęślą jaźń" data-title="nie liczy się">
            <ul role="menu" aria-label="Menu źdźbła" />
            <div role={open ? 'menu' : undefined} />
            <Menu role="menu" entries={[]} />
            <Popover role="listbox" aria-label="Wybór" />
            <ul role='listbox' />
            <button role="switch" aria-checked={open} title="Przełącz" />
            <Switch checked={open} onChange={() => {}} aria-label="Pokaż" />
            <span role="tooltip">Podpowiedź</span>
            <Chip title="nie liczy się (komponent)" />
            <input className="b-field" />
            <input className="b-field b-field--capsule" />
            <div className="b-field-group b-field--capsule" />
            <div data-role="menu" aria-role="switch" />
          </div>
        );
      }
    `;
    expect(countUsageInTsx(fixture)).toEqual({
      buttons: 1,
      dialogs: 0,
      menus: 2,
      listboxes: 1,
      switches: 1,
      tooltips: 1,
      titles: 2,
      fieldClasses: 2,
    });
  });

  it('counts raw buttons and non-Modal dialog roles accurately on fixture TSX', () => {
    const fixture = `
      export function Zażółć() {
        const alert = true;
        return (
          <div>
            <button>Zapisz żółć</button>
            <button
              type="button"
            >Zamknij gęś</button>
            <buttonGroup />
            <div role="dialog" aria-label="Okno źdźbła" />
            <section role={alert ? 'alertdialog' : 'dialog'} />
            <Modal open={true} onClose={() => {}} role="alertdialog" ariaLabel="Potwierdź" />
            {alert && <div role="dialog">Zagnieżdżone okno</div>}
          </div>
        );
      }
    `;
    expect(countUsageInTsx(fixture)).toMatchObject({ buttons: 2, dialogs: 3 });
  });
});
