//! The Dataview Query Language read into a [`Query`] (parse.cpp): a lexer and a recursive-descent
//! parser. Positions are byte offsets (R5); the C++ counts UTF-16 units, which changes nothing
//! observable (texts are sliced at the same characters).

use std::rc::Rc;

use brulion_util::{paths, unicode};

use crate::ast::*;
use crate::eval::is_date_word;
use crate::functions::{find_builtin, is_unsupported_function};
use crate::msg::Msg;
use crate::value::{Value, canonical_key, parse_date, parse_duration};
use crate::{MAX_EXPRESSION_DEPTH, MAX_EXPRESSION_NESTING, MAX_ROWS};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tk {
    #[default]
    End,
    Ident,
    Number,
    String,
    Link,
    Tag,
    Op,
    Literal,
}

#[derive(Debug, Clone, Default)]
struct Token {
    kind: Tk,
    text: String,
    number: f64,
    value: Value,
    embed: bool,
    line: i32,
    from: usize,
    to: usize,
}

pub(crate) struct ParseError {
    pub msg: Msg,
    pub line: i32,
}

type PResult<T> = Result<T, ParseError>;

fn err<T>(msg: Msg, line: i32) -> PResult<T> {
    Err(ParseError { msg, line })
}

/// `QChar::isDigit` of a character: a character outside the BMP is two surrogates in Qt, no digit.
pub(crate) fn q_digit(c: char) -> bool {
    (c as u32) <= 0xFFFF && unicode::is_digit(c)
}

fn is_ident_start(c: char) -> bool {
    (c as u32) > 0xFFFF || unicode::is_letter(c) || c == '_' || unicode::is_symbol_other(c)
}

fn is_ident_char(c: char) -> bool {
    is_ident_start(c) || q_digit(c) || c == '-' || unicode::is_mark(c)
}

fn is_tag_char(c: char) -> bool {
    !unicode::is_space(c) && !matches!(c, '(' | ')' | ',' | '"' | '[' | ']' | '!')
}

fn char_at(s: &str, at: usize) -> Option<char> {
    s.get(at..).and_then(|r| r.chars().next())
}

struct Lexer<'s> {
    s: &'s str,
    at: usize,
    line: i32,
}

impl<'s> Lexer<'s> {
    fn new(s: &'s str) -> Self {
        Lexer { s, at: 0, line: 1 }
    }

    fn ahead(&self, text: &str) -> bool {
        self.s[self.at..].starts_with(text)
    }

    fn run(mut self) -> PResult<Vec<Token>> {
        let mut out = Vec::new();
        loop {
            self.skip_blank();
            let mut t = Token {
                line: self.line,
                from: self.at,
                ..Token::default()
            };
            let Some(c) = char_at(self.s, self.at) else {
                t.to = self.at;
                out.push(t);
                return Ok(out);
            };
            if q_digit(c) {
                self.lex_number(&mut t);
            } else if c == '"' {
                self.lex_string(&mut t)?;
            } else if c == '#' && char_at(self.s, self.at + 1).is_some_and(is_tag_char) {
                self.at += 1;
                let start = self.at;
                while let Some(c) = char_at(self.s, self.at) {
                    if !is_tag_char(c) {
                        break;
                    }
                    self.at += c.len_utf8();
                }
                t.kind = Tk::Tag;
                t.text = self.s[start..self.at].to_owned();
            } else if self.ahead("[[") || self.ahead("![[") {
                self.lex_link(&mut t)?;
            } else if is_ident_start(c) {
                let start = self.at;
                while let Some(c) = char_at(self.s, self.at) {
                    if !is_ident_char(c) {
                        break;
                    }
                    self.at += c.len_utf8();
                }
                // A trailing '-' belongs to the next token.
                while self.at > start + 1 && self.s.as_bytes()[self.at - 1] == b'-' {
                    self.at -= 1;
                }
                t.kind = Tk::Ident;
                t.text = self.s[start..self.at].to_owned();
            } else {
                self.lex_operator(&mut t)?;
            }
            t.to = self.at;
            let ident = t.kind == Tk::Ident;
            let name = t.text.clone();
            out.push(t);
            if ident {
                self.lex_raw_argument(&name, &mut out)?;
            }
        }
    }

