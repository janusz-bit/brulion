//! A formula's LaTeX as Qt rich text (`renderMath` of `math.h`/`math.cpp`, SYNTAX §11 "Math
//! formulas"): a KaTeX-like subset of LaTeX turned into Unicode symbols and rich text (`<i>`,
//! `<sup>`, `<sub>`, overlined radicals): Greek letters, operators, `^` / `_`, `\frac`, `\sqrt`,
//! `\text`, matrices… What is not understood stays as written. Formulas are display-only: the
//! file keeps the LaTeX source. Where formulas are is [`crate::math::find_math_spans`].
//!
//! Security: the output is rich text shown by Qt's `Text`. Everything that is not recognised is
//! escaped (`&lt;` `&gt;` `&amp;` `&quot;`, as `QString::toHtmlEscaped`); only tags built here
//! are emitted. The output is byte for byte the C++'s.
//!
//! # Differences from the C++
//!
//! * The C++ works on UTF-16 units: `QChar::isLetter` / `isDigit` / `isSpace` of a surrogate are
//!   false, so a letter or digit outside the BMP (𝔸, 𝟏) is a plain character there, never part
//!   of a letter run or a command name. Here the same holds: those classes are only true for BMP
//!   characters ([`bmp_letter`], [`bmp_digit`]). Lengths that decide the output (how much fits
//!   in a script) are counted in UTF-16 units, as in the C++.
//! * Nesting depth is passed down explicitly instead of the C++'s `thread_local` counter (the
//!   same limit, [`MAX_MATH_DEPTH`], counted the same way).
//! * Lone surrogates cannot reach Rust.

use brulion_util::unicode::{is_digit, is_letter, is_space};

use crate::lines::is_ascii_punct;

/// Formulas nested deeper than this (braces, `\frac`, `\sqrt`, `^{…}`, environments) show the
/// rest as their source, so a hostile note cannot overflow the stack.
pub const MAX_MATH_DEPTH: usize = 48;

/// An argument that fits in a superscript / subscript has at most this many visible characters
/// (UTF-16 units, as the C++ counts).
const MAX_SCRIPT_CHARS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Atom,
    Bin,
    Rel,
    Punct,
    Open,
    Close,
    Func,
    Big,
}

use Kind::*;

#[derive(Debug, Clone, Default)]
struct Node {
    html: String,
    kind: Kind,
    sub: String,
    sup: String,
}

/// `QChar::isLetter` of one UTF-16 unit: a character outside the BMP is a surrogate pair, never
/// a letter there.
pub fn bmp_letter(c: char) -> bool {
    (c as u32) < 0x10000 && is_letter(c)
}

/// `QChar::isDigit` of one UTF-16 unit (see [`bmp_letter`]).
pub fn bmp_digit(c: char) -> bool {
    (c as u32) < 0x10000 && is_digit(c)
}

/// `QChar::isSpace` of one UTF-16 unit (no space lies outside the BMP).
fn space(c: char) -> bool {
    is_space(c)
}

fn char_at(s: &str, i: usize) -> Option<char> {
    s.get(i..).and_then(|r| r.chars().next())
}

fn char_before(s: &str, i: usize) -> Option<char> {
    s[..i].chars().next_back()
}

/// The byte length of the character at `i` (`charLength` of the C++: a surrogate pair is one
/// character, never split).
fn char_len(s: &str, i: usize) -> usize {
    char_at(s, i).map_or(1, char::len_utf8)
}

/// End of the run of BMP letters starting at `i`.
fn letters_end(s: &str, mut i: usize) -> usize {
    while let Some(c) = char_at(s, i)
        && bmp_letter(c)
    {
        i += c.len_utf8();
    }
    i
}

/// Index after skipping white space from `i`.
fn skip_spaces(s: &str, mut i: usize) -> usize {
    while let Some(c) = char_at(s, i)
        && space(c)
    {
        i += c.len_utf8();
    }
    i
}

/// `QString::toHtmlEscaped`: `<`, `>`, `&` and `"` as entities.
fn escape_into(out: &mut String, s: &str) {
    let mut last = 0;
    for (i, b) in s.bytes().enumerate() {
        let entity = match b {
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'&' => "&amp;",
            b'"' => "&quot;",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        out.push_str(entity);
        last = i + 1;
    }
    out.push_str(&s[last..]);
}

fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape_into(&mut out, s);
    out
}

/// `html` in a `<span>` with the CSS `style`.
fn styled(html: &str, style: &str) -> String {
    format!("<span style=\"{style}\">{html}</span>")
}

/// Space between two neighbouring nodes: TeX's medium space around Bin/Rel, none around
/// parentheses, a thin-ish space after punctuation and functions.
fn needs_space(prev: Kind, cur: Kind) -> bool {
    if cur == Bin || cur == Rel {
        return !matches!(prev, Open | Bin | Rel | Punct | Func);
    }
    if prev == Bin || prev == Rel {
        return cur != Close && cur != Punct;
    }
    if prev == Punct {
        return true;
    }
    // A big operator keeps a space after its limits: "∑ᵢ₌₁ⁿ i", "∫₀¹ x dx".
    if prev == Big {
        return cur == Atom || cur == Func;
    }
    if prev == Func {
        return cur != Open && cur != Close;
    }
    if cur == Func {
        return matches!(prev, Atom | Close | Big);
    }
    false
}

/// The nodes put together with TeX's spacing, every node's scripts as `<sub>` / `<sup>`; no
/// space at the ends and no two in a row.
fn assemble(nodes: &[Node]) -> String {
    let mut out = String::new();
    let mut first = true;
    let mut prev = Atom;
    for n in nodes {
        if n.html.is_empty() && n.sub.is_empty() && n.sup.is_empty() {
            continue;
        }
        if !first && needs_space(prev, n.kind) {
            out.push(' ');
        }
        out.push_str(&n.html);
        if !n.sub.is_empty() {
            out.push_str("<sub>");
            out.push_str(&n.sub);
            out.push_str("</sub>");
        }
        if !n.sup.is_empty() {
            out.push_str("<sup>");
            out.push_str(&n.sup);
            out.push_str("</sup>");
        }
        prev = n.kind;
        first = false;
    }
    // Trimmed of spaces, runs of spaces as one (the C++ replaces "  " until none is left).
    let trimmed = out.trim_matches(' ');
    if !trimmed.contains("  ") {
        return if trimmed.len() == out.len() {
            out
        } else {
            trimmed.to_string()
        };
    }
    let mut collapsed = String::with_capacity(trimmed.len());
    let mut after_space = false;
    for c in trimmed.chars() {
        if c == ' ' {
            if after_space {
                continue;
            }
            after_space = true;
        } else {
            after_space = false;
        }
        collapsed.push(c);
    }
    collapsed
}

