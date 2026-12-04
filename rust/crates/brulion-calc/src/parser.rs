//! The abstract syntax tree and the Pratt parser of calc expressions (`calc/ast_p.h`,
//! `calc/parser_p.h`, `parser.cpp`).
//!
//! Precedence, loosest first: statements (`;`, `name = expr`, `f(x) = expr`) · ternary `?:` · or ·
//! xor · and · not · comparisons (chained: 1 < x <= 3) · conversion `to`/`in`/`na`/`w` · `x as % of
//! y` · `+ -` · `* / mod %(modulo)` and `20% of x` · implicit multiplication (`5 km`, `2 pi`, `2(3)`)
//! · unary `- + !` · `^ **` (right-assoc.) · postfix `! %` and superscripts (`m²`) · `√`.

use brulion_util::unicode::{eq_ignore_case, to_lower};

use crate::errors::{CalcError, CalcErrorCode};
use crate::lexer::{Token, TokenKind, is_of_word, is_operator_word};
use crate::numbers::{currency_code, strip_inline_markup};
use crate::units::find_quantity_unit;
use crate::util::to_nfc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Number,
    String,
    /// A variable, constant, unit, currency or aggregate word.
    Ident,
    Negate,
    Plus,
    Not,
    Sqrt,
    Factorial,
    Percent,
    Add,
    Sub,
    Mul,
    /// Juxtaposition: `5 km`, `2 pi`, `2(3)`.
    ImplicitMul,
    Div,
    Mod,
    /// a ^ b, a ** b, a² (a superscript: children[1] is a Number).
    Pow,
    And,
    Or,
    Xor,
    /// A chained comparison: children = operands, `ops` = operators.
    Compare,
    Ternary,
    /// `text` = the function's name, children = the arguments.
    Call,
    List,
    /// a to <unit expression>.
    Convert,
    /// 20% of x (`text` = the word as written: of, z, od).
    PercentOf,
    /// x as % of y.
    AsPercentOf,
    /// `text` = the symbol written before a number: $12, €5, PLN 12.
    CurrencyPrefix,
    /// `text` = the symbol written alone or after a number: 12 €, $.
    CurrencyUnit,
    /// A table reference, `ref_index` into ParsedProgram::refs.
    Ref,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompareOp {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

/// Left-associative binary operators whose chains (`1 + 2 - 3 + …`) are evaluated iteratively
/// along the left spine, so a long line of terms is not a deep recursion.
pub(crate) fn is_left_chain(kind: NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::Add
            | NodeKind::Sub
            | NodeKind::Mul
            | NodeKind::ImplicitMul
            | NodeKind::Div
            | NodeKind::Mod
    )
}

#[derive(Debug)]
pub(crate) struct Node {
    pub kind: NodeKind,
    pub number: f64,
    pub text: String,
    pub children: Vec<Node>,
    pub ops: Vec<CompareOp>,
    pub ref_index: usize,
    /// A Call written like `round(2,5)` (see the lexer).
    pub ambiguous_comma: bool,
    /// The evaluation recursion depth of the subtree (bounded by the parser): like its height,
    /// but the left operand of a left-associative chain does not count.
    pub depth: i32,
}

impl Drop for Node {
    /// Iterative: a chain of thousands of terms is thousands of nodes deep.
    fn drop(&mut self) {
        let mut pending = std::mem::take(&mut self.children);
        while let Some(mut node) = pending.pop() {
            pending.append(&mut node.children);
        }
    }
}

/// A number literal, possibly signed (`5`, `-5`): the left side of a quantity ("5 a") and of
/// mathjs' "rule 2" (`1/2 kg`).
pub(crate) fn is_number_literal(node: &Node) -> bool {
    match node.kind {
        NodeKind::Negate | NodeKind::Plus => node
            .children
            .first()
            .is_some_and(|c| c.kind == NodeKind::Number),
        kind => kind == NodeKind::Number,
    }
}

/// A user-defined function: `brutto(netto) = netto * 1,23`.
#[derive(Debug)]
pub struct FunctionDef {
    pub name: String,
    pub params: Vec<String>,
    pub(crate) body: Node,
}

