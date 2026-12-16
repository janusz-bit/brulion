//! Obsidian Bases expressions (bases.cpp): their JavaScript-like syntax read by our own parser into
//! the Dataview evaluator's tree — methods, Bases' own functions and its operators with their Bases
//! meaning become calls of "b:" built-ins — and those built-ins. Nothing runs as a script; regular
//! expressions are refused, so is HTML as markup.

use std::rc::Rc;

use brulion_dates::qt_format::{self, QtLocale};
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use brulion_util::unicode;
use jiff::civil::{Date, Time};

use crate::ast::{Expr, ExprKind, ExprPtr};
use crate::context::{Context, EvalError};
use crate::eval::*;
use crate::functions::{Builtin, BuiltinFn, left16, mid16, pad};
use crate::msg::{self, Msg, Unit, amount};
use crate::parse::{ParsedExpression, q_digit};
use crate::value::*;
use crate::{MAX_EXPRESSION_DEPTH, MAX_EXPRESSION_NESTING};

type R = Result<Value, EvalError>;

// ---- tokens ----------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Bk {
    #[default]
    End,
    Ident,
    Number,
    String,
    Op,
}

#[derive(Debug, Clone, Default)]
struct BToken {
    kind: Bk,
    text: String,
    number: f64,
    from: usize,
    to: usize,
}

fn ident_start(c: char) -> bool {
    (c as u32) > 0xFFFF || unicode::is_letter(c) || c == '_' || c == '$'
}

fn ident_char(c: char) -> bool {
    ident_start(c) || q_digit(c) || unicode::is_mark(c)
}

fn lex(s: &str) -> Result<Vec<BToken>, Msg> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let n = chars.len();
    let pos = |i: usize| if i < n { chars[i].0 } else { s.len() };
    let mut out: Vec<BToken> = Vec::new();
    let mut i = 0;
    loop {
        while i < n && unicode::is_space(chars[i].1) {
            i += 1;
        }
        let mut t = BToken {
            from: pos(i),
            ..BToken::default()
        };
        if i >= n {
            t.to = pos(i);
            out.push(t);
            return Ok(out);
        }
        let c = chars[i].1;
        let operand_next = match out.last() {
            None => true,
            Some(last) => last.kind == Bk::Op && last.text != ")" && last.text != "]",
        };
        if q_digit(c) || (c == '.' && i + 1 < n && q_digit(chars[i + 1].1)) {
            let mut j = i;
            while j < n && q_digit(chars[j].1) {
                j += 1;
            }
            if j < n && chars[j].1 == '.' && j + 1 < n && q_digit(chars[j + 1].1) {
                j += 1;
                while j < n && q_digit(chars[j].1) {
                    j += 1;
                }
            }
            if j < n && (chars[j].1 == 'e' || chars[j].1 == 'E') {
                let mut k = j + 1;
                if k < n && (chars[k].1 == '+' || chars[k].1 == '-') {
                    k += 1;
                }
                if k < n && q_digit(chars[k].1) {
                    while k < n && q_digit(chars[k].1) {
                        k += 1;
                    }
                    j = k;
                }
            }
            t.kind = Bk::Number;
            // (`QStringView::toDouble()`: 0 when it is no number.)
            t.number = brulion_qt::to_double(&s[pos(i)..pos(j)]).unwrap_or(0.0);
            if !t.number.is_finite() {
                t.number = 0.0;
            }
            i = j;
        } else if c == '"' || c == '\'' || c == '`' {
            let mut text = String::new();
            let mut j = i + 1;
            let mut closed = false;
            while j < n {
                let d = chars[j].1;
                if d == c {
                    closed = true;
                    j += 1;
                    break;
                }
                if d == '\\' && j + 1 < n {
                    let e = chars[j + 1].1;
                    text.push(match e {
                        'n' => '\n',
                        't' => '\t',
                        e => e,
                    });
                    j += 2;
                    continue;
                }
                text.push(d);
                j += 1;
            }
            if !closed {
                return Err(Msg::UnclosedString);
            }
            t.kind = Bk::String;
            t.text = text;
            i = j;
        } else if ident_start(c) {
            let mut j = i + 1;
            while j < n && ident_char(chars[j].1) {
                j += 1;
            }
            t.kind = Bk::Ident;
            t.text = s[pos(i)..pos(j)].to_owned();
            i = j;
        } else if c == '/' && operand_next {
            return Err(Msg::RegexNotSupported);
        } else {
            const TWO: [&str; 7] = ["==", "!=", "<=", ">=", "&&", "||", "=>"];
            let two = &s[pos(i)..pos((i + 2).min(n))];
            if TWO.contains(&two) {
                t.text = two.to_owned();
                i += 2;
                if (two == "==" || two == "!=") && i < n && chars[i].1 == '=' {
                    i += 1;
                }
            } else if "+-*/%<>!()[]{},.:?=".contains(c) {
                t.text = c.to_string();
                i += 1;
            } else {
                return Err(Msg::Unexpected(c.to_string()));
            }
            t.kind = Bk::Op;
        }
        t.to = pos(i);
        out.push(t);
    }
}

// ---- the functions a Bases expression may call ------------------------------------------------------

fn global_signature(name: &str) -> Option<(i32, i32)> {
    Some(match name {
        "if" => (2, 3),
        "date" | "duration" | "file" | "list" | "number" | "escapehtml" | "html" | "image"
        | "icon" => (1, 1),
        "link" => (1, 2),
        "max" | "min" => (1, -1),
        "now" | "today" | "random" => (0, 0),
        _ => return None,
    })
}

fn method_signature(name: &str) -> Option<(i32, i32)> {
    Some(match name {
        "istruthy" | "tostring" | "isempty" | "lower" | "upper" | "title" | "trim" | "reverse"
        | "abs" | "ceil" | "floor" | "date" | "time" | "relative" | "flat" | "sort" | "unique"
        | "asfile" | "keys" | "values" | "mean" | "average" | "sum" | "min" | "max" | "median"
        | "stddev" | "length" => (0, 0),
        "istype" | "contains" | "startswith" | "endswith" | "repeat" | "tofixed" | "format"
        | "filter" | "map" | "linksto" | "haslink" | "hasproperty" | "infolder" => (1, 1),
        "containsall" | "containsany" | "hastag" => (1, -1),
        "slice" | "split" => (1, 2),
        "replace" | "reduce" => (2, 2),
        "round" | "join" | "aslink" => (0, 1),
        _ => return None,
    })
}

// ---- parser ------------------------------------------------------------------------------------------

struct BParser<'s> {
    s: &'s str,
    t: Vec<BToken>,
    pos: usize,
    nesting: i32,
    formulas: Vec<String>,
}

type BResult<T> = Result<T, Msg>;

fn node(kind: ExprKind) -> Expr {
    Expr::new(kind)
}

fn set_args(e: &mut Expr, args: Vec<ExprPtr>) -> BResult<()> {
    for a in &args {
        e.depth = e.depth.max(a.depth + 1);
    }
    if e.depth > MAX_EXPRESSION_DEPTH {
        return Err(Msg::TooLong(MAX_EXPRESSION_DEPTH));
    }
    e.args = args;
    Ok(())
}

fn literal(v: Value) -> ExprPtr {
    let mut e = node(ExprKind::Literal);
    e.value = v;
    Rc::new(e)
}

fn variable(name: &str) -> ExprPtr {
    let mut e = node(ExprKind::Variable);
    e.name = name.to_owned();
    Rc::new(e)
}

fn call(name: &str, args: Vec<ExprPtr>) -> BResult<ExprPtr> {
    let mut e = node(ExprKind::Call);
    e.name = name.to_owned();
    set_args(&mut e, args)?;
    Ok(Rc::new(e))
}

fn lambda(params: &[&str], body: ExprPtr) -> BResult<ExprPtr> {
    let mut e = node(ExprKind::Lambda);
    e.params = params.iter().map(|p| (*p).to_owned()).collect();
    set_args(&mut e, vec![body])?;
    Ok(Rc::new(e))
}

fn binary(op: &str, a: ExprPtr, b: ExprPtr) -> BResult<ExprPtr> {
    let mut e = node(ExprKind::Binary);
    e.name = op.to_owned();
    set_args(&mut e, vec![a, b])?;
    Ok(Rc::new(e))
}

