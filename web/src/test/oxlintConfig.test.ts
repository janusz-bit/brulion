import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import ts from 'typescript';
import { describe, expect, it } from 'vitest';

/**
 * The accessibility lint of the web UI (`jsx-a11y`, run by `npm run lint`) is on for every rule
 * except the one that is decided off, and the places that switch a rule off for a line are
 * counted, named and explained. This test keeps it so: an oxlint upgrade that adds a rule, a
 * config that quietly drops a default plugin, or a disable without a reason fails here.
 */

const WEB = path.resolve(__dirname, '../..');
const SRC = path.join(WEB, 'src');

/** The jsx-a11y rules of oxlint 1.97 (`oxlint --rules`). A new rule in a newer oxlint fails the test. */
export const JSX_A11Y_RULES = [
  'alt-text',
  'anchor-ambiguous-text',
  'anchor-has-content',
  'anchor-is-valid',
  'aria-activedescendant-has-tabindex',
  'aria-props',
  'aria-proptypes',
  'aria-role',
  'aria-unsupported-elements',
  'autocomplete-valid',
  'click-events-have-key-events',
  'control-has-associated-label',
  'heading-has-content',
  'html-has-lang',
  'iframe-has-title',
  'img-redundant-alt',
  'interactive-supports-focus',
  'label-has-associated-control',
  'lang',
  'media-has-caption',
  'mouse-events-have-key-events',
  'no-access-key',
  'no-aria-hidden-on-focusable',
  'no-autofocus',
  'no-distracting-elements',
  'no-interactive-element-to-noninteractive-role',
  'no-noninteractive-element-interactions',
  'no-noninteractive-element-to-interactive-role',
  'no-noninteractive-tabindex',
  'no-redundant-roles',
  'no-static-element-interactions',
  'prefer-tag-over-role',
  'role-has-required-aria-props',
  'role-supports-aria-props',
  'scope',
  'tabindex-no-positive',
] as const;

/** Rules that are off by decision, each with the reason (docs/UI-COPY-CHECKS.md, "Accessibility lint"). */
export const DECIDED_OFF: Record<string, string> = {
  'prefer-tag-over-role':
    'Would replace live regions with <output>, custom dialogs with native <dialog> (which clashes with useOverlay and stacking) and ARIA listboxes with <select>; it is not in eslint-plugin-jsx-a11y\'s recommended set.',
};

/** The most line-level jsx-a11y disables the sources may hold. It may only be lowered. */
export const A11Y_DISABLE_CEILING = 126;

const DEFAULT_PLUGINS = ['typescript', 'unicorn', 'oxc'];

function readConfig(): { plugins?: string[]; rules?: Record<string, unknown> } {
  const text = fs.readFileSync(path.join(WEB, '.oxlintrc.json'), 'utf8');
  const parsed = ts.parseConfigFileTextToJson('.oxlintrc.json', text);
  expect(parsed.error, 'the config does not parse').toBeUndefined();
  return parsed.config as { plugins?: string[]; rules?: Record<string, unknown> };
}

function* sourceFiles(dir: string): Generator<string> {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) yield* sourceFiles(full);
    else if (/\.(ts|tsx)$/.test(full)) yield full;
  }
}

/** A `oxlint-disable…` comment of a source file that names a jsx-a11y rule. */
export interface DisableComment {
  file: string;
  line: number;
  text: string;
}

const DIRECTIVE = /oxlint-disable(?:-[a-z-]+)?[^\n]*/g;

function isBareRulelessDisable(directive: string): boolean {
  const afterKeyword = directive.replace(/^oxlint-disable(?:-[a-z-]+)?/, '');
  const beforeReason = afterKeyword.split('--')[0] ?? '';
  const cleaned = beforeReason.replace(/\*\/\}?\s*$/, '').trim();
  return cleaned.length === 0;
}

export function a11yDisables(file: string, source: string): DisableComment[] {
  const found: DisableComment[] = [];
  source.split('\n').forEach((line, index) => {
    for (const match of line.matchAll(DIRECTIVE)) {
      const text = match[0];
      if (text.includes('jsx-a11y') || isBareRulelessDisable(text)) {
        found.push({ file, line: index + 1, text });
      }
    }
  });
  return found;
}

/** What is wrong with one disable comment (an empty list: nothing). */
export function disableProblems(comment: string): string[] {
  const problems: string[] = [];
  const match = /^oxlint-disable-next-line\s+([^\n]*?)\s+--\s+(.*?)\s*(?:\*\/\}?)?$/.exec(comment);
  if (!match) {
    return ['must be `oxlint-disable-next-line <rules> -- <reason>`: a whole-file or same-line disable hides more than it explains'];
  }
  const rules = (match[1] ?? '').split(',').map((rule) => rule.trim()).filter(Boolean);
  if (rules.length === 0) problems.push('names no rule');
  for (const rule of rules) {
    if (!rule.startsWith('jsx-a11y/')) problems.push(`${rule}: names a rule of another plugin`);
    else if (!(JSX_A11Y_RULES as readonly string[]).includes(rule.slice('jsx-a11y/'.length))) {
      problems.push(`${rule}: is no jsx-a11y rule`);
    }
  }
  if ((match[2] ?? '').trim().length < 15) problems.push('the reason is shorter than 15 characters');
  return problems;
}

function parseOxlintJsxA11yRules(output: string): Array<{ name: string; enabled: boolean }> {
  const rows: Array<{ name: string; enabled: boolean }> = [];
  for (const rawLine of output.split('\n')) {
    const line = rawLine.trim();
    if (line.startsWith('|')) {
      // Non-TTY / Markdown table output:
      // | Rule name | Source | Default | Enabled? | Fixable? |
      const cells = line.split('|').slice(1, -1).map((cell) => cell.trim());
      if (cells.length >= 4 && cells[1] === 'jsx_a11y' && cells[0]) {
        rows.push({ name: cells[0], enabled: cells[3]!.includes('✅') });
      }
      continue;
    }
    const ttyMatch = /jsx_a11y\s+(\S+)/.exec(line);
    if (ttyMatch?.[1]) {
      rows.push({ name: ttyMatch[1], enabled: line.startsWith('✅') });
    }
  }
  return rows;
}

