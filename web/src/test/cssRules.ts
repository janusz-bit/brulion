export interface CssDeclaration {
  property: string;
  value: string;
  important: boolean;
}

export interface CssRule {
  selector: string;
  atRules: string[];
  declarations: CssDeclaration[];
}

export interface ParsedStylesheet {
  rules: CssRule[];
  mediaQueries: string[];
}

const TRANSPARENT_AT_RULE = /^@(?:media|supports|container|layer)\b/i;

function stripComments(css: string): string {
  return css.replace(/\/\*[\s\S]*?\*\//g, (match) => match.replace(/[^\n]/g, ' '));
}

function collapseWs(text: string): string {
  return text.replace(/\s+/g, ' ').trim();
}

/**
 * Style rules outside @keyframes, @font-face and other at-rules that hold no style rules of the page.
 * Throws on unbalanced braces and on nested style rules so a future nested sheet fails loudly.
 */
export function parseStylesheet(css: string): ParsedStylesheet {
  const clean = stripComments(css);
  const rules: CssRule[] = [];
  const mediaQueries: string[] = [];

  type StackEntry = { kind: 'at'; prelude: string } | { kind: 'opaque' } | { kind: 'rule' };
  const stack: StackEntry[] = [];
  let current: { rule: CssRule; opaque: boolean } | null = null;
  let start = 0;

  const n = clean.length;
  let i = 0;
  while (i < n) {
    const ch = clean[i]!;
    if (ch === '"' || ch === "'") {
      let j = i + 1;
      while (j < n && clean[j] !== ch) {
        j += clean[j] === '\\' ? 2 : 1;
      }
      i = j + 1;
      continue;
    }
    if (ch === '(') {
      let depth = 1;
      let j = i + 1;
      while (j < n && depth > 0) {
        const inner = clean[j]!;
        if (inner === '"' || inner === "'") {
          let k = j + 1;
          while (k < n && clean[k] !== inner) {
            k += clean[k] === '\\' ? 2 : 1;
          }
          j = k + 1;
          continue;
        }
        if (inner === '(') depth += 1;
        else if (inner === ')') depth -= 1;
        j += 1;
      }
      i = j;
      continue;
    }
    if (ch === '{') {
      const header = collapseWs(clean.slice(start, i));
      if (header.startsWith('@')) {
        if (TRANSPARENT_AT_RULE.test(header)) {
          stack.push({ kind: 'at', prelude: header });
          if (/^@media\b/i.test(header)) {
            mediaQueries.push(header);
          }
        } else {
          stack.push({ kind: 'opaque' });
        }
        current = null;
      } else {
        if (stack.some((entry) => entry.kind === 'rule')) {
          throw new Error(`Nested rule "${header}": CSS nesting is not supported by this walker`);
        }
        const atRules = stack
          .filter((entry): entry is { kind: 'at'; prelude: string } => entry.kind === 'at')
          .map((entry) => entry.prelude);
        const opaque = stack.some((entry) => entry.kind === 'opaque');
        const rule: CssRule = { selector: header, atRules, declarations: [] };
        if (!opaque) {
          rules.push(rule);
        }
        current = { rule, opaque };
        stack.push({ kind: 'rule' });
      }
      start = i + 1;
    } else if (ch === ';' || ch === '}') {
      if (current !== null) {
        const segment = clean.slice(start, i).trim();
        const colonIdx = segment.indexOf(':');
        if (colonIdx !== -1) {
          const property = segment.slice(0, colonIdx).trim().toLowerCase();
          const rawValue = collapseWs(segment.slice(colonIdx + 1));
          const important = /\s*!important$/i.test(rawValue);
          const value = rawValue.replace(/\s*!important$/i, '').trim();
          current.rule.declarations.push({ property, value, important });
        }
      }
      if (ch === '}') {
        if (stack.length === 0) {
          throw new Error('Unbalanced closing brace "}" in stylesheet');
        }
        stack.pop();
        current = null;
      }
      start = i + 1;
    }
    i += 1;
  }

  if (stack.length > 0) {
    throw new Error('Unbalanced opening brace "{" in stylesheet');
  }

  return { rules, mediaQueries };
}
