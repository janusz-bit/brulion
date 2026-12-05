//! The parsed form of a query and of an expression (ast_p.h).

use std::rc::Rc;

use crate::value::Value;

pub type ExprPtr = Rc<Expr>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExprKind {
    /// `value`
    #[default]
    Literal,
    /// `[[target]]` written in the query: `name` the target, `value` the display (a string, or
    /// null), `raw` the subpath, `params` ["embed"] for `![[…]]`.
    Link,
    /// `name` (canonical)
    Variable,
    /// args[0].name
    Field,
    /// args[0][args[1]]
    Index,
    /// `name`: "-" or "!"
    Unary,
    /// args[0] name args[1]; name: + - * / % = != < <= > >= and or
    Binary,
    /// `name`(args…)
    Call,
    /// [args…]
    List,
    /// (params) => args[0]
    Lambda,
    /// date(today) and friends: `name` the word
    DateWord,
}

#[derive(Debug, Clone, Default)]
pub struct Expr {
    pub kind: ExprKind,
    pub value: Value,
    pub name: String,
    pub raw: String,
    pub params: Vec<String>,
    pub args: Vec<ExprPtr>,
    /// The expression as written (set on the outermost node of a chain only).
    pub text: String,
    /// Levels from this node down to its deepest leaf.
    pub depth: i32,
}

impl Expr {
    pub fn new(kind: ExprKind) -> Self {
        Expr {
            kind,
            depth: 1,
            ..Expr::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Tag,
    Folder,
    Link,
    Outgoing,
    Current,
    And,
    Or,
    Not,
}

#[derive(Debug, Clone)]
pub struct Source {
    pub kind: SourceKind,
    /// tag (lower-case, no '#'), folder / file path, link target
    pub value: String,
    pub a: Option<Rc<Source>>,
    pub b: Option<Rc<Source>>,
    pub depth: i32,
}

#[derive(Debug, Clone)]
pub struct SortKey {
    pub expr: ExprPtr,
    pub descending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    Where,
    Sort,
    GroupBy,
    Flatten,
    Limit,
}

#[derive(Debug, Clone)]
pub struct Command {
    pub kind: CommandKind,
    /// Where, GroupBy, Flatten
    pub expr: Option<ExprPtr>,
    /// GroupBy / Flatten: the `AS` name, else the expression's text
    pub name: String,
    pub sort: Vec<SortKey>,
    pub limit: i32,
    /// 1-based line of the command
    pub line: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueryType {
    #[default]
    List,
    Table,
    Task,
    Calendar,
}

/// A validated query.
#[derive(Debug, Clone, Default)]
pub struct Query {
    pub source: String,
    pub kind: QueryType,
    pub without_id: bool,
    /// TABLE columns (expression, header); LIST: at most one; CALENDAR: one (the date).
    pub columns: Vec<(ExprPtr, String)>,
    /// None: every page
    pub from: Option<Rc<Source>>,
    pub commands: Vec<Command>,
}