    fn skip_blank(&mut self) {
        while let Some(c) = char_at(self.s, self.at) {
            if c == '\n' {
                self.line += 1;
                self.at += 1;
            } else if unicode::is_space(c) {
                self.at += c.len_utf8();
            } else if c == '/' && self.s.as_bytes().get(self.at + 1) == Some(&b'/') {
                while self.at < self.s.len() && self.s.as_bytes()[self.at] != b'\n' {
                    self.at += 1;
                }
            } else {
                return;
            }
        }
    }

    fn digits(&mut self) {
        while let Some(c) = char_at(self.s, self.at) {
            if !q_digit(c) {
                break;
            }
            self.at += c.len_utf8();
        }
    }

    fn lex_number(&mut self, t: &mut Token) {
        let start = self.at;
        self.digits();
        if self.s.as_bytes().get(self.at) == Some(&b'.')
            && char_at(self.s, self.at + 1).is_some_and(q_digit)
        {
            self.at += 1;
            self.digits();
        }
        t.kind = Tk::Number;
        t.text = self.s[start..self.at].to_owned();
        t.number = brulion_qt::to_double(&t.text).unwrap_or(0.0);
    }

    fn lex_string(&mut self, t: &mut Token) -> PResult<()> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = char_at(self.s, self.at) else {
                return err(Msg::UnclosedString, t.line);
            };
            if c == '\n' {
                return err(Msg::UnclosedString, t.line);
            }
            self.at += c.len_utf8();
            if c == '"' {
                break;
            }
            if c == '\\'
                && let Some(e) = char_at(self.s, self.at)
            {
                self.at += e.len_utf8();
                out.push(match e {
                    'n' => '\n',
                    't' => '\t',
                    e => e,
                });
                continue;
            }
            out.push(c);
        }
        t.kind = Tk::String;
        t.text = out;
        Ok(())
    }

    fn lex_link(&mut self, t: &mut Token) -> PResult<()> {
        if self.s.as_bytes()[self.at] == b'!' {
            t.embed = true;
            self.at += 1;
        }
        self.at += 2;
        let Some(end) = self.s[self.at..].find("]]").map(|e| e + self.at) else {
            return err(Msg::UnclosedLink, t.line);
        };
        if self.s[self.at..end].contains('\n') {
            return err(Msg::UnclosedLink, t.line);
        }
        t.kind = Tk::Link;
        t.text = self.s[self.at..end].to_owned();
        self.at = end + 2;
        Ok(())
    }

    fn lex_operator(&mut self, t: &mut Token) -> PResult<()> {
        const TWO: [&str; 7] = ["!=", "<=", ">=", "=>", "==", "&&", "||"];
        let c = char_at(self.s, self.at).unwrap_or(' ');
        let length = if TWO.iter().any(|op| self.ahead(op)) {
            2
        } else if "()[]{},.+-*/%=<>!&|".contains(c) {
            1
        } else {
            return err(Msg::Unexpected(c.to_string()), t.line);
        };
        t.kind = Tk::Op;
        t.text = self.s[self.at..self.at + length].to_owned();
        self.at += length;
        Ok(())
    }

    /// date(today), date(2026-10-15), dur(3 days): the argument is a literal, not an expression.
    fn lex_raw_argument(&mut self, name: &str, out: &mut Vec<Token>) -> PResult<()> {
        let is_date = brulion_qt::eq_ignoring_case(name, "date");
        if !is_date && !brulion_qt::eq_ignoring_case(name, "dur") {
            return Ok(());
        }
        let b = self.s.as_bytes();
        let mut paren = self.at;
        while let Some(c) = char_at(self.s, paren) {
            if !unicode::is_space(c) || c == '\n' {
                break;
            }
            paren += c.len_utf8();
        }
        if b.get(paren) != Some(&b'(') {
            return Ok(());
        }
        let mut close = paren + 1;
        while close < b.len() && !b")(\n\",".contains(&b[close]) {
            close += 1;
        }
        if b.get(close) != Some(&b')') {
            return Ok(());
        }
        let raw = self.s[paren + 1..close].trim();
        if raw.is_empty() {
            return Ok(());
        }
        let mut lit = Token {
            kind: Tk::Literal,
            line: self.line,
            from: paren + 1,
            to: close,
            ..Token::default()
        };
        let first_digit = raw.chars().next().is_some_and(q_digit);
        if is_date {
            let word = unicode::to_lower(raw);
            if is_date_word(&word) {
                lit.text = word;
            } else if first_digit {
                match parse_date(raw) {
                    Some(d) => lit.value = Value::Date(d),
                    None => return err(Msg::BadDate(raw.to_owned()), self.line),
                }
            } else {
                return Ok(());
            }
        } else {
            if !first_digit {
                return Ok(());
            }
            match parse_duration(raw) {
                Some(d) => lit.value = Value::Duration(d),
                None => return err(Msg::BadDuration(raw.to_owned()), self.line),
            }
        }
        let op = |text: &str, from: usize| Token {
            kind: Tk::Op,
            text: text.to_owned(),
            line: self.line,
            from,
            to: from + 1,
            ..Token::default()
        };
        out.push(op("(", paren));
        out.push(lit);
        out.push(op(")", close));
        self.at = close + 1;
        Ok(())
    }
}

