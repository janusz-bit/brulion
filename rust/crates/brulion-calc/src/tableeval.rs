//! Table formulas (`tableeval.cpp`, docs/SYNTAX.md §9): every body cell starting with '=' is
//! evaluated, references first. Dependencies are found with an iterative Tarjan SCC over lazily
//! enumerated edges, so long reference chains cannot overflow the stack and dense graphs are never
//! materialised; cycles are reported, everything is bounded by a work budget.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::CalcLocale;
use crate::errors::{CalcError, CalcErrorCode};
use crate::evaluator::{EvalEnv, Evaluator, MAX_EXPRESSION_LENGTH, WorkBudget, run_program};
use crate::lexer::{lex, normalize_numbers};
use crate::numbers::{NumberFormatOptions, parse_locale_number, strip_inline_markup};
use crate::parser::{
    Direction, ParseOptions, ParsedProgram, RefKind, TableRef, normalize_header, parse_program,
};
use crate::table::{TableModel, cell_name, table_column_count};
use crate::util::{is_table_formula, to_nfc, utf16_len};
use crate::value::{Scope, Value};

/// Shown for a formula cell whose evaluation failed (the message is in [`TableEval::errors`]).
pub const ERROR_MARKER: &str = "#ERR";
/// Shown for a formula cell that is part of a reference cycle.
pub const CYCLE_MARKER: &str = "#CYCLE";

/// The results of [`evaluate_table`], indexed like [`TableModel::rows`]: `values[row][column]`.
/// Cells that are not formulas hold None.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableEval {
    /// The formatted result, "#ERR" or "#CYCLE" for formula cells.
    pub values: Vec<Vec<Option<String>>>,
    /// The translated error message of failed formula cells.
    pub errors: Vec<Vec<Option<String>>>,
}

/// The normalize_header() of every header cell: the names [Header] references match.
pub(crate) fn normalized_headers(header: &[String]) -> Vec<String> {
    header.iter().map(|h| normalize_header(h)).collect()
}

/// The expression of a table formula parsed as one expression with table references, [Header]
/// matching `headers` and numbers read in `locale`.
pub(crate) fn parse_table_formula(
    expression: &str,
    headers: &[String],
    locale: CalcLocale,
) -> ParsedProgram {
    let tokens = normalize_numbers(lex(expression), expression, locale);
    let options = ParseOptions {
        statements: false,
        table_refs: true,
        headers: headers.to_vec(),
    };
    parse_program(&tokens, expression, &options)
}

/// A rectangle of cells covered by a reference; `skip` is a cell left out (the formula's own).
#[derive(Debug, Clone, Copy, Default)]
struct Area {
    r1: i64,
    r2: i64,
    c1: i64,
    c2: i64,
    skip: Option<i64>,
}

impl Area {
    fn size(&self) -> i64 {
        (self.r2 - self.r1 + 1).max(0) * (self.c2 - self.c1 + 1).max(0)
    }
}

/// The table's cells (trimmed once), formula flags and plain values parsed at most once.
struct Grid {
    rows: i64,
    cols: i64,
    locale: CalcLocale,
    texts: Vec<String>,
    formula_ids: Vec<Option<usize>>,
    formula_keys: Vec<i64>,
    /// The rows of formula cells per column, ascending.
    formula_rows: Vec<Vec<i64>>,
    plain: RefCell<HashMap<i64, Value>>,
}

impl Grid {
    fn new(model: &TableModel, cols: usize, locale: CalcLocale) -> Self {
        let rows = model.rows.len();
        let mut grid = Grid {
            rows: rows as i64,
            cols: cols as i64,
            locale,
            texts: Vec::with_capacity(rows * cols),
            formula_ids: vec![None; rows * cols],
            formula_keys: Vec::new(),
            formula_rows: vec![Vec::new(); cols],
            plain: RefCell::new(HashMap::new()),
        };
        for (r, row) in model.rows.iter().enumerate() {
            for c in 0..cols {
                let text = row.get(c).map_or(String::new(), |t| t.trim().to_string());
                if is_table_formula(&text) {
                    let key = grid.key(r as i64, c as i64);
                    grid.formula_ids[key as usize] = Some(grid.formula_keys.len());
                    grid.formula_keys.push(key);
                    grid.formula_rows[c].push(r as i64);
                }
                grid.texts.push(text);
            }
        }
        grid
    }

    fn key(&self, r: i64, c: i64) -> i64 {
        r * self.cols + c
    }

    fn text(&self, r: i64, c: i64) -> &str {
        &self.texts[self.key(r, c) as usize]
    }