fn push(nodes: &mut Vec<Node>, html: impl Into<String>, kind: Kind) {
    nodes.push(Node {
        html: html.into(),
        kind,
        ..Node::default()
    });
}

/// The number of characters `html` shows (UTF-16 units): a tag or an entity counts as one
/// character. Decides how much room an argument of `\frac` has in a superscript / subscript.
fn visible_length(html: &str) -> usize {
    let b = html.as_bytes();
    let mut n = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            i = html[i..].find('>').map_or(b.len(), |p| i + p + 1);
            continue;
        }
        if b[i] == b'&' {
            i = html[i..].find(';').map_or(b.len(), |p| i + p + 1);
            n += 1;
            continue;
        }
        let c = char_at(html, i).unwrap_or('\0');
        n += c.len_utf16();
        i += c.len_utf8();
    }
    n
}

#[derive(Debug, Default)]
struct Arg {
    html: String,
    simple: bool,
}

/// An argument that fits in a superscript / subscript: no scripts, decorations or line breaks of
/// its own and at most a few characters ("a", "12", "n+1"; not "<i>x</i><sup>2</sup>").
fn scriptable(arg: &Arg) -> bool {
    arg.simple
        && !arg.html.contains("<sup")
        && !arg.html.contains("<sub")
        && !arg.html.contains("<span")
        && !arg.html.contains("<br")
        && visible_length(&arg.html) <= MAX_SCRIPT_CHARS
}

/// Position of the `}` matching the `{` at `open`; `None` when the braces are unbalanced.
fn matching_brace(s: &str, open: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut i = open;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' && i + 1 < b.len() && is_ascii_punct(b[i + 1]) {
            i += 2;
            continue;
        }
        if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// The argument at `i` (spaces before it skipped): a `{group}`, a command or one character.
/// `depth` is that of the enclosing [`parse_range`].
fn parse_arg(s: &str, i: &mut usize, display: bool, depth: usize) -> Arg {
    *i = skip_spaces(s, *i);
    let mut a = Arg {
        html: String::new(),
        simple: true,
    };
    if *i >= s.len() {
        a.simple = false;
        return a;
    }
    let b = s.as_bytes();
    if b[*i] == b'{' {
        let Some(close) = matching_brace(s, *i) else {
            a.html = escaped(&s[*i + 1..]);
            a.simple = false;
            *i = s.len();
            return a;
        };
        a.html = assemble(&parse_range(&s[*i + 1..close], false, display, depth));
        *i = close + 1;
    } else if b[*i] == b'\\' {
        let start = *i;
        *i += 1;
        if char_at(s, *i).is_some_and(bmp_letter) {
            *i = letters_end(s, *i);
        } else if *i < s.len() {
            *i += char_len(s, *i);
        }
        a.html = assemble(&parse_range(&s[start..*i], false, display, depth));
    } else {
        let length = char_len(s, *i);
        a.html = assemble(&parse_range(&s[*i..*i + length], false, display, depth));
        *i += length;
    }
    a
}

fn attach_script(nodes: &mut Vec<Node>, sup: bool, html: &str) {
    if html.is_empty() {
        return;
    }
    if nodes.is_empty() {
        nodes.push(Node::default());
    }
    let last = nodes.last_mut().expect("a node");
    if sup {
        last.sup.push_str(html);
    } else {
        last.sub.push_str(html);
    }
}

/// Puts the combining mark of an accent on the last character of `html` (inside its tags:
/// `<i>x</i>` + ̂ → `<i>x̂</i>`).
fn with_combining(html: &str, mark: char) -> String {
    if html.ends_with('>')
        && let Some(open) = html.rfind('<')
        && html.as_bytes().get(open + 1) == Some(&b'/')
    {
        return format!("{}{mark}{}", &html[..open], &html[open..]);
    }
    format!("{html}{mark}")
}

// --- symbols -----------------------------------------------------------------------------------

