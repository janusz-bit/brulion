import fs from 'node:fs';
import path from 'node:path';
import ts from 'typescript';
import { describe, expect, it } from 'vitest';
import { LITERAL_ALLOW_LIST, type LiteralAllowEntry } from './literalAllowList';

/**
 * No text the user reads may be written in a component. JSX text, the literals in `aria-label`,
 * `placeholder`, `title`, `alt` and friends, and the strings a JSX expression puts on the screen
 * ("{ok ? 'ON' : 'OFF'}") come from the dictionaries (`t('key')`), so that Polish, English and
 * German stay in step and a translator finds every word in one place.
 *
 * What is not language is exempt here by a pattern (keyboard shortcuts, URLs, e-mail addresses) or
 * listed with its reason in `literalAllowList.ts` (brands, units, code, file names).
 */

const ROOT = path.resolve(__dirname, '..');

/** Attributes whose value a person reads or hears. */
const USER_VISIBLE_ATTRIBUTES = new Set([
  'aria-label',
  'aria-description',
  'aria-roledescription',
  'aria-valuetext',
  'aria-placeholder',
  'placeholder',
  'title',
  'alt',
  'label',
]);

/** A finding needs a run of two letters: "·", "→", "×" and "{' '}" are not words. */
const HAS_WORD = /\p{L}{2,}/u;

const KEY = '(?:Ctrl|Alt|Shift|Cmd|Meta|Esc|Enter|Tab|Space|F\\d{1,2})';
const KEY_PART = `(?:${KEY}|[A-Za-z0-9.,\\\\/\\[\\]=-]|[↑↓←→↵⌫⌘⌥⇧])`;
/** Keyboard shortcuts such as "Esc", "Ctrl+Shift+H", " (Alt+←)" and "Ctrl ↵": the same in every language. */
const SHORTCUT = new RegExp(`^\\s*\\(?\\s*${KEY}(?:[+ ]${KEY_PART}+)*\\s*\\)?\\s*$`);
/** A URL or an e-mail address (an example value, not a sentence). */
const URL_OR_EMAIL = /^\s*(?:https?:\/\/\S*|[^\s@]+@[^\s@]+\.[a-z]{2,}(?:,\s*[^\s@]+@[^\s@]+\.[a-z]{2,})*)\s*$/i;

export function isExemptByPattern(text: string): boolean {
  return SHORTCUT.test(text) || URL_OR_EMAIL.test(text);
}

export interface LiteralFinding {
  file: string;
  line: number;
  kind: 'text' | 'expression' | 'attribute';
  attribute?: string;
  text: string;
}

/** The text of the string literals an expression can put on the screen (`a ? 'x' : 'y'`, `` `x ${y}` ``). */
function literalTexts(expr: ts.Expression | undefined): string[] {
  if (!expr) return [];
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) return [expr.text];
  if (ts.isTemplateExpression(expr)) {
    return [expr.head.text, ...expr.templateSpans.map((span) => span.literal.text)];
  }
  if (ts.isConditionalExpression(expr)) {
    return [...literalTexts(expr.whenTrue), ...literalTexts(expr.whenFalse)];
  }
  if (ts.isBinaryExpression(expr)) {
    const operator = expr.operatorToken.kind;
    const chooses =
      operator === ts.SyntaxKind.BarBarToken ||
      operator === ts.SyntaxKind.QuestionQuestionToken ||
      operator === ts.SyntaxKind.AmpersandAmpersandToken;
    return chooses ? [...literalTexts(expr.left), ...literalTexts(expr.right)] : [];
  }
  if (ts.isParenthesizedExpression(expr)) return literalTexts(expr.expression);
  return [];
}

