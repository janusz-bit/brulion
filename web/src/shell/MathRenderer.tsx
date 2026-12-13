import type { ReactNode } from 'react';

const LATEX_SYMBOLS: Record<string, string> = {
  // Greek lowercase
  alpha: 'α',
  beta: 'β',
  gamma: 'γ',
  delta: 'δ',
  epsilon: 'ϵ',
  varepsilon: 'ε',
  zeta: 'ζ',
  eta: 'η',
  theta: 'θ',
  vartheta: 'ϑ',
  iota: 'ι',
  kappa: 'κ',
  lambda: 'λ',
  mu: 'μ',
  nu: 'ν',
  xi: 'ξ',
  pi: 'π',
  varpi: 'ϖ',
  rho: 'ρ',
  varrho: 'ϱ',
  sigma: 'σ',
  varsigma: 'ς',
  tau: 'τ',
  upsilon: 'υ',
  phi: 'ϕ',
  varphi: 'φ',
  chi: 'χ',
  psi: 'ψ',
  omega: 'ω',
  // Greek uppercase
  Gamma: 'Γ',
  Delta: 'Δ',
  Theta: 'Θ',
  Lambda: 'Λ',
  Xi: 'Ξ',
  Pi: 'Π',
  Sigma: 'Σ',
  Upsilon: 'Υ',
  Phi: 'Φ',
  Psi: 'Ψ',
  Omega: 'Ω',
  // Operators & relations
  pm: '±',
  mp: '∓',
  times: '×',
  div: '÷',
  cdot: '·',
  cdots: '⋯',
  ldots: '…',
  dots: '…',
  vdots: '⋮',
  ddots: '⋱',
  ast: '∗',
  star: '⋆',
  circ: '∘',
  bullet: '•',
  oplus: '⊕',
  otimes: '⊗',
  leq: '≤',
  le: '≤',
  geq: '≥',
  ge: '≥',
  neq: '≠',
  ne: '≠',
  approx: '≈',
  equiv: '≡',
  sim: '∼',
  simeq: '≃',
  cong: '≅',
  propto: '∝',
  ll: '≪',
  gg: '≫',
  subset: '⊂',
  supset: '⊃',
  subseteq: '⊆',
  supseteq: '⊇',
  in: '∈',
  notin: '∉',
  ni: '∋',
  cup: '∪',
  cap: '∩',
  setminus: '∖',
  emptyset: '∅',
  varnothing: '∅',
  forall: '∀',
  exists: '∃',
  nexists: '∄',
  neg: '¬',
  lnot: '¬',
  land: '∧',
  lor: '∨',
  implies: '⟹',
  iff: '⟺',
  therefore: '∴',
  because: '∵',
  infty: '∞',
  partial: '∂',
  nabla: '∇',
  angle: '∠',
  perp: '⊥',
  parallel: '∥',
  degree: '°',
  prime: '′',
  hbar: 'ℏ',
  ell: 'ℓ',
  Re: 'ℜ',
  Im: 'ℑ',
  aleph: 'ℵ',
  // Arrows
  to: '→',
  rightarrow: '→',
  leftarrow: '←',
  leftrightarrow: '↔',
  Rightarrow: '⇒',
  Leftarrow: '⇐',
  Leftrightarrow: '⇔',
  mapsto: '↦',
  uparrow: '↑',
  downarrow: '↓',
  longrightarrow: '⟶',
  longleftarrow: '⟵',
  // Big operators
  sum: '∑',
  prod: '∏',
  coprod: '∐',
  int: '∫',
  iint: '∬',
  iiint: '∭',
  oint: '∮',
  bigcup: '⋃',
  bigcap: '⋂',
  // Spacing & punctuation
  quad: '\u2001',
  qquad: '\u2001\u2001',
  ',': '\u2009',
  ';': '\u2005',
  ':': '\u2005',
  '!': '',
  ' ': '\u00A0',
  '%': '%',
  '{': '{',
  '}': '}',
  _: '_',
  '#': '#',
  $: '$',
  '&': '&',
  '\\': '\n',
  langle: '⟨',
  rangle: '⟩',
  lfloor: '⌊',
  rfloor: '⌋',
  lceil: '⌈',
  rceil: '⌉',
  lvert: '|',
  rvert: '|',
  lVert: '‖',
  rVert: '‖',
};