/// The symbol a command names: its rich text and its kind. Lowercase Greek letters are italic, as
/// TeX sets them (uppercase ones are upright).
fn symbol(name: &str) -> Option<(&'static str, Kind)> {
    Some(match name {
        "alpha" => ("<i>α</i>", Atom),
        "beta" => ("<i>β</i>", Atom),
        "gamma" => ("<i>γ</i>", Atom),
        "delta" => ("<i>δ</i>", Atom),
        "epsilon" => ("<i>ϵ</i>", Atom),
        "varepsilon" => ("<i>ε</i>", Atom),
        "zeta" => ("<i>ζ</i>", Atom),
        "eta" => ("<i>η</i>", Atom),
        "theta" => ("<i>θ</i>", Atom),
        "vartheta" => ("<i>ϑ</i>", Atom),
        "iota" => ("<i>ι</i>", Atom),
        "kappa" => ("<i>κ</i>", Atom),
        "varkappa" => ("<i>ϰ</i>", Atom),
        "lambda" => ("<i>λ</i>", Atom),
        "mu" => ("<i>μ</i>", Atom),
        "nu" => ("<i>ν</i>", Atom),
        "xi" => ("<i>ξ</i>", Atom),
        "omicron" => ("<i>ο</i>", Atom),
        "pi" => ("<i>π</i>", Atom),
        "varpi" => ("<i>ϖ</i>", Atom),
        "rho" => ("<i>ρ</i>", Atom),
        "varrho" => ("<i>ϱ</i>", Atom),
        "sigma" => ("<i>σ</i>", Atom),
        "varsigma" => ("<i>ς</i>", Atom),
        "tau" => ("<i>τ</i>", Atom),
        "upsilon" => ("<i>υ</i>", Atom),
        "phi" => ("<i>φ</i>", Atom),
        "varphi" => ("<i>ϕ</i>", Atom),
        "chi" => ("<i>χ</i>", Atom),
        "psi" => ("<i>ψ</i>", Atom),
        "omega" => ("<i>ω</i>", Atom),
        "digamma" => ("<i>ϝ</i>", Atom),
        "Gamma" => ("Γ", Atom),
        "Delta" => ("Δ", Atom),
        "Theta" => ("Θ", Atom),
        "Lambda" => ("Λ", Atom),
        "Xi" => ("Ξ", Atom),
        "Pi" => ("Π", Atom),
        "Sigma" => ("Σ", Atom),
        "Upsilon" => ("Υ", Atom),
        "Phi" => ("Φ", Atom),
        "Psi" => ("Ψ", Atom),
        "Omega" => ("Ω", Atom),
        "pm" => ("±", Bin),
        "mp" => ("∓", Bin),
        "times" => ("×", Bin),
        "div" => ("÷", Bin),
        "cdot" => ("⋅", Bin),
        "ast" => ("∗", Bin),
        "star" => ("⋆", Bin),
        "circ" => ("∘", Bin),
        "bullet" => ("∙", Bin),
        "oplus" => ("⊕", Bin),
        "ominus" => ("⊖", Bin),
        "otimes" => ("⊗", Bin),
        "oslash" => ("⊘", Bin),
        "odot" => ("⊙", Bin),
        "cap" => ("∩", Bin),
        "cup" => ("∪", Bin),
        "sqcap" => ("⊓", Bin),
        "sqcup" => ("⊔", Bin),
        "vee" => ("∨", Bin),
        "wedge" => ("∧", Bin),
        "land" => ("∧", Bin),
        "lor" => ("∨", Bin),
        "setminus" => ("∖", Bin),
        "uplus" => ("⊎", Bin),
        "dagger" => ("†", Bin),
        "ddagger" => ("‡", Bin),
        "amalg" => ("⨿", Bin),
        "wr" => ("≀", Bin),
        "diamond" => ("⋄", Bin),
        "dotplus" => ("∔", Bin),
        "ltimes" => ("⋉", Bin),
        "rtimes" => ("⋊", Bin),
        "boxplus" => ("⊞", Bin),
        "boxminus" => ("⊟", Bin),
        "boxtimes" => ("⊠", Bin),
        "boxdot" => ("⊡", Bin),
        "bmod" => ("mod", Bin),
        "le" => ("≤", Rel),
        "leq" => ("≤", Rel),
        "ge" => ("≥", Rel),
        "geq" => ("≥", Rel),
        "ne" => ("≠", Rel),
        "neq" => ("≠", Rel),
        "equiv" => ("≡", Rel),
        "sim" => ("∼", Rel),
        "simeq" => ("≃", Rel),
        "approx" => ("≈", Rel),
        "cong" => ("≅", Rel),
        "propto" => ("∝", Rel),
        "parallel" => ("∥", Rel),
        "perp" => ("⊥", Rel),
        "mid" => ("∣", Rel),
        "nmid" => ("∤", Rel),
        "in" => ("∈", Rel),
        "notin" => ("∉", Rel),
        "ni" => ("∋", Rel),
        "owns" => ("∋", Rel),
        "subset" => ("⊂", Rel),
        "supset" => ("⊃", Rel),
        "subseteq" => ("⊆", Rel),
        "supseteq" => ("⊇", Rel),
        "nsubseteq" => ("⊈", Rel),
        "nsupseteq" => ("⊉", Rel),
        "sqsubset" => ("⊏", Rel),
        "sqsupset" => ("⊐", Rel),
        "sqsubseteq" => ("⊑", Rel),
        "sqsupseteq" => ("⊒", Rel),
        "prec" => ("≺", Rel),
        "succ" => ("≻", Rel),
        "preceq" => ("⪯", Rel),
        "succeq" => ("⪰", Rel),
        "ll" => ("≪", Rel),
        "gg" => ("≫", Rel),
        "asymp" => ("≍", Rel),
        "bowtie" => ("⋈", Rel),
        "models" => ("⊨", Rel),
        "vdash" => ("⊢", Rel),
        "dashv" => ("⊣", Rel),
        "doteq" => ("≐", Rel),
        "frown" => ("⌢", Rel),
        "smile" => ("⌣", Rel),
        "lesssim" => ("≲", Rel),
        "gtrsim" => ("≳", Rel),
        "trianglelefteq" => ("⊴", Rel),
        "trianglerighteq" => ("⊵", Rel),
        "colon" => (":", Rel),
        "leftarrow" => ("←", Rel),
        "gets" => ("←", Rel),
        "rightarrow" => ("→", Rel),
        "to" => ("→", Rel),
        "leftrightarrow" => ("↔", Rel),
        "Leftarrow" => ("⇐", Rel),
        "Rightarrow" => ("⇒", Rel),
        "Leftrightarrow" => ("⇔", Rel),
        "implies" => ("⟹", Rel),
        "iff" => ("⟺", Rel),
        "longleftarrow" => ("⟵", Rel),
        "longrightarrow" => ("⟶", Rel),
        "longleftrightarrow" => ("⟷", Rel),
        "Longleftarrow" => ("⟸", Rel),
        "Longrightarrow" => ("⟹", Rel),
        "Longleftrightarrow" => ("⟺", Rel),
        "uparrow" => ("↑", Rel),
        "downarrow" => ("↓", Rel),
        "updownarrow" => ("↕", Rel),
        "Uparrow" => ("⇑", Rel),
        "Downarrow" => ("⇓", Rel),
        "Updownarrow" => ("⇕", Rel),
        "mapsto" => ("↦", Rel),
        "longmapsto" => ("⟼", Rel),
        "hookleftarrow" => ("↩", Rel),
        "hookrightarrow" => ("↪", Rel),
        "leadsto" => ("⇝", Rel),
        "rightleftharpoons" => ("⇌", Rel),
        "leftrightharpoons" => ("⇋", Rel),
        "twoheadrightarrow" => ("↠", Rel),
        "twoheadleftarrow" => ("↞", Rel),
        "Rrightarrow" => ("⇛", Rel),
        "Lleftarrow" => ("⇚", Rel),
        "curvearrowright" => ("↷", Rel),
        "curvearrowleft" => ("↶", Rel),
        "circlearrowright" => ("↻", Rel),
        "circlearrowleft" => ("↺", Rel),
        "nwarrow" => ("↖", Rel),
        "nearrow" => ("↗", Rel),
        "searrow" => ("↘", Rel),
        "swarrow" => ("↙", Rel),
        "sum" => ("∑", Big),
        "prod" => ("∏", Big),
        "coprod" => ("∐", Big),
        "int" => ("∫", Big),
        "iint" => ("∬", Big),
        "iiint" => ("∭", Big),
        "oint" => ("∮", Big),
        "smallint" => ("∫", Big),
        "bigcup" => ("⋃", Big),
        "bigcap" => ("⋂", Big),
        "bigvee" => ("⋁", Big),
        "bigwedge" => ("⋀", Big),
        "bigoplus" => ("⨁", Big),
        "bigotimes" => ("⨂", Big),
        "bigodot" => ("⨀", Big),
        "biguplus" => ("⨄", Big),
        "bigsqcup" => ("⨆", Big),
        "bigstar" => ("★", Atom),
        "bigcirc" => ("◯", Bin),
        "bigtriangleup" => ("△", Bin),
        "bigtriangledown" => ("▽", Bin),
        "sin" => ("sin", Func),
        "cos" => ("cos", Func),
        "tan" => ("tan", Func),
        "cot" => ("cot", Func),
        "sec" => ("sec", Func),
        "csc" => ("csc", Func),
        "sinh" => ("sinh", Func),
        "cosh" => ("cosh", Func),
        "tanh" => ("tanh", Func),
        "coth" => ("coth", Func),
        "arcsin" => ("arcsin", Func),
        "arccos" => ("arccos", Func),
        "arctan" => ("arctan", Func),
        "arg" => ("arg", Func),
        "deg" => ("deg", Func),
        "dim" => ("dim", Func),
        "exp" => ("exp", Func),
        "hom" => ("hom", Func),
        "ker" => ("ker", Func),
        "lg" => ("lg", Func),
        "ln" => ("ln", Func),
        "log" => ("log", Func),
        "max" => ("max", Func),
        "min" => ("min", Func),
        "Pr" => ("Pr", Func),
        "sup" => ("sup", Func),
        "inf" => ("inf", Func),
        "lim" => ("lim", Func),
        "limsup" => ("lim sup", Func),
        "liminf" => ("lim inf", Func),
        "det" => ("det", Func),
        "gcd" => ("gcd", Func),
        "mod" => ("mod", Func),
        "lbrace" => ("{", Open),
        "rbrace" => ("}", Close),
        "lbrack" => ("[", Open),
        "rbrack" => ("]", Close),
        "langle" => ("⟨", Open),
        "rangle" => ("⟩", Close),
        "lfloor" => ("⌊", Open),
        "rfloor" => ("⌋", Close),
        "lceil" => ("⌈", Open),
        "rceil" => ("⌉", Close),
        "lgroup" => ("⟮", Open),
        "rgroup" => ("⟯", Close),
        "lmoustache" => ("⎰", Open),
        "rmoustache" => ("⎱", Close),
        "lvert" => ("|", Open),
        "rvert" => ("|", Close),
        "lVert" => ("‖", Open),
        "rVert" => ("‖", Close),
        "vert" => ("|", Atom),
        "Vert" => ("‖", Atom),
        "backslash" => ("\\", Atom),
        "infty" => ("∞", Atom),
        "partial" => ("∂", Atom),
        "nabla" => ("∇", Atom),
        "forall" => ("∀", Atom),
        "exists" => ("∃", Atom),
        "nexists" => ("∄", Atom),
        "emptyset" => ("∅", Atom),
        "varnothing" => ("∅", Atom),
        "neg" => ("¬", Atom),
        "lnot" => ("¬", Atom),
        "top" => ("⊤", Atom),
        "bot" => ("⊥", Atom),
        "angle" => ("∠", Atom),
        "measuredangle" => ("∡", Atom),
        "triangle" => ("△", Atom),
        "square" => ("□", Atom),
        "Box" => ("□", Atom),
        "Diamond" => ("◇", Atom),
        "clubsuit" => ("♣", Atom),
        "diamondsuit" => ("♢", Atom),
        "heartsuit" => ("♥", Atom),
        "spadesuit" => ("♠", Atom),
        "flat" => ("♭", Atom),
        "natural" => ("♮", Atom),
        "sharp" => ("♯", Atom),
        "checkmark" => ("✓", Atom),
        "dag" => ("†", Atom),
        "prime" => ("′", Atom),
        "backprime" => ("‵", Atom),
        "ell" => ("ℓ", Atom),
        "hbar" => ("ℏ", Atom),
        "hslash" => ("ℏ", Atom),
        "imath" => ("ı", Atom),
        "jmath" => ("ȷ", Atom),
        "Re" => ("ℜ", Atom),
        "Im" => ("ℑ", Atom),
        "aleph" => ("ℵ", Atom),
        "beth" => ("ℶ", Atom),
        "gimel" => ("ℷ", Atom),
        "daleth" => ("ℸ", Atom),
        "wp" => ("℘", Atom),
        "mho" => ("℧", Atom),
        "angstrom" => ("Å", Atom),
        "AA" => ("Å", Atom),
        "S" => ("§", Atom),
        "P" => ("¶", Atom),
        "copyright" => ("©", Atom),
        "pounds" => ("£", Atom),
        "euro" => ("€", Atom),
        "degree" => ("°", Atom),
        "celsius" => ("℃", Atom),
        "micro" => ("µ", Atom),
        "therefore" => ("∴", Atom),
        "because" => ("∵", Atom),
        "ldots" => ("…", Atom),
        "dots" => ("…", Atom),
        "cdots" => ("⋯", Atom),
        "vdots" => ("⋮", Atom),
        "ddots" => ("⋱", Atom),
        "dotsb" => ("⋯", Atom),
        "dotsc" => ("…", Atom),
        "dotso" => ("…", Atom),
        "quad" => ("&#8195;", Atom),
        "qquad" => ("&#8195;&#8195;", Atom),
        "enspace" => ("&#8194;", Atom),
        "thinspace" => ("&#8201;", Atom),
        _ => return None,
    })
}

