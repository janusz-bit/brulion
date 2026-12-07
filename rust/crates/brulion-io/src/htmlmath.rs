//! Math formulas of web pages (docs/CLIPPER.md "Math formulas"): KaTeX, MathJax 2 and 3,
//! Wikipedia's `<math>` and plain MathML found in HTML and turned into the TeX of `$…$` / `$$…$$`
//! (`htmlmath_p.h`, `htmlmath.cpp`). [`crate::htmlmarkdown::html_to_markdown`] uses it when
//! `HtmlToMarkdownOptions::math_formulas` is set.
//!
//! What is recognised, as the elements it leaves are matched by their end tags, not by a DOM:
//!   - KaTeX: `.katex-display` / `.katex` with the `<annotation encoding="application/x-tex">` of
//!     its MathML; its `.katex-html` copy is dropped with the rest of the container;
//!   - MathJax 3: `<mjx-container>` with its assistive MathML (an annotation's TeX, else the MathML
//!     converted), else a `data-tex` / `data-latex` attribute; MathJax 2: `<script
//!     type="math/tex">` (`; mode=display`), `<script type="math/mml">`, their rendered
//!     `MathJax_*` / `MathJax` spans dropped;
//!   - Wikipedia: `.mwe-math-element` with its `<math>` (annotation, else converted) or the TeX in
//!     the `alt` of its fallback picture;
//!   - any `<math>`: the annotation's TeX, else the MathML converted to TeX (mi, mn, mo, mtext,
//!     mfrac, msqrt, mroot, msup, msub, msubsup, munder, mover, munderover, mfenced, mtable…), else
//!     its `alttext`, else its text;
//!   - Pandoc's and Sphinx's `<span class="math">\(x\)</span>`.
//!
//! Formulas inside `<pre>` and `<code>` stay as they are. Linear time; at most 10000 formulas.
//! Tag names are matched ASCII case-insensitively (the C++ folds more).

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_qt::to_double;
use brulion_util::unicode::{is_digit, is_letter, is_space, to_lower};
use regex::Regex;

use crate::htmlutil::{
    decode_html_entities, find_ci, html_attribute, is_tag_name_char, start_tag_end,
};

/// One formula found in a page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MathFormula {
    /// The TeX source, on one line, without the delimiters.
    pub tex: String,
    /// `$$…$$`, a block of its own.
    pub display: bool,
}

/// A slot in the HTML that [`extract_math`] leaves where a formula was: [`MATH_SLOT_OPEN`], the
/// formula's index in decimal and [`MATH_SLOT_CLOSE`] (private-use characters, removed from the
/// input first).
pub const MATH_SLOT_OPEN: char = '\u{E0F4}';
pub const MATH_SLOT_CLOSE: char = '\u{E0F5}';

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MathExtracted {
    /// `html` with each formula replaced by its slot, its rendering dropped.
    pub html: String,
    /// What the slots stand for.
    pub formulas: Vec<MathFormula>,
}

/// Formulas taken from one page; later ones stay as the page has them.
const MAX_FORMULAS: usize = 10000;
/// Tags read: a page with more is not read any further (memory).
const MAX_TAGS: usize = 1_500_000;
/// MathML nesting and number of elements converted; beyond them the text content is taken.
const MAX_MATH_DEPTH: usize = 40;
const MAX_MATH_NODES: i32 = 20000;

// --- tags --------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct Tag {
    /// [start, end) of the whole tag.
    start: usize,
    end: usize,
    /// The attribute text.
    attr_from: usize,
    attr_to: usize,
    /// Lower case.
    name: String,
    closing: bool,
    /// Void or self-closing.
    leaf: bool,
    /// A start tag: its end tag; an end tag: its start tag; `None` when none.
    matched: Option<usize>,
}

fn char_at(s: &str, at: usize) -> Option<char> {
    s.get(at..).and_then(|rest| rest.chars().next())
}

/// The first `target` at or after `from`.
fn index_of(s: &str, target: char, from: usize) -> Option<usize> {
    s.get(from..)
        .and_then(|rest| rest.find(target))
        .map(|p| p + from)
}

/// The tags of `html` in order, start and end tags matched: an end tag closes the nearest open
/// element of its name (those above it are closed implicitly, their `matched` stays `None`); one
/// with no open element is a stray. Comments are skipped, the content of raw-text elements
/// (`script`, `style`, `textarea`, `title`, …) is no markup. Linear time.
fn tokenize(html: &str) -> Vec<Tag> {
    const VOIDS: [&str; 14] = [
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ];
    const RAW_TEXT: [&str; 8] = [
        "script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes",
    ];
    let mut tags: Vec<Tag> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut open: HashMap<String, i32> = HashMap::new();
    let size = html.len();
    let mut i = html.find('<');
    while let Some(at) = i {
        if at + 1 >= size || tags.len() >= MAX_TAGS {
            break;
        }
        if html[at..].starts_with("<!--") {
            let Some(e) = html[at + 4..].find("-->").map(|p| p + at + 4) else {
                break;
            };
            i = index_of(html, '<', e + 3);
            continue;
        }
        let c = html.as_bytes()[at + 1];
        if c == b'!' || c == b'?' {
            let Some(gt) = index_of(html, '>', at + 2) else {
                break;
            };
            i = index_of(html, '<', gt + 1);
            continue;
        }
        let closing = c == b'/';
        let name_start = at + 1 + usize::from(closing);
        let mut name_end = name_start;
        while let Some(ch) = char_at(html, name_end).filter(|&ch| is_tag_name_char(ch)) {
            name_end += ch.len_utf8();
        }
        if name_end == name_start || !char_at(html, name_start).is_some_and(is_letter) {
            i = index_of(html, '<', at + 1);
            continue;
        }
        let gt = if closing {
            index_of(html, '>', name_end)
        } else {
            start_tag_end(html, name_end)
        };
        let Some(gt) = gt else {
            break;
        };
        let mut t = Tag {
            start: at,
            end: gt + 1,
            attr_from: name_end,
            attr_to: gt,
            name: to_lower(&html[name_start..name_end]),
            closing,
            leaf: false,
            matched: None,
        };
        let index = tags.len();
        if closing {
            if open.get(&t.name).is_some_and(|&n| n > 0) {
                while let Some(s) = stack.pop() {
                    if let Some(n) = open.get_mut(&tags[s].name) {
                        *n -= 1;
                    }
                    if tags[s].name == t.name {
                        tags[s].matched = Some(index);
                        t.matched = Some(s);
                        break;
                    }
                }
            }
            tags.push(t);
        } else {
            if html.as_bytes()[gt - 1] == b'/' {
                t.leaf = true;
                t.attr_to = gt - 1;
            } else {
                t.leaf = VOIDS.contains(&t.name.as_str());
            }
            let leaf = t.leaf;
            let name = t.name.clone();
            tags.push(t);
            if !leaf {
                stack.push(index);
                *open.entry(name.clone()).or_insert(0) += 1;
                if RAW_TEXT.contains(&name.as_str()) {
                    let close = format!("</{name}");
                    let mut found = find_ci(html, &close, gt + 1);
                    while let Some(f) = found
                        && f + close.len() < size
                        && char_at(html, f + close.len()).is_some_and(is_tag_name_char)
                    {
                        found = find_ci(html, &close, f + close.len());
                    }
                    let Some(f) = found else {
                        break;
                    };
                    i = Some(f);
                    continue;
                }
            }
        }
        i = index_of(html, '<', gt + 1);
    }
    tags
}