/** Finds the user-visible literals of one TSX source. */
export function scanSource(fileName: string, source: string): LiteralFinding[] {
  const sf = ts.createSourceFile(fileName, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const findings: LiteralFinding[] = [];
  const add = (node: ts.Node, kind: LiteralFinding['kind'], text: string, attribute?: string) => {
    if (!HAS_WORD.test(text) || isExemptByPattern(text)) return;
    const line = sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1;
    findings.push({ file: fileName, line, kind, text, ...(attribute ? { attribute } : {}) });
  };
  const visit = (node: ts.Node): void => {
    if (ts.isJsxText(node)) {
      add(node, 'text', node.text.replace(/\s+/g, ' ').trim());
    } else if (ts.isJsxAttribute(node)) {
      const name = node.name.getText(sf);
      const init = node.initializer;
      if (USER_VISIBLE_ATTRIBUTES.has(name) && init) {
        const texts = ts.isStringLiteral(init)
          ? [init.text]
          : ts.isJsxExpression(init)
            ? literalTexts(init.expression)
            : [];
        for (const text of texts) add(node, 'attribute', text, name);
      }
    } else if (
      ts.isJsxExpression(node) &&
      node.parent &&
      (ts.isJsxElement(node.parent) || ts.isJsxFragment(node.parent))
    ) {
      for (const text of literalTexts(node.expression)) add(node, 'expression', text);
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return findings;
}

function* sourceFiles(dir: string): Generator<string> {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) yield* sourceFiles(full);
    else if (full.endsWith('.tsx') && !/\.(test|spec)\.tsx$/.test(full)) yield full;
  }
}

/** A finding is covered by an entry for the same file and the exact same text (never by line). */
export function unlisted(
  findings: LiteralFinding[],
  allow: readonly LiteralAllowEntry[],
): LiteralFinding[] {
  return findings.filter(
    (finding) => !allow.some((entry) => entry.file === finding.file && entry.text === finding.text),
  );
}

/** The entries no finding needs (a literal that was translated or deleted): they must go. */
export function stale(findings: LiteralFinding[], allow: readonly LiteralAllowEntry[]): LiteralAllowEntry[] {
  return allow.filter(
    (entry) => !findings.some((finding) => finding.file === entry.file && finding.text === entry.text),
  );
}

const allFindings: LiteralFinding[] = [];
for (const file of sourceFiles(ROOT)) {
  const rel = path.relative(ROOT, file).split(path.sep).join('/');
  allFindings.push(...scanSource(rel, fs.readFileSync(file, 'utf8')));
}

describe('no user-visible literal outside the dictionaries', () => {
  it('finds every literal a component shows in a place the allow-list does not cover', () => {
    const rest = unlisted(allFindings, LITERAL_ALLOW_LIST).map(
      (finding) =>
        `${finding.file}:${finding.line} ${finding.attribute ?? finding.kind}: ${JSON.stringify(finding.text)}` +
        ' — move it into web/src/i18n/{pl,en,de}.ts, or list it in literalAllowList.ts with the reason',
    );
    expect(rest).toEqual([]);
  });

  it('lists only literals that are still there, in files that exist, each with a reason', () => {
    expect(
      stale(allFindings, LITERAL_ALLOW_LIST).map((entry) => `${entry.file}: ${JSON.stringify(entry.text)}`),
    ).toEqual([]);
    for (const entry of LITERAL_ALLOW_LIST) {
      expect(fs.existsSync(path.join(ROOT, entry.file)), `${entry.file} does not exist`).toBe(true);
      expect(entry.reason.trim().length, `${entry.file} ${JSON.stringify(entry.text)}: reason too short`).toBeGreaterThanOrEqual(
        15,
      );
    }
    const keys = LITERAL_ALLOW_LIST.map((entry) => `${entry.file}\0${entry.text}`);
    expect(new Set(keys).size, 'an entry is listed twice').toBe(keys.length);
  });

  it('scans the component files (a scan that sees nothing proves nothing)', () => {
    const files = [...sourceFiles(ROOT)];
    expect(files.length).toBeGreaterThan(150);
    expect(allFindings.length).toBeGreaterThan(30);
  });
});

describe('the literal scan on fixtures (a failing and a passing case each)', () => {
  const scan = (source: string) => scanSource('Fixture.tsx', source).map((f) => f.text);

  it('flags JSX text and passes a translated one', () => {
    expect(scan('const A = () => <p>Zapisz</p>;')).toEqual(['Zapisz']);
    expect(scan("const A = () => <p>{t('save')}</p>;")).toEqual([]);
  });

  it('flags a literal in a user-visible attribute, with Polish diacritics', () => {
    expect(scan('const A = () => <input aria-label="Zażółć gęślą jaźń" />;')).toEqual(['Zażółć gęślą jaźń']);
    expect(scan('const A = () => <input placeholder="Nazwa pliku" title="Ścieżka" alt="Obraz" />;')).toEqual([
      'Nazwa pliku',
      'Ścieżka',
      'Obraz',
    ]);
    expect(scan("const A = () => <input aria-label={t('x')} data-testid=\"save-button\" className=\"b-field\" />;")).toEqual(
      [],
    );
  });

  it('flags the strings of a conditional and of a fallback', () => {
    expect(scan("const A = () => <b>{on ? 'ON' : 'OFF'}</b>;")).toEqual(['ON', 'OFF']);
    expect(scan("const A = () => <i aria-label={label ?? 'Hide'} />;")).toEqual(['Hide']);
    expect(scan("const A = () => <i aria-label={`Expand ${title}`} />;")).toEqual(['Expand ']);
  });

  it('passes keyboard shortcuts, URLs, e-mail addresses and symbols', () => {
    expect(scan('const A = () => <kbd>Esc</kbd>;')).toEqual([]);
    expect(scan('const A = () => <kbd>Ctrl+Shift+H</kbd>;')).toEqual([]);
    expect(scan('const A = () => <kbd>Alt+Shift+↑</kbd>;')).toEqual([]);
    expect(scan("const A = () => <b title={`${t('x')} (Ctrl+K)`} />;")).toEqual([]);
    expect(scan('const A = () => <input placeholder="https://notes.example.org" />;')).toEqual([]);
    expect(scan('const A = () => <input placeholder="anna@example.org, jan@example.org" />;')).toEqual([]);
    expect(scan('const A = () => <span>·</span>;')).toEqual([]);
    expect(scan("const A = () => <span>{' '}</span>;")).toEqual([]);
  });

  it('matches allow-list entries by file and exact text, never by line', () => {
    const finding: LiteralFinding = { file: 'A.tsx', line: 3, kind: 'text', text: 'Aa' };
    const entry: LiteralAllowEntry = { file: 'A.tsx', text: 'Aa', reason: 'the glyph of case-sensitive search' };
    expect(unlisted([finding], [entry])).toEqual([]);
    expect(unlisted([{ ...finding, line: 99 }], [entry])).toEqual([]);
    expect(unlisted([finding], [{ ...entry, text: 'AA' }])).toEqual([finding]);
    expect(unlisted([finding], [{ ...entry, file: 'B.tsx' }])).toEqual([finding]);
    expect(stale([finding], [entry])).toEqual([]);
    expect(stale([], [entry])).toEqual([entry]);
  });
});