// --- fractions, radicals, environments ---------------------------------------------------------

/// Vulgar fractions for the simple cases: 1/2 → ½.
fn vulgar(numerator: &str, denominator: &str) -> Option<&'static str> {
    Some(match (numerator, denominator) {
        ("1", "2") => "½",
        ("1", "3") => "⅓",
        ("2", "3") => "⅔",
        ("1", "4") => "¼",
        ("3", "4") => "¾",
        ("1", "5") => "⅕",
        ("2", "5") => "⅖",
        ("3", "5") => "⅗",
        ("4", "5") => "⅘",
        ("1", "6") => "⅙",
        ("5", "6") => "⅚",
        ("1", "7") => "⅐",
        ("1", "8") => "⅛",
        ("3", "8") => "⅜",
        ("5", "8") => "⅝",
        ("7", "8") => "⅞",
        ("1", "9") => "⅑",
        // ("1", "10") => "⅒" is in the C++'s table too, but its denominator is no single digit:
        // never reached.
        _ => return None,
    })
}

fn fraction_html(numerator: &Arg, denominator: &Arg) -> String {
    // One UTF-16 unit that is a decimal digit.
    let digit = |html: &str| {
        let mut chars = html.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if bmp_digit(c))
    };
    if digit(&numerator.html)
        && digit(&denominator.html)
        && let Some(v) = vulgar(&numerator.html, &denominator.html)
    {
        return v.to_string();
    }
    let script_top = scriptable(numerator);
    let script_bottom = scriptable(denominator);
    let top = if script_top {
        numerator.html.clone()
    } else {
        format!("({})", numerator.html)
    };
    let bottom = if script_bottom {
        denominator.html.clone()
    } else {
        format!("({})", denominator.html)
    };
    if script_top && script_bottom {
        return format!("<sup>{top}</sup>&#8260;<sub>{bottom}</sub>");
    }
    format!("{top}&#8260;{bottom}")
}