/// `name` without a namespace prefix (`m:math`).
fn local_name(name: &str) -> &str {
    match name.rfind(':') {
        Some(colon) => &name[colon + 1..],
        None => name,
    }
}

// --- MathML text -------------------------------------------------------------------------------

/// Named entities of MathML pages (decoded to the text, "" for the invisible operators).
const NAMED: &[(&str, &str)] = &[
    ("InvisibleTimes", ""),
    ("ApplyFunction", ""),
    ("InvisibleComma", ""),
    ("InvisiblePlus", ""),
    ("it", ""),
    ("af", ""),
    ("ic", ""),
    ("minus", "−"),
    ("times", "×"),
    ("middot", "·"),
    ("sdot", "⋅"),
    ("plusmn", "±"),
    ("divide", "÷"),
    ("deg", "°"),
    ("prime", "′"),
    ("hellip", "…"),
    ("ne", "≠"),
    ("le", "≤"),
    ("ge", "≥"),
    ("infin", "∞"),
    ("part", "∂"),
    ("PartialD", "∂"),
    ("nabla", "∇"),
    ("sum", "∑"),
    ("Sum", "∑"),
    ("prod", "∏"),
    ("int", "∫"),
    ("Integral", "∫"),
    ("radic", "√"),
    ("rarr", "→"),
    ("larr", "←"),
    ("rArr", "⇒"),
    ("lArr", "⇐"),
    ("hArr", "⇔"),
    ("isin", "∈"),
    ("notin", "∉"),
    ("cup", "∪"),
    ("cap", "∩"),
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ϵ"),
    ("theta", "θ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("pi", "π"),
    ("sigma", "σ"),
    ("phi", "ϕ"),
    ("omega", "ω"),
    ("Delta", "Δ"),
    ("Sigma", "Σ"),
    ("Omega", "Ω"),
];

static ENTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&([A-Za-z][A-Za-z0-9]*);").expect("valid pattern"));

/// Text of MathML (and of a formula's source): entities decoded, the named ones MathML pages use
/// too, the invisible operators (function application, invisible times…) and zero-width spaces
/// dropped.
fn math_text(raw: &str) -> String {
    let mut s = decode_html_entities(raw);
    if s.contains('&') {
        let mut out = String::new();
        let mut last = 0;
        for m in ENTITY.captures_iter(&s) {
            let Some((_, to)) = NAMED.iter().find(|(name, _)| *name == &m[1]) else {
                continue;
            };
            let whole = m.get(0).expect("whole match");
            out.push_str(&s[last..whole.start()]);
            out.push_str(to);
            last = whole.end();
        }
        if last > 0 {
            out.push_str(&s[last..]);
            s = out;
        }
    }
    s.retain(|c| {
        let u = c as u32;
        !((0x2061..=0x2064).contains(&u) || u == 0x200B || u == 0xFEFF)
    });
    s
}

/// Whitespace runs (also NBSP and line breaks) as one space, trimmed.
fn simplified(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if is_space(c) {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

/// Whitespace runs (also NBSP and line breaks) as one space each, nothing trimmed.
fn collapsed_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let space = is_space(c);
        if !space || out.is_empty() || !out.ends_with(' ') {
            out.push(if space { ' ' } else { c });
        }
    }
    out
}

/// The number a CSS-like length starts with ("0", "1.5em", "-2px"), `None` when it has none.
fn leading_number(s: &str) -> Option<f64> {
    let t = s.trim();
    let mut n = 0;
    for (i, c) in t.char_indices() {
        if is_digit(c) || c == '.' || (i == 0 && (c == '-' || c == '+')) {
            n = i + c.len_utf8();
        } else {
            break;
        }
    }
    to_double(&t[..n])
}

// --- MathML -> TeX -----------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct Node {
    /// Local name, lower case.
    name: String,
    attrs: String,
    /// The text directly inside (entities decoded).
    text: String,
    kids: Vec<Node>,
}

impl Node {
    fn attr(&self, key: &str) -> Option<String> {
        html_attribute(&self.attrs, key)
    }
}