const BLACKBOARD_BOLD: Record<string, string> = {
  A: '𝔸',
  B: '𝔹',
  C: 'ℂ',
  D: '𝔻',
  E: '𝔼',
  F: '𝔽',
  G: '𝔾',
  H: 'ℍ',
  I: '𝕀',
  J: '𝕁',
  K: '𝕂',
  L: '𝕃',
  M: '𝕄',
  N: 'ℕ',
  O: '𝕆',
  P: 'ℙ',
  Q: 'ℚ',
  R: 'ℝ',
  S: '𝕊',
  T: '𝕋',
  U: '𝕌',
  V: '𝕍',
  W: '𝕎',
  X: '𝕏',
  Y: '𝕐',
  Z: 'ℤ',
};

const MATH_FUNCTIONS = new Set([
  'sin',
  'cos',
  'tan',
  'cot',
  'sec',
  'csc',
  'arcsin',
  'arccos',
  'arctan',
  'sinh',
  'cosh',
  'tanh',
  'log',
  'ln',
  'lg',
  'exp',
  'lim',
  'limsup',
  'liminf',
  'sup',
  'inf',
  'max',
  'min',
  'arg',
  'det',
  'dim',
  'gcd',
  'hom',
  'ker',
  'Pr',
  'deg',
  'mod',
]);

interface Cursor {
  src: string;
  pos: number;
}

function skipWs(cur: Cursor): void {
  while (cur.pos < cur.src.length && /\s/.test(cur.src[cur.pos]!)) {
    cur.pos += 1;
  }
}

function readBalanced(cur: Cursor, openCh: string, closeCh: string): string {
  skipWs(cur);
  if (cur.src[cur.pos] !== openCh) return '';
  cur.pos += 1;
  let depth = 1;
  const start = cur.pos;
  while (cur.pos < cur.src.length && depth > 0) {
    const ch = cur.src[cur.pos]!;
    if (ch === '\\' && cur.pos + 1 < cur.src.length) {
      cur.pos += 2;
      continue;
    }
    if (ch === openCh) depth += 1;
    else if (ch === closeCh) depth -= 1;
    cur.pos += 1;
  }
  return depth === 0 ? cur.src.slice(start, cur.pos - 1) : cur.src.slice(start);
}

function readArg(cur: Cursor): string {
  skipWs(cur);
  if (cur.pos >= cur.src.length) return '';
  if (cur.src[cur.pos] === '{') {
    return readBalanced(cur, '{', '}');
  }
  if (cur.src[cur.pos] === '\\') {
    const start = cur.pos;
    cur.pos += 1;
    while (cur.pos < cur.src.length && /[A-Za-z]/.test(cur.src[cur.pos]!)) {
      cur.pos += 1;
    }
    if (cur.pos === start + 1 && cur.pos < cur.src.length) cur.pos += 1;
    return cur.src.slice(start, cur.pos);
  }
  const ch = cur.src[cur.pos]!;
  cur.pos += 1;
  return ch;
}

function renderMatrixEnv(
  env: string,
  body: string,
  keyPrefix: string,
  depth: number,
  display: boolean,
): ReactNode {
  const rows = body
    .split(/\\\\/)
    .map((r) => r.trim())
    .filter((r) => r.length > 0);
  const [leftFence, rightFence]: [string, string] =
    env === 'pmatrix'
      ? ['(', ')']
      : env === 'bmatrix'
        ? ['[', ']']
        : env === 'Bmatrix'
          ? ['{', '}']
          : env === 'vmatrix'
            ? ['|', '|']
            : env === 'Vmatrix'
              ? ['‖', '‖']
              : env === 'cases'
                ? ['{', '']
                : ['', ''];

  return (
    <span key={keyPrefix} className="math-matrix-wrap">
      {leftFence ? <span className="math-fence">{leftFence}</span> : null}
      <span className="math-matrix" role="table">
        {rows.map((row, rIdx) => {
          const cols = row.split('&');
          return (
            <span key={`${keyPrefix}-r${rIdx}`} className="math-matrix-row" role="row">
              {cols.map((col, cIdx) => (
                <span
                  key={`${keyPrefix}-r${rIdx}-c${cIdx}`}
                  className={
                    env === 'aligned' || env === 'align' || env === 'align*'
                      ? `math-matrix-cell math-matrix-cell--align-${cIdx % 2 === 0 ? 'right' : 'left'}`
                      : 'math-matrix-cell'
                  }
                  role="cell"
                >
                  {renderMathNodes(col.trim(), `${keyPrefix}-r${rIdx}c${cIdx}`, depth + 1, display)}
                </span>
              ))}
            </span>
          );
        })}
      </span>
      {rightFence ? <span className="math-fence">{rightFence}</span> : null}
    </span>
  );
}