fn radical_html(index: &str, body: &str) -> String {
    let head = match index {
        "" => "√".to_string(),
        "3" => "∛".to_string(),
        "4" => "∜".to_string(),
        _ => format!("√<sup>{index}</sup>"),
    };
    head + &styled(body, "text-decoration:overline")
}

/// The rows of an environment's body and the cells of each row. Only the body's own `\\` and
/// `&` separate them, not those inside braces (`{a & b}`), nested environments or escapes (`\&`).
fn environment_cells(body: &str) -> Vec<Vec<&str>> {
    let b = body.as_bytes();
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    let mut cell_start = 0;
    let mut braces = 0i32;
    let mut environments = 0i32;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' && i + 1 < b.len() {
            let next = b[i + 1];
            if next == b'\\' && braces == 0 && environments == 0 {
                cells.push(&body[cell_start..i]);
                rows.push(std::mem::take(&mut cells));
                i += 2;
                cell_start = i;
                continue;
            }
            if char_at(body, i + 1).is_some_and(bmp_letter) {
                let j = letters_end(body, i + 1);
                let name = &body[i + 1..j];
                if name == "begin" {
                    environments += 1;
                } else if name == "end" && environments > 0 {
                    environments -= 1;
                }
                i = j;
                continue;
            }
            i += 1 + char_len(body, i + 1); // an escaped character: \&, \{, \}
            continue;
        }
        if c == b'{' {
            braces += 1;
        } else if c == b'}' {
            if braces > 0 {
                braces -= 1;
            }
        } else if c == b'&' && braces == 0 && environments == 0 {
            cells.push(&body[cell_start..i]);
            cell_start = i + 1;
        }
        i += 1;
    }
    cells.push(&body[cell_start..]);
    rows.push(cells);
    rows
}

/// `\begin{env} … \end{env}`: a matrix, `cases`, `aligned` or an `array` as plain rich text
/// (cells separated by spaces, rows by "; "). No stacking — a formula is one line here.
fn environment_html(body: &str, env: &str, display: bool, depth: usize) -> String {
    // The grids (matrices, arrays) with their delimiters.
    let grid: Option<(&str, &str)> = match env {
        "matrix" | "smallmatrix" | "array" | "tabular" => Some(("", "")),
        "pmatrix" => Some(("(", ")")),
        "bmatrix" => Some(("[", "]")),
        "Bmatrix" => Some(("{", "}")),
        "vmatrix" => Some(("|", "|")),
        "Vmatrix" => Some(("‖", "‖")),
        _ => None,
    };
    let mut source = body;
    // The column specification {ccc} of an array is not part of the cells.
    if (env == "array" || env == "tabular")
        && source.starts_with('{')
        && let Some(close) = matching_brace(source, 0)
        && close > 0
    {
        source = &source[close + 1..];
    }
    // `aligned`, `gather`…: the alignment point (&) is where the rows line up — one space between
    // the cells reads "a = b", a grid (array, matrix) keeps its columns apart.
    let aligned = matches!(
        env,
        "aligned" | "align" | "alignedat" | "gathered" | "split" | "multline"
    );
    let separator = if env == "cases" {
        ", "
    } else if aligned {
        " "
    } else {
        "&nbsp;&nbsp;"
    };
    let mut rows: Vec<String> = Vec::new();
    for cells in environment_cells(source) {
        let rendered: Vec<String> = cells
            .iter()
            .map(|cell| {
                assemble(&parse_range(
                    cell.trim_matches(space),
                    false,
                    display,
                    depth,
                ))
            })
            .filter(|html| !html.is_empty())
            .collect();
        if !rendered.is_empty() {
            rows.push(rendered.join(separator));
        }
    }
    let joined = rows.join(if grid.is_some() || !display {
        "; "
    } else {
        "<br/>"
    });
    if env == "cases" {
        return format!("{{ {joined} }}");
    }
    if let Some((left, right)) = grid
        && !left.is_empty()
    {
        return format!("{left} {joined} {right}");
    }
    joined
}

/// Position of the `\end{env}` that closes an environment whose body starts at `from`, skipping
/// nested `\begin{env}` … `\end{env}` pairs; `None` when the environment is not closed.
fn matching_end(s: &str, from: usize, env: &str) -> Option<usize> {
    let begin = format!("\\begin{{{env}}}");
    let end = format!("\\end{{{env}}}");
    let mut open = 1;
    let mut pos = from;
    loop {
        let next_end = pos + s[pos..].find(&end)?;
        // Each part of the text is searched once: linear even for a hostile note.
        let before = &s[..next_end];
        let mut b = before[pos..].find(&begin).map(|p| p + pos);
        while let Some(at) = b {
            open += 1;
            let from = at + begin.len();
            b = before[from..].find(&begin).map(|p| p + from);
        }
        open -= 1;
        if open == 0 {
            return Some(next_end);
        }
        pos = next_end + end.len();
    }
}