    fn formula_id(&self, r: i64, c: i64) -> Option<usize> {
        self.formula_ids[self.key(r, c) as usize]
    }

    /// The value of a plain cell: None when empty, a number when it parses, else the text.
    fn plain_value(&self, r: i64, c: i64) -> Value {
        let key = self.key(r, c);
        if let Some(v) = self.plain.borrow().get(&key) {
            return v.clone();
        }
        let t = self.text(r, c);
        let mut v = Value::default();
        if !t.is_empty() {
            v = match parse_locale_number(t, self.locale) {
                Some(n) => {
                    let mut v = if n.percent {
                        Value::percent(n.value)
                    } else {
                        Value::number(n.value)
                    };
                    if n.currency.is_valid() {
                        v.set_currency(n.currency);
                    }
                    v
                }
                None => Value::string(strip_inline_markup(t)),
            };
        }
        self.plain.borrow_mut().insert(key, v.clone());
        v
    }
}

/// The cells covered by a reference from cell (r, c); ranges and directions are clamped.
fn area_of(reference: &TableRef, r: i64, c: i64, grid: &Grid, err: &mut CalcError) -> Option<Area> {
    let (row1, row2, col1, col2) = (
        i64::from(reference.row1),
        i64::from(reference.row2),
        i64::from(reference.col1),
        i64::from(reference.col2),
    );
    Some(match reference.kind {
        RefKind::Cell => {
            if row1 < 0 || row1 >= grid.rows || col1 < 0 || col1 >= grid.cols {
                *err = CalcError::new(CalcErrorCode::RefOutside, &reference.text);
                return None;
            }
            Area {
                r1: row1,
                r2: row1,
                c1: col1,
                c2: col1,
                skip: None,
            }
        }
        RefKind::Deleted => {
            *err = CalcError::code(CalcErrorCode::RefDeleted);
            return None;
        }
        RefKind::Header => Area {
            r1: r,
            r2: r,
            c1: col1,
            c2: col1,
            skip: None,
        },
        RefKind::Range => Area {
            r1: row1.min(row2).max(0),
            r2: (grid.rows - 1).min(row1.max(row2)),
            c1: col1.min(col2).max(0),
            c2: (grid.cols - 1).min(col1.max(col2)),
            skip: Some(grid.key(r, c)),
        },
        RefKind::Direction => match reference.direction {
            Direction::Above => Area {
                r1: 0,
                r2: r - 1,
                c1: c,
                c2: c,
                skip: None,
            },
            Direction::Below => Area {
                r1: r + 1,
                r2: grid.rows - 1,
                c1: c,
                c2: c,
                skip: None,
            },
            Direction::Left => Area {
                r1: r,
                r2: r,
                c1: 0,
                c2: c - 1,
                skip: None,
            },
            Direction::Right => Area {
                r1: r,
                r2: r,
                c1: c + 1,
                c2: grid.cols - 1,
                skip: None,
            },
        },
    })
}

fn is_single(reference: &TableRef) -> bool {
    matches!(reference.kind, RefKind::Cell | RefKind::Header)
}

#[derive(Debug, Default)]
struct Formula {
    r: i64,
    c: i64,
    program: ParsedProgram,
    error: CalcError,
}

/// Lazily enumerates the formula cells a formula depends on.
#[derive(Debug, Clone, Default)]
struct EdgeCursor {
    reference: usize,
    ready: bool,
    area: Area,
    col: i64,
    pos: usize,
}