fn property_of(e: &Expr) -> String {
    if e.kind == ExprKind::Variable && !e.raw.is_empty() {
        return e.raw.clone();
    }
    if e.kind == ExprKind::Call
        && e.name == "b:field"
        && e.args.len() == 2
        && e.args[0].kind == ExprKind::Variable
        && e.args[0].name == "row"
        && e.args[1].kind == ExprKind::Literal
    {
        return e.args[1].raw.clone();
    }
    String::new()
}

fn check_count(name: &str, sig: (i32, i32), n: usize) -> BResult<()> {
    let n = n as i32;
    if n < sig.0 || (sig.1 >= 0 && n > sig.1) {
        return Err(Msg::WrongArgumentCount(name.to_owned()));
    }
    Ok(())
}

impl<'s> BParser<'s> {
    fn peek(&self, ahead: usize) -> &BToken {
        &self.t[(self.pos + ahead).min(self.t.len() - 1)]
    }
    fn next(&mut self) -> BToken {
        let cur = self.t[self.pos].clone();
        if self.pos < self.t.len() - 1 {
            self.pos += 1;
        }
        cur
    }
    fn is_op(&self, op: &str) -> bool {
        let k = self.peek(0);
        k.kind == Bk::Op && k.text == op
    }
    fn describe(&self, k: &BToken) -> String {
        if k.kind == Bk::End {
            String::new()
        } else {
            self.s[k.from..k.to].to_owned()
        }
    }
    fn expect_op(&mut self, op: &str) -> BResult<()> {
        if !self.is_op(op) {
            return Err(Msg::ExpectedClosing(
                op.to_owned(),
                self.describe(self.peek(0)),
            ));
        }
        self.next();
        Ok(())
    }
    fn enter(&mut self) -> BResult<()> {
        self.nesting += 1;
        if self.nesting > MAX_EXPRESSION_NESTING {
            return Err(Msg::TooDeep);
        }
        Ok(())
    }

    fn run(&mut self) -> BResult<ParsedExpression> {
        if self.peek(0).kind == Bk::End {
            return Err(Msg::ExpectedExpression(String::new()));
        }
        let expr = self.expression()?;
        if self.peek(0).kind != Bk::End {
            return Err(Msg::Unexpected(self.describe(self.peek(0))));
        }
        let property = property_of(&expr);
        Ok(ParsedExpression {
            expr,
            formulas: std::mem::take(&mut self.formulas),
            property,
        })
    }

    fn expression(&mut self) -> BResult<ExprPtr> {
        self.enter()?;
        let r = self.or_expr();
        self.nesting -= 1;
        r
    }
    fn or_expr(&mut self) -> BResult<ExprPtr> {
        let mut a = self.and_expr()?;
        while self.is_op("||") {
            self.next();
            let b = self.and_expr()?;
            a = binary("or", a, b)?;
        }
        Ok(a)
    }
    fn and_expr(&mut self) -> BResult<ExprPtr> {
        let mut a = self.equality()?;
        while self.is_op("&&") {
            self.next();
            let b = self.equality()?;
            a = binary("and", a, b)?;
        }
        Ok(a)
    }
    fn equality(&mut self) -> BResult<ExprPtr> {
        let mut a = self.relation()?;
        while self.is_op("==") || self.is_op("!=") || self.is_op("=") {
            let op = self.next().text;
            let b = self.relation()?;
            a = call(if op == "!=" { "b:ne" } else { "b:eq" }, vec![a, b])?;
        }
        Ok(a)
    }
    fn arith_loop(
        &mut self,
        ops: &[&str],
        operand: fn(&mut Self) -> BResult<ExprPtr>,
    ) -> BResult<ExprPtr> {
        let mut a = operand(self)?;
        while ops.iter().any(|o| self.is_op(o)) {
            let op = self.next().text;
            let b = operand(self)?;
            a = call("b:arith", vec![literal(Value::string(op)), a, b])?;
        }
        Ok(a)
    }
    fn relation(&mut self) -> BResult<ExprPtr> {
        self.arith_loop(&["<", "<=", ">", ">="], Self::additive)
    }
    fn additive(&mut self) -> BResult<ExprPtr> {
        self.arith_loop(&["+", "-"], Self::multiplicative)
    }
    fn multiplicative(&mut self) -> BResult<ExprPtr> {
        self.arith_loop(&["*", "/", "%"], Self::unary)
    }
    fn unary(&mut self) -> BResult<ExprPtr> {
        if self.is_op("!") || self.is_op("-") || self.is_op("+") {
            self.enter()?;
            let op = self.next().text;
            let operand = self.unary()?;
            let r = if op == "+" {
                operand
            } else if op == "-"
                && operand.kind == ExprKind::Literal
                && let Value::Number(n) = operand.value
            {
                literal(Value::Number(-n))
            } else {
                let mut e = node(ExprKind::Unary);
                e.name = op;
                set_args(&mut e, vec![operand])?;
                Rc::new(e)
            };
            self.nesting -= 1;
            return Ok(r);
        }
        self.postfix()
    }

    fn arguments(&mut self, method: &str) -> BResult<Vec<ExprPtr>> {
        let mut out = Vec::new();
        if !self.is_op(")") {
            loop {
                let mut arg = self.expression()?;
                if out.is_empty() && (method == "filter" || method == "map") {
                    arg = lambda(&["value", "index"], arg)?;
                } else if out.is_empty() && method == "reduce" {
                    arg = lambda(&["acc", "value", "index"], arg)?;
                }
                out.push(arg);
                if !self.is_op(",") {
                    break;
                }
                self.next();
            }
        }
        self.expect_op(")")?;
        Ok(out)
    }

    fn note_formula(&mut self, name: &str) {
        let key = canonical_key(name);
        if !self.formulas.contains(&key) {
            self.formulas.push(key);
        }
    }

    fn field_call(e: ExprPtr, name: &str) -> BResult<ExprPtr> {
        let mut lit = node(ExprKind::Literal);
        lit.value = Value::string(name);
        lit.raw = name.to_owned();
        call("b:field", vec![e, Rc::new(lit)])
    }