describe('the oxlint configuration', () => {
  it('keeps the plugins oxlint enables by default and adds jsx-a11y (a "plugins" list replaces the defaults)', () => {
    const config = readConfig();
    expect(config.plugins).toEqual(expect.arrayContaining([...DEFAULT_PLUGINS, 'jsx-a11y']));
  });

  it('knows every jsx-a11y rule of the installed oxlint (an upgrade that adds one fails here)', () => {
    const output = execFileSync(
      path.join(WEB, 'node_modules/.bin/oxlint'),
      ['--rules', '--format', 'default'],
      {
        cwd: WEB,
        encoding: 'utf8',
      },
    );
    const listed = parseOxlintJsxA11yRules(output).map((row) => row.name);
    expect(listed.slice().sort()).toEqual([...JSX_A11Y_RULES].sort());
  });

  it('has every jsx-a11y rule on except the ones decided off, which carry a reason', () => {
    const output = execFileSync(
      path.join(WEB, 'node_modules/.bin/oxlint'),
      ['--rules', '--format', 'default'],
      {
        cwd: WEB,
        encoding: 'utf8',
      },
    );
    const off = parseOxlintJsxA11yRules(output)
      .filter((row) => !row.enabled)
      .map((row) => row.name);
    expect(off.sort()).toEqual(Object.keys(DECIDED_OFF).sort());
    for (const [rule, reason] of Object.entries(DECIDED_OFF)) {
      expect(reason.length, `${rule}: the reason is too short`).toBeGreaterThanOrEqual(40);
      const config = readConfig();
      expect(config.rules?.[`jsx-a11y/${rule}`], `${rule} has to be "off" in the config`).toBe('off');
    }
    // The restriction rule is not on by default: the config has to ask for it.
    expect(readConfig().rules?.['jsx-a11y/anchor-ambiguous-text']).toBe('error');
  });

  it('has no rule off in the config that is not decided off', () => {
    const rules = readConfig().rules ?? {};
    const off = Object.entries(rules)
      .filter(([name, level]) => name.startsWith('jsx-a11y/') && (level === 'off' || level === 0))
      .map(([name]) => name.slice('jsx-a11y/'.length));
    expect(off.sort()).toEqual(Object.keys(DECIDED_OFF).sort());
  });
});

describe('the line-level jsx-a11y disables of the sources', () => {
  const all: DisableComment[] = [];
  for (const file of sourceFiles(SRC)) {
    // This file quotes disable comments in its fixtures.
    if (file === __filename) continue;
    all.push(...a11yDisables(path.relative(SRC, file), fs.readFileSync(file, 'utf8')));
  }

  it('are each for the next line, name jsx-a11y rules and give a reason', () => {
    const bad = all.flatMap((comment) =>
      disableProblems(comment.text).map((problem) => `${comment.file}:${comment.line}: ${problem}`),
    );
    expect(bad).toEqual([]);
  });

  it('do not grow past the ceiling (lower it when one goes)', () => {
    expect(all.length).toBeGreaterThan(0);
    expect(all.length).toBeLessThanOrEqual(A11Y_DISABLE_CEILING);
  });
});

describe('the disable check on fixtures (a failing and a passing case each)', () => {
  it('accepts a next-line disable of a named rule with a reason', () => {
    expect(
      disableProblems('oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened'),
    ).toEqual([]);
    expect(
      disableProblems(
        'oxlint-disable-next-line jsx-a11y/no-static-element-interactions, jsx-a11y/click-events-have-key-events -- the click is only stopped here */}',
      ),
    ).toEqual([]);
  });

  it('rejects a whole-file disable, a disable without a reason and one of an unknown rule', () => {
    expect(disableProblems('oxlint-disable jsx-a11y/no-autofocus')).toHaveLength(1);
    expect(disableProblems('oxlint-disable-next-line jsx-a11y/no-autofocus')).toHaveLength(1);
    expect(disableProblems('oxlint-disable-next-line jsx-a11y/no-autofocus -- short')).toContain(
      'the reason is shorter than 15 characters',
    );
    expect(
      disableProblems('oxlint-disable-next-line jsx-a11y/not-a-rule -- a reason that is long enough'),
    ).toEqual(['jsx-a11y/not-a-rule: is no jsx-a11y rule']);
    expect(
      disableProblems('oxlint-disable-next-line react/no-danger -- a reason that is long enough'),
    ).toEqual(['react/no-danger: names a rule of another plugin']);
  });

  it('finds the directives of a source, whatever the comment style, including bare rule-less disables', () => {
    const source = [
      '// oxlint-disable-next-line jsx-a11y/no-autofocus -- a reason that is long enough',
      '{/* oxlint-disable-next-line jsx-a11y/no-autofocus -- a reason that is long enough */}',
      '// oxlint-disable-next-line no-console -- not an accessibility rule',
      '// oxlint-disable',
      '{/* oxlint-disable-next-line -- blank rule silently suppresses jsx-a11y */}',
    ].join('\n');
    expect(a11yDisables('x.tsx', source).map((d) => d.line)).toEqual([1, 2, 4, 5]);
    expect(disableProblems('oxlint-disable')).toHaveLength(1);
    expect(
      disableProblems('oxlint-disable-next-line -- blank rule silently suppresses jsx-a11y */}'),
    ).toHaveLength(1);
  });
});
