//! Standalone expressions (expression.h / expression.cpp): the formulas of query views (Dataview
//! syntax) and Obsidian Bases' filters, formulas and summaries, parsed once and evaluated row by
//! row with the limits of queries.

use crate::ast::ExprPtr;
use crate::bases::parse_bases_expression;
use crate::context::{Context, EvalError, Options};
use crate::eval::{Bound, evaluate};
use crate::msg::Msg;
use crate::parse::parse_dataview_expression;
use crate::run::{to_markdown, to_plain_text};
use crate::value::Value;
use brulion_index::VaultIndex;

/// The language of an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Syntax {
    #[default]
    Dataview,
    Bases,
}

/// A parsed expression: shared, immutable, cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct Expression {
    expr: Option<ExprPtr>,
    text: String,
    formulas: Vec<String>,
    property: String,
}

impl Expression {
    pub fn is_null(&self) -> bool {
        self.expr.is_none()
    }
    /// The text it was parsed from.
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Bases: the formulas it reads (canonical keys), in order, each once.
    pub fn formulas(&self) -> &[String] {
        &self.formulas
    }
    /// It is one name and nothing else: the property as written ("" when it is more).
    pub fn property(&self) -> &str {
        &self.property
    }
}

/// Parse `text` as one expression of `syntax`: the Expression, or the message what is wrong.
pub fn parse_expression(text: &str, syntax: Syntax) -> Result<Expression, Msg> {
    let p = match syntax {
        Syntax::Bases => parse_bases_expression(text)?,
        Syntax::Dataview => parse_dataview_expression(text)?,
    };
    Ok(Expression {
        expr: Some(p.expr),
        text: text.to_owned(),
        formulas: p.formulas,
        property: p.property,
    })
}

/// Evaluates expressions for rows of one run: its work counts against Options::max_steps across all
/// evaluations, the objects it made are kept for the run.
#[derive(Debug)]
pub struct Evaluator<'a> {
    ctx: Context<'a>,
    exhausted: bool,
}

impl<'a> Evaluator<'a> {
    pub fn new(index: &'a VaultIndex, options: Options) -> Self {
        Evaluator {
            ctx: Context::new(index, options),
            exhausted: false,
        }
    }

    /// The run's context (values read through it: `compare`, `to_markdown`).
    pub fn context(&mut self) -> &mut Context<'a> {
        &mut self.ctx
    }

    /// The row of a note (its page object), null for a path that is no note.
    pub fn page(&mut self, path: &str) -> Value {
        self.ctx.page(path).unwrap_or_default()
    }
    /// The row of a block (its list item or task object).
    pub fn block(&mut self, path: &str, block: usize) -> Value {
        self.ctx.item(path, block).unwrap_or_default()
    }
    /// The row of any file: a note's page object, else an object holding only `file`.
    pub fn file(&mut self, path: &str) -> Value {
        self.ctx.file_row(path).unwrap_or_default()
    }

    fn settle<T>(&mut self, r: Result<T, EvalError>) -> Result<T, Msg> {
        r.map_err(|e| {
            if e == EvalError::Costly {
                self.exhausted = true;
            }
            e.msg()
        })
    }

    /// Evaluate `expression` for `row` with `bound` names in scope (latest last).
    pub fn evaluate(
        &mut self,
        expression: &Expression,
        row: &Value,
        bound: &Bound,
    ) -> Result<Value, Msg> {
        let Some(expr) = &expression.expr else {
            return Ok(Value::Null);
        };
        if self.exhausted {
            return Err(Msg::TooCostly);
        }
        let r = evaluate(expr, &mut self.ctx, row, bound);
        self.settle(r)
    }

    /// A value as Markdown (`toMarkdown`), with the run's steps.
    pub fn to_markdown(&mut self, value: &Value) -> Result<String, Msg> {
        let r = to_markdown(value, &mut self.ctx);
        self.settle(r)
    }

    /// A value as plain text (`toPlainText`), with the run's steps.
    pub fn to_plain_text(&mut self, value: &Value) -> Result<String, Msg> {
        let r = to_plain_text(value, &mut self.ctx);
        self.settle(r)
    }

    /// The Bases type name of a value for `isType()`.
    pub fn bases_type_name(&mut self, value: &Value) -> Result<&'static str, Msg> {
        let r = crate::bases::bases_type_name(value, &mut self.ctx);
        self.settle(r)
    }

    /// Has an evaluation failed for good (the steps ran out)?
    pub fn exhausted(&self) -> bool {
        self.exhausted
    }
}