fn is_keyword(t: &Token, word: &str) -> bool {
    t.kind == Tk::Ident && brulion_qt::eq_ignoring_case(&t.text, word)
}

fn is_command_start(t: &Token) -> bool {
    ["from", "where", "sort", "group", "flatten", "limit"]
        .iter()
        .any(|w| is_keyword(t, w))
}

struct Parser<'s> {
    s: &'s str,
    t: Vec<Token>,
    pos: usize,
    last_end: usize,
    nesting: i32,
}

/// Which level of the precedence ladder a binary loop reads its operands with.
#[derive(Clone, Copy)]
enum Level {
    And,
    Compare,
    Add,
    Mul,
    Unary,
}

impl<'s> Parser<'s> {
    fn new(s: &'s str, t: Vec<Token>) -> Self {
        Parser {
            s,
            t,
            pos: 0,
            last_end: 0,
            nesting: 0,
        }
    }

    fn peek(&self, ahead: usize) -> &Token {
        &self.t[(self.pos + ahead).min(self.t.len() - 1)]
    }
    fn next(&mut self) -> Token {
        let cur = self.t[self.pos].clone();
        self.last_end = cur.to;
        if self.pos < self.t.len() - 1 {
            self.pos += 1;
        }
        cur
    }
    fn is_op(&self, op: &str, ahead: usize) -> bool {
        let k = self.peek(ahead);
        k.kind == Tk::Op && k.text == op
    }
    fn at_command_or_end(&self) -> bool {
        if self.peek(0).kind == Tk::End {
            return true;
        }
        is_command_start(self.peek(0))
            && !(self.is_op("(", 1) && self.peek(1).from == self.peek(0).to)
    }
    fn describe(&self, k: &Token) -> String {
        if k.kind == Tk::End {
            return String::new();
        }
        brulion_qt::simplified(&self.s[k.from..k.to])
    }
    fn expect_op(&mut self, op: &str) -> PResult<()> {
        if !self.is_op(op, 0) {
            let found = self.describe(self.peek(0));
            return err(
                Msg::ExpectedClosing(op.to_owned(), found),
                self.peek(0).line,
            );
        }
        self.next();
        Ok(())
    }
    fn alias(&mut self, fallback: &str) -> PResult<String> {
        if !is_keyword(self.peek(0), "as") {
            return Ok(fallback.to_owned());
        }
        self.next();
        let k = self.peek(0).clone();
        if k.kind != Tk::Ident && k.kind != Tk::String {
            return err(Msg::ExpectedName("AS".to_owned()), k.line);
        }
        self.next();
        Ok(k.text)
    }