/// Characters and the TeX that writes them.
const SYMBOLS: &[(&str, &str)] = &[
    ("α", "\\alpha"),
    ("β", "\\beta"),
    ("γ", "\\gamma"),
    ("δ", "\\delta"),
    ("ε", "\\varepsilon"),
    ("ϵ", "\\epsilon"),
    ("ζ", "\\zeta"),
    ("η", "\\eta"),
    ("θ", "\\theta"),
    ("ϑ", "\\vartheta"),
    ("ι", "\\iota"),
    ("κ", "\\kappa"),
    ("λ", "\\lambda"),
    ("μ", "\\mu"),
    ("ν", "\\nu"),
    ("ξ", "\\xi"),
    ("π", "\\pi"),
    ("ϖ", "\\varpi"),
    ("ρ", "\\rho"),
    ("ϱ", "\\varrho"),
    ("σ", "\\sigma"),
    ("ς", "\\varsigma"),
    ("τ", "\\tau"),
    ("υ", "\\upsilon"),
    ("φ", "\\varphi"),
    ("ϕ", "\\phi"),
    ("χ", "\\chi"),
    ("ψ", "\\psi"),
    ("ω", "\\omega"),
    ("Γ", "\\Gamma"),
    ("Δ", "\\Delta"),
    ("Θ", "\\Theta"),
    ("Λ", "\\Lambda"),
    ("Ξ", "\\Xi"),
    ("Π", "\\Pi"),
    ("Σ", "\\Sigma"),
    ("Υ", "\\Upsilon"),
    ("Φ", "\\Phi"),
    ("Ψ", "\\Psi"),
    ("Ω", "\\Omega"),
    ("∑", "\\sum"),
    ("∏", "\\prod"),
    ("∐", "\\coprod"),
    ("∫", "\\int"),
    ("∬", "\\iint"),
    ("∭", "\\iiint"),
    ("∮", "\\oint"),
    ("⋃", "\\bigcup"),
    ("⋂", "\\bigcap"),
    ("⋁", "\\bigvee"),
    ("⋀", "\\bigwedge"),
    ("⨁", "\\bigoplus"),
    ("⨂", "\\bigotimes"),
    ("⨀", "\\bigodot"),
    ("∂", "\\partial"),
    ("∇", "\\nabla"),
    ("∞", "\\infty"),
    ("±", "\\pm"),
    ("∓", "\\mp"),
    ("×", "\\times"),
    ("÷", "\\div"),
    ("⋅", "\\cdot"),
    ("·", "\\cdot"),
    ("∘", "\\circ"),
    ("∙", "\\bullet"),
    ("•", "\\bullet"),
    ("∗", "\\ast"),
    ("⋆", "\\star"),
    ("⊕", "\\oplus"),
    ("⊗", "\\otimes"),
    ("⊙", "\\odot"),
    ("⊖", "\\ominus"),
    ("≤", "\\le"),
    ("⩽", "\\leqslant"),
    ("≥", "\\ge"),
    ("⩾", "\\geqslant"),
    ("≠", "\\ne"),
    ("≈", "\\approx"),
    ("≡", "\\equiv"),
    ("≅", "\\cong"),
    ("∼", "\\sim"),
    ("≃", "\\simeq"),
    ("∝", "\\propto"),
    ("≪", "\\ll"),
    ("≫", "\\gg"),
    ("≺", "\\prec"),
    ("≻", "\\succ"),
    ("⊥", "\\perp"),
    ("∥", "\\parallel"),
    ("‖", "\\|"),
    ("∣", "\\mid"),
    ("→", "\\to"),
    ("←", "\\leftarrow"),
    ("↔", "\\leftrightarrow"),
    ("⇒", "\\Rightarrow"),
    ("⇐", "\\Leftarrow"),
    ("⇔", "\\Leftrightarrow"),
    ("↦", "\\mapsto"),
    ("↑", "\\uparrow"),
    ("↓", "\\downarrow"),
    ("⟶", "\\longrightarrow"),
    ("⟹", "\\Longrightarrow"),
    ("⟵", "\\longleftarrow"),
    ("⟺", "\\Longleftrightarrow"),
    ("⟼", "\\longmapsto"),
    ("↗", "\\nearrow"),
    ("↘", "\\searrow"),
    ("⇌", "\\rightleftharpoons"),
    ("∈", "\\in"),
    ("∉", "\\notin"),
    ("∋", "\\ni"),
    ("⊂", "\\subset"),
    ("⊃", "\\supset"),
    ("⊆", "\\subseteq"),
    ("⊇", "\\supseteq"),
    ("⊄", "\\not\\subset"),
    ("∪", "\\cup"),
    ("∩", "\\cap"),
    ("∖", "\\setminus"),
    ("∅", "\\emptyset"),
    ("⊎", "\\uplus"),
    ("⊔", "\\sqcup"),
    ("⊓", "\\sqcap"),
    ("∀", "\\forall"),
    ("∃", "\\exists"),
    ("∄", "\\nexists"),
    ("¬", "\\neg"),
    ("∧", "\\wedge"),
    ("∨", "\\vee"),
    ("⊢", "\\vdash"),
    ("⊨", "\\models"),
    ("⊤", "\\top"),
    ("…", "\\ldots"),
    ("⋯", "\\cdots"),
    ("⋮", "\\vdots"),
    ("⋱", "\\ddots"),
    ("′", "'"),
    ("″", "''"),
    ("‴", "'''"),
    ("°", "^\\circ"),
    ("ℝ", "\\mathbb{R}"),
    ("ℕ", "\\mathbb{N}"),
    ("ℤ", "\\mathbb{Z}"),
    ("ℚ", "\\mathbb{Q}"),
    ("ℂ", "\\mathbb{C}"),
    ("ℙ", "\\mathbb{P}"),
    ("ℍ", "\\mathbb{H}"),
    ("ℓ", "\\ell"),
    ("ℏ", "\\hbar"),
    ("ħ", "\\hbar"),
    ("ℜ", "\\Re"),
    ("ℑ", "\\Im"),
    ("ℵ", "\\aleph"),
    ("℘", "\\wp"),
    ("⟨", "\\langle"),
    ("⟩", "\\rangle"),
    ("〈", "\\langle"),
    ("〉", "\\rangle"),
    ("⌈", "\\lceil"),
    ("⌉", "\\rceil"),
    ("⌊", "\\lfloor"),
    ("⌋", "\\rfloor"),
    ("−", "-"),
    ("–", "-"),
    ("‐", "-"),
    ("∠", "\\angle"),
    ("△", "\\triangle"),
    ("□", "\\square"),
    ("∎", "\\blacksquare"),
    ("∴", "\\therefore"),
    ("∵", "\\because"),
    ("{", "\\{"),
    ("}", "\\}"),
    ("&", "\\&"),
    ("#", "\\#"),
    ("%", "\\%"),
    ("$", "\\$"),
    ("_", "\\_"),
    ("\\", "\\backslash"),
    ("~", "\\sim"),
    ("^", "\\wedge"),
    ("ˆ", "\\hat{}"),
];

static SYMBOL_MAP: LazyLock<HashMap<&'static str, &'static str>> =
    LazyLock::new(|| SYMBOLS.iter().copied().collect());

/// A letter of a Unicode mathematical alphabet as TeX (`𝑥` → `x`, `𝐱` → `\mathbf{x}`, `𝔸` →
/// `\mathbb{A}`), `None` for any other code point.
fn alphanumeric_tex(cp: u32) -> Option<String> {
    let letter = |index: u32| -> char {
        char::from_u32(if index < 26 {
            u32::from(b'A') + index
        } else {
            u32::from(b'a') + (index - 26)
        })
        .unwrap_or('?')
    };
    if cp == 0x210E {
        return Some("h".to_owned());
    }
    match cp {
        0x1D434..=0x1D467 => Some(letter(cp - 0x1D434).to_string()), // italic
        0x1D400..=0x1D433 => Some(format!("\\mathbf{{{}}}", letter(cp - 0x1D400))), // bold
        0x1D468..=0x1D49B => Some(format!("\\boldsymbol{{{}}}", letter(cp - 0x1D468))), // bold italic
        0x1D538..=0x1D56B => Some(format!("\\mathbb{{{}}}", letter(cp - 0x1D538))), // double-struck
        0x1D49C..=0x1D4CF => Some(format!("\\mathcal{{{}}}", letter(cp - 0x1D49C))), // script
        0x1D504..=0x1D537 => Some(format!("\\mathfrak{{{}}}", letter(cp - 0x1D504))), // fraktur
        0x1D7D8..=0x1D7E1 => Some(format!("\\mathbb{{{}}}", cp - 0x1D7D8)), // double-struck digits
        0x1D7CE..=0x1D7D7 => Some(format!("\\mathbf{{{}}}", cp - 0x1D7CE)), // bold digits
        _ => None,
    }
}

