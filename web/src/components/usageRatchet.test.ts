import { readdirSync, readFileSync } from 'node:fs';
import { dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { ratchetProblems, readBaseline, type Counts } from '@/test/ratchet';

const COMPONENTS_DIR = dirname(fileURLToPath(import.meta.url));
const SRC_ROOT = resolve(COMPONENTS_DIR, '..');
const BASELINE_PATH = resolve(COMPONENTS_DIR, 'usageRatchet.baseline.json');
const BASELINE_NAME = 'web/src/components/usageRatchet.baseline.json';
const METRICS = ['buttons', 'dialogs'] as const;

const BUTTON_RE = /<button(?=[\s>/])/g;
const DIALOG_ROLE_RE =
  /(?<![[\w-])role=(?:"(?:alert)?dialog"|'(?:alert)?dialog'|\{[^{}]*['"](?:alert)?dialog['"][^{}]*\})/g;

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
  return { buttons, dialogs };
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
    expect(countUsageInTsx(fixture)).toEqual({ buttons: 2, dialogs: 3 });
  });
});