/** Operators whose limits stack above and below the symbol in display mode. */
const BIG_OPERATORS = new Set([
  'sum',
  'prod',
  'coprod',
  'int',
  'iint',
  'iiint',
  'oint',
  'bigcup',
  'bigcap',
]);

/** Named operators that take limits underneath in display mode (`\lim_{x \to 0}`). */
const LIMIT_FUNCTIONS = new Set(['lim', 'limsup', 'liminf', 'sup', 'inf', 'max', 'min']);

interface Scripts {
  sub?: string;
  sup?: string;
}

/**
 * Reads the scripts that follow a base: `_{..}` and `^{..}` in either order, at most one of
 * each. Leaves the cursor untouched when no script follows.
 */
function readScripts(cur: Cursor, initial: Scripts = {}): Scripts {
  const scripts: Scripts = { ...initial };
  for (;;) {
    const saved = cur.pos;
    skipWs(cur);
    // `\limits` / `\nolimits` only choose a placement the renderer already picks itself.
    const placement = /^\\(?:no)?limits(?![A-Za-z])/.exec(cur.src.slice(cur.pos));
    if (placement) {
      cur.pos += placement[0].length;
      continue;
    }
    const ch = cur.src[cur.pos];
    if (ch === '_' && scripts.sub === undefined) {
      cur.pos += 1;
      scripts.sub = readArg(cur);
    } else if (ch === '^' && scripts.sup === undefined) {
      cur.pos += 1;
      scripts.sup = readArg(cur);
    } else {
      cur.pos = saved;
      return scripts;
    }
  }
}

/** Scripts set beside their base: a lone `<sub>`/`<sup>`, or both stacked in one column. */
function renderSideScripts(scripts: Scripts, key: string, depth: number): ReactNode {
  const sup = scripts.sup ? (
    <sup key={`${key}-sup`} className="math-sup">
      {renderMathNodes(scripts.sup, `${key}-sp`, depth + 1, false)}
    </sup>
  ) : null;
  const sub = scripts.sub ? (
    <sub key={`${key}-sub`} className="math-sub">
      {renderMathNodes(scripts.sub, `${key}-sb`, depth + 1, false)}
    </sub>
  ) : null;
  if (sup && sub) {
    return (
      <span key={key} className="brulion-math__scripts">
        {sup}
        {sub}
      </span>
    );
  }
  return sup ?? sub;
}

/**
 * A big operator or a limit function with its scripts: stacked limits in display mode
 * (upper, symbol, lower), side scripts inline.
 */
function renderOperator(
  symbol: ReactNode,
  symbolClass: string,
  scripts: Scripts,
  key: string,
  depth: number,
  display: boolean,
): ReactNode {
  const symbolNode = (
    <span key={`${key}-sym`} className={symbolClass}>
      {symbol}
    </span>
  );
  if (!scripts.sub && !scripts.sup) return symbolNode;
  if (!display) {
    return (
      <span key={key} className="brulion-math__op">
        {symbolNode}
        {renderSideScripts(scripts, `${key}-sc`, depth)}
      </span>
    );
  }
  return (
    <span key={key} className="brulion-math__op-stack" data-testid="math-op-stack">
      {scripts.sup ? (
        <span className="brulion-math__op-limit brulion-math__op-limit--upper">
          {renderMathNodes(scripts.sup, `${key}-up`, depth + 1, false)}
        </span>
      ) : null}
      {symbolNode}
      {scripts.sub ? (
        <span className="brulion-math__op-limit brulion-math__op-limit--lower">
          {renderMathNodes(scripts.sub, `${key}-lo`, depth + 1, false)}
        </span>
      ) : null}
    </span>
  );
}