/// `a` followed by `b`; a space between them when `a` ends with a control word and `b` starts with
/// a letter (`\alpha x`).
fn join_tex(a: &str, b: &str) -> String {
    if a.is_empty() {
        return b.to_owned();
    }
    if b.is_empty() {
        return a.to_owned();
    }
    let ab = a.as_bytes();
    let mut k = ab.len();
    while k > 0 && ab[k - 1].is_ascii_alphabetic() {
        k -= 1;
    }
    if k < ab.len() && k > 0 && ab[k - 1] == b'\\' && b.chars().next().is_some_and(is_letter) {
        return format!("{a} {b}");
    }
    format!("{a}{b}")
}

/// `text` (of an `<mo>` or `<mi>`) as TeX, character by character.
fn symbol_tex(text: &str) -> String {
    if let Some(whole) = SYMBOL_MAP.get(text) {
        return (*whole).to_owned();
    }
    let mut out = String::new();
    for c in text.chars() {
        let one = c.to_string();
        let piece = if let Some(alnum) = alphanumeric_tex(c as u32) {
            alnum
        } else if let Some(found) = SYMBOL_MAP.get(one.as_str()) {
            (*found).to_owned()
        } else {
            one
        };
        out = if out.is_empty() {
            piece
        } else {
            join_tex(&out, &piece)
        };
    }
    out
}

/// `\text{…}` of plain text: what TeX would read as syntax is escaped.
fn text_command(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '#' => out.push_str("\\#"),
            '%' => out.push_str("\\%"),
            '&' => out.push_str("\\&"),
            '_' => out.push_str("\\_"),
            '$' => out.push_str("\\$"),
            '^' => out.push_str("\\^{}"),
            '~' => out.push_str("\\~{}"),
            '\u{A0}' => out.push(' '),
            c => out.push(c),
        }
    }
    format!("\\text{{{out}}}")
}

fn group(s: &str) -> String {
    format!("{{{s}}}")
}

/// An exponent or index: a single letter or digit as it is, anything else in braces.
fn script_arg(s: &str, always_braced: bool) -> String {
    let mut it = s.chars();
    if !always_braced
        && let (Some(c), None) = (it.next(), it.next())
        && c.is_ascii_alphanumeric()
    {
        return s.to_owned();
    }
    group(s)
}

static ATOM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\\[A-Za-z]+(?:\{[^{}]*\})?$").expect("valid pattern"));

/// Is `tex` one TeX atom — a character, a control word or a control word with one group (`\alpha`,
/// `\mathbb{R}`) — so that a script may follow it without braces around it?
fn is_atomic_tex(tex: &str) -> bool {
    let mut it = tex.chars();
    let Some(first) = it.next() else {
        return false;
    };
    if it.next().is_none() {
        return first.len_utf16() == 1 && first != '}' && first != '\'';
    }
    ATOM.is_match(tex)
}

fn is_token(n: &Node) -> bool {
    matches!(n.name.as_str(), "mi" | "mn" | "mo" | "mtext" | "ms")
}

fn token_text(n: &Node) -> String {
    simplified(&n.text)
}

fn is_opening_fence(t: &str) -> bool {
    matches!(t, "(" | "[" | "{" | "|" | "‖" | "∥" | "⟨" | "⌊" | "⌈")
}

fn is_closing_fence(t: &str) -> bool {
    matches!(t, ")" | "]" | "}" | "|" | "‖" | "∥" | "⟩" | "⌋" | "⌉")
}

/// The only element a row-like element holds (`<mrow><mi>x</mi></mrow>`), else `n` itself.
fn unwrapped(n: &Node) -> &Node {
    if matches!(n.name.as_str(), "mrow" | "mstyle" | "mpadded") && n.kids.len() == 1 {
        return unwrapped(&n.kids[0]);
    }
    n
}

/// Does a script need braces around this base (`{a+b}^2`)?
fn needs_braces(base: &Node) -> bool {
    let n = unwrapped(base);
    if is_token(n) {
        return !is_atomic_tex(&tex_of(n));
    }
    if matches!(
        n.name.as_str(),
        "mfrac" | "msqrt" | "mroot" | "mfenced" | "mtable"
    ) {
        return false;
    }
    if n.name == "mrow"
        && n.kids.len() >= 2
        && let (Some(first), Some(last)) = (n.kids.first(), n.kids.last())
        && first.name == "mo"
        && last.name == "mo"
        && is_opening_fence(&token_text(first))
        && is_closing_fence(&token_text(last))
    {
        return false;
    }
    true
}

/// A big operator or a function name that keeps its limits above and below: `\sum`, `\lim`.
fn is_limit_operator(base: &Node) -> bool {
    const OPERATORS: [&str; 14] = [
        "∑", "∏", "∐", "∫", "∬", "∭", "∮", "⋃", "⋂", "⋁", "⋀", "⨁", "⨂", "⨀",
    ];
    const NAMES: [&str; 12] = [
        "lim", "limsup", "liminf", "max", "min", "sup", "inf", "det", "gcd", "Pr", "argmax",
        "argmin",
    ];
    let n = unwrapped(base);
    let t = token_text(n);
    (n.name == "mo" && OPERATORS.contains(&t.as_str()))
        || (n.name == "mi" && NAMES.contains(&t.as_str()))
}

fn scripts_tex(base: &Node, sub: Option<&Node>, sup: Option<&Node>) -> String {
    let mut b = tex_of(base);
    if b.is_empty() {
        b = "{}".to_owned();
    } else if needs_braces(base) {
        b = group(&b);
    }
    // Limits of a sum or an integral are in braces, so what follows them stays apart.
    let braced = is_limit_operator(base);
    if let Some(sub) = sub {
        b.push('_');
        b.push_str(&script_arg(&tex_of(sub), braced));
    }
    if let Some(sup) = sup {
        b.push('^');
        b.push_str(&script_arg(&tex_of(sup), braced));
    }
    b
}

fn variant_command(variant: &str) -> &'static str {
    match variant {
        "bold" => "\\mathbf",
        "double-struck" => "\\mathbb",
        "script" | "bold-script" => "\\mathcal",
        "fraktur" | "bold-fraktur" => "\\mathfrak",
        "sans-serif" => "\\mathsf",
        "monospace" => "\\mathtt",
        "bold-italic" => "\\boldsymbol",
        _ => "",
    }
}

fn is_ascii_word(t: &str) -> bool {
    t.chars().all(|c| c.is_ascii_alphanumeric())
}