    fn postfix(&mut self) -> BResult<ExprPtr> {
        let mut e = self.primary()?;
        loop {
            if self.is_op(".") {
                self.next();
                let k = self.peek(0).clone();
                if k.kind != Bk::Ident {
                    return Err(Msg::ExpectedName(".".to_owned()));
                }
                self.next();
                let name = k.text;
                if self.is_op("(") {
                    self.enter()?;
                    self.next();
                    let lower = unicode::to_lower(&name);
                    let Some(sig) = method_signature(&lower) else {
                        return Err(Msg::UnknownFunction(name));
                    };
                    let mut args = self.arguments(&lower)?;
                    check_count(&name, sig, args.len())?;
                    args.insert(0, e);
                    e = call(&format!("b:m:{lower}"), args)?;
                    self.nesting -= 1;
                    continue;
                }
                if e.kind == ExprKind::Variable && e.name == "formula" {
                    self.note_formula(&name);
                    let mut f = node(ExprKind::Field);
                    f.name = canonical_key(&name);
                    set_args(&mut f, vec![e])?;
                    e = Rc::new(f);
                    continue;
                }
                e = Self::field_call(e, &name)?;
            } else if self.is_op("[") {
                self.enter()?;
                self.next();
                let index = self.expression()?;
                self.expect_op("]")?;
                if index.kind == ExprKind::Literal
                    && let Value::String(name) = &index.value
                {
                    if e.kind == ExprKind::Variable && e.name == "formula" {
                        self.note_formula(name);
                    }
                    e = Self::field_call(e, name)?;
                } else {
                    let mut ix = node(ExprKind::Index);
                    set_args(&mut ix, vec![e, index])?;
                    e = Rc::new(ix);
                }
                self.nesting -= 1;
            } else if self.is_op("(") {
                return Err(Msg::Unexpected("(".to_owned()));
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> BResult<ExprPtr> {
        let k = self.peek(0).clone();
        match k.kind {
            Bk::Number => {
                self.next();
                return Ok(literal(Value::Number(k.number)));
            }
            Bk::String => {
                self.next();
                return Ok(literal(Value::string(k.text)));
            }
            Bk::Ident => {
                self.next();
                let name = k.text;
                if self.is_op("(") {
                    self.enter()?;
                    self.next();
                    let lower = unicode::to_lower(&name);
                    let Some(sig) = global_signature(&lower) else {
                        return Err(Msg::UnknownFunction(name));
                    };
                    let args = self.arguments("")?;
                    check_count(&name, sig, args.len())?;
                    let r = call(&format!("b:{lower}"), args)?;
                    self.nesting -= 1;
                    return Ok(r);
                }
                return Ok(match name.as_str() {
                    "true" | "false" => literal(Value::Boolean(name == "true")),
                    "null" | "undefined" => literal(Value::Null),
                    "note" => variable("row"),
                    "file" | "this" | "formula" | "values" | "value" | "index" | "acc" => {
                        variable(&name)
                    }
                    _ => {
                        let mut v = node(ExprKind::Variable);
                        v.name = canonical_key(&name);
                        v.raw = name;
                        Rc::new(v)
                    }
                });
            }
            Bk::Op => {
                if k.text == "(" {
                    self.next();
                    let e = self.expression()?;
                    self.expect_op(")")?;
                    return Ok(e);
                }
                if k.text == "[" {
                    self.enter()?;
                    self.next();
                    let mut items = Vec::new();
                    if !self.is_op("]") {
                        loop {
                            items.push(self.expression()?);
                            if !self.is_op(",") {
                                break;
                            }
                            self.next();
                        }
                    }
                    self.expect_op("]")?;
                    let mut e = node(ExprKind::List);
                    set_args(&mut e, items)?;
                    self.nesting -= 1;
                    return Ok(Rc::new(e));
                }
                if k.text == "{" {
                    self.enter()?;
                    self.next();
                    let mut parts = Vec::new();
                    if !self.is_op("}") {
                        loop {
                            let key = self.peek(0).clone();
                            if key.kind != Bk::String && key.kind != Bk::Ident {
                                return Err(Msg::ExpectedName("{".to_owned()));
                            }
                            self.next();
                            parts.push(literal(Value::string(key.text)));
                            self.expect_op(":")?;
                            parts.push(self.expression()?);
                            if !self.is_op(",") {
                                break;
                            }
                            self.next();
                        }
                    }
                    self.expect_op("}")?;
                    let r = call("object", parts)?;
                    self.nesting -= 1;
                    return Ok(r);
                }
            }
            Bk::End => {}
        }
        Err(Msg::ExpectedExpression(self.describe(&k)))
    }
}

/// One Bases expression translated into Dataview's tree.
pub(crate) fn parse_bases_expression(source: &str) -> Result<ParsedExpression, Msg> {
    let tokens = lex(source)?;
    let mut p = BParser {
        s: source,
        t: tokens,
        pos: 0,
        nesting: 0,
        formulas: Vec::new(),
    };
    p.run()
}

// ---- helpers of the built-ins ---------------------------------------------------------------------

/// A file object: it has the file's fields (outlinks, frontmatter and ext among its keys).
pub(crate) fn is_file_object(v: &Value, ctx: &mut Context<'_>) -> Result<bool, EvalError> {
    let Value::Object(o) = v else {
        return Ok(false);
    };
    if crate::objects::is_file_object_ptr(&**o) {
        return Ok(true);
    }
    let keys = o.keys(ctx)?;
    Ok(["outlinks", "frontmatter", "ext"]
        .iter()
        .all(|k| keys.iter().any(|x| x == k)))
}

fn file_of(v: &Value, ctx: &mut Context<'_>) -> R {
    if is_file_object(v, ctx)? {
        return Ok(v.clone());
    }
    match v {
        Value::Object(o) => {
            let f = o.field("file", ctx)?;
            match f {
                Some(f) if is_file_object(&f, ctx)? => Ok(f),
                _ => Ok(Value::Null),
            }
        }
        Value::Link(_) | Value::String(_) => {
            let from = ctx.options().current_path.clone();
            let mut l = match v {
                Value::Link(l) => (**l).clone(),
                Value::String(s) => ctx.resolve_link(s, "", "", false, &from),
                _ => unreachable!(),
            };
            if !l.resolved && matches!(v, Value::Link(_)) {
                l = ctx.resolve_link(&l.path, "", "", false, &from);
            }
            if !l.resolved {
                return Ok(Value::Null);
            }
            let row = ctx.file_row(&l.path)?;
            file_of(&row, ctx)
        }
        _ => Ok(Value::Null),
    }
}

fn path_of(v: &Value, ctx: &mut Context<'_>) -> Result<String, EvalError> {
    let Value::Object(f) = file_of(v, ctx)? else {
        return Ok(String::new());
    };
    Ok(match f.field("path", ctx)? {
        Some(Value::String(p)) => p.as_str().to_owned(),
        _ => String::new(),
    })
}

fn as_linkish(v: &Value, ctx: &mut Context<'_>) -> R {
    if let Value::Object(_) = v {
        let path = path_of(v, ctx)?;
        if !path.is_empty() {
            return Ok(Value::link(LinkValue {
                path,
                resolved: true,
                ..LinkValue::default()
            }));
        }
    }
    Ok(v.clone())
}

fn bases_equals(x: &Value, y: &Value, ctx: &mut Context<'_>) -> Result<bool, EvalError> {
    let a = as_linkish(x, ctx)?;
    let b = as_linkish(y, ctx)?;
    if matches!(a, Value::Link(_)) || matches!(b, Value::Link(_)) {
        let linkish = |v: &Value| matches!(v, Value::Link(_) | Value::String(_));
        if !linkish(&a) || !linkish(&b) {
            return Ok(false);
        }
        let from = ctx.options().current_path.clone();
        let target = |v: &Value| -> (String, bool) {
            match v {
                Value::Link(l) if l.resolved => (l.path.clone(), true),
                Value::Link(l) => {
                    let r = ctx.resolve_link(&l.path, "", "", false, &from);
                    (r.path, r.resolved)
                }
                Value::String(s) => {
                    let r = ctx.resolve_link(s, "", "", false, &from);
                    (
                        if r.resolved {
                            r.path
                        } else {
                            s.as_str().to_owned()
                        },
                        r.resolved,
                    )
                }
                _ => (String::new(), false),
            }
        };
        let (pa, ra) = target(&a);
        let (pb, rb) = target(&b);
        return Ok(!pa.is_empty() && pa == pb && ra == rb);
    }
    equals(&a, &b, ctx)
}

fn text(v: &Value, ctx: &mut Context<'_>) -> Result<String, EvalError> {
    match v {
        Value::String(s) => Ok(s.as_str().to_owned()),
        v => to_text(v, ctx, 0),
    }
}

/// A duration as Bases writes them: "1M", "2h", "1 day", "3 weeks", "1y 2M 4d".
pub fn bases_duration(s: &str) -> Option<Duration> {
    let mut s = s.trim();
    let mut sign = 1i64;
    if let Some(r) = s.strip_prefix('-') {
        sign = -1;
        s = r.trim();
    } else if let Some(r) = s.strip_prefix('+') {
        s = r.trim();
    }
    if s.is_empty() {
        return None;
    }
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let pos = |i: usize| if i < chars.len() { chars[i].0 } else { s.len() };
    let mut d = Duration::default();
    let mut i = 0;
    let mut any = false;
    while i < chars.len() {
        while i < chars.len() && (unicode::is_space(chars[i].1) || chars[i].1 == ',') {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let mut j = i;
        while j < chars.len() && (q_digit(chars[j].1) || chars[j].1 == '.') {
            j += 1;
        }
        if j == i {
            return None;
        }
        let n = brulion_qt::to_double(&s[pos(i)..pos(j)])?;
        if n > 1e7 {
            return None;
        }
        while j < chars.len() && unicode::is_space(chars[j].1) {
            j += 1;
        }
        let mut k = j;
        while k < chars.len() && (chars[k].1 as u32) <= 0xFFFF && unicode::is_letter(chars[k].1) {
            k += 1;
        }
        let unit = &s[pos(j)..pos(k)];
        let lower = unicode::to_lower(unit);
        let l = lower.as_str();
        let mut ms = |per: f64| d.ms = d.ms.wrapping_add(llround(n * per));
        if unit == "M" || matches!(l, "month" | "months" | "mo") {
            d.months = d.months.wrapping_add(llround(n));
        } else if unit == "y" || unit == "Y" || matches!(l, "year" | "years") {
            d.months = d.months.wrapping_add(llround(n * 12.0));
        } else if unit == "w" || unit == "W" || matches!(l, "week" | "weeks") {
            ms(7.0 * 86_400_000.0);
        } else if unit == "d" || unit == "D" || matches!(l, "day" | "days") {
            ms(86_400_000.0);
        } else if unit == "h" || unit == "H" || matches!(l, "hour" | "hours") {
            ms(3_600_000.0);
        } else if unit == "m" || matches!(l, "minute" | "minutes" | "min") {
            ms(60_000.0);
        } else if unit == "s" || unit == "S" || matches!(l, "second" | "seconds") {
            ms(1000.0);
        } else if matches!(l, "ms" | "millisecond" | "milliseconds") {
            ms(1.0);
        } else {
            return None;
        }
        any = true;
        i = k;
    }
    if !any {
        return None;
    }
    d.months = d.months.wrapping_mul(sign);
    d.ms = d.ms.wrapping_mul(sign);
    Some(d)
}

fn shift(d: &DateValue, dur: Duration, sign: i64, ctx: &Context<'_>) -> Value {
    let dur = Duration {
        months: dur.months.wrapping_mul(sign),
        ms: dur.ms.wrapping_mul(sign),
    };
    shifted(d, dur, ctx).map_or(Value::Null, Value::Date)
}

/// "YYYY-MM-DD", "YYYY-MM-DD HH:mm[:ss]", "…THH:mm[:ss]" as a date.
pub fn parse_bases_date(t: &str) -> Option<DateValue> {
    let t = t.trim();
    if utf16_len(t) < 10 {
        return None;
    }
    let head = left16(t, 10);
    let (y, m, d) = brulion_qt::date_from_iso(head)?;
    let day = Date::new(y as i16, m as i8, d as i8).ok()?;
    if head.len() == t.len() {
        return Some(DateValue::day(day));
    }
    let rest = &t[head.len()..];
    let sep = rest.chars().next()?;
    if sep != ' ' && sep != 'T' {
        return None;
    }
    let mut time = rest[1..].to_owned();
    if let Some(dot) = time.find('.') {
        time.truncate(dot);
    }
    if time.ends_with('Z') {
        time.pop();
    }
    let (h, mi, s) = match brulion_qt::time_from_hh_mm_ss(&time) {
        Some(t) => t,
        None => {
            let (h, mi) = brulion_qt::time_from_hh_mm(&time)?;
            (h, mi, 0)
        }
    };
    let tm = Time::new(h as i8, mi as i8, s as i8, 0).ok()?;
    Some(DateValue::civil(day.to_datetime(tm), true))
}

/// Moment.js format tokens (Obsidian's `format()`).
fn format_moment(d: &DateValue, fmt: &str, ctx: &Context<'_>) -> String {
    let tz = ctx.tz();
    let at = d.civil_in(tz);
    let date = at.date();
    let f: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let month = i64::from(date.month());
    let dow = i64::from(date.weekday().to_monday_one_offset());
    while i < f.len() {
        let ch = f[i];
        if ch == '[' {
            match f[i + 1..].iter().position(|&c| c == ']') {
                None => {
                    out.extend(&f[i..]);
                    break;
                }
                Some(p) => {
                    out.extend(&f[i + 1..i + 1 + p]);
                    i = i + 2 + p;
                    continue;
                }
            }
        }
        let mut n = 0;
        while i + n < f.len() && f[i + n] == ch {
            n += 1;
        }
        let k = n.min(2);
        match ch {
            'Y' => {
                out += &if n == 2 {
                    pad(i64::from(date.year()) % 100, 2)
                } else {
                    date.year().to_string()
                }
            }
            'M' => {
                out += &if n >= 4 {
                    qt_format::month_name(QtLocale::C, month, true).to_owned()
                } else if n == 3 {
                    qt_format::month_name(QtLocale::C, month, false).to_owned()
                } else {
                    pad(month, n)
                }
            }
            'D' => {
                if n == 1 && f.get(i + 1) == Some(&'o') {
                    let day = date.day();
                    let r = day % 100;
                    let suffix = if (11..=13).contains(&r) {
                        "th"
                    } else {
                        match day % 10 {
                            1 => "st",
                            2 => "nd",
                            3 => "rd",
                            _ => "th",
                        }
                    };
                    out += &format!("{day}{suffix}");
                    i += 2;
                    continue;
                }
                out += &if n >= 3 {
                    pad(i64::from(date.day_of_year()), 3)
                } else {
                    pad(i64::from(date.day()), n)
                };
            }
            'd' => {
                out += &match n {
                    n if n >= 4 => qt_format::day_name(QtLocale::C, dow, true).to_owned(),
                    3 => qt_format::day_name(QtLocale::C, dow, false).to_owned(),
                    2 => qt_format::narrow_day_name(QtLocale::C, dow).to_owned(),
                    _ => (dow % 7).to_string(),
                }
            }
            'H' => out += &pad(i64::from(at.hour()), k),
            'h' => {
                let h = i64::from(at.hour()) % 12;
                out += &pad(if h == 0 { 12 } else { h }, k);
            }
            'm' => out += &pad(i64::from(at.minute()), k),
            's' => out += &pad(i64::from(at.second()), k),
            'S' => out += left16(&pad(i64::from(at.millisecond()), 3), n),
            'A' => out += if at.hour() < 12 { "AM" } else { "PM" },
            'a' => out += if at.hour() < 12 { "am" } else { "pm" },
            'Q' => out += &((month - 1) / 3 + 1).to_string(),
            'W' => out += &pad(i64::from(date.iso_week_date().week()), k),
            'X' => out += &(d.ms_in(tz) / 1000).to_string(),
            'x' => out += &d.ms_in(tz).to_string(),
            _ => out.extend(&f[i..i + n]),
        }
        i += n;
    }
    out
}

/// "3 days ago", "in 2 hours" — the difference to now.
fn relative(d: &DateValue, ctx: &Context<'_>) -> String {
    let tz = ctx.tz();
    let now = DateValue::civil(ctx.options().now, true);
    let secs = (d.ms_in(tz) - now.ms_in(tz)) / 1000;
    let a = secs.abs();
    let tr = ctx.tr();
    let amount_of = if a < 45 {
        msg::few_seconds(&*tr)
    } else if a < 45 * 60 {
        amount(&*tr, Unit::Minutes, ((a + 30) / 60).max(1) as i32)
    } else if a < 22 * 3600 {
        amount(&*tr, Unit::Hours, ((a + 1800) / 3600).max(1) as i32)
    } else if a < 26 * 86400 {
        amount(&*tr, Unit::Days, ((a + 43200) / 86400).max(1) as i32)
    } else if a < 320 * 86400 {
        amount(
            &*tr,
            Unit::Months,
            ((a + 15 * 86400) / (30 * 86400)).max(1) as i32,
        )
    } else {
        amount(
            &*tr,
            Unit::Years,
            ((a + 182 * 86400) / (365 * 86400)).max(1) as i32,
        )
    };
    msg::relative(&*tr, &amount_of, secs >= 0)
}

fn list_or_empty(v: &Value) -> &[Value] {
    v.as_list().unwrap_or(&[])
}

fn numbers_of(v: &Value) -> Vec<f64> {
    list_or_empty(v)
        .iter()
        .filter_map(|i| i.as_number())
        .filter(|n| n.is_finite())
        .collect()
}

/// JavaScript's slice indices: negative from the end, clamped.
fn slice_range(size: usize, a: &[Value]) -> (usize, usize) {
    let at = |i: usize, fallback: usize| -> usize {
        match a.get(i) {
            Some(Value::Number(n)) if !n.is_nan() => {
                let mut n = n.trunc();
                if n < 0.0 {
                    n += size as f64;
                }
                n.clamp(0.0, size as f64) as usize
            }
            _ => fallback,
        }
    };
    let from = at(1, 0);
    let to = at(2, size);
    (from, from.max(to))
}

// ---- built-ins --------------------------------------------------------------------------------------

fn b_if(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(if a[0].truthy(ctx)? {
        a[1].clone()
    } else {
        a.get(2).cloned().unwrap_or_default()
    })
}

fn b_date(a: &[Value], ctx: &mut Context<'_>) -> R {
    match &a[0] {
        v @ Value::Date(_) => Ok(v.clone()),
        Value::String(s) => {
            if let Some(d) = parse_bases_date(s) {
                return Ok(Value::Date(d));
            }
            ctx.step(1)?;
            Ok(Value::Null)
        }
        _ => Ok(Value::Null),
    }
}

fn b_duration(a: &[Value], _: &mut Context<'_>) -> R {
    Ok(match &a[0] {
        v @ Value::Duration(_) => v.clone(),
        Value::String(s) => bases_duration(s).map_or(Value::Null, Value::Duration),
        _ => Value::Null,
    })
}

fn b_file(a: &[Value], ctx: &mut Context<'_>) -> R {
    file_of(&a[0], ctx)
}

fn b_link(a: &[Value], ctx: &mut Context<'_>) -> R {
    let target = &a[0];
    let display = match a.get(1) {
        Some(d) if !d.is_null() => text(d, ctx)?,
        _ => String::new(),
    };
    if is_file_object(target, ctx)? || matches!(target, Value::Object(_)) {
        let path = path_of(target, ctx)?;
        return Ok(if path.is_empty() {
            Value::Null
        } else {
            Value::link(LinkValue {
                path,
                display,
                resolved: true,
                ..LinkValue::default()
            })
        });
    }
    if let Value::Link(l) = target {
        let mut l = (**l).clone();
        if !display.is_empty() {
            l.display = display;
        }
        return Ok(Value::link(l));
    }
    let mut t = text(target, ctx)?.trim().to_owned();
    if t.starts_with("http://") || t.starts_with("https://") {
        return Ok(Value::string(if display.is_empty() {
            t
        } else {
            format!("[{display}]({t})")
        }));
    }
    if t.starts_with("[[") && t.ends_with("]]") && t.len() >= 4 {
        t = t[2..t.len() - 2].to_owned();
    }
    let mut subpath = String::new();
    if let Some(bar) = t.find('|') {
        t.truncate(bar);
    }
    if let Some(hash) = t.find('#') {
        subpath = t[hash + 1..].to_owned();
        t.truncate(hash);
    }
    if t.is_empty() {
        return Ok(Value::Null);
    }
    let from = ctx.options().current_path.clone();
    Ok(Value::link(
        ctx.resolve_link(&t, &display, &subpath, false, &from),
    ))
}

fn b_list(a: &[Value], ctx: &mut Context<'_>) -> R {
    match &a[0] {
        v @ Value::List(_) => Ok(v.clone()),
        Value::Null => ctx.list(Vec::new()),
        v => ctx.list(vec![v.clone()]),
    }
}

fn extreme_of(a: &[Value], sign: i32, ctx: &mut Context<'_>) -> R {
    let items: &[Value] = match a {
        [Value::List(l)] => &l.items,
        _ => a,
    };
    let mut best = Value::Null;
    for v in items {
        if v.is_null() {
            continue;
        }
        if best.is_null() || compare(v, &best, ctx)? as i32 * sign > 0 {
            best = v.clone();
        }
    }
    Ok(best)
}

fn b_max(a: &[Value], ctx: &mut Context<'_>) -> R {
    extreme_of(a, 1, ctx)
}
fn b_min(a: &[Value], ctx: &mut Context<'_>) -> R {
    extreme_of(a, -1, ctx)
}

fn b_now(_: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Date(DateValue::civil(ctx.options().now, true)))
}

fn b_today(_: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::day(ctx.options().now.date()))
}

fn b_number(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(match &a[0] {
        v @ Value::Number(_) => v.clone(),
        Value::Boolean(b) => Value::Number(if *b { 1.0 } else { 0.0 }),
        Value::Date(d) => Value::Number(d.ms_in(ctx.tz()) as f64),
        Value::Duration(d) => {
            Value::Number(d.ms.wrapping_add(d.months.wrapping_mul(30 * 86_400_000)) as f64)
        }
        Value::String(s) => match brulion_qt::to_double(s.trim()) {
            Some(n) if n.is_finite() => Value::Number(n),
            _ => Value::Null,
        },
        _ => Value::Null,
    })
}

fn b_random(_: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Number(
        ctx.options().random.as_ref().map_or(0.0, |r| r()),
    ))
}

fn b_escape_html(a: &[Value], ctx: &mut Context<'_>) -> R {
    let t = text(&a[0], ctx)?;
    ctx.text(brulion_qt::to_html_escaped(&t).into_owned())
}

fn b_html(a: &[Value], ctx: &mut Context<'_>) -> R {
    let t = text(&a[0], ctx)?;
    ctx.text(t)
}

fn b_image(a: &[Value], ctx: &mut Context<'_>) -> R {
    if let Value::Link(l) = &a[0] {
        let mut l = (**l).clone();
        l.embed = true;
        return Ok(Value::link(l));
    }
    let t = text(&a[0], ctx)?.trim().to_owned();
    if t.starts_with("http://") || t.starts_with("https://") {
        return Ok(Value::string(format!("![]({t})")));
    }
    let link = b_link(&[Value::string(t)], ctx)?;
    if let Value::Link(l) = &link {
        let mut l = (**l).clone();
        l.embed = true;
        return Ok(Value::link(l));
    }
    Ok(link)
}

fn b_icon(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::string(text(&a[0], ctx)?))
}

