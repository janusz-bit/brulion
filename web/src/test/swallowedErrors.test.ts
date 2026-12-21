import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';
import { describe, expect, it } from 'vitest';
import { SWALLOWED_ERRORS_BASELINE } from './swallowedErrors.baseline';

const SRC = resolve(dirname(fileURLToPath(import.meta.url)), '..');

export interface SwallowedErrorCounts {
  catchBlocks: number;
  catchHandlers: number;
}

function unwrapParens(expr: ts.Expression): ts.Expression {
  let cur = expr;
  while (ts.isParenthesizedExpression(cur)) {
    cur = cur.expression;
  }
  return cur;
}

function isDroppedExpression(expr: ts.Expression): boolean {
  const inner = unwrapParens(expr);
  if (inner.kind === ts.SyntaxKind.NullKeyword) {
    return true;
  }
  if (ts.isIdentifier(inner) && inner.text === 'undefined') {
    return true;
  }
  if (ts.isVoidExpression(inner)) {
    return true;
  }
  return false;
}

function isEmptyBlock(block: ts.Block): boolean {
  return block.statements.every((stmt) => ts.isEmptyStatement(stmt));
}

function isSwallowedCallback(node: ts.Expression): boolean {
  const fn = unwrapParens(node);
  if (!ts.isArrowFunction(fn) && !ts.isFunctionExpression(fn)) {
    return false;
  }
  if (!ts.isBlock(fn.body)) {
    return isDroppedExpression(fn.body);
  }
  const nonEmpty = fn.body.statements.filter((stmt) => !ts.isEmptyStatement(stmt));
  if (nonEmpty.length === 0) {
    return true;
  }
  if (nonEmpty.length === 1 && ts.isReturnStatement(nonEmpty[0]!)) {
    const ret = nonEmpty[0]!.expression;
    return !ret || isDroppedExpression(ret);
  }
  return false;
}

export function countSwallowedErrors(fileName: string, text: string): SwallowedErrorCounts {
  const scriptKind = fileName.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const sourceFile = ts.createSourceFile(fileName, text, ts.ScriptTarget.Latest, false, scriptKind);
  let catchBlocks = 0;
  let catchHandlers = 0;

  const visit = (node: ts.Node): void => {
    if (ts.isCatchClause(node) && isEmptyBlock(node.block)) {
      catchBlocks += 1;
    } else if (
      ts.isCallExpression(node) &&
      ts.isPropertyAccessExpression(node.expression) &&
      node.expression.name.text === 'catch' &&
      node.arguments.length >= 1 &&
      isSwallowedCallback(node.arguments[0]!)
    ) {
      catchHandlers += 1;
    }
    ts.forEachChild(node, visit);
  };

  visit(sourceFile);
  return { catchBlocks, catchHandlers };
}

function walkNonTestSources(folder: string): string[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const full = join(folder, entry.name);
    if (entry.isDirectory()) {
      return entry.name === 'wasm' || entry.name === 'test' || entry.name === '__tests__'
        ? []
        : walkNonTestSources(full);
    }
    return /\.tsx?$/.test(entry.name) && !/\.(test|spec|d)\.tsx?$/.test(entry.name) ? [full] : [];
  });
}