    fn run(&mut self) -> PResult<Query> {
        let mut q = Query {
            source: self.s.to_owned(),
            ..Query::default()
        };
        let head = self.peek(0).clone();
        if head.kind == Tk::End {
            return err(Msg::EmptyQuery, 0);
        }
        q.kind = if is_keyword(&head, "list") {
            QueryType::List
        } else if is_keyword(&head, "table") {
            QueryType::Table
        } else if is_keyword(&head, "task") {
            QueryType::Task
        } else if is_keyword(&head, "calendar") {
            QueryType::Calendar
        } else {
            return err(Msg::ExpectedQueryType(self.describe(&head)), head.line);
        };
        self.next();
        let without_id = is_keyword(self.peek(0), "without") && is_keyword(self.peek(1), "id");
        if q.kind == QueryType::Calendar && without_id {
            return err(Msg::CalendarWithoutId, self.peek(0).line);
        }
        if q.kind != QueryType::Task && without_id {
            self.next();
            self.next();
            q.without_id = true;
        }
        if q.kind == QueryType::Calendar {
            if self.at_command_or_end() {
                return err(Msg::CalendarNeedsDate, head.line);
            }
            let e = self.expression()?;
            let text = e.text.clone();
            q.columns.push((e, text));
        } else if q.kind == QueryType::List && !self.at_command_or_end() {
            let e = self.expression()?;
            let text = e.text.clone();
            q.columns.push((e, text));
        } else if q.kind == QueryType::Table && !self.at_command_or_end() {
            loop {
                let e = self.expression()?;
                let name = self.alias(&e.text)?;
                q.columns.push((e, name));
                if !self.is_op(",", 0) {
                    break;
                }
                self.next();
            }
        }
        if is_keyword(self.peek(0), "from") {
            self.next();
            q.from = Some(self.source_or()?);
        }
        while self.peek(0).kind != Tk::End {
            let c = self.peek(0).clone();
            let mut cmd = Command {
                kind: CommandKind::Where,
                expr: None,
                name: String::new(),
                sort: Vec::new(),
                limit: 0,
                line: c.line,
            };
            if is_keyword(&c, "where") {
                self.next();
                cmd.expr = Some(self.expression()?);
            } else if is_keyword(&c, "sort") {
                self.next();
                cmd.kind = CommandKind::Sort;
                loop {
                    let expr = self.expression()?;
                    let mut descending = false;
                    if is_keyword(self.peek(0), "asc") || is_keyword(self.peek(0), "ascending") {
                        self.next();
                    } else if is_keyword(self.peek(0), "desc")
                        || is_keyword(self.peek(0), "descending")
                    {
                        self.next();
                        descending = true;
                    }
                    cmd.sort.push(SortKey { expr, descending });
                    if !self.is_op(",", 0) {
                        break;
                    }
                    self.next();
                }
            } else if is_keyword(&c, "group") && is_keyword(self.peek(1), "by") {
                self.next();
                self.next();
                cmd.kind = CommandKind::GroupBy;
                let e = self.expression()?;
                cmd.name = self.alias(&e.text)?;
                cmd.expr = Some(e);
            } else if is_keyword(&c, "flatten") {
                self.next();
                cmd.kind = CommandKind::Flatten;
                let e = self.expression()?;
                cmd.name = self.alias(&e.text)?;
                cmd.expr = Some(e);
            } else if is_keyword(&c, "limit") {
                self.next();
                cmd.kind = CommandKind::Limit;
                let n = self.peek(0).clone();
                let whole = n.kind == Tk::Number && !n.text.contains('.');
                if !whole || n.number < 1.0 || n.number > f64::from(MAX_ROWS) {
                    return err(Msg::BadLimit(self.describe(&n), MAX_ROWS), n.line);
                }
                cmd.limit = n.number as i32;
                self.next();
            } else if is_keyword(&c, "from") {
                return err(Msg::FromNotFirst, c.line);
            } else {
                return err(Msg::UnknownCommand(self.describe(&c)), c.line);
            }
            q.commands.push(cmd);
        }
        Ok(q)
    }