fn b_eq(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(bases_equals(&a[0], &a[1], ctx)?))
}

fn b_ne(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(!bases_equals(&a[0], &a[1], ctx)?))
}

fn b_arith(a: &[Value], ctx: &mut Context<'_>) -> R {
    let op = a[0].as_str().unwrap_or("").to_owned();
    let (x, y) = (&a[1], &a[2]);
    let relational = matches!(op.as_str(), "<" | "<=" | ">" | ">=");
    if (op == "+" || op == "-")
        && let Value::Date(d) = x
        && matches!(y, Value::String(_) | Value::Duration(_))
    {
        let dur = match y {
            Value::Duration(u) => Some(*u),
            Value::String(s) => bases_duration(s),
            _ => None,
        };
        if let Some(u) = dur {
            return Ok(shift(d, u, if op == "+" { 1 } else { -1 }, ctx));
        }
        if op == "-" {
            return Ok(Value::Null);
        }
    }
    if (op == "*" || op == "/")
        && let (Value::Duration(d), Value::Number(n)) = (x, y)
    {
        let n = *n;
        if !n.is_finite() || (op == "/" && n == 0.0) {
            return Ok(Value::Null);
        }
        let f = if op == "*" { n } else { 1.0 / n };
        return Ok(Value::Duration(Duration {
            months: llround(d.months as f64 * f),
            ms: llround(d.ms as f64 * f),
        }));
    }
    if op == "*" && matches!(x, Value::Number(_)) && matches!(y, Value::Duration(_)) {
        return b_arith(&[Value::string(op), y.clone(), x.clone()], ctx);
    }
    let (xd, yd) = (matches!(x, Value::Date(_)), matches!(y, Value::Date(_)));
    if relational && xd != yd {
        let other = if xd { y } else { x };
        if let Value::String(s) = other
            && let Some(d) = parse_bases_date(s)
        {
            let date = Value::Date(d);
            let (l, r) = if xd {
                (x.clone(), date)
            } else {
                (date, y.clone())
            };
            return apply_operator(&op, &l, &r, ctx);
        }
        return Ok(Value::Boolean(false));
    }
    if relational && (x.is_null() || y.is_null() || x.kind() != y.kind()) {
        return Ok(Value::Boolean(false));
    }
    apply_operator(&op, x, y, ctx)
}

