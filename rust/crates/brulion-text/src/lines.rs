//! Lines with their terminators, split and joined without losing a byte.

/// A line terminator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Eol {
    /// None: only the last line of a text.
    #[default]
    None,
    Lf,
    CrLf,
    Cr,
}

impl Eol {
    /// "", "\n", "\r\n" or "\r".
    pub fn as_str(self) -> &'static str {
        match self {
            Eol::None => "",
            Eol::Lf => "\n",
            Eol::CrLf => "\r\n",
            Eol::Cr => "\r",
        }
    }

    pub fn is_none(self) -> bool {
        self == Eol::None
    }
}

/// One line of a document and the terminator that followed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line<'a> {
    /// Without the terminator.
    pub text: &'a str,
    /// [`Eol::None`] only for the last line.
    pub eol: Eol,
    /// Byte offset of the line's first character in the document.
    pub start: usize,
}

/// Splits `content` into lines remembering each terminator exactly. Line endings are "\n",
/// "\r\n" and a lone "\r" (as in CommonMark). Always at least one line; a trailing terminator
/// yields a final empty line. `join_lines(&split_lines(s)) == s` for every `s`.
pub fn split_lines(content: &str) -> Vec<Line<'_>> {
    let bytes = content.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let eol = match bytes[i] {
            b'\n' => Eol::Lf,
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => Eol::CrLf,
            b'\r' => Eol::Cr,
            _ => {
                i += 1;
                continue;
            }
        };
        lines.push(Line {
            text: &content[start..i],
            eol,
            start,
        });
        i += eol.as_str().len();
        start = i;
    }
    lines.push(Line {
        text: &content[start..],
        eol: Eol::None,
        start,
    });
    lines
}

/// The inverse of [`split_lines`]: every line's text and terminator.
pub fn join_lines(lines: &[Line<'_>]) -> String {
    let size = lines
        .iter()
        .map(|l| l.text.len() + l.eol.as_str().len())
        .sum();
    let mut out = String::with_capacity(size);
    for l in lines {
        out.push_str(l.text);
        out.push_str(l.eol.as_str());
    }
    out
}

/// The first line terminator used in `content`, or "\n" ([`Eol::Lf`]) when it has none.
pub fn detect_eol(content: &str) -> Eol {
    let bytes = content.as_bytes();
    match bytes.iter().position(|&c| c == b'\n' || c == b'\r') {
        Some(i) if bytes[i] == b'\r' => {
            if bytes.get(i + 1) == Some(&b'\n') {
                Eol::CrLf
            } else {
                Eol::Cr
            }
        }
        _ => Eol::Lf,
    }
}

/// The terminator for a line inserted next to line `index`: that line's own terminator, else the
/// first terminator used in the document, else "\n".
pub fn preferred_eol(lines: &[Line<'_>], index: usize) -> Eol {
    if let Some(line) = lines.get(index)
        && !line.eol.is_none()
    {
        return line.eol;
    }
    lines
        .iter()
        .map(|l| l.eol)
        .find(|e| !e.is_none())
        .unwrap_or(Eol::Lf)
}