    fn single(&mut self) -> PResult<ExprPtr> {
        if self.peek(0).kind == Tk::End {
            return err(Msg::ExpectedExpression(String::new()), 0);
        }
        let e = self.expression()?;
        if self.peek(0).kind != Tk::End {
            return err(
                Msg::Unexpected(self.describe(self.peek(0))),
                self.peek(0).line,
            );
        }
        Ok(e)
    }

    // ---- sources --------------------------------------------------------------------------------

    fn combined(
        kind: SourceKind,
        line: i32,
        a: Rc<Source>,
        b: Option<Rc<Source>>,
    ) -> PResult<Rc<Source>> {
        let depth = 1 + a.depth.max(b.as_ref().map_or(0, |b| b.depth));
        if depth > MAX_EXPRESSION_DEPTH {
            return err(Msg::TooLong(MAX_EXPRESSION_DEPTH), line);
        }
        Ok(Rc::new(Source {
            kind,
            value: String::new(),
            a: Some(a),
            b,
            depth,
        }))
    }

    fn source_or(&mut self) -> PResult<Rc<Source>> {
        let mut a = self.source_and()?;
        while is_keyword(self.peek(0), "or") || self.is_op("|", 0) || self.is_op("||", 0) {
            let line = self.next().line;
            let b = self.source_and()?;
            a = Self::combined(SourceKind::Or, line, a, Some(b))?;
        }
        Ok(a)
    }

    fn source_and(&mut self) -> PResult<Rc<Source>> {
        let mut a = self.source_not()?;
        while is_keyword(self.peek(0), "and") || self.is_op("&", 0) || self.is_op("&&", 0) {
            let line = self.next().line;
            let b = self.source_not()?;
            a = Self::combined(SourceKind::And, line, a, Some(b))?;
        }
        Ok(a)
    }

    fn enter(&mut self) -> PResult<()> {
        self.nesting += 1;
        if self.nesting > MAX_EXPRESSION_NESTING {
            return err(Msg::TooDeep, self.peek(0).line);
        }
        Ok(())
    }

    fn source_not(&mut self) -> PResult<Rc<Source>> {
        self.enter()?;
        let r = if !self.is_op("-", 0) && !self.is_op("!", 0) {
            self.source_atom()
        } else {
            let line = self.next().line;
            let inner = self.source_not()?;
            Self::combined(SourceKind::Not, line, inner, None)
        };
        self.nesting -= 1;
        r
    }

    fn leaf(kind: SourceKind, value: String) -> Rc<Source> {
        Rc::new(Source {
            kind,
            value,
            a: None,
            b: None,
            depth: 1,
        })
    }

    fn source_atom(&mut self) -> PResult<Rc<Source>> {
        let k = self.peek(0).clone();
        if k.kind == Tk::Tag {
            self.next();
            return Ok(Self::leaf(
                SourceKind::Tag,
                unicode::to_lower(&unicode::nfc(&k.text)),
            ));
        }
        if k.kind == Tk::String {
            self.next();
            let path = k.text.trim().trim_start_matches('/').trim_end_matches('/');
            let value = if path.is_empty() {
                String::new()
            } else {
                paths::normalize(path)
            };
            return Ok(Self::leaf(SourceKind::Folder, value));
        }
        if k.kind == Tk::Link {
            self.next();
            let target = link_target(&k.text);
            let kind = if target.is_empty() {
                SourceKind::Current
            } else {
                SourceKind::Link
            };
            return Ok(Self::leaf(kind, target));
        }
        if is_keyword(&k, "outgoing") && self.is_op("(", 1) {
            self.next();
            self.next();
            let l = self.peek(0).clone();
            if l.kind != Tk::Link {
                return err(Msg::BadSource(self.describe(&l)), l.line);
            }
            self.next();
            self.expect_op(")")?;
            return Ok(Self::leaf(SourceKind::Outgoing, link_target(&l.text)));
        }
        if is_keyword(&k, "csv") {
            return err(Msg::CsvNotSupported, k.line);
        }
        if self.is_op("(", 0) {
            self.next();
            let inner = self.source_or()?;
            self.expect_op(")")?;
            return Ok(inner);
        }
        err(Msg::BadSource(self.describe(&k)), k.line)
    }