fn b_field(a: &[Value], ctx: &mut Context<'_>) -> R {
    let x = &a[0];
    let name = a[1].as_str().unwrap_or("").to_owned();
    ctx.step(1)?;
    if name == "length" {
        match x {
            Value::String(s) => return Ok(Value::Number(s.units() as f64)),
            Value::List(l) => return Ok(Value::Number(l.items.len() as f64)),
            _ => {}
        }
    }
    if let Value::Date(d) = x {
        let at = d.civil_in(ctx.tz());
        let n = |v: i64| Value::Number(v as f64);
        return Ok(match name.as_str() {
            "year" => n(i64::from(at.year())),
            "month" => n(i64::from(at.month())),
            "day" => n(i64::from(at.day())),
            "hour" => n(i64::from(at.hour())),
            "minute" => n(i64::from(at.minute())),
            "second" => n(i64::from(at.second())),
            "millisecond" => n(i64::from(at.millisecond())),
            _ => Value::Null,
        });
    }
    if is_file_object(x, ctx)? {
        let Value::Object(o) = x else {
            return Ok(Value::Null);
        };
        let f =
            |key: &str, ctx: &mut Context<'_>| -> R { Ok(o.field(key, ctx)?.unwrap_or_default()) };
        return match name.as_str() {
            "name" => {
                // The file's name as it is: extension case and a trailing dot kept (Obsidian).
                if let Value::String(p) = f("path", ctx)? {
                    return Ok(Value::string(paths::basename(p.as_str())));
                }
                let base = f("name", ctx)?;
                let ext = f("ext", ctx)?;
                if let (Value::String(b), Value::String(e)) = (&base, &ext)
                    && !e.is_empty()
                {
                    return Ok(Value::string(format!("{}.{}", b.as_str(), e.as_str())));
                }
                Ok(base)
            }
            "basename" => f("name", ctx),
            "links" => f("outlinks", ctx),
            "backlinks" => f("inlinks", ctx),
            "properties" => f("frontmatter", ctx),
            "file" => Ok(x.clone()),
            "embeds" => {
                let outlinks = f("outlinks", ctx)?;
                let out = list_or_empty(&outlinks)
                    .iter()
                    .filter(|l| matches!(l, Value::Link(l) if l.embed))
                    .cloned()
                    .collect();
                ctx.list(out)
            }
            _ => f(&canonical_key(&name), ctx),
        };
    }
    field_of(x, &canonical_key(&name), ctx)
}