function renderMathNodes(
  tex: string,
  keyPrefix: string,
  depth: number,
  display: boolean,
): ReactNode[] {
  if (!tex || depth > 12) return tex ? [tex] : [];
  const cur: Cursor = { src: tex, pos: 0 };
  const out: ReactNode[] = [];
  let seq = 0;

  while (cur.pos < cur.src.length) {
    const ch = cur.src[cur.pos]!;
    const key = `${keyPrefix}-${seq++}`;

    if (ch === '{') {
      const inner = readBalanced(cur, '{', '}');
      out.push(
        <span key={key} className="math-group">
          {renderMathNodes(inner, `${key}-g`, depth + 1, display)}
        </span>,
      );
      continue;
    }

    if (ch === '^' || ch === '_') {
      cur.pos += 1;
      const first = readArg(cur);
      const scripts = readScripts(cur, ch === '^' ? { sup: first } : { sub: first });
      const rendered = renderSideScripts(scripts, key, depth);
      if (rendered) out.push(rendered);
      continue;
    }

    if (ch === '\\') {
      cur.pos += 1;
      if (cur.pos >= cur.src.length) break;
      const start = cur.pos;
      if (/[A-Za-z]/.test(cur.src[cur.pos]!)) {
        while (cur.pos < cur.src.length && /[A-Za-z]/.test(cur.src[cur.pos]!)) {
          cur.pos += 1;
        }
      } else {
        cur.pos += 1;
      }
      const cmd = cur.src.slice(start, cur.pos);

      if (cmd === 'begin') {
        const env = readArg(cur).trim();
        const endToken = `\\end{${env}}`;
        const endIdx = cur.src.indexOf(endToken, cur.pos);
        if (endIdx >= 0) {
          const body = cur.src.slice(cur.pos, endIdx);
          cur.pos = endIdx + endToken.length;
          out.push(renderMatrixEnv(env, body, `${key}-env`, depth + 1, display));
          continue;
        }
      }

      if (cmd === 'frac' || cmd === 'dfrac' || cmd === 'tfrac') {
        const num = readArg(cur);
        const den = readArg(cur);
        out.push(
          <span key={key} className="math-frac">
            <span className="math-frac__num">{renderMathNodes(num, `${key}-n`, depth + 1, display)}</span>
            <span className="math-frac__den">{renderMathNodes(den, `${key}-d`, depth + 1, display)}</span>
          </span>,
        );
        continue;
      }

      if (cmd === 'sqrt') {
        skipWs(cur);
        let rootIdx = '';
        if (cur.src[cur.pos] === '[') {
          rootIdx = readBalanced(cur, '[', ']');
        }
        const radicand = readArg(cur);
        out.push(
          <span key={key} className="math-sqrt">
            {rootIdx ? <sup className="math-sqrt__idx">{rootIdx}</sup> : null}
            <span className="math-sqrt__sym" aria-hidden="true">
              √
            </span>
            <span className="math-sqrt__body">
              {renderMathNodes(radicand, `${key}-r`, depth + 1, display)}
            </span>
          </span>,
        );
        continue;
      }

      if (cmd === 'text' || cmd === 'textrm' || cmd === 'mathrm' || cmd === 'operatorname') {
        const arg = readArg(cur);
        out.push(
          <span key={key} className="math-roman">
            {arg}
          </span>,
        );
        continue;
      }

      if (cmd === 'mathbf' || cmd === 'boldsymbol' || cmd === 'bm') {
        const arg = readArg(cur);
        out.push(
          <strong key={key} className="math-bold">
            {renderMathNodes(arg, `${key}-bf`, depth + 1, display)}
          </strong>,
        );
        continue;
      }

      if (cmd === 'mathbb') {
        const arg = readArg(cur);
        const mapped = [...arg].map((c) => BLACKBOARD_BOLD[c] ?? c).join('');
        out.push(
          <span key={key} className="math-bb">
            {mapped}
          </span>,
        );
        continue;
      }

      if (cmd === 'mathcal' || cmd === 'mathfrak') {
        const arg = readArg(cur);
        out.push(
          <em key={key} className="math-cal">
            {arg}
          </em>,
        );
        continue;
      }

      if (cmd === 'boxed') {
        const arg = readArg(cur);
        out.push(
          <span key={key} className="math-boxed">
            {renderMathNodes(arg, `${key}-box`, depth + 1, display)}
          </span>,
        );
        continue;
      }

      if (cmd === 'overline' || cmd === 'bar') {
        const arg = readArg(cur);
        out.push(
          <span key={key} className="math-overline">
            {renderMathNodes(arg, `${key}-ov`, depth + 1, display)}
          </span>,
        );
        continue;
      }

      if (cmd === 'underline') {
        const arg = readArg(cur);
        out.push(
          <span key={key} className="math-underline">
            {renderMathNodes(arg, `${key}-un`, depth + 1, display)}
          </span>,
        );
        continue;
      }

      if (cmd === 'hat' || cmd === 'vec' || cmd === 'tilde' || cmd === 'dot') {
        const arg = readArg(cur);
        const accent = cmd === 'hat' ? '̂' : cmd === 'vec' ? '⃗' : cmd === 'tilde' ? '̃' : '̇';
        out.push(
          <span key={key} className="math-accent">
            {arg}
            {accent}
          </span>,
        );
        continue;
      }

      if (cmd === 'left' || cmd === 'right') {
        skipWs(cur);
        if (cur.pos < cur.src.length) {
          const delim = cur.src[cur.pos]!;
          cur.pos += 1;
          if (delim !== '.') {
            if (delim === '\\') {
              const dStart = cur.pos;
              while (cur.pos < cur.src.length && /[A-Za-z]/.test(cur.src[cur.pos]!)) cur.pos += 1;
              if (cur.pos === dStart && cur.pos < cur.src.length) cur.pos += 1;
              const dCmd = cur.src.slice(dStart, cur.pos);
              out.push(LATEX_SYMBOLS[dCmd] ?? dCmd);
            } else {
              out.push(delim);
            }
          }
        }
        continue;
      }

      if (cmd === 'color' || cmd === 'textcolor') {
        void readArg(cur);
        if (cmd === 'textcolor') {
          const body = readArg(cur);
          out.push(
            <span key={key} className="math-colored">
              {renderMathNodes(body, `${key}-c`, depth + 1, display)}
            </span>,
          );
        }
        continue;
      }

      if (BIG_OPERATORS.has(cmd)) {
        out.push(
          renderOperator(
            LATEX_SYMBOLS[cmd]!,
            'math-bigop',
            readScripts(cur),
            key,
            depth,
            display,
          ),
        );
        continue;
      }

      if (LIMIT_FUNCTIONS.has(cmd)) {
        out.push(renderOperator(cmd, 'math-fn', readScripts(cur), key, depth, display));
        continue;
      }

      if (cmd in LATEX_SYMBOLS) {
        const sym = LATEX_SYMBOLS[cmd]!;
        if (sym === '\n') {
          out.push(<br key={key} />);
        } else {
          out.push(<span key={key}>{sym}</span>);
        }
        continue;
      }

      if (MATH_FUNCTIONS.has(cmd)) {
        out.push(
          <span key={key} className="math-fn">
            {cmd}
          </span>,
        );
        continue;
      }

      // Fallback: show unknown command name cleanly
      out.push(`\\${cmd}`);
      continue;
    }

    if (ch === '~') {
      cur.pos += 1;
      out.push('\u00A0');
      continue;
    }

    // Consume plain run up to next special token
    const start = cur.pos;
    cur.pos += 1;
    while (
      cur.pos < cur.src.length &&
      !'\\{}^_~'.includes(cur.src[cur.pos]!)
    ) {
      cur.pos += 1;
    }
    out.push(cur.src.slice(start, cur.pos));
  }

  return out;
}

export interface MathRendererProps {
  tex: string;
  display?: boolean;
}

/**
 * Pure-React LaTeX math renderer (zero eval / zero dangerouslySetInnerHTML).
 * Supports stacked fractions, roots, matrices/aligned/cases, big operators,
 * Greek/math symbols, blackboard bold, and nested scripts.
 */
export function MathRenderer({ tex, display = false }: MathRendererProps) {
  const trimmed = tex.trim();
  if (display) {
    return (
      <div
        className="ofm-math ofm-math--display"
        data-testid="ofm-math-display"
        role="math"
        aria-label={trimmed}
      >
        <span className="ofm-math__inner" data-testid="ofm-math-inner">
          {renderMathNodes(trimmed, 'mdisp', 0, true)}
        </span>
      </div>
    );
  }
  return (
    <span
      className="ofm-math ofm-math--inline"
      data-testid="ofm-math-inline"
      role="math"
      aria-label={trimmed}
    >
      {renderMathNodes(trimmed, 'minl', 0, false)}
    </span>
  );
}