    // ---- expressions ----------------------------------------------------------------------------

    fn set_args(e: &mut Expr, args: Vec<ExprPtr>, line: i32) -> PResult<()> {
        for a in &args {
            e.depth = e.depth.max(a.depth + 1);
        }
        if e.depth > MAX_EXPRESSION_DEPTH {
            return err(Msg::TooLong(MAX_EXPRESSION_DEPTH), line);
        }
        e.args = args;
        Ok(())
    }

    fn text_from(&self, from: usize) -> String {
        if self.last_end <= from {
            return String::new();
        }
        brulion_qt::simplified(&self.s[from..self.last_end])
    }

    fn make(&self, kind: ExprKind, from: Option<usize>) -> Expr {
        let mut e = Expr::new(kind);
        if let Some(from) = from {
            e.text = self.text_from(from);
        }
        e
    }

    fn expression(&mut self) -> PResult<ExprPtr> {
        self.enter()?;
        let r = self.binary(Level::And, &["||", "|"], "or");
        self.nesting -= 1;
        r
    }

    fn operand(&mut self, level: Level) -> PResult<ExprPtr> {
        match level {
            Level::And => self.binary(Level::Compare, &["&&", "&"], "and"),
            Level::Compare => self.binary(Level::Add, &["!=", "<=", ">=", "==", "=", "<", ">"], ""),
            Level::Add => self.binary(Level::Mul, &["+", "-"], ""),
            Level::Mul => self.binary(Level::Unary, &["*", "/", "%"], ""),
            Level::Unary => self.unary(),
        }
    }

    /// `operand (op operand)…`, left-associative.
    fn binary(&mut self, level: Level, ops: &[&str], word: &str) -> PResult<ExprPtr> {
        let from = self.peek(0).from;
        let mut left = self.operand(level)?;
        let mut chained = false;
        loop {
            let op = ops.iter().find(|o| self.is_op(o, 0)).copied();
            if op.is_none() && (word.is_empty() || !is_keyword(self.peek(0), word)) {
                if chained {
                    let text = self.text_from(from);
                    Rc::get_mut(&mut left).expect("fresh").text = text;
                }
                return Ok(left);
            }
            let line = self.next().line;
            let mut chain = self.make(ExprKind::Binary, None);
            chain.name = if word.is_empty() {
                op.unwrap_or_default().to_owned()
            } else {
                word.to_owned()
            };
            if chain.name == "==" {
                chain.name = "=".to_owned();
            }
            let right = self.operand(level)?;
            Self::set_args(&mut chain, vec![left, right], line)?;
            left = Rc::new(chain);
            chained = true;
        }
    }

    fn unary(&mut self) -> PResult<ExprPtr> {
        let from = self.peek(0).from;
        if !self.is_op("-", 0) && !self.is_op("!", 0) {
            return self.postfix();
        }
        self.enter()?;
        let op = self.next();
        let operand = self.unary()?;
        let r = if op.text == "-"
            && operand.kind == ExprKind::Literal
            && let Value::Number(n) = operand.value
        {
            let mut e = self.make(ExprKind::Literal, Some(from));
            e.value = Value::Number(-n);
            Rc::new(e)
        } else {
            let mut e = self.make(ExprKind::Unary, Some(from));
            e.name = op.text.clone();
            Self::set_args(&mut e, vec![operand], op.line)?;
            Rc::new(e)
        };
        self.nesting -= 1;
        Ok(r)
    }