/// A delimiter after `\left`, `\right`, `\big`…: the character itself or its command
/// (`\langle`). Always text the renderer escaped or built itself, never a raw character of the
/// note: a raw `<` … `>` pair around `\text{…}` would be a real HTML element.
fn delimiter_at(s: &str, i: &mut usize) -> String {
    *i = skip_spaces(s, *i);
    if *i >= s.len() {
        return String::new();
    }
    if s.as_bytes()[*i] == b'\\' {
        *i += 1;
        let start = *i;
        if let Some(c) = char_at(s, *i)
            && !bmp_letter(c)
        {
            // An escaped character: \{ and \} are braces, \| a double bar.
            *i += c.len_utf8();
            let c = &s[start..*i];
            return if c == "|" {
                "‖".to_string()
            } else {
                escaped(c)
            };
        }
        *i = letters_end(s, *i);
        let name = &s[start..*i];
        // An unknown command stays as written.
        return match symbol(name) {
            Some((text, _)) => text.to_string(),
            None => escaped(&format!("\\{name}")),
        };
    }
    let start = *i;
    *i += char_len(s, *i);
    match &s[start..*i] {
        "." => String::new(), // \left. / \right.: no delimiter
        // \left< … \right> are angle brackets, as in LaTeX.
        "<" => "⟨".to_string(),
        ">" => "⟩".to_string(),
        c => escaped(c),
    }
}

/// The text of `\text{…}`: its escaped characters (`\& \{ \} \$ \% \# \_`) as themselves.
fn text_characters(inner: &str) -> String {
    let b = inner.as_bytes();
    let mut out = String::with_capacity(inner.len());
    let mut last = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() && b"{}$&%#_".contains(&b[i + 1]) {
            out.push_str(&inner[last..i]);
            last = i + 1;
            i += 2;
            continue;
        }
        i += 1;
    }
    out.push_str(&inner[last..]);
    out
}

/// `\big`, `\Big`, `\bigg`, `\Bigg` and their l / r / m forms: a larger delimiter follows. Exact
/// names — `\bigcup`, `\bigoplus`, `\bigstar`… are symbols.
fn is_size_command(name: &str) -> bool {
    matches!(
        name,
        "big"
            | "Big"
            | "bigg"
            | "Bigg"
            | "bigl"
            | "bigr"
            | "bigm"
            | "Bigl"
            | "Bigr"
            | "Bigm"
            | "biggl"
            | "biggr"
            | "biggm"
            | "Biggl"
            | "Biggr"
            | "Biggm"
    )
}

/// The last `]` of a range, looked up once: a run of unclosed `\sqrt[` in a hostile note does not
/// search the rest of the formula once per command.
#[derive(Debug, Default)]
struct LastBracket(Option<Option<usize>>);

/// The `]` that ends an optional argument (`\sqrt[3]`, `\cfrac[l]`) opened at `open`; `None` when
/// none follows.
fn optional_argument_end(s: &str, open: usize, last: &mut LastBracket) -> Option<usize> {
    let last_bracket = *last.0.get_or_insert_with(|| s.rfind(']'));
    if last_bracket.is_some_and(|l| l > open) {
        s[open..].find(']').map(|p| p + open)
    } else {
        None
    }
}

/// The formula `s` as nodes. Every nesting (`{…}`, arguments, scripts, environments) passes
/// through here with `depth` one more than its parent's: deeper parts are shown as their escaped
/// source.
fn parse_range(s: &str, upright: bool, display: bool, depth: usize) -> Vec<Node> {
    if depth >= MAX_MATH_DEPTH {
        return vec![Node {
            html: escaped(s),
            kind: Atom,
            ..Node::default()
        }];
    }
    let depth = depth + 1;
    let b = s.as_bytes();
    let mut nodes: Vec<Node> = Vec::new();
    let mut last_bracket = LastBracket::default();
    let mut i = 0;
    while i < b.len() {
        let c = char_at(s, i).unwrap_or('\0');
        // Spaces, a stray `}` and `&` (alignment: a column break in cells, split before parsing them).
        if space(c) || c == '}' || c == '&' {
            i += c.len_utf8();
            continue;
        }
        if c == '{' {
            let Some(close) = matching_brace(s, i) else {
                push(&mut nodes, escaped(&s[i + 1..]), Atom);
                break;
            };
            let html = assemble(&parse_range(&s[i + 1..close], upright, display, depth));
            push(&mut nodes, html, Atom);
            i = close + 1;
            continue;
        }
        if c == '^' || c == '_' {
            i += 1;
            let html = parse_arg(s, &mut i, display, depth).html;
            attach_script(&mut nodes, c == '^', &html);
            continue;
        }
        if c == '\'' {
            match nodes.last_mut() {
                None => push(&mut nodes, "′", Atom),
                Some(last) => last.sup.push('′'),
            }
            i += 1;
            continue;
        }
        if c == '\\' {
            i = parse_command(s, i, &mut nodes, display, depth, &mut last_bracket);
            continue;
        }
        if bmp_letter(c) {
            let start = i;
            i = letters_end(s, i);
            let run = escaped(&s[start..i]);
            push(
                &mut nodes,
                if upright {
                    run
                } else {
                    format!("<i>{run}</i>")
                },
                Atom,
            );
            continue;
        }
        if bmp_digit(c) {
            let start = i;
            while let Some(d) = char_at(s, i) {
                let decimal_point = d == '.' && char_at(s, i + 1).is_some_and(bmp_digit);
                if !bmp_digit(d) && !decimal_point {
                    break;
                }
                i += d.len_utf8();
            }
            push(&mut nodes, escaped(&s[start..i]), Atom);
            continue;
        }

        // Operators, punctuation and plain characters.
        let unary = nodes
            .last()
            .is_none_or(|n| matches!(n.kind, Open | Bin | Rel | Punct));
        let sign = if unary { Atom } else { Bin };
        let length = c.len_utf8();
        match c {
            '+' => push(&mut nodes, "+", sign),
            '-' => push(&mut nodes, "−", sign), // U+2212
            '*' => push(&mut nodes, "∗", Bin),
            '=' => push(&mut nodes, "=", Rel),
            '<' => push(&mut nodes, "&lt;", Rel),
            '>' => push(&mut nodes, "&gt;", Rel),
            ',' => {
                // A comma between digits is a decimal comma, not punctuation ("3,14").
                let decimal = char_before(s, i).is_some_and(bmp_digit)
                    && char_at(s, i + 1).is_some_and(bmp_digit);
                push(&mut nodes, ",", if decimal { Atom } else { Punct });
            }
            ';' => push(&mut nodes, ";", Punct),
            ':' => push(&mut nodes, ":", Rel),
            '(' => push(&mut nodes, "(", Open),
            ')' => push(&mut nodes, ")", Close),
            '[' => push(&mut nodes, "[", Open),
            ']' => push(&mut nodes, "]", Close),
            '~' => push(&mut nodes, "&nbsp;", Atom),
            _ => push(&mut nodes, escaped(&s[i..i + length]), Atom),
        }
        i += length;
    }
    nodes
}