fn identifier_tex(n: &Node) -> String {
    let t = token_text(n);
    if t.is_empty() {
        return String::new();
    }
    let variant = n.attr("mathvariant").unwrap_or_default();
    let command = variant_command(&variant);
    let mut chars = t.chars();
    if let (Some(first), None) = (chars.next(), chars.next()) {
        if first.is_ascii_alphanumeric() {
            if !command.is_empty() {
                return format!("{command}{}", group(&t));
            }
            if variant == "normal" {
                return format!("\\mathrm{}", group(&t));
            }
        }
        return symbol_tex(&t);
    }
    const FUNCTIONS: [&str; 32] = [
        "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh",
        "tanh", "coth", "log", "ln", "lg", "exp", "lim", "limsup", "liminf", "max", "min", "sup",
        "inf", "det", "dim", "gcd", "deg", "hom", "ker", "arg", "Pr",
    ];
    if FUNCTIONS.contains(&t.as_str()) {
        return format!("\\{t}");
    }
    if is_ascii_word(&t) {
        let command = if command.is_empty() {
            "\\mathrm"
        } else {
            command
        };
        return format!("{command}{}", group(&t));
    }
    symbol_tex(&t)
}

fn number_tex(n: &Node) -> String {
    // `(?<=\d),(?=\d)` → `{,}`
    let t = token_text(n);
    let chars: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        let digit_before = i > 0 && chars[i - 1].is_ascii_digit();
        let digit_after = chars.get(i + 1).is_some_and(char::is_ascii_digit);
        if c == ',' && digit_before && digit_after {
            out.push_str("{,}");
        } else {
            out.push(c);
        }
    }
    out
}

fn space_tex(n: &Node) -> String {
    let Some(value) = leading_number(&n.attr("width").unwrap_or_default()) else {
        return "\\,".to_owned();
    };
    if value <= 0.0 {
        return String::new();
    }
    if value >= 1.0 {
        "\\quad ".to_owned()
    } else if value >= 0.5 {
        "\\ ".to_owned()
    } else {
        "\\,".to_owned()
    }
}

fn over_accent(accent: &str, over: bool) -> &'static str {
    if over {
        match accent {
            "¯" | "‾" | "\u{305}" | "-" => "\\overline",
            "^" | "ˆ" => "\\hat",
            "~" | "˜" | "∼" => "\\tilde",
            "→" | "\u{20D7}" => "\\vec",
            "˙" => "\\dot",
            "¨" => "\\ddot",
            "ˇ" => "\\check",
            "˘" => "\\breve",
            "´" => "\\acute",
            "`" => "\\grave",
            "⏞" => "\\overbrace",
            "°" => "\\mathring",
            _ => "",
        }
    } else {
        match accent {
            "_" | "\u{332}" | "¯" | "‾" => "\\underline",
            "⏟" => "\\underbrace",
            _ => "",
        }
    }
}

fn under_over_tex(n: &Node) -> String {
    let k = &n.kids;
    if k.len() < 2 {
        return row_of(k);
    }
    let has_under = n.name == "munder" || n.name == "munderover";
    let has_over = n.name == "mover" || n.name == "munderover";
    let base = &k[0];
    let under = has_under.then(|| &k[1]);
    let over = if has_over {
        k.get(if has_under { 2 } else { 1 })
    } else {
        None
    };
    if let (true, false, Some(over)) = (has_over, has_under, over)
        && over.name == "mo"
    {
        let command = over_accent(&token_text(over), true);
        if !command.is_empty() && !is_limit_operator(base) {
            return format!("{command}{}", group(&tex_of(base)));
        }
    }
    if let (true, false, Some(under)) = (has_under, has_over, under)
        && under.name == "mo"
    {
        let command = over_accent(&token_text(under), false);
        if !command.is_empty() && !is_limit_operator(base) {
            return format!("{command}{}", group(&tex_of(base)));
        }
    }
    if is_limit_operator(base) {
        return scripts_tex(base, under, over);
    }
    let mut out = tex_of(base);
    if let Some(under) = under {
        out = format!("\\underset{}{}", group(&tex_of(under)), group(&out));
    }
    if let Some(over) = over {
        out = format!("\\overset{}{}", group(&tex_of(over)), group(&out));
    }
    out
}

fn table_tex(table: &Node, environment: &str) -> String {
    let mut rows: Vec<String> = Vec::new();
    for row in &table.kids {
        if row.name != "mtr" && row.name != "mlabeledtr" {
            continue;
        }
        let mut cells: Vec<String> = Vec::new();
        let mut label = row.name == "mlabeledtr";
        for cell in &row.kids {
            if label {
                label = false;
                continue;
            }
            cells.push(tex_of(cell));
        }
        rows.push(cells.join(" & "));
    }
    if rows.is_empty() {
        return String::new();
    }
    format!(
        "\\begin{{{environment}}} {} \\end{{{environment}}}",
        rows.join(" \\\\ ")
    )
}

fn matrix_environment(open: &str, close: &str) -> &'static str {
    match (open, close) {
        ("(", ")") => "pmatrix",
        ("[", "]") => "bmatrix",
        ("{", "}") => "Bmatrix",
        ("|", "|") => "vmatrix",
        ("‖", "‖") | ("∥", "∥") => "Vmatrix",
        _ => "",
    }
}

fn row_of(kids: &[Node]) -> String {
    let items: Vec<&Node> = kids
        .iter()
        .filter(|k| k.name != "annotation" && k.name != "annotation-xml")
        .collect();
    if items.len() >= 2 && items[0].name == "mo" && items[1].name == "mtable" {
        let open = token_text(items[0]);
        if items.len() == 2 && open == "{" {
            return table_tex(items[1], "cases");
        }
        if items.len() == 3 && items[2].name == "mo" {
            let environment = matrix_environment(&open, &token_text(items[2]));
            if !environment.is_empty() {
                return table_tex(items[1], environment);
            }
        }
    }
    let mut out = String::new();
    let mut k = 0;
    while k < items.len() {
        let item = items[k];
        if item.name == "mo" && token_text(item) == "√" && k + 1 < items.len() {
            out = join_tex(&out, &format!("\\sqrt{}", group(&tex_of(items[k + 1]))));
            k += 2;
            continue;
        }
        out = join_tex(&out, &tex_of(item));
        k += 1;
    }
    out
}