    fn postfix(&mut self) -> PResult<ExprPtr> {
        let from = self.peek(0).from;
        let mut e = self.primary()?;
        let mut chained = false;
        loop {
            if self.is_op(".", 0) {
                let line = self.next().line;
                let k = self.peek(0).clone();
                if k.kind != Tk::Ident {
                    return err(Msg::ExpectedName(".".to_owned()), k.line);
                }
                self.next();
                let mut chain = self.make(ExprKind::Field, None);
                chain.name = canonical_key(&k.text);
                Self::set_args(&mut chain, vec![e], line)?;
                e = Rc::new(chain);
            } else if self.is_op("[", 0) {
                let line = self.next().line;
                let mut chain = self.make(ExprKind::Index, None);
                let index = self.expression()?;
                Self::set_args(&mut chain, vec![e, index], line)?;
                self.expect_op("]")?;
                e = Rc::new(chain);
            } else if self.is_op("(", 0) {
                if e.kind != ExprKind::Variable {
                    return err(Msg::Unexpected("(".to_owned()), self.peek(0).line);
                }
                let line = self.next().line;
                let mut chain = self.make(ExprKind::Call, None);
                chain.name = e.name.clone();
                let args = self.expression_list(")")?;
                Self::set_args(&mut chain, args, line)?;
                check_call(&chain, self.peek(0).line)?;
                e = Rc::new(chain);
            } else {
                if chained {
                    let text = self.text_from(from);
                    Rc::get_mut(&mut e).expect("fresh").text = text;
                }
                return Ok(e);
            }
            chained = true;
        }
    }

    fn expression_list(&mut self, closing: &str) -> PResult<Vec<ExprPtr>> {
        let mut out = Vec::new();
        if !self.is_op(closing, 0) {
            out.push(self.expression()?);
            while self.is_op(",", 0) {
                self.next();
                out.push(self.expression()?);
            }
        }
        self.expect_op(closing)?;
        Ok(out)
    }

    fn lambda_ahead(&self) -> bool {
        if !self.is_op("(", 0) {
            return false;
        }
        let mut i = 1;
        if !self.is_op(")", i) {
            loop {
                if self.peek(i).kind != Tk::Ident {
                    return false;
                }
                i += 1;
                if self.is_op(")", i) {
                    break;
                }
                if !self.is_op(",", i) {
                    return false;
                }
                i += 1;
            }
        }
        self.is_op("=>", i + 1)
    }