fn b_is_truthy(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(a[0].truthy(ctx)?))
}

fn b_is_type(a: &[Value], ctx: &mut Context<'_>) -> R {
    let mut want = unicode::to_lower(text(&a[1], ctx)?.trim());
    if want == "array" {
        want = "list".to_owned();
    }
    if want == "text" {
        want = "string".to_owned();
    }
    Ok(Value::Boolean(bases_type_name(&a[0], ctx)? == want))
}

fn b_to_string(a: &[Value], ctx: &mut Context<'_>) -> R {
    let t = text(&a[0], ctx)?;
    ctx.text(t)
}

fn b_is_empty(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(match &a[0] {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::List(l) => l.items.is_empty(),
        v @ Value::Object(o) => {
            if is_file_object(v, ctx)? {
                false
            } else {
                o.keys(ctx)?.is_empty()
            }
        }
        _ => false,
    }))
}

fn contains_one(hay: &Value, needle: &Value, ctx: &mut Context<'_>) -> Result<bool, EvalError> {
    ctx.step(1)?;
    match hay {
        Value::String(s) => {
            ctx.step_text(s.units())?;
            let n = text(needle, ctx)?;
            Ok(s.contains(n.as_str()))
        }
        Value::List(l) => {
            for item in &l.items {
                if bases_equals(item, needle, ctx)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Value::Link(l) => Ok(needle.as_str().is_some_and(|n| l.path.contains(n))),
        _ => Ok(false),
    }
}

fn b_contains(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(contains_one(&a[0], &a[1], ctx)?))
}

fn b_contains_all(a: &[Value], ctx: &mut Context<'_>) -> R {
    for n in &a[1..] {
        if !contains_one(&a[0], n, ctx)? {
            return Ok(Value::Boolean(false));
        }
    }
    Ok(Value::Boolean(true))
}

fn b_contains_any(a: &[Value], ctx: &mut Context<'_>) -> R {
    for n in &a[1..] {
        if contains_one(&a[0], n, ctx)? {
            return Ok(Value::Boolean(true));
        }
    }
    Ok(Value::Boolean(false))
}

fn b_starts_with(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(s) = &a[0] else {
        return Ok(Value::Boolean(false));
    };
    let p = text(&a[1], ctx)?;
    Ok(Value::Boolean(s.starts_with(p.as_str())))
}

fn b_ends_with(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(s) = &a[0] else {
        return Ok(Value::Boolean(false));
    };
    let p = text(&a[1], ctx)?;
    Ok(Value::Boolean(s.ends_with(p.as_str())))
}

fn b_lower(a: &[Value], ctx: &mut Context<'_>) -> R {
    match &a[0] {
        Value::String(s) => ctx.text(unicode::to_lower(s)),
        _ => Ok(Value::Null),
    }
}

fn b_upper(a: &[Value], ctx: &mut Context<'_>) -> R {
    match &a[0] {
        Value::String(s) => ctx.text(unicode::to_upper(s)),
        _ => Ok(Value::Null),
    }
}

/// `QChar::toUpper`: the simple mapping (a character whose full mapping is several keeps itself).
fn char_upper(c: char) -> char {
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

fn b_title(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(s) = &a[0] else {
        return Ok(Value::Null);
    };
    let mut start = true;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if (c as u32) <= 0xFFFF && unicode::is_letter(c) {
            out.push(if start { char_upper(c) } else { c });
            start = false;
        } else {
            start = unicode::is_space(c) || c == '-';
            out.push(c);
        }
    }
    ctx.text(out)
}

fn b_trim(a: &[Value], ctx: &mut Context<'_>) -> R {
    match &a[0] {
        Value::String(s) => ctx.text(s.trim().to_owned()),
        _ => Ok(Value::Null),
    }
}

fn b_reverse(a: &[Value], ctx: &mut Context<'_>) -> R {
    match &a[0] {
        Value::String(s) => ctx.text(crate::functions::reverse_text(s)),
        Value::List(l) => {
            let mut items = l.items.clone();
            items.reverse();
            ctx.list(items)
        }
        _ => Ok(Value::Null),
    }
}

fn b_repeat(a: &[Value], ctx: &mut Context<'_>) -> R {
    let (Value::String(s), Value::Number(n)) = (&a[0], &a[1]) else {
        return Ok(Value::Null);
    };
    let n = n.trunc();
    if n.is_nan() || n < 0.0 {
        return Ok(Value::Null);
    }
    let size = s.units() as i64;
    check_size(1, (n.min(1e12) as i64).saturating_mul(size.max(1)))?;
    ctx.text(s.repeat(n as usize))
}

fn b_slice(a: &[Value], ctx: &mut Context<'_>) -> R {
    match &a[0] {
        Value::String(s) => {
            let (from, to) = slice_range(s.units(), a);
            ctx.text(mid16(s, from, to - from).to_owned())
        }
        Value::List(l) => {
            let (from, to) = slice_range(l.items.len(), a);
            ctx.list(l.items[from..to].to_vec())
        }
        _ => Ok(Value::Null),
    }
}

fn b_split(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(s) = &a[0] else {
        return Ok(Value::Null);
    };
    let sep = text(&a[1], ctx)?;
    ctx.step_text(s.units())?;
    let mut parts: Vec<String> = if sep.is_empty() {
        s.chars().map(|c| c.to_string()).collect()
    } else {
        s.split(sep.as_str()).map(str::to_owned).collect()
    };
    check_size(parts.len() as i64, 0)?;
    if let Some(Value::Number(n)) = a.get(2)
        && *n >= 0.0
    {
        let keep = n.min(parts.len() as f64) as usize;
        parts.truncate(keep);
    }
    ctx.list(parts.into_iter().map(Value::string).collect())
}

fn b_replace(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(s) = &a[0] else {
        return Ok(Value::Null);
    };
    let pattern = text(&a[1], ctx)?;
    let with = text(&a[2], ctx)?;
    if pattern.is_empty() {
        return Ok(a[0].clone());
    }
    let count = s.matches(pattern.as_str()).count() as i64;
    let grow = (utf16_len(&with) as i64 - utf16_len(&pattern) as i64).max(0);
    check_size(1, s.units() as i64 + count * grow)?;
    ctx.step_text(s.units())?;
    ctx.text(s.replace(pattern.as_str(), &with))
}

fn b_abs(a: &[Value], _: &mut Context<'_>) -> R {
    Ok(a[0]
        .as_number()
        .map_or(Value::Null, |n| Value::Number(n.abs())))
}
fn b_ceil(a: &[Value], _: &mut Context<'_>) -> R {
    Ok(a[0]
        .as_number()
        .map_or(Value::Null, |n| Value::Number(n.ceil())))
}
fn b_floor(a: &[Value], _: &mut Context<'_>) -> R {
    Ok(a[0]
        .as_number()
        .map_or(Value::Null, |n| Value::Number(n.floor())))
}

fn b_round(a: &[Value], _: &mut Context<'_>) -> R {
    let Value::Number(x) = a[0] else {
        return Ok(Value::Null);
    };
    let digits = match a.get(1) {
        Some(Value::Number(d)) => d.clamp(0.0, 15.0) as i32,
        _ => 0,
    };
    let f = 10f64.powi(digits);
    Ok(Value::Number((x * f).round() / f))
}

fn b_to_fixed(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Number(x) = a[0] else {
        return Ok(Value::Null);
    };
    let digits = match a.get(1) {
        Some(Value::Number(d)) => d.clamp(0.0, 20.0) as usize,
        _ => 0,
    };
    ctx.text(brulion_qt::number_f(x, digits))
}

fn b_date_only(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Date(d) = &a[0] else {
        return Ok(Value::Null);
    };
    Ok(Value::day(d.date_in(ctx.tz())))
}

fn b_format(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Date(d) = &a[0] else {
        return Ok(Value::Null);
    };
    let fmt = text(&a[1], ctx)?;
    ctx.step_text(utf16_len(&fmt))?;
    let out = format_moment(d, &fmt, ctx);
    ctx.text(out)
}

fn b_time(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Date(d) = &a[0] else {
        return Ok(Value::Null);
    };
    let at = d.civil_in(ctx.tz());
    ctx.text(format!(
        "{:02}:{:02}:{:02}",
        at.hour(),
        at.minute(),
        at.second()
    ))
}

fn b_relative(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Date(d) = &a[0] else {
        return Ok(Value::Null);
    };
    let t = relative(d, ctx);
    ctx.text(t)
}

fn b_filter(a: &[Value], ctx: &mut Context<'_>) -> R {
    let (Value::List(l), Value::Function(f)) = (&a[0], &a[1]) else {
        return Ok(Value::Null);
    };
    let mut out = Vec::new();
    for (i, item) in l.items.iter().enumerate() {
        if call_function(f, &[item.clone(), Value::Number(i as f64)], ctx)?.truthy(ctx)? {
            out.push(item.clone());
        }
    }
    ctx.list(out)
}

fn b_map(a: &[Value], ctx: &mut Context<'_>) -> R {
    let (Value::List(l), Value::Function(f)) = (&a[0], &a[1]) else {
        return Ok(Value::Null);
    };
    let mut out = Vec::new();
    let mut kept = Kept::default();
    for (i, item) in l.items.iter().enumerate() {
        let v = call_function(f, &[item.clone(), Value::Number(i as f64)], ctx)?;
        kept.add(&v)?;
        out.push(v);
    }
    ctx.list(out)
}

fn b_reduce(a: &[Value], ctx: &mut Context<'_>) -> R {
    let (Value::List(l), Value::Function(f)) = (&a[0], &a[1]) else {
        return Ok(Value::Null);
    };
    let mut acc = a[2].clone();
    for (i, item) in l.items.iter().enumerate() {
        acc = call_function(f, &[acc, item.clone(), Value::Number(i as f64)], ctx)?;
    }
    Ok(acc)
}

fn flatten_into(
    items: &[Value],
    out: &mut Vec<Value>,
    ctx: &mut Context<'_>,
    depth: i32,
) -> Result<(), EvalError> {
    for v in items {
        ctx.step(1)?;
        match v {
            Value::List(l) if depth < MAX_VALUE_DEPTH => {
                flatten_into(&l.items, out, ctx, depth + 1)?
            }
            v => out.push(v.clone()),
        }
        check_size(out.len() as i64, 0)?;
    }
    Ok(())
}

fn b_flat(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(l) = &a[0] else {
        return Ok(Value::Null);
    };
    let mut out = Vec::new();
    flatten_into(&l.items, &mut out, ctx, 0)?;
    ctx.list(out)
}

fn b_join(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(l) = &a[0] else {
        return Ok(if matches!(a[0], Value::String(_)) {
            a[0].clone()
        } else {
            Value::Null
        });
    };
    let sep = match a.get(1) {
        Some(s) => text(s, ctx)?,
        None => ",".to_owned(),
    };
    let sep_units = utf16_len(&sep) as i64;
    let mut out = String::new();
    let mut chars: i64 = 0;
    for (i, item) in l.items.iter().enumerate() {
        let part = text(item, ctx)?;
        chars += utf16_len(&part) as i64 + sep_units;
        check_size(1, chars)?;
        if i > 0 {
            out += &sep;
        }
        out += &part;
    }
    ctx.text(out)
}

fn b_sort(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(l) = &a[0] else {
        return Ok(Value::Null);
    };
    let mut items = l.items.clone();
    ctx.step(items.len() as i64)?;
    try_sort_by(&mut items, |x, y| Ok(compare(x, y, ctx)?.is_lt()))?;
    ctx.list(items)
}

fn b_unique(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(l) = &a[0] else {
        return Ok(Value::Null);
    };
    let mut out: Vec<Value> = Vec::new();
    for v in &l.items {
        ctx.step(1 + out.len() as i64 / 64)?;
        let mut seen = false;
        for o in &out {
            if bases_equals(o, v, ctx)? {
                seen = true;
                break;
            }
        }
        if !seen {
            out.push(v.clone());
        }
    }
    ctx.list(out)
}

fn links_to(from: &Value, to: &Value, ctx: &mut Context<'_>) -> Result<bool, EvalError> {
    let file = file_of(from, ctx)?;
    let target = path_of(to, ctx)?;
    let Value::Object(f) = &file else {
        return Ok(false);
    };
    let outlinks = f.field("outlinks", ctx)?.unwrap_or_default();
    for l in list_or_empty(&outlinks) {
        let Value::Link(link) = l else { continue };
        let hit = if !target.is_empty() {
            link.path == target
        } else {
            bases_equals(l, to, ctx)?
        };
        if hit {
            return Ok(true);
        }
    }
    Ok(false)
}

fn b_links_to(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(links_to(&a[0], &a[1], ctx)?))
}