/// A table reference found in a formula (tables only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TableRef {
    pub kind: RefKind,
    /// The 0-based data row (row 1 = the first row under the header).
    pub row1: i32,
    pub col1: i32,
    /// i32::MAX for whole-column ranges ("B:B").
    pub row2: i32,
    pub col2: i32,
    pub direction: Direction,
    /// As written ("A1", "A1:B3", "[Cena]", "above").
    pub text: String,
    /// Cell and Range: the byte offset in the parsed source.
    pub pos: usize,
    /// Cell and Range: the byte length in the parsed source.
    pub length: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RefKind {
    Cell,
    Range,
    Header,
    Direction,
    /// `REF!`: what a reference to a deleted row or column becomes.
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Above,
    Below,
    Left,
    Right,
}

impl TableRef {
    fn new(kind: RefKind, text: String) -> Self {
        TableRef {
            kind,
            row1: 0,
            col1: 0,
            row2: 0,
            col2: 0,
            direction: Direction::Above,
            text,
            pos: 0,
            length: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatementKind {
    Expression,
    Assignment,
    FunctionDefinition,
}

/// One statement of a line (statements are separated by ';').
#[derive(Debug)]
pub(crate) struct Statement {
    pub kind: StatementKind,
    pub name: String,
    pub params: Vec<String>,
    pub expr: Option<Node>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ParseOptions {
    /// Allow `name = expr`, `f(x) = expr` and several statements separated by ';'. When off
    /// (table formulas) a single expression is parsed and `=` compares.
    pub statements: bool,
    /// Recognise table references: A1, A1:B3, A:C, [Header], above/below/left/right.
    pub table_refs: bool,
    /// Normalised column headers for [Header] references.
    pub headers: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct ParsedProgram {
    pub statements: Vec<Statement>,
    pub refs: Vec<TableRef>,
    pub error: CalcError,
}

/// The deepest nesting of the recursive descent (brackets, unary chains, right-assoc. powers).
const MAX_PARSE_DEPTH: i32 = 200;
/// The deepest AST allowed (Node::depth: bounds the evaluator's recursion).
const MAX_AST_DEPTH: i32 = 500;

const TERNARY_BP: i32 = 5;
const OR_BP: i32 = 10;
const XOR_BP: i32 = 12;
const AND_BP: i32 = 14;
const NOT_BP: i32 = 16;
const COMPARE_BP: i32 = 20;
const CONVERT_BP: i32 = 25;
const AS_PERCENT_BP: i32 = 27;
const ADDITIVE_BP: i32 = 30;
const MULTIPLICATIVE_BP: i32 = 40;
const IMPLICIT_BP: i32 = 45;
const UNARY_BP: i32 = 50;
const POWER_BP: i32 = 60;
const POSTFIX_BP: i32 = 70;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Infix {
    None,
    Binary,
    Postfix,
    Compare,
    Ternary,
    Convert,
    PercentOf,
    AsPercentOf,
    Implicit,
}

#[derive(Debug, Clone, Copy)]
struct InfixRule {
    kind: Infix,
    node: NodeKind,
    lbp: i32,
    right_assoc: bool,
}

impl InfixRule {
    const NONE: InfixRule = InfixRule {
        kind: Infix::None,
        node: NodeKind::Add,
        lbp: 0,
        right_assoc: false,
    };
    const IMPLICIT: InfixRule = InfixRule {
        kind: Infix::Implicit,
        node: NodeKind::ImplicitMul,
        lbp: IMPLICIT_BP,
        right_assoc: false,
    };

    const fn new(kind: Infix, node: NodeKind, lbp: i32) -> Self {
        InfixRule {
            kind,
            node,
            lbp,
            right_assoc: false,
        }
    }
}

fn compare_op(t: Option<&Token>) -> Option<CompareOp> {
    let t = t?;
    if t.kind != TokenKind::Operator {
        return None;
    }
    Some(match t.text.as_str() {
        "==" | "=" => CompareOp::Equal,
        "!=" => CompareOp::NotEqual,
        "<" => CompareOp::Less,
        "<=" => CompareOp::LessEqual,
        ">" => CompareOp::Greater,
        ">=" => CompareOp::GreaterEqual,
        _ => return None,
    })
}

fn is_upper_letters(s: &str, max_length: usize) -> bool {
    !s.is_empty() && s.len() <= max_length && s.bytes().all(|b| b.is_ascii_uppercase())
}

/// `^[A-Z]{1,3}[1-9]\d{0,8}$` → (row, column), both 0-based.
fn parse_cell_ref(s: &str) -> Option<(i32, i32)> {
    let letters = s.bytes().take_while(u8::is_ascii_uppercase).count();
    let digits = &s[letters..];
    if !(1..=3).contains(&letters)
        || digits.is_empty()
        || digits.len() > 9
        || digits.starts_with('0')
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((
        digits.parse::<i32>().ok()? - 1,
        column_index_of(&s[..letters]),
    ))
}

fn direction_word(word: &str) -> Option<Direction> {
    match to_lower(word).as_str() {
        "above" | "powyżej" => Some(Direction::Above),
        "below" | "poniżej" => Some(Direction::Below),
        "left" => Some(Direction::Left),
        "right" => Some(Direction::Right),
        _ => None,
    }
}

struct Parser<'a> {
    tokens: &'a [Token],
    source: &'a str,
    options: &'a ParseOptions,
    pos: usize,
    depth: i32,
    /// Open `?` per bracket level: their ':' is not a range.
    ternaries: Vec<i32>,
    refs: Vec<TableRef>,
    error: CalcError,
}

impl<'a> Parser<'a> {
    fn run(mut self) -> ParsedProgram {
        let mut program = ParsedProgram::default();
        while !self.at_end() && !self.error.is_error() {
            let statement = self.parse_statement();
            if self.error.is_error() {
                break;
            }
            program.statements.push(statement);
            if self.options.statements && self.peek_kind(TokenKind::Semicolon, 0) {
                self.pos += 1;
                continue;
            }
            if let Some(t) = self.peek(0) {
                self.fail_unexpected(t);
            }
            break;
        }
        program.refs = std::mem::take(&mut self.refs);
        program.error = std::mem::take(&mut self.error);
        if program.error.is_error() {
            program.statements.clear();
        }
        program
    }

    // --- token access -------------------------------------------------------------------

    fn peek(&self, offset: usize) -> Option<&'a Token> {
        self.tokens.get(self.pos + offset)
    }

    fn at_end(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    fn peek_kind(&self, kind: TokenKind, offset: usize) -> bool {
        self.peek(offset).is_some_and(|t| t.kind == kind)
    }

    fn peek_operator(&self, op: &str, offset: usize) -> bool {
        self.peek(offset).is_some_and(|t| t.is_operator(op))
    }

    fn source_text(&self, t: &Token) -> String {
        self.source.get(t.pos..t.end()).unwrap_or("").to_string()
    }

    // --- errors ---------------------------------------------------------------------------

    fn fail(&mut self, code: CalcErrorCode, arg: &str) -> Option<Node> {
        if !self.error.is_error() {
            self.error = CalcError::new(code, arg);
        }
        None
    }

    fn fail_unexpected(&mut self, t: &Token) -> Option<Node> {
        if t.kind == TokenKind::Operator {
            return self.fail(CalcErrorCode::UnexpectedOperator, &t.text.clone());
        }
        let text = self.source_text(t);
        self.fail(CalcErrorCode::UnexpectedPart, &text)
    }

    // --- node construction -------------------------------------------------------------------

    fn make(&mut self, kind: NodeKind, children: Vec<Node>) -> Option<Node> {
        let mut depth = children.iter().map(|c| c.depth).max().unwrap_or(0) + 1;
        if is_left_chain(kind) && children.len() == 2 && is_left_chain(children[0].kind) {
            depth = children[0].depth.max(children[1].depth + 1); // evaluated in a loop
        }
        if depth > MAX_AST_DEPTH {
            return self.fail(CalcErrorCode::TooComplex, "");
        }
        Some(Node {
            kind,
            number: 0.0,
            text: String::new(),
            children,
            ops: Vec::new(),
            ref_index: 0,
            ambiguous_comma: false,
            depth,
        })
    }

    fn make_leaf(&mut self, kind: NodeKind, text: String, number: f64) -> Option<Node> {
        let mut node = self.make(kind, Vec::new())?;
        node.text = text;
        node.number = number;
        Some(node)
    }

    fn make_unary(&mut self, kind: NodeKind, child: Option<Node>) -> Option<Node> {
        let child = child?;
        self.make(kind, vec![child])
    }

    fn make_binary(&mut self, kind: NodeKind, a: Option<Node>, b: Option<Node>) -> Option<Node> {
        let (a, b) = (a?, b?);
        self.make(kind, vec![a, b])
    }

    fn with_text(node: Option<Node>, text: &str, number: f64) -> Option<Node> {
        node.map(|mut n| {
            n.text = text.to_string();
            n.number = number;
            n
        })
    }

    // --- statements -------------------------------------------------------------------

    fn parse_statement(&mut self) -> Statement {
        let mut s = Statement {
            kind: StatementKind::Expression,
            name: String::new(),
            params: Vec::new(),
            expr: None,
        };
        if self.options.statements && self.peek_kind(TokenKind::Ident, 0) {
            let mut head = 0; // the tokens before the expression: `name =` or `name(params) =`
            if self.peek_operator("=", 1) {
                s.kind = StatementKind::Assignment;
                head = 2;
            } else if let Some(params) = self.function_definition_params() {
                s.kind = StatementKind::FunctionDefinition;
                head = 4 + (2 * params.len()).saturating_sub(1); // name ( params ) =
                s.params = params;
            }
            if head > 0 {
                s.name = self.peek(0).map(|t| t.text.clone()).unwrap_or_default();
                if is_operator_word(&s.name) {
                    let name = s.name.clone();
                    self.fail(CalcErrorCode::CannotAssign, &name);
                    return s;
                }
                self.pos += head;
            }
        }
        s.expr = self.parse_expression(0);
        s
    }

    /// `name(a, b) =` at the current position: the parameter names.
    fn function_definition_params(&self) -> Option<Vec<String>> {
        if !self.peek_kind(TokenKind::LParen, 1) {
            return None;
        }
        let mut params = Vec::new();
        let mut i = 2; // after `name (`
        if !self.peek_kind(TokenKind::RParen, i) {
            loop {
                if !self.peek_kind(TokenKind::Ident, i) {
                    return None;
                }
                params.push(self.peek(i)?.text.clone());
                i += 1;
                if !self.peek_kind(TokenKind::Comma, i) && !self.peek_kind(TokenKind::Semicolon, i)
                {
                    break;
                }
                i += 1;
            }
        }
        if !self.peek_kind(TokenKind::RParen, i) || !self.peek_operator("=", i + 1) {
            return None;
        }
        Some(params)
    }

    // --- expressions ----------------------------------------------------------------------

    fn parse_expression(&mut self, min_bp: i32) -> Option<Node> {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            self.depth -= 1;
            return self.fail(CalcErrorCode::TooComplex, "");
        }
        let mut left = self.parse_prefix();
        if min_bp < IMPLICIT_BP {
            left = self.fold_number_divisions(left);
        }
        while left.is_some() && !self.error.is_error() {
            let rule = self.infix_rule(0);
            if rule.kind == Infix::None || rule.lbp <= min_bp {
                break;
            }
            left = self.parse_infix(left, rule);
        }
        self.depth -= 1;
        if self.error.is_error() { None } else { left }
    }

    /// mathjs' "rule 2": in `number / number factor` the division binds before the implicit
    /// multiplication, so `1/2 kg` is (1/2)·kg, while `100 km / 2 h` stays (100 km)/(2 h).
    fn fold_number_divisions(&mut self, mut left: Option<Node>) -> Option<Node> {
        let mut last_is_literal = left.as_ref().is_some_and(is_number_literal);
        while left.is_some()
            && last_is_literal
            && self.peek_operator("/", 0)
            && self.peek_kind(TokenKind::Number, 1)
            && self.infix_rule(2).kind == Infix::Implicit
        {
            self.pos += 1; // '/'
            let divisor = self.parse_prefix()?;
            last_is_literal = is_number_literal(&divisor);
            left = self.make_binary(NodeKind::Div, left, Some(divisor));
        }
        left
    }

    fn starts_operand(&self, t: Option<&Token>) -> bool {
        let Some(t) = t else { return false };
        match t.kind {
            TokenKind::Number
            | TokenKind::String
            | TokenKind::LParen
            | TokenKind::LBracket
            | TokenKind::Currency => true,
            TokenKind::Ident => !is_operator_word(&t.text),
            TokenKind::Operator => t.text == "√",
            _ => false,
        }
    }

    /// A unit or currency name follows (`5 km in mi`, `na PLN`).
    fn starts_unit(&self, t: Option<&Token>) -> bool {
        let Some(t) = t else { return false };
        t.kind == TokenKind::Currency
            || (t.kind == TokenKind::Ident
                && (find_quantity_unit(&t.text).is_some() || !currency_code(&t.text).is_empty()))
    }

    /// How the token `at` positions ahead continues an expression.
    fn infix_rule(&self, at: usize) -> InfixRule {
        let Some(t) = self.peek(at) else {
            return InfixRule::NONE;
        };
        match t.kind {
            TokenKind::Operator => self.operator_rule(t, at),
            TokenKind::Superscript => InfixRule::new(Infix::Postfix, NodeKind::Pow, POSTFIX_BP),
            TokenKind::Ident => self.word_rule(t, at),
            TokenKind::LParen | TokenKind::Currency => InfixRule::IMPLICIT,
            // `0,5 [Cena]` (a list literal is never a factor)
            TokenKind::LBracket if self.header_at(self.pos + at).is_some() => InfixRule::IMPLICIT,
            _ => InfixRule::NONE,
        }
    }

    fn operator_rule(&self, t: &Token, at: usize) -> InfixRule {
        match t.text.as_str() {
            "+" => InfixRule::new(Infix::Binary, NodeKind::Add, ADDITIVE_BP),
            "-" => InfixRule::new(Infix::Binary, NodeKind::Sub, ADDITIVE_BP),
            "*" => InfixRule::new(Infix::Binary, NodeKind::Mul, MULTIPLICATIVE_BP),
            "/" => InfixRule::new(Infix::Binary, NodeKind::Div, MULTIPLICATIVE_BP),
            "^" => InfixRule {
                right_assoc: true,
                ..InfixRule::new(Infix::Binary, NodeKind::Pow, POWER_BP)
            },
            "%" => {
                let next = self.peek(at + 1);
                if self.starts_operand(next)
                    && !next.is_some_and(|n| n.kind == TokenKind::Ident && is_of_word(&n.text))
                {
                    InfixRule::new(Infix::Binary, NodeKind::Mod, MULTIPLICATIVE_BP)
                } else {
                    InfixRule::new(Infix::Postfix, NodeKind::Percent, POSTFIX_BP)
                }
            }
            "!" => InfixRule::new(Infix::Postfix, NodeKind::Factorial, POSTFIX_BP),
            "and" => InfixRule::new(Infix::Binary, NodeKind::And, AND_BP),
            "or" => InfixRule::new(Infix::Binary, NodeKind::Or, OR_BP),
            "?" => InfixRule {
                right_assoc: true,
                ..InfixRule::new(Infix::Ternary, NodeKind::Ternary, TERNARY_BP)
            },
            "√" => InfixRule::IMPLICIT,
            _ if compare_op(Some(t)).is_some() => {
                InfixRule::new(Infix::Compare, NodeKind::Compare, COMPARE_BP)
            }
            _ => InfixRule::NONE,
        }
    }

    fn word_rule(&self, t: &Token, at: usize) -> InfixRule {
        let lower = to_lower(&t.text);
        match lower.as_str() {
            "to" => return InfixRule::new(Infix::Convert, NodeKind::Convert, CONVERT_BP),
            "mod" => return InfixRule::new(Infix::Binary, NodeKind::Mod, MULTIPLICATIVE_BP),
            "and" => return InfixRule::new(Infix::Binary, NodeKind::And, AND_BP),
            "or" => return InfixRule::new(Infix::Binary, NodeKind::Or, OR_BP),
            "xor" => return InfixRule::new(Infix::Binary, NodeKind::Xor, XOR_BP),
            "not" => return InfixRule::NONE,
            _ => {}
        }
        if lower == "in" || t.text == "na" || t.text == "w" {
            return if self.starts_unit(self.peek(at + 1)) {
                InfixRule::new(Infix::Convert, NodeKind::Convert, CONVERT_BP)
            } else {
                InfixRule::IMPLICIT
            };
        }
        if is_of_word(&t.text) {
            let next = self.peek(at + 1);
            let operand = self.starts_operand(next)
                || next.is_some_and(|n| n.is_operator("-") || n.is_operator("+"));
            return if operand {
                InfixRule::new(Infix::PercentOf, NodeKind::PercentOf, MULTIPLICATIVE_BP)
            } else {
                InfixRule::IMPLICIT
            };
        }
        if (lower == "as" || t.text == "jako")
            && self.peek_operator("%", at + 1)
            && self
                .peek(at + 2)
                .is_some_and(|of| of.kind == TokenKind::Ident && is_of_word(&of.text))
        {
            return InfixRule::new(Infix::AsPercentOf, NodeKind::AsPercentOf, AS_PERCENT_BP);
        }
        InfixRule::IMPLICIT
    }

    fn parse_infix(&mut self, left: Option<Node>, rule: InfixRule) -> Option<Node> {
        match rule.kind {
            Infix::Binary => {
                self.pos += 1;
                let right = self.parse_expression(if rule.right_assoc {
                    rule.lbp - 1
                } else {
                    rule.lbp
                });
                self.make_binary(rule.node, left, right)
            }
            Infix::Postfix => {
                let t = &self.tokens[self.pos];
                self.pos += 1;
                if t.kind == TokenKind::Superscript {
                    let exponent = self.make_leaf(NodeKind::Number, String::new(), t.number);
                    return self.make_binary(NodeKind::Pow, left, exponent);
                }
                self.make_unary(rule.node, left)
            }
            Infix::Compare => self.parse_comparison(left),
            Infix::Ternary => self.parse_ternary(left),
            Infix::Convert => {
                self.pos += 1;
                let right = self.parse_expression(CONVERT_BP);
                self.make_binary(NodeKind::Convert, left, right)
            }
            Infix::PercentOf => {
                let word = self.source_text(&self.tokens[self.pos]); // for the error of `5 z 10`
                self.pos += 1;
                let right = self.parse_expression(MULTIPLICATIVE_BP);
                let node = self.make_binary(NodeKind::PercentOf, left, right);
                Self::with_text(node, &word, 0.0)
            }
            Infix::AsPercentOf => {
                self.pos += 3; // as % of
                let right = self.parse_expression(AS_PERCENT_BP);
                self.make_binary(NodeKind::AsPercentOf, left, right)
            }
            Infix::Implicit => {
                let right = self.parse_expression(IMPLICIT_BP);
                self.make_binary(NodeKind::ImplicitMul, left, right)
            }
            Infix::None => left,
        }
    }

    fn parse_comparison(&mut self, left: Option<Node>) -> Option<Node> {
        let mut operands = vec![left?];
        let mut ops = Vec::new();
        while let Some(op) = compare_op(self.peek(0)) {
            self.pos += 1;
            let right = self.parse_expression(COMPARE_BP)?;
            ops.push(op);
            operands.push(right);
        }
        let mut node = self.make(NodeKind::Compare, operands)?;
        node.ops = ops;
        Some(node)
    }

    fn parse_ternary(&mut self, condition: Option<Node>) -> Option<Node> {
        self.pos += 1; // ?
        if let Some(last) = self.ternaries.last_mut() {
            *last += 1;
        }
        let then = self.parse_expression(0);
        if let Some(last) = self.ternaries.last_mut() {
            *last -= 1;
        }
        let then = then?;
        if !self.peek_operator(":", 0) {
            return match self.peek(0) {
                None => self.fail(CalcErrorCode::UnexpectedEnd, ""),
                Some(t) => self.fail_unexpected(t),
            };
        }
        self.pos += 1;
        let otherwise = self.parse_expression(TERNARY_BP - 1)?;
        self.make(NodeKind::Ternary, vec![condition?, then, otherwise])
    }

    fn parse_prefix(&mut self) -> Option<Node> {
        let Some(t) = self.peek(0) else {
            return self.fail(CalcErrorCode::UnexpectedEnd, "");
        };
        match t.kind {
            TokenKind::Number => {
                self.pos += 1;
                if !t.number.is_finite() {
                    return self.fail(CalcErrorCode::TooBig, "");
                }
                self.make_leaf(NodeKind::Number, t.text.clone(), t.number)
            }
            TokenKind::String => {
                self.pos += 1;
                if t.unterminated {
                    return self.fail(CalcErrorCode::UnterminatedString, "");
                }
                self.make_leaf(NodeKind::String, t.text.clone(), 0.0)
            }
            TokenKind::Ident => self.parse_identifier(),
            TokenKind::LParen => self.parse_group(),
            TokenKind::LBracket => self.parse_bracket(),
            TokenKind::Currency => {
                self.pos += 1;
                let next = self.peek(0);
                if self.starts_operand(next) && next.is_some_and(|n| n.kind != TokenKind::Currency)
                {
                    let inner = self.parse_expression(IMPLICIT_BP);
                    let node = self.make_unary(NodeKind::CurrencyPrefix, inner);
                    return Self::with_text(node, &t.text, 0.0);
                }
                self.make_leaf(NodeKind::CurrencyUnit, t.text.clone(), 0.0)
            }
            TokenKind::Operator => self.parse_prefix_operator(t),
            _ => self.fail_unexpected(t),
        }
    }

    fn parse_prefix_operator(&mut self, t: &Token) -> Option<Node> {
        match t.text.as_str() {
            "-" | "+" | "!" => {
                self.pos += 1;
                let kind = match t.text.as_str() {
                    "-" => NodeKind::Negate,
                    "+" => NodeKind::Plus,
                    _ => NodeKind::Not,
                };
                let inner = self.parse_expression(UNARY_BP);
                self.make_unary(kind, inner)
            }
            "√" => {
                self.pos += 1;
                let inner = self.parse_expression(POSTFIX_BP);
                self.make_unary(NodeKind::Sqrt, inner)
            }
            _ => self.fail_unexpected(t),
        }
    }

    fn parse_group(&mut self) -> Option<Node> {
        self.pos += 1; // (
        self.ternaries.push(0);
        let inner = self.parse_expression(0);
        self.ternaries.pop();
        let inner = inner?;
        if !self.peek_kind(TokenKind::RParen, 0) {
            return self.fail(CalcErrorCode::ParenExpected, ")");
        }
        self.pos += 1;
        Some(inner)
    }

    fn parse_identifier(&mut self) -> Option<Node> {
        let t = self.peek(0)?;
        if self.options.table_refs {
            let reference = self.parse_table_ref();
            if reference.is_some() || self.error.is_error() {
                return reference;
            }
        }
        if eq_ignore_case(&t.text, "not") {
            self.pos += 1;
            let inner = self.parse_expression(NOT_BP);
            return self.make_unary(NodeKind::Not, inner);
        }
        if self.peek_kind(TokenKind::LParen, 1) {
            // a call, also of operator words: mod(10, 3)
            self.pos += 1;
            return self.parse_call(&t.text);
        }
        if is_operator_word(&t.text) {
            return self.fail_unexpected(t);
        }
        if !currency_code(&t.text).is_empty() && self.peek_kind(TokenKind::Number, 1) {
            self.pos += 1; // "PLN 12": a prefix currency code (a variable of that name wins at evaluation)
            let inner = self.parse_expression(IMPLICIT_BP);
            let node = self.make_unary(NodeKind::CurrencyPrefix, inner);
            return Self::with_text(node, &t.text, 1.0);
        }
        self.pos += 1;
        self.make_leaf(NodeKind::Ident, t.text.clone(), 0.0)
    }

    /// The items of a call or list after its opening bracket: expressions separated by ',' or
    /// ';' up to the `close` bracket.
    fn parse_items(&mut self, close: TokenKind) -> Vec<Node> {
        self.ternaries.push(0);
        let mut items = Vec::new();
        if self.peek_kind(close, 0) {
            self.pos += 1;
        } else {
            while let Some(item) = self.parse_expression(0) {
                items.push(item);
                if self.peek_kind(TokenKind::Comma, 0) || self.peek_kind(TokenKind::Semicolon, 0) {
                    self.pos += 1;
                    continue;
                }
                if self.peek_kind(close, 0) {
                    self.pos += 1;
                } else if let Some(t) = self.peek(0) {
                    self.fail_unexpected(t);
                } else if close == TokenKind::RParen {
                    self.fail(CalcErrorCode::ParenExpected, ")");
                } else {
                    self.fail(CalcErrorCode::ParenExpected, "]");
                }
                break;
            }
        }
        self.ternaries.pop();
        items
    }

    fn parse_call(&mut self, name: &str) -> Option<Node> {
        let ambiguous = self.peek(0).is_some_and(|t| t.ambiguous_comma);
        self.pos += 1; // (
        let args = self.parse_items(TokenKind::RParen);
        if self.error.is_error() {
            return None;
        }
        let mut node = self.make(NodeKind::Call, args)?;
        node.text = name.to_string();
        node.ambiguous_comma = ambiguous;
        Some(node)
    }

    fn parse_bracket(&mut self) -> Option<Node> {
        if let Some(header) = self.parse_header_ref() {
            return Some(header);
        }
        self.pos += 1; // [
        let items = self.parse_items(TokenKind::RBracket);
        if self.error.is_error() {
            return None;
        }
        self.make(NodeKind::List, items)
    }

    // --- table references -------------------------------------------------------------------

    fn ref_node(&mut self, reference: TableRef) -> Option<Node> {
        let mut node = self.make_leaf(NodeKind::Ref, reference.text.clone(), 0.0)?;
        node.ref_index = self.refs.len();
        self.refs.push(reference);
        Some(node)
    }

    fn range_colon_follows(&self) -> bool {
        self.peek_operator(":", 1)
            && self.ternaries.last() == Some(&0)
            && self.peek_kind(TokenKind::Ident, 2)
    }

    /// A1, A1:B3, A:C, above/below/left/right at the current identifier; None if none.
    fn parse_table_ref(&mut self) -> Option<Node> {
        let t = self.peek(0)?;
        if self.peek_kind(TokenKind::LParen, 1) {
            return None; // a function call (LOG10(…))
        }
        if t.text == "REF" && self.peek_operator("!", 1) {
            self.pos += 2;
            return self.ref_node(TableRef::new(RefKind::Deleted, format!("{}!", t.text)));
        }
        if let Some((row, col)) = parse_cell_ref(&t.text) {
            let last = if self.range_colon_follows() {
                self.peek(2)
            } else {
                None
            };
            if let Some(last) = last
                && let Some((row2, col2)) = parse_cell_ref(&last.text)
            {
                self.pos += 3;
                let mut r = TableRef::new(RefKind::Range, format!("{}:{}", t.text, last.text));
                (r.row1, r.col1, r.row2, r.col2) = (row, col, row2, col2);
                (r.pos, r.length) = (t.pos, last.end() - t.pos);
                return self.ref_node(r);
            }
            self.pos += 1;
            let mut r = TableRef::new(RefKind::Cell, t.text.clone());
            (r.row1, r.col1, r.row2, r.col2) = (row, col, row, col);
            (r.pos, r.length) = (t.pos, t.length);
            return self.ref_node(r);
        }
        if is_upper_letters(&t.text, 3)
            && self.range_colon_follows()
            && self
                .peek(2)
                .is_some_and(|last| is_upper_letters(&last.text, 3))
        {
            let last = self.peek(2)?;
            self.pos += 3;
            let mut r = TableRef::new(RefKind::Range, format!("{}:{}", t.text, last.text));
            (r.col1, r.row2, r.col2) = (
                column_index_of(&t.text),
                i32::MAX,
                column_index_of(&last.text),
            );
            (r.pos, r.length) = (t.pos, last.end() - t.pos);
            return self.ref_node(r);
        }
        if let Some(direction) = direction_word(&t.text) {
            self.pos += 1;
            let mut r = TableRef::new(RefKind::Direction, t.text.clone());
            r.direction = direction;
            return self.ref_node(r);
        }
        None
    }

    /// The `[` at token index `open` starts a [Header] naming a column (headers may contain
    /// brackets: "[Ilość [szt]]"): the index of its closing ']' and the column.
    fn header_at(&self, open: usize) -> Option<(usize, i32)> {
        if !self.options.table_refs {
            return None;
        }
        let mut depth = 0;
        for i in open..self.tokens.len() {
            match self.tokens[i].kind {
                TokenKind::LBracket => depth += 1,
                TokenKind::RBracket => {
                    depth -= 1;
                    if depth == 0 {
                        let from = self.tokens[open].end();
                        let name = normalize_header(
                            self.source.get(from..self.tokens[i].pos).unwrap_or(""),
                        );
                        if name.is_empty() {
                            return None;
                        }
                        let column = self.options.headers.iter().position(|h| *h == name)?;
                        return Some((i, column as i32));
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// [Header] at the current token.
    fn parse_header_ref(&mut self) -> Option<Node> {
        let (close, column) = self.header_at(self.pos)?;
        let open = &self.tokens[self.pos];
        let close_token = &self.tokens[close];
        let text = self
            .source
            .get(open.pos..close_token.end())
            .unwrap_or("")
            .to_string();
        self.pos = close + 1;
        let mut r = TableRef::new(RefKind::Header, text);
        (r.col1, r.col2) = (column, column);
        self.ref_node(r)
    }
}

/// The tokens of one line parsed. `source` is the lexed text (for error messages and headers).
pub(crate) fn parse_program(
    tokens: &[Token],
    source: &str,
    options: &ParseOptions,
) -> ParsedProgram {
    Parser {
        tokens,
        source,
        options,
        pos: 0,
        depth: 0,
        ternaries: vec![0],
        refs: Vec::new(),
        error: CalcError::default(),
    }
    .run()
}

/// Header text as [Header] references match it: inline markup stripped, NFC, white space
/// collapsed, lower case.
pub fn normalize_header(header: &str) -> String {
    let stripped = strip_inline_markup(header);
    let nfc = to_nfc(&stripped);
    to_lower(&nfc.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The 0-based column index of spreadsheet letters ("A" → 0, "AA" → 26).
pub fn column_index_of(letters: &str) -> i32 {
    letters.chars().fold(0i32, |n, c| {
        n.saturating_mul(26)
            .saturating_add(c.to_ascii_uppercase() as i32 - 'A' as i32 + 1)
    }) - 1
}
