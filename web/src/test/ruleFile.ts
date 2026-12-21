export interface RuleReference {
  path: string;
  title: string;
}

export interface Rule {
  line: number;
  text: string;
  references: RuleReference[];
}

export interface RuleFile {
  paths: string[];
  lineCount: number;
  rules: Rule[];
}

/**
 * Parses a path-scoped `.claude/rules/*.md` file.
 * Throws with the line number on missing frontmatter, non-quoted path entries,
 * a rule without a verdict, or a malformed reference.
 */
export function parseRuleFile(markdown: string): RuleFile {
  const normalized = markdown.replace(/\r\n/g, '\n');
  const lines = normalized.split('\n');
  const trimmedLines = normalized.replace(/\n$/, '').split('\n');

  if (lines[0] !== '---') {
    throw new Error('line 1: rule file must start with "---" frontmatter');
  }
  const endIdx = lines.indexOf('---', 1);
  if (endIdx === -1) {
    throw new Error('line 1: frontmatter is not closed by "---"');
  }

  const paths: string[] = [];
  let inPaths = false;
  for (let i = 1; i < endIdx; i += 1) {
    const raw = lines[i]!;
    if (!raw.trim()) continue;
    if (raw.trim() === 'paths:') {
      inPaths = true;
      continue;
    }
    if (inPaths) {
      const match = /^\s+-\s+"([^"]+)"\s*$/.exec(raw);
      if (!match) {
        throw new Error(`line ${i + 1}: paths entry must be a double-quoted string: ${raw}`);
      }
      paths.push(match[1]!);
    } else {
      throw new Error(`line ${i + 1}: unexpected frontmatter line: ${raw}`);
    }
  }
  if (paths.length === 0) {
    throw new Error('line 2: frontmatter must declare at least one entry in paths');
  }

  const rawRules: Array<{ startLine: number; lines: string[] }> = [];
  let current: { startLine: number; lines: string[] } | null = null;
  for (let i = endIdx + 1; i < lines.length; i += 1) {
    const line = lines[i]!;
    if (line.startsWith('- ')) {
      current = { startLine: i + 1, lines: [line] };
      rawRules.push(current);
    } else if (current !== null && line.startsWith('  ')) {
      current.lines.push(line);
    } else {
      current = null;
    }
  }

  const rules: Rule[] = [];
  for (const item of rawRules) {
    const joined = item.lines.map((l) => l.trim()).join(' ');
    if (joined.endsWith('Not enforced yet.')) {
      rules.push({ line: item.startLine, text: joined, references: [] });
      continue;
    }
    const markerIdx = joined.indexOf('Enforced by:');
    if (markerIdx === -1) {
      throw new Error(
        `line ${item.startLine}: rule must end with "Enforced by: ..." or "Not enforced yet."`,
      );
    }
    const tail = joined.slice(markerIdx + 'Enforced by:'.length).trim();
    const refs: RuleReference[] = [];
    // Parse semicolon-separated backtick references; a title may contain backticks only when escaped,
    // or we match `` `...` `` separated by `;`.
    const parts = tail.split(/;\s*(?=`)/);
    for (const part of parts) {
      const trimmed = part.trim();
      if (!trimmed.startsWith('`') || !trimmed.endsWith('`') || trimmed.length < 2) {
        throw new Error(`line ${item.startLine}: malformed reference in Enforced by: ${trimmed}`);
      }
      const inner = trimmed.slice(1, -1);
      const sepIdx = inner.indexOf(' :: ');
      if (sepIdx === -1) {
        throw new Error(`line ${item.startLine}: reference missing " :: " separator: ${trimmed}`);
      }
      const refPath = inner.slice(0, sepIdx).trim();
      const title = inner.slice(sepIdx + 4).trim();
      if (!refPath || !title) {
        throw new Error(`line ${item.startLine}: empty path or title in reference: ${trimmed}`);
      }
      refs.push({ path: refPath, title });
    }
    if (refs.length === 0) {
      throw new Error(`line ${item.startLine}: Enforced by has no references`);
    }
    rules.push({ line: item.startLine, text: joined, references: refs });
  }

  return { paths, lineCount: trimmedLines.length, rules };
}

/**
 * First string argument of every active it(, test( and describe( — not .skip, .todo or xit.
 */
export function testTitles(source: string): Set<string> {
  const out = new Set<string>();
  const re = /(?<![.\w$])(?:it|test|describe)\(\s*(['"`])((?:\\.|(?!\1)[\s\S])*)\1/g;
  for (const match of source.matchAll(re)) {
    const raw = match[2] ?? '';
    out.add(raw.replace(/\\(.)/g, '$1'));
  }
  return out;
}