/// `\left` and `\bigl`… open, `\right` and `\bigr`… close; `\middle`, `\big`… are neither.
fn delimiter_kind(command: &str) -> Kind {
    if command == "left" || command.ends_with('l') {
        return Open;
    }
    if command == "right" || command.ends_with('r') {
        return Close;
    }
    Atom
}

/// `\text{…}` and its kin: `inner` keeps its own spaces ("\text{jeśli } x" separates the words),
/// a line break inside becomes a space, and `\{ \} \$ \& \% \# \_` are the characters.
fn text_html(command: &str, inner: &str) -> String {
    let html = escaped(&text_characters(inner)).replace('\n', " ");
    match command {
        "textbf" => format!("<b>{html}</b>"),
        "textit" => format!("<i>{html}</i>"),
        "texttt" => styled(&html, "font-family:monospace"),
        "textsc" => styled(&html, "font-variant:small-caps"),
        _ => html,
    }
}

/// `\mathrm{…}`, `\mathbb{…}` and the other math alphabets: the formula `inner` in that alphabet.
fn alphabet_html(command: &str, inner: &str, display: bool, depth: usize) -> String {
    let upright = matches!(
        command,
        "mathrm" | "mathbf" | "mathsf" | "mathtt" | "mathbb"
    );
    let html = assemble(&parse_range(inner, upright, display, depth));
    match command {
        "mathbb" => {
            // Letters with a Unicode double-struck form: ℝ, ℕ, ℤ, ℚ, ℂ, ℍ, ℙ.
            let double = match html.as_str() {
                "C" => "ℂ",
                "H" => "ℍ",
                "N" => "ℕ",
                "P" => "ℙ",
                "Q" => "ℚ",
                "R" => "ℝ",
                "Z" => "ℤ",
                _ => return html,
            };
            double.to_string()
        }
        "mathbf" | "boldsymbol" | "bm" => format!("<b>{html}</b>"),
        "mathsf" => styled(&html, "font-family:sans-serif"),
        "mathtt" => styled(&html, "font-family:monospace"),
        _ => html,
    }
}

/// The combining mark of an accent command.
fn accent(name: &str) -> Option<char> {
    Some(match name {
        "hat" => '\u{0302}',
        "bar" => '\u{0304}',
        "tilde" => '\u{0303}',
        "vec" => '\u{20D7}',
        "dot" => '\u{0307}',
        "ddot" => '\u{0308}',
        "acute" => '\u{0301}',
        "grave" => '\u{0300}',
        "check" => '\u{030C}',
        "breve" => '\u{0306}',
        "mathring" => '\u{030A}',
        _ => return None,
    })
}

/// `\not` before a relation: its negated symbol.
fn negated(html: &str) -> Option<&'static str> {
    Some(match html {
        "=" => "≠",
        "&lt;" => "≮",
        "&gt;" => "≯",
        "∈" => "∉",
        "∋" => "∌",
        "≤" => "≰",
        "≥" => "≱",
        "≈" => "≉",
        "≡" => "≢",
        "⊂" => "⊄",
        "⊃" => "⊅",
        "⊆" => "⊈",
        "⊇" => "⊉",
        "∣" => "∤",
        "∥" => "∦",
        _ => return None,
    })
}