fn tex_of(n: &Node) -> String {
    let name = n.name.as_str();
    match name {
        "mi" => return identifier_tex(n),
        "mn" => return number_tex(n),
        "mo" => return symbol_tex(&token_text(n)),
        "mtext" | "ms" => {
            let collapsed = collapsed_spaces(&n.text);
            if collapsed.is_empty() {
                return String::new();
            }
            return if collapsed.trim().is_empty() {
                "\\ ".to_owned()
            } else {
                text_command(&collapsed)
            };
        }
        "mspace" => return space_tex(n),
        "annotation" | "annotation-xml" | "mprescripts" | "none" => return String::new(),
        _ => {}
    }
    if name == "mfrac" && n.kids.len() >= 2 {
        let thickness = leading_number(&n.attr("linethickness").unwrap_or_default());
        let none = thickness == Some(0.0);
        return format!(
            "{}{}{}",
            if none { "\\binom" } else { "\\frac" },
            group(&tex_of(&n.kids[0])),
            group(&tex_of(&n.kids[1]))
        );
    }
    if name == "msqrt" {
        return format!("\\sqrt{}", group(&row_of(&n.kids)));
    }
    if name == "mroot" && n.kids.len() >= 2 {
        return format!(
            "\\sqrt[{}]{}",
            tex_of(&n.kids[1]),
            group(&tex_of(&n.kids[0]))
        );
    }
    if (name == "msub" || name == "msup") && n.kids.len() >= 2 {
        return scripts_tex(
            &n.kids[0],
            (name == "msub").then(|| &n.kids[1]),
            (name == "msup").then(|| &n.kids[1]),
        );
    }
    if name == "msubsup" && n.kids.len() >= 3 {
        return scripts_tex(&n.kids[0], Some(&n.kids[1]), Some(&n.kids[2]));
    }
    if matches!(name, "munder" | "mover" | "munderover") {
        return under_over_tex(n);
    }
    if name == "semantics" || name == "maction" {
        for k in &n.kids {
            if k.name != "annotation" && k.name != "annotation-xml" {
                return tex_of(k);
            }
        }
        return String::new();
    }
    if name == "mphantom" {
        return format!("\\phantom{}", group(&row_of(&n.kids)));
    }
    if name == "mfenced" {
        let open = n
            .attr("open")
            .unwrap_or_else(|| "(".to_owned())
            .trim()
            .to_owned();
        let close = n
            .attr("close")
            .unwrap_or_else(|| ")".to_owned())
            .trim()
            .to_owned();
        let separators: Vec<char> =
            brulion_qt::simplified(&n.attr("separators").unwrap_or_else(|| ",".to_owned()))
                .chars()
                .filter(|&c| c != ' ')
                .collect();
        let mut out = symbol_tex(&open);
        for (k, kid) in n.kids.iter().enumerate() {
            if k > 0 && !separators.is_empty() {
                out.push_str(&symbol_tex(
                    &separators[(k - 1).min(separators.len() - 1)].to_string(),
                ));
            }
            out = join_tex(&out, &tex_of(kid));
        }
        return join_tex(&out, &symbol_tex(&close));
    }
    if name == "mtable" {
        return table_tex(n, "matrix");
    }
    // mrow, math, mstyle, mpadded, merror, menclose and what is unknown: the content.
    if n.kids.is_empty() {
        let t = simplified(&n.text);
        return if t.is_empty() {
            String::new()
        } else {
            text_command(&t)
        };
    }
    row_of(&n.kids)
}

/// `{\displaystyle …}` / `{\textstyle …}` around a whole formula (Wikipedia writes every formula
/// that way) taken off.
fn without_style_group(tex: &str) -> String {
    // `^\{\\(?:display|text|scriptscript|script)style(?![A-Za-z])`
    let prefix_len = ["display", "text", "scriptscript", "script"]
        .iter()
        .find_map(|keyword| {
            let head = format!("{{\\{keyword}style");
            tex.strip_prefix(head.as_str())
                .filter(|rest| !rest.chars().next().is_some_and(|c| c.is_ascii_alphabetic()))
                .map(|_| head.len())
        });
    let Some(prefix_len) = prefix_len.filter(|_| tex.ends_with('}')) else {
        return tex.to_owned();
    };
    let mut depth = 0i32;
    let mut iter = tex.char_indices();
    while let Some((i, c)) = iter.next() {
        if c == '\\' {
            iter.next();
        } else if c == '{' {
            depth += 1;
        } else if c == '}' {
            depth -= 1;
            if depth == 0 {
                if i != tex.len() - 1 {
                    return tex.to_owned();
                }
                break;
            }
        }
    }
    let close = tex.len() - 1;
    tex.get(prefix_len..close).unwrap_or("").trim().to_owned()
}

/// A formula's TeX as written on one line: whitespace runs (line breaks too) are one space, the
/// style group around it is gone.
fn clean_tex(tex: &str) -> String {
    without_style_group(&simplified(tex))
}

// --- the tree of a MathML element ----------------------------------------------------------------

struct TreeBuilder<'a> {
    html: &'a str,
    tags: &'a [Tag],
    budget: i32,
}

impl<'a> TreeBuilder<'a> {
    fn new(html: &'a str, tags: &'a [Tag]) -> Self {
        TreeBuilder {
            html,
            tags,
            budget: MAX_MATH_NODES,
        }
    }

    /// The element of the matched start tag `j`, its content read as far as the limits allow.
    fn build(&mut self, j: usize) -> Node {
        self.budget = MAX_MATH_NODES;
        self.element(j, 0)
    }

    /// The text between the tags `from` and `to`, markup left out.
    fn text_between(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        for k in from..to {
            let (Some(a), Some(b)) = (self.tags.get(k), self.tags.get(k + 1)) else {
                break;
            };
            out.push_str(self.html.get(a.end..b.start).unwrap_or(""));
        }
        out
    }

    fn leaf(&self, t: &Tag) -> Node {
        Node {
            name: local_name(&t.name).to_owned(),
            attrs: self
                .html
                .get(t.attr_from..t.attr_to)
                .unwrap_or("")
                .to_owned(),
            ..Node::default()
        }
    }

    fn element(&mut self, j: usize, depth: usize) -> Node {
        let tags = self.tags;
        let t = &tags[j];
        let mut n = self.leaf(t);
        let Some(stop) = t.matched else {
            return n;
        };
        let too_deep = depth >= MAX_MATH_DEPTH;
        if !too_deep {
            self.budget -= 1;
        }
        if too_deep || self.budget < 0 {
            n.text = math_text(&self.text_between(j, stop));
            return n;
        }
        let mut raw = String::new();
        let mut pos = t.end;
        let mut k = j + 1;
        while k < stop {
            let c = &tags[k];
            raw.push_str(self.html.get(pos..c.start).unwrap_or(""));
            pos = c.end;
            if c.closing {
                k += 1;
            } else if c.leaf || c.matched.is_none_or(|m| m > stop) {
                n.kids.push(self.leaf(c));
                k += 1;
            } else {
                let matched = c.matched.expect("a matched start tag");
                n.kids.push(self.element(k, depth + 1));
                pos = tags[matched].end;
                k = matched + 1;
            }
        }
        raw.push_str(self.html.get(pos..tags[stop].start).unwrap_or(""));
        n.text = math_text(&raw);
        n
    }
}

// --- finding the formulas ------------------------------------------------------------------------

struct Rep {
    from: usize,
    to: usize,
    text: String,
}

struct Found {
    tex: String,
    display: bool,
}

struct Extractor<'a> {
    html: &'a str,
    tags: Vec<Tag>,
    reps: Vec<Rep>,
    formulas: Vec<MathFormula>,
}