export function checkSwallowedErrorsBaseline(
  measured: ReadonlyMap<string, SwallowedErrorCounts>,
  baseline: Readonly<Record<string, readonly [number, number]>>,
): string[] {
  const problems: string[] = [];
  const baselineKeys = Object.keys(baseline);
  const sortedKeys = [...baselineKeys].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  if (baselineKeys.some((k, idx) => k !== sortedKeys[idx])) {
    problems.push(
      'SWALLOWED_ERRORS_BASELINE keys in web/src/test/swallowedErrors.baseline.ts must be sorted by path.',
    );
  }

  for (const key of baselineKeys) {
    const [bCatch, bHandler] = baseline[key]!;
    if (!measured.has(key)) {
      problems.push(
        `${key}: listed in web/src/test/swallowedErrors.baseline.ts but no such source file exists — remove the entry.`,
      );
      continue;
    }
    if (bCatch === 0 && bHandler === 0) {
      problems.push(
        `${key}: baseline entry is [0, 0] — remove the entry from web/src/test/swallowedErrors.baseline.ts.`,
      );
    }
  }

  const allFiles = [...measured.keys()].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  for (const file of allFiles) {
    const actual = measured.get(file)!;
    const [allowedCatch, allowedHandler] = baseline[file] ?? [0, 0];

    if (actual.catchBlocks > allowedCatch) {
      problems.push(
        `${file}: ${actual.catchBlocks} catch blocks without a statement, the baseline allows ${allowedCatch}. Handle the error, show it to the user, or log it with its reason (diagLogEvent); the baseline is never raised.`,
      );
    } else if (actual.catchBlocks < allowedCatch) {
      problems.push(
        `${file}: ${actual.catchBlocks} catch blocks without a statement, the baseline says ${allowedCatch}: lower its entry in web/src/test/swallowedErrors.baseline.ts in this change.`,
      );
    }

    if (actual.catchHandlers > allowedHandler) {
      problems.push(
        `${file}: ${actual.catchHandlers} .catch handlers that drop the error, the baseline allows ${allowedHandler}. Handle the error, show it to the user, or log it with its reason (diagLogEvent); the baseline is never raised.`,
      );
    } else if (actual.catchHandlers < allowedHandler) {
      problems.push(
        `${file}: ${actual.catchHandlers} .catch handlers that drop the error, the baseline says ${allowedHandler}: lower its entry in web/src/test/swallowedErrors.baseline.ts in this change.`,
      );
    }
  }

  return problems;
}

describe('swallowedErrors ratchet', () => {
  it('counts empty catch blocks and no-op .catch handlers accurately on inline sources', () => {
    const countedSource = `
      try { a(); } catch {}
      try { b(); } catch { /* komentarz z żółwiem */ }
      try { c(); } catch (e) { ; }
      p.catch(() => {});
      p.catch(() => undefined);
      p.catch(() => (null));
      p.catch(() => void 0);
      p.catch(function () {});
      p.catch(async () => { /* nic */ });
      p.catch(() => { return; });
      p?.catch(() => {});
    `;
    expect(countSwallowedErrors('inline.ts', countedSource)).toEqual({
      catchBlocks: 3,
      catchHandlers: 8,
    });

    const handledSource = `
      try { a(); } catch (e) { report(e); }
      p.catch((e) => { report(e); });
      p.catch(report);
      p.catch(() => []);
      p.catch(() => { throw new Error('x'); });
      const s = 'catch {}';
      const t = \`.catch(() => {})\`;
      // catch {}
      export function View() {
        return <div>catch {} zażółć gęślą jaźń</div>;
      }
    `;
    expect(countSwallowedErrors('inline.tsx', handledSource)).toEqual({
      catchBlocks: 0,
      catchHandlers: 0,
    });
  });

  it('handles empty and malformed sources without throwing', () => {
    expect(countSwallowedErrors('empty.ts', '')).toEqual({ catchBlocks: 0, catchHandlers: 0 });
    expect(() =>
      countSwallowedErrors('broken.ts', 'try { x(); } catch { {{{{{'),
    ).not.toThrow();
  });

  it('reports higher, lower, stale, zero, and unsorted baseline mismatches', () => {
    const measured = new Map<string, SwallowedErrorCounts>([
      ['a.ts', { catchBlocks: 3, catchHandlers: 0 }],
      ['b.ts', { catchBlocks: 1, catchHandlers: 0 }],
    ]);
    const problems = checkSwallowedErrorsBaseline(measured, {
      'z.ts': [1, 0],
      'a.ts': [2, 0],
      'b.ts': [2, 0],
    });
    expect(problems.some((p) => p.includes('must be sorted'))).toBe(true);
    expect(problems.some((p) => p.includes('z.ts') && p.includes('remove the entry'))).toBe(true);
    expect(problems.some((p) => p.includes('a.ts') && p.includes('the baseline allows 2'))).toBe(
      true,
    );
    expect(problems.some((p) => p.includes('b.ts') && p.includes('lower its entry'))).toBe(true);
  });

  it(
    'matches the per-file swallowed-error baseline across web/src (counts may only fall)',
    () => {
      const measured = new Map<string, SwallowedErrorCounts>();
      for (const file of walkNonTestSources(SRC)) {
        const rel = relative(SRC, file).replace(/\\/g, '/');
        const text = readFileSync(file, 'utf8');
        measured.set(rel, countSwallowedErrors(rel, text));
      }
      const problems = checkSwallowedErrorsBaseline(measured, SWALLOWED_ERRORS_BASELINE);
      expect(problems, problems.join('\n')).toEqual([]);
    },
    120_000,
  );
});