/// The next dependency (a formula id) of `f`, or None when there are no more.
fn next_edge(f: &Formula, cur: &mut EdgeCursor, grid: &Grid) -> Option<usize> {
    let refs = &f.program.refs;
    while cur.reference < refs.len() {
        if !cur.ready {
            let mut err = CalcError::default();
            let Some(area) = area_of(&refs[cur.reference], f.r, f.c, grid, &mut err) else {
                cur.reference += 1;
                continue;
            };
            cur.area = area;
            cur.col = area.c1.max(0);
            if cur.col <= area.c2 {
                cur.pos = grid.formula_rows[cur.col as usize].partition_point(|&row| row < area.r1);
            }
            cur.ready = true;
        }
        let last_col = (grid.cols - 1).min(cur.area.c2);
        while cur.col <= last_col {
            let rows = &grid.formula_rows[cur.col as usize];
            if cur.pos < rows.len() && rows[cur.pos] <= cur.area.r2 {
                let row = rows[cur.pos];
                cur.pos += 1;
                if Some(grid.key(row, cur.col)) == cur.area.skip {
                    continue;
                }
                return grid.formula_id(row, cur.col);
            }
            cur.col += 1;
            if cur.col <= last_col {
                cur.pos =
                    grid.formula_rows[cur.col as usize].partition_point(|&row| row < cur.area.r1);
            }
        }
        cur.reference += 1;
        cur.ready = false;
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellState {
    Pending,
    Ok,
    Error,
    Cycle,
}

struct TableEvaluator<'a> {
    locale: CalcLocale,
    scope: &'a Scope,
    grid: Grid,
    headers: Vec<String>,
    formulas: Vec<Formula>,
    states: Vec<CellState>,
    values: Vec<Value>,
    budget: WorkBudget,
    result: TableEval,
}

impl TableEvaluator<'_> {
    fn run(mut self) -> TableEval {
        let (rows, cols) = (self.grid.rows as usize, self.grid.cols as usize);
        self.result.values = vec![vec![None; cols]; rows];
        self.result.errors = vec![vec![None; cols]; rows];
        self.parse_formulas();
        self.states = vec![CellState::Pending; self.formulas.len()];
        self.values = vec![Value::default(); self.formulas.len()];
        self.strongly_connected();
        self.result
    }

    fn parse_formulas(&mut self) {
        for &key in &self.grid.formula_keys {
            let (r, c) = (key / self.grid.cols, key % self.grid.cols);
            let mut f = Formula {
                r,
                c,
                ..Formula::default()
            };
            let text = &self.grid.text(r, c)[1..];
            if utf16_len(text) > MAX_EXPRESSION_LENGTH {
                f.error = CalcError::code(CalcErrorCode::TooLong);
            } else {
                f.program = parse_table_formula(&to_nfc(text), &self.headers, self.locale);
                f.error = f.program.error.clone();
                if !f.error.is_error() && f.program.statements.is_empty() {
                    f.error = CalcError::code(CalcErrorCode::ValueExpected);
                }
                // References outside the table.
                for reference in &f.program.refs {
                    if f.error.is_error() {
                        break;
                    }
                    area_of(reference, f.r, f.c, &self.grid, &mut f.error);
                }
            }
            self.formulas.push(f);
        }
    }

    /// Tarjan's SCC, iterative; components are evaluated as soon as they are complete
    /// (dependencies first), so a huge table that exhausts the budget still gets its first
    /// formulas computed.
    fn strongly_connected(&mut self) {
        let n = self.formulas.len();
        let mut index: Vec<Option<usize>> = vec![None; n];
        let mut low = vec![0usize; n];
        let mut on_stack = vec![false; n];
        let mut self_loop = vec![false; n];
        let mut stack: Vec<usize> = Vec::new();
        let mut work: Vec<(usize, EdgeCursor)> = Vec::new();
        let mut counter = 0;
        for root in 0..n {
            if index[root].is_some() {
                continue;
            }
            let mut open = |v: usize,
                            index: &mut Vec<Option<usize>>,
                            low: &mut Vec<usize>,
                            stack: &mut Vec<usize>,
                            on_stack: &mut Vec<bool>,
                            work: &mut Vec<(usize, EdgeCursor)>| {
                index[v] = Some(counter);
                low[v] = counter;
                counter += 1;
                stack.push(v);
                on_stack[v] = true;
                work.push((v, EdgeCursor::default()));
            };
            open(
                root,
                &mut index,
                &mut low,
                &mut stack,
                &mut on_stack,
                &mut work,
            );
            while let Some((v, _)) = work.last() {
                let v = *v;
                let mut w = None;
                if !self.formulas[v].error.is_error() {
                    if !self.budget.charge_total(1) {
                        self.formulas[v].error = CalcError::code(CalcErrorCode::TooComplex);
                    } else if let Some((_, cursor)) = work.last_mut() {
                        w = next_edge(&self.formulas[v], cursor, &self.grid);
                    }
                }
                if let Some(w) = w {
                    if w == v {
                        self_loop[w] = true;
                    }
                    match index[w] {
                        None => open(
                            w,
                            &mut index,
                            &mut low,
                            &mut stack,
                            &mut on_stack,
                            &mut work,
                        ),
                        Some(iw) if on_stack[w] => low[v] = low[v].min(iw),
                        Some(_) => {}
                    }
                    continue;
                }
                work.pop();
                if Some(low[v]) == index[v] {
                    let mut component = Vec::new();
                    while let Some(x) = stack.pop() {
                        on_stack[x] = false;
                        component.push(x);
                        if x == v {
                            break;
                        }
                    }
                    let cyclic = component.len() > 1 || self_loop[v];
                    self.evaluate_component(&component, cyclic);
                }
                if let Some((p, _)) = work.last() {
                    low[*p] = low[*p].min(low[v]);
                }
            }
        }
    }

    fn evaluate_component(&mut self, component: &[usize], cyclic: bool) {
        for &id in component {
            let (r, c) = (self.formulas[id].r as usize, self.formulas[id].c as usize);
            if cyclic {
                self.states[id] = CellState::Cycle;
                self.result.values[r][c] = Some(CYCLE_MARKER.to_string());
                self.result.errors[r][c] =
                    Some(CalcError::code(CalcErrorCode::Cycle).message(self.locale));
                continue;
            }
            let mut err = self.formulas[id].error.clone();
            let mut v = Value::default();
            if !err.is_error() {
                v = self.evaluate_formula(id, &mut err);
            }
            if err.is_error() {
                self.states[id] = CellState::Error;
                self.result.values[r][c] = Some(ERROR_MARKER.to_string());
                self.result.errors[r][c] = Some(err.message(self.locale));
                continue;
            }
            self.states[id] = CellState::Ok;
            // Empty, never None: a formula's cell.
            self.result.values[r][c] = Some(if v.is_none() {
                String::new()
            } else {
                v.format(self.locale, NumberFormatOptions::default())
            });
            self.values[id] = v;
        }
    }

    fn evaluate_formula(&mut self, id: usize, err: &mut CalcError) -> Value {
        self.budget.start_expression();
        let mut program = std::mem::take(&mut self.formulas[id].program);
        let (fr, fc) = (self.formulas[id].r, self.formulas[id].c);
        let mut scope = self.scope.clone(); // formulas cannot assign; a copy keeps the caller's scope
        let refs = std::mem::take(&mut program.refs);
        let run = {
            let refs = &refs;
            let grid = &self.grid;
            let states = &self.states;
            let values = &self.values;
            let budget = &self.budget;
            let cell_value = |r: i64, c: i64, e: &mut CalcError| -> Option<Value> {
                match grid.formula_id(r, c) {
                    None => Some(grid.plain_value(r, c)),
                    Some(id) if states[id] == CellState::Ok => Some(values[id].clone()),
                    Some(_) => {
                        *e = CalcError::new(CalcErrorCode::RefError, cell_name(r, c));
                        None
                    }
                }
            };
            let resolve = |ref_index: usize, e: &mut CalcError| -> Value {
                let reference = &refs[ref_index];
                let Some(area) = area_of(reference, fr, fc, grid, e) else {
                    return Value::default();
                };
                if is_single(reference) {
                    let Some(v) = cell_value(area.r1, area.c1, e) else {
                        return Value::default();
                    };
                    return if v.is_none() { Value::number(0.0) } else { v };
                }
                if !budget.charge(area.size()) {
                    *e = CalcError::code(CalcErrorCode::TooComplex);
                    return Value::default();
                }
                let mut items = Vec::new();
                for r in area.r1..=area.r2 {
                    for c in area.c1..=area.c2 {
                        if Some(grid.key(r, c)) == area.skip {
                            continue;
                        }
                        let Some(v) = cell_value(r, c, e) else {
                            return Value::default();
                        };
                        if v.is_number() {
                            items.push(v);
                        }
                    }
                }
                Value::list(items)
            };
            let mut env = EvalEnv::new(self.locale);
            env.scope = Some(&mut scope);
            env.budget = Some(budget);
            env.reference = Some(&resolve);
            let mut evaluator = Evaluator::new(env);
            run_program(&mut program, &mut evaluator)
        };
        if run.error.is_error() {
            *err = run.error;
            return Value::default();
        }
        run.value
    }
}

/// The body cells starting with '=' evaluated (`=sum(above)`, `=[Cena]*[Ilość]`, `=B2*C2`).
/// References: A1 (a column letter and a data row, row 1 = the first row under the header), ranges
/// A1:B3, whole columns B:B, [Header] (the current row, case-insensitive), above/below/left/right
/// (powyżej/poniżej). Plain cells are read with [`parse_locale_number`] ("12,50 zł", "23%"); empty
/// cells count as 0, ranges skip text. Formulas are evaluated in dependency order; cycles give
/// "#CYCLE", other failures "#ERR". `scope` provides variables. Work is bounded. Never panics.
pub fn evaluate_table(model: &TableModel, locale: CalcLocale, scope: &Scope) -> TableEval {
    let cols = table_column_count(model);
    TableEvaluator {
        locale,
        scope,
        grid: Grid::new(model, cols, locale),
        headers: normalized_headers(&model.header),
        formulas: Vec::new(),
        states: Vec::new(),
        values: Vec::new(),
        budget: WorkBudget::default(),
        result: TableEval::default(),
    }
    .run()
}