/// The command at `i` (a backslash) of `s` as nodes; the position after it. `last_bracket`: the
/// last `]` of `s` for optional arguments, shared by the commands of `s`.
fn parse_command(
    s: &str,
    mut i: usize,
    nodes: &mut Vec<Node>,
    display: bool,
    depth: usize,
    last_bracket: &mut LastBracket,
) -> usize {
    let b = s.as_bytes();
    i += 1; // the backslash
    let Some(c) = char_at(s, i) else {
        push(nodes, "\\", Atom);
        return i;
    };
    if !bmp_letter(c) {
        let character = &s[i..i + c.len_utf8()];
        i += c.len_utf8();
        match c {
            ',' => push(nodes, "&#8201;", Atom), // thin space
            ':' => push(nodes, "&#8197;", Atom), // medium space
            ';' => push(nodes, "&#8196;", Atom), // thick space
            '!' => {}                            // negative thin space
            ' ' => push(nodes, "&nbsp;", Atom),
            '\\' => push(nodes, "<br/>", Atom), // a row / line of its own
            '|' => push(nodes, "‖", Atom),
            _ => push(nodes, escaped(character), Atom),
        }
        return i;
    }
    let name_start = i;
    i = letters_end(s, i);
    let name = &s[name_start..i];
    let arg = |i: &mut usize| parse_arg(s, i, display, depth);

    // Delimiters: \left( … \right), \bigl[ … \bigr], \middle|, \big|.
    if matches!(name, "left" | "right" | "middle") || is_size_command(name) {
        let delim = delimiter_at(s, &mut i);
        if !delim.is_empty() {
            push(nodes, delim, delimiter_kind(name));
        }
        return i;
    }
    if matches!(name, "frac" | "dfrac" | "tfrac" | "cfrac" | "sfrac") {
        if b.get(i) == Some(&b'[') {
            // \cfrac[l]{…}{…}
            if let Some(close) = optional_argument_end(s, i, last_bracket)
                && close > i
            {
                i = close + 1;
            }
        }
        let numerator = arg(&mut i);
        let denominator = arg(&mut i);
        push(nodes, fraction_html(&numerator, &denominator), Atom);
        return i;
    }
    if matches!(name, "binom" | "dbinom" | "tbinom") {
        let top = arg(&mut i);
        let bottom = arg(&mut i);
        push(nodes, format!("({})", fraction_html(&top, &bottom)), Atom);
        return i;
    }
    if name == "sqrt" {
        let mut index = String::new();
        if b.get(i) == Some(&b'[')
            && let Some(close) = optional_argument_end(s, i, last_bracket)
            && close > i
        {
            index = assemble(&parse_range(&s[i + 1..close], false, display, depth));
            i = close + 1;
        }
        let body = arg(&mut i);
        push(nodes, radical_html(&index, &body.html), Atom);
        return i;
    }

    // Text and math alphabets.
    let raw_text = matches!(
        name,
        "text"
            | "mbox"
            | "textrm"
            | "textnormal"
            | "textup"
            | "textsf"
            | "texttt"
            | "textsc"
            | "textbf"
            | "textit"
            | "operatorname"
    );
    let math_alphabet = matches!(
        name,
        "mathrm"
            | "mathnormal"
            | "mathbf"
            | "boldsymbol"
            | "bm"
            | "mathit"
            | "mathsf"
            | "mathtt"
            | "mathbb"
            | "mathcal"
            | "mathfrak"
    );
    if raw_text || math_alphabet {
        let kind = if name == "operatorname" { Func } else { Atom };
        if b.get(i) != Some(&b'{') {
            let html = arg(&mut i).html;
            push(nodes, html, kind);
            return i;
        }
        let Some(close) = matching_brace(s, i) else {
            push(nodes, escaped(&s[i + 1..]), Atom);
            return s.len();
        };
        let inner = &s[i + 1..close];
        let html = if raw_text {
            text_html(name, inner)
        } else {
            alphabet_html(name, inner, display, depth)
        };
        push(nodes, html, kind);
        return close + 1;
    }

    // Decorations over or under the argument (\widehat and \widetilde too: no accents here).
    if matches!(
        name,
        "overline"
            | "underline"
            | "widehat"
            | "widetilde"
            | "overrightarrow"
            | "overleftarrow"
            | "overbrace"
            | "underbrace"
    ) {
        let a = arg(&mut i);
        let html = if name == "overbrace" || name == "underbrace" {
            a.html
        } else if name == "underline" {
            styled(&a.html, "text-decoration:underline")
        } else {
            styled(&a.html, "text-decoration:overline")
        };
        push(nodes, html, Atom);
        return i;
    }

    // Accents: a combining mark on the last character of the argument.
    if let Some(mark) = accent(name) {
        let a = arg(&mut i);
        push(nodes, with_combining(&a.html, mark), Atom);
        return i;
    }

    match name {
        "not" => {
            let a = arg(&mut i);
            let html = match negated(&a.html) {
                Some(n) => n.to_string(),
                None => a.html + "\u{0338}",
            };
            push(nodes, html, Rel);
            return i;
        }
        "pmod" => {
            let a = arg(&mut i);
            push(nodes, format!("&nbsp;(mod {})", a.html), Atom);
            return i;
        }
        "overset" | "underset" | "stackrel" => {
            let over = arg(&mut i);
            let base = arg(&mut i);
            let mut node = Node {
                html: base.html,
                kind: Atom,
                ..Node::default()
            };
            if name == "underset" {
                node.sub = over.html;
            } else {
                node.sup = over.html;
            }
            nodes.push(node);
            return i;
        }
        "genfrac" => {
            // The delimiters, the thickness and the style are ignored: the fraction keeps its own
            // shape.
            for _ in 0..4 {
                arg(&mut i);
            }
            let numerator = arg(&mut i);
            let denominator = arg(&mut i);
            push(nodes, fraction_html(&numerator, &denominator), Atom);
            return i;
        }
        "substack" => {
            let html = arg(&mut i).html;
            push(nodes, html, Atom);
            return i;
        }
        "hspace" | "phantom" | "hphantom" | "vphantom" => {
            arg(&mut i);
            if name != "vphantom" {
                push(nodes, "&#8195;", Atom);
            }
            return i;
        }
        "color" => {
            arg(&mut i); // the rest of the group keeps the surrounding colour
            return i;
        }
        "textcolor" => {
            arg(&mut i);
            let html = arg(&mut i).html;
            push(nodes, html, Atom);
            return i;
        }
        "tag" | "label" => {
            if b.get(i) == Some(&b'{') {
                arg(&mut i);
            }
            return i;
        }
        _ => {}
    }
    // \mathrel{…} and the other math classes: the argument spaced as that class.
    let class = match name {
        "mathord" | "mathop" => Some(Atom),
        "mathrel" => Some(Rel),
        "mathbin" => Some(Bin),
        "mathopen" => Some(Open),
        "mathclose" => Some(Close),
        "mathpunct" => Some(Punct),
        _ => None,
    };
    if let Some(kind) = class {
        let html = arg(&mut i).html;
        push(nodes, html, kind);
        return i;
    }
    if name == "begin" {
        let close = if b.get(i) == Some(&b'{') {
            matching_brace(s, i)
        } else {
            None
        };
        let Some(close) = close else {
            return i;
        };
        let env = &s[i + 1..close];
        let end = matching_end(s, close + 1, env);
        let body = match end {
            Some(end) => &s[close + 1..end],
            None => &s[close + 1..],
        };
        push(nodes, environment_html(body, env, display, depth), Atom);
        return match end {
            Some(end) => end + "\\end{".len() + env.len() + 1,
            None => s.len(),
        };
    }

    // Limits placement and math styles: nothing to show here, and the ^ / _ after them still
    // belong to the operator before (\sum\limits_{i=1}^n).
    if matches!(
        name,
        "limits" | "nolimits" | "displaystyle" | "textstyle" | "scriptstyle" | "scriptscriptstyle"
    ) {
        return i;
    }

    if let Some((text, kind)) = symbol(name) {
        push(nodes, text, kind);
        return i;
    }
    // Not understood: shown as written, so a note never loses what it says.
    push(nodes, escaped(&format!("\\{name}")), Atom);
    i
}

/// The LaTeX `latex` of a formula as a Qt rich-text fragment (`Text { textFormat: RichText }`):
/// Unicode symbols, `^` / `_` as `<sup>` / `<sub>`, `\frac` as a fraction, `\sqrt` with an
/// overlined radicand, `\text` as it is written. The formula inherits the font and colour around
/// it. `display` (a `$$…$$` or ```` ```math ```` formula) keeps its `\\` line breaks as `<br/>`;
/// an inline one joins them with a space.
///
/// Security: everything that is not recognised is escaped — only tags built here are emitted
/// (`<i> <b> <sup> <sub> <br/>` and `<span style="…">` with a fixed style). An empty result means
/// "nothing to show" (empty formula).
pub fn render_math(latex: &str, display: bool) -> String {
    let out = assemble(&parse_range(latex, false, display, 0));
    // A display formula keeps its own lines; an inline one joins them with a space.
    if !display && out.contains("<br/>") {
        return out.replace("<br/>", " ");
    }
    out
}
