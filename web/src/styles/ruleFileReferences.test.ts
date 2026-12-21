import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { parseRuleFile, testTitles } from '@/test/ruleFile';

const STYLES_DIR = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(STYLES_DIR, '../../..');
const RULE_FILE_PATH = resolve(REPO_ROOT, '.claude/rules/design.md');

describe('.claude/rules/design.md structure and enforcing test references', () => {
  it('scopes the rule file to the four frontend folders and keeps it within 100 to 150 lines', () => {
    const markdown = readFileSync(RULE_FILE_PATH, 'utf8');
    const parsed = parseRuleFile(markdown);

    expect(parsed.paths).toEqual([
      'web/src/components/**',
      'web/src/shell/**',
      'web/src/views/**',
      'web/src/styles/**',
    ]);
    expect(parsed.lineCount).toBeGreaterThanOrEqual(100);
    expect(parsed.lineCount).toBeLessThanOrEqual(150);
  });

  it('ends every rule with its enforcing test or says that nothing enforces it', () => {
    const markdown = readFileSync(RULE_FILE_PATH, 'utf8');
    const parsed = parseRuleFile(markdown);
    expect(parsed.rules.length).toBeGreaterThanOrEqual(20);
    for (const rule of parsed.rules) {
      if (rule.references.length === 0) {
        expect(rule.text).toMatch(/Not enforced yet\.$/);
      } else {
        expect(rule.text).toContain('Enforced by:');
      }
    }
  });

  it('names only test files and titles that exist', () => {
    const markdown = readFileSync(RULE_FILE_PATH, 'utf8');
    const parsed = parseRuleFile(markdown);
    const titleCache = new Map<string, Set<string>>();
    const sourceCache = new Map<string, string>();
    const missing: string[] = [];

    for (const rule of parsed.rules) {
      for (const ref of rule.references) {
        const fullPath = resolve(REPO_ROOT, ref.path);
        if (!existsSync(fullPath)) {
          missing.push(`line ${rule.line}: missing file "${ref.path}" for title "${ref.title}"`);
          continue;
        }
        let source = sourceCache.get(ref.path);
        if (source === undefined) {
          source = readFileSync(fullPath, 'utf8');
          sourceCache.set(ref.path, source);
        }
        if (ref.path.endsWith('.ts') || ref.path.endsWith('.tsx')) {
          let titles = titleCache.get(ref.path);
          if (!titles) {
            titles = testTitles(source);
            titleCache.set(ref.path, titles);
          }
          if (!titles.has(ref.title)) {
            missing.push(
              `line ${rule.line}: test title "${ref.title}" not found in "${ref.path}"`,
            );
          }
        } else if (ref.path.endsWith('.rs')) {
          const fnRe = new RegExp(`\\bfn\\s+${ref.title.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\(`);
          if (!fnRe.test(source)) {
            missing.push(
              `line ${rule.line}: Rust fn "${ref.title}" not found in "${ref.path}"`,
            );
          }
        } else if (!source.includes(ref.title)) {
          missing.push(`line ${rule.line}: label "${ref.title}" not found in "${ref.path}"`);
        }
      }
    }

    expect(missing).toEqual([]);
  });

  it('parses valid multi-reference fixtures and rejects malformed ones', () => {
    const valid = [
      '---',
      'paths:',
      '  - "web/src/styles/**"',
      '---',
      '',
      '- Rule with Polish text, apostrophe, backtick and colons.',
      "  Enforced by: `web/src/a.test.ts :: it's `ok` :: zażółć gęślą jaźń`;",
      '  `web/src/b.test.ts :: second ref`',
      '- Unenforced rule.',
      '  Not enforced yet.',
    ].join('\n');

    const parsed = parseRuleFile(valid);
    expect(parsed.rules).toHaveLength(2);
    expect(parsed.rules[0]!.references).toEqual([
      { path: 'web/src/a.test.ts', title: "it's `ok` :: zażółć gęślą jaźń" },
      { path: 'web/src/b.test.ts', title: 'second ref' },
    ]);
    expect(parsed.rules[1]!.references).toEqual([]);

    expect(() => parseRuleFile('# no frontmatter\n- rule\n  Not enforced yet.')).toThrow(/line 1/);
    expect(() =>
      parseRuleFile('---\npaths:\n  - "a"\n---\n- rule without verdict\n'),
    ).toThrow(/line 5/);
    expect(() =>
      parseRuleFile('---\npaths:\n  - "a"\n---\n- bad ref\n  Enforced by: `missing-separator`\n'),
    ).toThrow(/line 5/);

    const sampleTests = `
      describe('Active suite', () => {
        it('active test with zażółć', () => {});
        test("double quoted test", () => {});
        it.skip('skipped test', () => {});
        it.todo('todo test');
        xit('xit test', () => {});
      });
    `;
    const titles = testTitles(sampleTests);
    expect(titles.has('Active suite')).toBe(true);
    expect(titles.has('active test with zażółć')).toBe(true);
    expect(titles.has('double quoted test')).toBe(true);
    expect(titles.has('skipped test')).toBe(false);
    expect(titles.has('todo test')).toBe(false);
    expect(titles.has('xit test')).toBe(false);
  });
});