static WHITESPACE_RUNS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[ \t\n\x0B\x0C\r]+").expect("valid pattern"));
static BLOCK_DISPLAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"display[ \t\n\x0B\x0C\r]*=[ \t\n\x0B\x0C\r]*["']block["']"#)
        .expect("valid pattern")
});

impl<'a> Extractor<'a> {
    fn new(html: &'a str) -> Self {
        Extractor {
            html,
            tags: tokenize(html),
            reps: Vec::new(),
            formulas: Vec::new(),
        }
    }

    fn run(mut self) -> MathExtracted {
        let mut i = 0;
        while i < self.tags.len() {
            let (closing, leaf, matched, name) = {
                let t = &self.tags[i];
                (t.closing, t.leaf, t.matched, t.name.clone())
            };
            let Some(end) = matched.filter(|_| !closing && !leaf) else {
                i += 1;
                continue;
            };
            if name == "script" {
                self.handle_source(i, false);
                i = end;
            } else if name == "brulion-math-source" {
                if self.handle_source(i, true) {
                    i = end;
                }
            } else if matches!(
                name.as_str(),
                "pre" | "code" | "textarea" | "style" | "title"
            ) {
                i = end;
            } else if local_name(&name) == "math" {
                let tex = self.math_element_tex(i);
                if !tex.is_empty() && self.add(i, end, &tex, self.display_of(i)) {
                    i = end;
                }
            } else if name == "mjx-container" {
                if self.handle_mathjax3(i) {
                    i = end;
                }
            } else if (name == "span" || name == "div")
                && self.may_be_formula(i)
                && self.handle_container(i)
            {
                i = end;
            }
            i += 1;
        }
        if self.reps.is_empty() {
            return MathExtracted {
                html: self.html.to_owned(),
                formulas: Vec::new(),
            };
        }
        let mut html = String::with_capacity(self.html.len());
        let mut last = 0;
        for r in &self.reps {
            html.push_str(self.html.get(last..r.from).unwrap_or(""));
            html.push_str(&r.text);
            last = r.to;
        }
        html.push_str(self.html.get(last..).unwrap_or(""));
        MathExtracted {
            html,
            formulas: self.formulas,
        }
    }

    fn attrs_of(&self, t: &Tag) -> &str {
        self.html.get(t.attr_from..t.attr_to).unwrap_or("")
    }

    fn attr_of(&self, t: &Tag, name: &str) -> Option<String> {
        html_attribute(self.attrs_of(t), name)
    }