fn b_as_link(a: &[Value], ctx: &mut Context<'_>) -> R {
    let path = path_of(&a[0], ctx)?;
    if path.is_empty() {
        return Ok(Value::Null);
    }
    let display = match a.get(1) {
        Some(d) if !d.is_null() => text(d, ctx)?,
        _ => String::new(),
    };
    Ok(Value::link(LinkValue {
        path,
        display,
        resolved: true,
        ..LinkValue::default()
    }))
}

fn b_has_property(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Object(f) = file_of(&a[0], ctx)? else {
        return Ok(Value::Boolean(false));
    };
    let props = f.field("frontmatter", ctx)?.unwrap_or_default();
    let Value::Object(p) = &props else {
        return Ok(Value::Boolean(false));
    };
    let key = canonical_key(&text(&a[1], ctx)?);
    Ok(Value::Boolean(p.field(&key, ctx)?.is_some()))
}

fn b_has_tag(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Object(f) = file_of(&a[0], ctx)? else {
        return Ok(Value::Boolean(false));
    };
    let etags = f.field("etags", ctx)?.unwrap_or_default();
    let tags: Vec<String> = list_or_empty(&etags)
        .iter()
        .filter_map(|t| t.as_str())
        .map(|t| unicode::to_lower(t.strip_prefix('#').unwrap_or(t)))
        .collect();
    for w in &a[1..] {
        let want = unicode::to_lower(text(w, ctx)?.trim());
        let want = want.strip_prefix('#').unwrap_or(&want).to_owned();
        if want.is_empty() {
            continue;
        }
        let prefix = format!("{want}/");
        if tags.iter().any(|t| *t == want || t.starts_with(&prefix)) {
            return Ok(Value::Boolean(true));
        }
    }
    Ok(Value::Boolean(false))
}