    fn primary(&mut self) -> PResult<ExprPtr> {
        let k = self.peek(0).clone();
        let from = Some(k.from);
        match k.kind {
            Tk::Number => {
                self.next();
                let mut e = self.make(ExprKind::Literal, from);
                e.value = Value::Number(k.number);
                return Ok(Rc::new(e));
            }
            Tk::String => {
                self.next();
                let mut e = self.make(ExprKind::Literal, from);
                e.value = Value::string(k.text);
                return Ok(Rc::new(e));
            }
            Tk::Literal => {
                self.next();
                let kind = if k.text.is_empty() {
                    ExprKind::Literal
                } else {
                    ExprKind::DateWord
                };
                let mut e = self.make(kind, from);
                e.value = k.value;
                e.name = k.text;
                return Ok(Rc::new(e));
            }
            Tk::Link => {
                self.next();
                let mut e = self.make(ExprKind::Link, from);
                let mut inner = k.text.as_str();
                if let Some(bar) = inner.find('|') {
                    e.value = Value::string(inner[bar + 1..].trim());
                    inner = &inner[..bar];
                }
                if let Some(hash) = inner.find('#') {
                    e.raw = inner[hash + 1..].trim().to_owned();
                    inner = &inner[..hash];
                }
                e.name = inner.trim().to_owned();
                if k.embed {
                    e.params = vec!["embed".to_owned()];
                }
                return Ok(Rc::new(e));
            }
            Tk::Ident => {
                if is_keyword(&k, "true") || is_keyword(&k, "false") {
                    self.next();
                    let mut e = self.make(ExprKind::Literal, from);
                    e.value = Value::Boolean(is_keyword(&k, "true"));
                    return Ok(Rc::new(e));
                }
                if is_keyword(&k, "null") {
                    self.next();
                    return Ok(Rc::new(self.make(ExprKind::Literal, from)));
                }
                self.next();
                let mut e = self.make(ExprKind::Variable, from);
                e.name = if self.is_op("(", 0) {
                    unicode::to_lower(&k.text)
                } else {
                    canonical_key(&k.text)
                };
                return Ok(Rc::new(e));
            }
            Tk::Op => {
                if self.lambda_ahead() {
                    self.next();
                    let mut params = Vec::new();
                    while !self.is_op(")", 0) {
                        let p = self.next();
                        params.push(canonical_key(&p.text));
                        if self.is_op(",", 0) {
                            self.next();
                        }
                    }
                    self.next();
                    self.next();
                    let body = self.expression()?;
                    let mut e = self.make(ExprKind::Lambda, from);
                    e.params = params;
                    Self::set_args(&mut e, vec![body], k.line)?;
                    return Ok(Rc::new(e));
                }
                if self.is_op("(", 0) {
                    self.next();
                    let inner = self.expression()?;
                    self.expect_op(")")?;
                    return Ok(inner);
                }
                if self.is_op("[", 0) {
                    self.next();
                    let items = self.expression_list("]")?;
                    let mut e = self.make(ExprKind::List, from);
                    Self::set_args(&mut e, items, k.line)?;
                    return Ok(Rc::new(e));
                }
            }
            Tk::Tag | Tk::End => {}
        }
        err(Msg::ExpectedExpression(self.describe(&k)), k.line)
    }
}

fn check_call(call: &Expr, line: i32) -> PResult<()> {
    let name = &call.name;
    if is_unsupported_function(name) {
        return err(Msg::UnsupportedFunction(name.clone()), line);
    }
    let Some(b) = find_builtin(name) else {
        return err(Msg::UnknownFunction(name.clone()), line);
    };
    let n = call.args.len() as i32;
    if n < b.min_args || (b.max_args >= 0 && n > b.max_args) {
        return err(Msg::WrongArgumentCount(name.clone()), line);
    }
    Ok(())
}

/// The page of a [[link]] (no display, no heading); "" for [[]] / [[#]].
fn link_target(inner: &str) -> String {
    let page = inner.split('|').next().unwrap_or("");
    page.split('#').next().unwrap_or("").trim().to_owned()
}

fn finish<T>(r: PResult<T>) -> Result<T, Msg> {
    r.map_err(|e| {
        if e.line <= 0 {
            e.msg
        } else {
            Msg::AtLine(e.line, Box::new(e.msg))
        }
    })
}

/// What an expression parsed alone keeps (expression_p.h's `ParsedExpression`).
pub(crate) struct ParsedExpression {
    pub expr: ExprPtr,
    pub formulas: Vec<String>,
    pub property: String,
}

/// One Dataview expression: the whole text, nothing after it.
pub(crate) fn parse_dataview_expression(source: &str) -> Result<ParsedExpression, Msg> {
    finish((|| {
        let tokens = Lexer::new(source).run()?;
        let mut parser = Parser::new(source, tokens);
        let expr = parser.single()?;
        let property =
            if expr.kind == ExprKind::Variable && expr.name != "this" && expr.name != "row" {
                source.trim().to_owned()
            } else {
                String::new()
            };
        Ok(ParsedExpression {
            expr,
            formulas: Vec::new(),
            property,
        })
    })())
}

/// Parse a ```dataview block: the Query, or the message saying what is wrong and where.
pub fn parse_query(source: &str) -> Result<Query, Msg> {
    finish((|| {
        let tokens = Lexer::new(source).run()?;
        Parser::new(source, tokens).run()
    })())
}