    fn classes_of(&self, t: &Tag) -> Vec<String> {
        let class = self.attr_of(t, "class").unwrap_or_default();
        WHITESPACE_RUNS
            .split(&class)
            .filter(|c| !c.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn may_be_formula(&self, i: usize) -> bool {
        let attrs = to_lower(self.attrs_of(&self.tags[i]));
        attrs.contains("math") || attrs.contains("katex") || attrs.contains("mjx")
    }

    fn content_of(&self, i: usize) -> String {
        let t = &self.tags[i];
        let end = t.matched.map_or(t.end, |m| self.tags[m].start);
        self.html.get(t.end..end).unwrap_or("").to_owned()
    }

    /// Replaces the element between the start tag `from` and the end tag `to` by the formula.
    fn add(&mut self, from: usize, to: usize, raw_tex: &str, display: bool) -> bool {
        let tex = clean_tex(raw_tex);
        if tex.is_empty() || self.formulas.len() >= MAX_FORMULAS {
            return false;
        }
        let slot = format!("{MATH_SLOT_OPEN}{}{MATH_SLOT_CLOSE}", self.formulas.len());
        self.formulas.push(MathFormula { tex, display });
        self.reps.push(Rep {
            from: self.tags[from].start,
            to: self.tags[to].end,
            text: if display {
                format!("<p>{slot}</p>")
            } else {
                slot
            },
        });
        true
    }

    fn drop_range(&mut self, from: usize, to: usize) {
        self.reps.push(Rep {
            from: self.tags[from].start,
            to: self.tags[to].end,
            text: String::new(),
        });
    }

    fn display_of(&self, math_tag: usize) -> bool {
        self.attr_of(&self.tags[math_tag], "display")
            .unwrap_or_default()
            .eq_ignore_ascii_case("block")
    }

    /// The TeX of the `<math>` element at tag `j`: the annotation of the TeX source, else the
    /// MathML converted, else the `alttext`.
    fn math_element_tex(&self, j: usize) -> String {
        let Some(end) = self.tags[j].matched else {
            return String::new();
        };
        for k in j + 1..end {
            let c = &self.tags[k];
            if c.closing || c.matched.is_none() || local_name(&c.name) != "annotation" {
                continue;
            }
            let encoding = to_lower(&self.attr_of(c, "encoding").unwrap_or_default());
            if encoding.contains("tex") {
                let tex = clean_tex(&math_text(&self.content_of(k)));
                if !tex.is_empty() {
                    return tex;
                }
            }
        }
        let tree = TreeBuilder::new(self.html, &self.tags).build(j);
        let mut tex = clean_tex(&tex_of(&tree));
        if tex.is_empty() {
            tex = clean_tex(&math_text(
                &self.attr_of(&self.tags[j], "alttext").unwrap_or_default(),
            ));
            if tex.is_empty() {
                let between = TreeBuilder::new(self.html, &self.tags).text_between(j, end);
                tex = text_command_of(&between);
            }
        }
        tex
    }

    /// The first formula inside the element between the start tag `from` and the end tag `to`.
    fn first_formula_in(&self, from: usize, to: usize) -> Option<Found> {
        let mut k = from + 1;
        while k < to {
            let c = &self.tags[k];
            if c.closing || c.leaf || c.matched.is_none() || local_name(&c.name) != "math" {
                k += 1;
                continue;
            }
            let tex = self.math_element_tex(k);
            if !tex.is_empty() {
                return Some(Found {
                    tex,
                    display: self.display_of(k),
                });
            }
            k = c.matched.unwrap_or(k) + 1;
        }
        None
    }

    /// MathJax 2 and 3 keep the TeX of a formula in a `<script type="math/tex">` (mode=display for
    /// a block) or `type="math/mml"` of MathML next to the rendering; the extension's
    /// `<brulion-math-source type="…">` is the same where a page reader removed the scripts.
    fn handle_source(&mut self, i: usize, escaped: bool) -> bool {
        let t = self.tags[i].clone();
        let Some(matched) = t.matched else {
            return false;
        };
        let kind = to_lower(&self.attr_of(&t, "type").unwrap_or_default());
        if !kind.starts_with("math/") {
            return false;
        }
        let content = if escaped {
            decode_html_entities(&self.content_of(i))
        } else {
            self.content_of(i)
        };
        if kind.starts_with("math/tex") || kind.starts_with("math/latex") {
            return self.add(i, matched, &content, kind.contains("mode=display"));
        }
        if kind.starts_with("math/mml") {
            let display = BLOCK_DISPLAY.is_match(&content);
            return self.add(i, matched, &mathml_to_tex(&content), display);
        }
        false
    }

    fn handle_mathjax3(&mut self, i: usize) -> bool {
        let t = self.tags[i].clone();
        let Some(matched) = t.matched else {
            return false;
        };
        let mut found = self.first_formula_in(i, matched);
        if found.is_none() {
            for name in ["data-tex", "data-latex", "data-formula"] {
                if let Some(value) = self.attr_of(&t, name).filter(|v| !v.trim().is_empty()) {
                    found = Some(Found {
                        tex: value,
                        display: false,
                    });
                    break;
                }
            }
        }
        let Some(found) = found else {
            return false;
        };
        let display = self
            .attr_of(&t, "display")
            .unwrap_or_default()
            .eq_ignore_ascii_case("true");
        self.add(i, matched, &found.tex, display || found.display)
    }

    /// After the element at start tag `i`: only blanks and elements of MathJax 2 up to a math
    /// script?
    fn followed_by_math_script(&self, i: usize) -> bool {
        let Some(matched) = self.tags[i].matched else {
            return false;
        };
        let mut j = matched + 1;
        let mut pos = self.tags[matched].end;
        for _ in 0..8 {
            let Some(c) = self.tags.get(j) else {
                return false;
            };
            if !self.html.get(pos..c.start).unwrap_or("x").trim().is_empty() || c.closing {
                return false;
            }
            if c.name == "script" || c.name == "brulion-math-source" {
                return to_lower(&self.attr_of(c, "type").unwrap_or_default()).starts_with("math/");
            }
            let Some(cm) = c.matched else {
                return false;
            };
            if (c.name != "span" && c.name != "div") || !is_mathjax2(&self.classes_of(c)) {
                return false;
            }
            pos = self.tags[cm].end;
            j = cm + 1;
        }
        false
    }

    /// KaTeX (`.katex-display`, `.katex`), Wikipedia (`.mwe-math-element`), MathJax 2's rendering
    /// (`.MathJax`, `.MathJax_Preview`…) and Pandoc's and Sphinx's `.math`.
    fn handle_container(&mut self, i: usize) -> bool {
        let t = self.tags[i].clone();
        let Some(end) = t.matched else {
            return false;
        };
        let classes = self.classes_of(&t);
        let has = |name: &str| classes.iter().any(|c| c == name);
        if has("katex-display") || has("katex") || has("katex-mathml") {
            let found = self.first_formula_in(i, end);
            return match found {
                Some(found) => {
                    let display = has("katex-display") || found.display;
                    self.add(i, end, &found.tex, display)
                }
                None => false,
            };
        }
        if has("mwe-math-element") {
            let mut found = self.first_formula_in(i, end);
            let mut display =
                has("mwe-math-element-block") || found.as_ref().is_some_and(|f| f.display);
            if found.is_none() {
                let mut k = i + 1;
                while k < end && found.is_none() {
                    let c = &self.tags[k];
                    k += 1;
                    if c.closing || c.name != "img" {
                        continue;
                    }
                    let cls = self.attr_of(c, "class").unwrap_or_default();
                    let alt = self.attr_of(c, "alt").unwrap_or_default();
                    if cls.contains("mwe-math-fallback") && !alt.trim().is_empty() {
                        found = Some(Found {
                            tex: alt,
                            display: false,
                        });
                        display = display || cls.contains("display") || cls.contains("block");
                    }
                }
            }
            return match found {
                Some(found) => self.add(i, end, &found.tex, display),
                None => false,
            };
        }
        if is_mathjax2(&classes) {
            if self.followed_by_math_script(i) {
                self.drop_range(i, end);
                return true;
            }
            let found = self.first_formula_in(i, end);
            return match found {
                Some(found) => {
                    let display =
                        has("MathJax_Display") || has("MathJax_SVG_Display") || found.display;
                    self.add(i, end, &found.tex, display)
                }
                None => false,
            };
        }
        if has("math") {
            return self.handle_delimited(i);
        }
        false
    }

    /// `<span class="math inline">\(x\)</span>` and `<div class="math display">\[x\]</div>`
    /// (Pandoc, Sphinx): a formula only when its whole text is in the delimiters.
    fn handle_delimited(&mut self, i: usize) -> bool {
        let Some(end) = self.tags[i].matched else {
            return false;
        };
        let between = TreeBuilder::new(self.html, &self.tags).text_between(i, end);
        let text = decode_html_entities(&between).trim().to_owned();
        let wrapped = |open: &str, close: &str| {
            text.len() > open.len() + close.len() && text.starts_with(open) && text.ends_with(close)
        };
        if wrapped("\\(", "\\)") {
            let inner = text[2..text.len() - 2].to_owned();
            return self.add(i, end, &inner, false);
        }
        if wrapped("\\[", "\\]") || wrapped("$$", "$$") {
            let inner = text[2..text.len() - 2].to_owned();
            return self.add(i, end, &inner, true);
        }
        if wrapped("$", "$") && !text[1..text.len() - 1].contains('$') {
            let inner = text[1..text.len() - 1].to_owned();
            return self.add(i, end, &inner, false);
        }
        false
    }
}

fn is_mathjax2(classes: &[String]) -> bool {
    classes
        .iter()
        .any(|c| c == "MathJax" || c.starts_with("MathJax_") || c == "MJX_Assistive_MathML")
}

fn text_command_of(text: &str) -> String {
    let t = simplified(&math_text(text));
    if t.is_empty() {
        String::new()
    } else {
        text_command(&t)
    }
}

/// The formulas of `html`, replaced by slots (a display formula in a `<div>` of its own); see the
/// module's text for what is recognised.
pub fn extract_math(html: &str) -> MathExtracted {
    // Quick exit for the pages without a trace of math (the most of them).
    if find_ci(html, "math", 0).is_none()
        && find_ci(html, "katex", 0).is_none()
        && find_ci(html, "mjx", 0).is_none()
    {
        return MathExtracted {
            html: html.to_owned(),
            formulas: Vec::new(),
        };
    }
    Extractor::new(html).run()
}

/// The TeX of a MathML element (`<math>…</math>` as written in HTML; entities decoded), "" when it
/// holds nothing. Used by [`extract_math`]; public for tests.
pub fn mathml_to_tex(mathml: &str) -> String {
    let tags = tokenize(mathml);
    for i in 0..tags.len() {
        let Some(matched) = tags[i].matched else {
            continue;
        };
        if tags[i].closing || local_name(&tags[i].name) != "math" {
            continue;
        }
        let tree = TreeBuilder::new(mathml, &tags).build(i);
        let mut tex = clean_tex(&tex_of(&tree));
        if tex.is_empty() {
            let between = TreeBuilder::new(mathml, &tags).text_between(i, matched);
            tex = text_command_of(&between);
        }
        return tex;
    }
    String::new()
}