fn b_in_folder(a: &[Value], ctx: &mut Context<'_>) -> R {
    let path = path_of(&a[0], ctx)?;
    if path.is_empty() {
        return Ok(Value::Boolean(false));
    }
    let folder = text(&a[1], ctx)?;
    let folder = folder.trim().trim_end_matches('/').trim_start_matches('/');
    if folder.is_empty() {
        return Ok(Value::Boolean(true));
    }
    Ok(Value::Boolean(brulion_qt::starts_with_ignoring_case(
        &path,
        &format!("{folder}/"),
    )))
}

fn b_keys(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Object(o) = &a[0] else {
        return Ok(Value::Null);
    };
    let keys = o.keys(ctx)?.into_iter().map(Value::string).collect();
    ctx.list(keys)
}

fn b_values(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Object(o) = &a[0] else {
        return Ok(Value::Null);
    };
    let mut out = Vec::new();
    for k in o.keys(ctx)? {
        out.push(o.field(&k, ctx)?.unwrap_or_default());
    }
    ctx.list(out)
}

fn b_mean(a: &[Value], _: &mut Context<'_>) -> R {
    let n = numbers_of(&a[0]);
    if n.is_empty() {
        return Ok(Value::Null);
    }
    let mut sum = 0.0;
    for v in &n {
        sum += v;
    }
    Ok(Value::Number(sum / n.len() as f64))
}

fn b_sum(a: &[Value], _: &mut Context<'_>) -> R {
    let mut sum = 0.0;
    for v in numbers_of(&a[0]) {
        sum += v;
    }
    Ok(Value::Number(sum))
}

fn b_list_min(a: &[Value], ctx: &mut Context<'_>) -> R {
    extreme_of(&a[..1], -1, ctx)
}
fn b_list_max(a: &[Value], ctx: &mut Context<'_>) -> R {
    extreme_of(&a[..1], 1, ctx)
}

fn b_median(a: &[Value], _: &mut Context<'_>) -> R {
    let mut n = numbers_of(&a[0]);
    if n.is_empty() {
        return Ok(Value::Null);
    }
    n.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    let mid = n.len() / 2;
    Ok(Value::Number(if n.len() % 2 == 1 {
        n[mid]
    } else {
        (n[mid - 1] + n[mid]) / 2.0
    }))
}

fn b_stddev(a: &[Value], _: &mut Context<'_>) -> R {
    let n = numbers_of(&a[0]);
    if n.is_empty() {
        return Ok(Value::Null);
    }
    let mut mean = 0.0;
    for v in &n {
        mean += v;
    }
    mean /= n.len() as f64;
    let mut sq = 0.0;
    for v in &n {
        sq += (v - mean) * (v - mean);
    }
    Ok(Value::Number((sq / n.len() as f64).sqrt()))
}

fn b_length(a: &[Value], ctx: &mut Context<'_>) -> R {
    b_field(&[a[0].clone(), Value::string("length")], ctx)
}

const fn b(min_args: i32, max_args: i32, call: BuiltinFn) -> Builtin {
    Builtin {
        min_args,
        max_args,
        call,
    }
}

/// A "b:" built-in, or None.
pub fn find_bases_builtin(name: &str) -> Option<Builtin> {
    Some(match name {
        "b:if" => b(2, 3, b_if),
        "b:date" => b(1, 1, b_date),
        "b:duration" => b(1, 1, b_duration),
        "b:file" => b(1, 1, b_file),
        "b:link" => b(1, 2, b_link),
        "b:list" => b(1, 1, b_list),
        "b:max" => b(1, -1, b_max),
        "b:min" => b(1, -1, b_min),
        "b:now" => b(0, 0, b_now),
        "b:today" => b(0, 0, b_today),
        "b:number" => b(1, 1, b_number),
        "b:random" => b(0, 0, b_random),
        "b:escapehtml" => b(1, 1, b_escape_html),
        "b:html" => b(1, 1, b_html),
        "b:image" => b(1, 1, b_image),
        "b:icon" => b(1, 1, b_icon),
        "b:eq" => b(2, 2, b_eq),
        "b:ne" => b(2, 2, b_ne),
        "b:arith" => b(3, 3, b_arith),
        "b:field" => b(2, 2, b_field),
        "b:m:istruthy" => b(1, 1, b_is_truthy),
        "b:m:istype" => b(2, 2, b_is_type),
        "b:m:tostring" => b(1, 1, b_to_string),
        "b:m:isempty" => b(1, 1, b_is_empty),
        "b:m:contains" => b(2, 2, b_contains),
        "b:m:containsall" => b(2, -1, b_contains_all),
        "b:m:containsany" => b(2, -1, b_contains_any),
        "b:m:startswith" => b(2, 2, b_starts_with),
        "b:m:endswith" => b(2, 2, b_ends_with),
        "b:m:lower" => b(1, 1, b_lower),
        "b:m:upper" => b(1, 1, b_upper),
        "b:m:title" => b(1, 1, b_title),
        "b:m:trim" => b(1, 1, b_trim),
        "b:m:reverse" => b(1, 1, b_reverse),
        "b:m:repeat" => b(2, 2, b_repeat),
        "b:m:slice" => b(2, 3, b_slice),
        "b:m:split" => b(2, 3, b_split),
        "b:m:replace" => b(3, 3, b_replace),
        "b:m:abs" => b(1, 1, b_abs),
        "b:m:ceil" => b(1, 1, b_ceil),
        "b:m:floor" => b(1, 1, b_floor),
        "b:m:round" => b(1, 2, b_round),
        "b:m:tofixed" => b(2, 2, b_to_fixed),
        "b:m:date" => b(1, 1, b_date_only),
        "b:m:format" => b(2, 2, b_format),
        "b:m:time" => b(1, 1, b_time),
        "b:m:relative" => b(1, 1, b_relative),
        "b:m:filter" => b(2, 2, b_filter),
        "b:m:map" => b(2, 2, b_map),
        "b:m:reduce" => b(3, 3, b_reduce),
        "b:m:flat" => b(1, 1, b_flat),
        "b:m:join" => b(1, 2, b_join),
        "b:m:sort" => b(1, 1, b_sort),
        "b:m:unique" => b(1, 1, b_unique),
        "b:m:asfile" => b(1, 1, b_file),
        "b:m:linksto" => b(2, 2, b_links_to),
        "b:m:aslink" => b(1, 2, b_as_link),
        "b:m:haslink" => b(2, 2, b_links_to),
        "b:m:hasproperty" => b(2, 2, b_has_property),
        "b:m:hastag" => b(2, -1, b_has_tag),
        "b:m:infolder" => b(2, 2, b_in_folder),
        "b:m:keys" => b(1, 1, b_keys),
        "b:m:values" => b(1, 1, b_values),
        "b:m:mean" | "b:m:average" => b(1, 1, b_mean),
        "b:m:sum" => b(1, 1, b_sum),
        "b:m:min" => b(1, 1, b_list_min),
        "b:m:max" => b(1, 1, b_list_max),
        "b:m:median" => b(1, 1, b_median),
        "b:m:stddev" => b(1, 1, b_stddev),
        "b:m:length" => b(1, 1, b_length),
        _ => return None,
    })
}

/// The Bases type name of a value for `isType()`.
pub fn bases_type_name(value: &Value, ctx: &mut Context<'_>) -> Result<&'static str, EvalError> {
    Ok(match value {
        Value::Null => "null",
        Value::Boolean(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Date(_) => "date",
        Value::Duration(_) => "duration",
        Value::Link(_) => "link",
        Value::List(_) => "list",
        Value::Function(_) => "function",
        Value::Object(_) => {
            if is_file_object(value, ctx)? {
                "file"
            } else {
                "object"
            }
        }
    })
}
