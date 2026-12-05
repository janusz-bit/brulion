//! The view of a query's results (queryview.cpp, view.h's `buildQueryView`).

use std::collections::{HashMap, HashSet};

use brulion_dataview::{Expression, Syntax, parse_expression};
use brulion_index::query::{
    Query, QueryColumn, QueryColumnKind, QueryFilterKind, QueryGroupKey, QueryItem,
    QueryPropertyOp, QueryResult, QueryType, QueryView, query_property_key, query_status_label,
};
use brulion_index::{PropertyKeyInfo, VaultIndex};
use brulion_markdown::Value;
use brulion_markdown::blockprops::is_block_property_key;
use brulion_markdown::types::TaskStatus;
use brulion_util::paths;
use jiff::civil::Date;

use crate::cells::{CellReader, status_name};
use crate::messages;
use crate::summary::{summarize, summary_label};
use crate::view::{Cell, Column, Group, Row, ViewKind, ViewOptions, ViewResult, calendar_range};

fn column_id(c: &QueryColumn) -> String {
    use QueryColumnKind as K;
    match c.kind {
        K::Title => "title".into(),
        K::Path => "path".into(),
        K::Folder => "folder".into(),
        K::Tags => "tags".into(),
        K::Modified => "mtime".into(),
        K::Size => "size".into(),
        K::Date => "date".into(),
        K::Text => "text".into(),
        K::Status => "status".into(),
        K::Priority => "priority".into(),
        K::Due => "due".into(),
        K::Scheduled => "scheduled".into(),
        K::Start => "start".into(),
        K::Done => "done".into(),
        K::Created => "created".into(),
        K::Property => format!("prop:{}", c.property),
        K::Formula => format!("formula:{}", query_property_key(&c.label)),
    }
}

/// The `sort:` name of a column (`Column::sort_key`).
fn sort_key_of(c: &QueryColumn, kind: QueryType) -> String {
    use QueryColumnKind as K;
    let tasks = kind != QueryType::Pages;
    let only_tasks = |s: &str| if tasks { s.to_owned() } else { String::new() };
    match c.kind {
        K::Title => "page".into(),
        K::Text => {
            if kind == QueryType::Pages {
                "page".into()
            } else {
                String::new()
            }
        }
        K::Path => "path".into(),
        K::Date => "date".into(),
        K::Status => only_tasks("status"),
        K::Priority => only_tasks("priority"),
        K::Due => only_tasks("due"),
        K::Scheduled => only_tasks("scheduled"),
        K::Start => only_tasks("start"),
        K::Done => only_tasks("done"),
        K::Created => only_tasks("created"),
        K::Property => {
            // A name that is a built-in sort key of the query's type needs the property mark.
            const BUILTINS: [&str; 15] = [
                "due",
                "termin",
                "scheduled",
                "start",
                "done",
                "created",
                "remind",
                "date",
                "data",
                "priority",
                "status",
                "page",
                "title",
                "path",
                "strona",
            ];
            let clash = BUILTINS.contains(&c.property.as_str());
            let mut name = c.name.clone();
            if name.contains(' ') || name.contains(',') {
                name = format!("\"{name}\"");
            }
            if clash || c.name.contains(' ') {
                name + "::"
            } else {
                name
            }
        }
        _ => String::new(),
    }
}

fn builtin(kind: QueryColumnKind) -> QueryColumn {
    QueryColumn {
        kind,
        ..QueryColumn::default()
    }
}

fn property_column(name: &str) -> QueryColumn {
    QueryColumn {
        kind: QueryColumnKind::Property,
        name: name.to_owned(),
        property: query_property_key(name),
        ..QueryColumn::default()
    }
}

/// Page-property keys no table needs a column for (the page's look and mode, tags and aliases).
fn is_hidden_key(folded: &str) -> bool {
    matches!(
        folded,
        "tags"
            | "tag"
            | "aliases"
            | "alias"
            | "brulion"
            | "icon"
            | "banner"
            | "banner-y"
            | "banner-icon"
            | "cssclasses"
            | "cssclass"
            | "publish"
            | "position"
    )
}

/// A group of the result as the view reads it (the label translated).
struct QGroup {
    key: String,
    label: String,
    items: Vec<QueryItem>,
    value: String,
}

struct Builder<'a> {
    query: &'a Query,
    result: &'a QueryResult,
    index: &'a VaultIndex,
    options: &'a ViewOptions,
    cells: CellReader<'a>,
    out: ViewResult,
    columns: Vec<QueryColumn>,
    formulas: Vec<Expression>,
    key_info: HashMap<String, PropertyKeyInfo>,
    date_kind: &'static str,
    date_property: String,
}

impl<'a> Builder<'a> {
    fn default_columns(&self) -> Vec<QueryColumn> {
        let mut out: Vec<QueryColumn>;
        match self.query.kind {
            QueryType::Tasks => {
                out = vec![
                    builtin(QueryColumnKind::Text),
                    builtin(QueryColumnKind::Status),
                    builtin(QueryColumnKind::Due),
                    builtin(QueryColumnKind::Priority),
                    builtin(QueryColumnKind::Title),
                ];
            }
            QueryType::Blocks | QueryType::Reminders => {
                out = vec![
                    builtin(QueryColumnKind::Text),
                    builtin(QueryColumnKind::Title),
                ];
            }
            QueryType::Pages => {
                out = vec![builtin(QueryColumnKind::Title)];
                // The page properties most results have (at most five), as most notes spell them.
                let mut counts: HashMap<String, usize> = HashMap::new();
                let mut spelling: HashMap<String, String> = HashMap::new();
                let mut order: Vec<String> = Vec::new();
                for item in self.result.items.iter().take(300) {
                    let Some(note) = self.index.note(&item.path) else {
                        continue;
                    };
                    let mut seen: HashSet<String> = HashSet::new();
                    for key in note.frontmatter.keys().chain(note.properties.keys()) {
                        let k = query_property_key(key);
                        if k.is_empty() || is_hidden_key(&k) || seen.contains(&k) {
                            continue;
                        }
                        seen.insert(k.clone());
                        if !counts.contains_key(&k) {
                            order.push(k.clone());
                            spelling.insert(k.clone(), key.clone());
                        }
                        *counts.entry(k).or_insert(0) += 1;
                    }
                }
                order.sort_by(|a, b| counts[b].cmp(&counts[a]));
                for k in order.iter().take(5) {
                    out.push(property_column(&spelling[k]));
                }
            }
        }
        // A board or calendar shows the property it groups by.
        if self.query.group == QueryGroupKey::Property
            && !out.iter().any(|c| c.property == self.query.group_property)
        {
            out.insert(
                1.min(out.len()),
                property_column(&self.query.group_property_name),
            );
        }
        out
    }

    /// Columns of the view; an error message for a formula that does not parse.
    fn add_columns(&mut self, columns: Vec<QueryColumn>) -> Result<(), String> {
        let tr = self.options.translate.clone();
        for info in self.index.property_keys().iter() {
            self.key_info
                .insert(query_property_key(&info.key), info.clone());
        }
        let block_rows = self.query.kind != QueryType::Pages;
        for c in columns {
            let mut col = Column {
                kind: c.kind,
                id: column_id(&c),
                ..Column::default()
            };
            let mut formula = Expression::default();
            match c.kind {
                QueryColumnKind::Property => {
                    let info = self.key_info.get(&c.property);
                    // Pages write the key as most notes spell it; block lines as the query wrote it.
                    col.property = match info {
                        Some(i) if !block_rows => i.key.clone(),
                        _ => c.name.clone(),
                    };
                    col.label = if c.label.is_empty() {
                        c.name.clone()
                    } else {
                        c.label.clone()
                    };
                    col.type_name = match info {
                        Some(i) if !i.type_name.is_empty() => i.type_name.clone(),
                        _ => "text".to_owned(),
                    };
                    col.editable = col.type_name != "unsupported"
                        && (!block_rows || is_block_property_key(&col.property));
                }
                QueryColumnKind::Formula => {
                    col.label = c.label.clone();
                    match parse_expression(&c.formula, Syntax::Dataview) {
                        Ok(e) => formula = e,
                        Err(m) => {
                            return Err(messages::formula_error(&*tr, &c.label, &m.text(&*tr)));
                        }
                    }
                }
                QueryColumnKind::Status | QueryColumnKind::Priority => {
                    col.label = label_or(&c, &*tr);
                    col.type_name = if c.kind == QueryColumnKind::Status {
                        "status"
                    } else {
                        "priority"
                    }
                    .to_owned();
                    col.editable = self.query.kind == QueryType::Tasks;
                }
                QueryColumnKind::Due | QueryColumnKind::Scheduled | QueryColumnKind::Start => {
                    col.label = label_or(&c, &*tr);
                    col.type_name = "taskdate".to_owned();
                    col.editable = self.query.kind == QueryType::Tasks;
                }
                _ => col.label = label_or(&c, &*tr),
            }
            col.sort_key = sort_key_of(&c, self.query.kind);
            self.out.columns.push(col);
            self.columns.push(c);
            self.formulas.push(formula);
        }
        Ok(())
    }

    fn row_of(&self, item: &QueryItem) -> Row {
        let note = self.index.note(&item.path);
        let mut row = Row {
            path: item.path.to_string(),
            block: item.block,
            task: item.task.clone(),
            title: match note {
                Some(n) => n.title.clone(),
                None => paths::page_title(&item.path).to_owned(),
            },
            ..Row::default()
        };
        if let (Some(note), Some(b)) = (note, item.block)
            && let Some(block) = note.blocks.get(b)
        {
            row.line = block.line;
            row.own_end_line = block.own_end_line;
        }
        row
    }

    fn fill_cells(&mut self, row: &mut Row) {
        let tr = self.options.translate.clone();
        for i in 0..self.columns.len() {
            let kind = self.columns[i].kind;
            let cell = match kind {
                QueryColumnKind::Property => {
                    let p = self.columns[i].property.clone();
                    self.cells.property_cell(row, &p)
                }
                QueryColumnKind::Formula => {
                    let eval = self.cells.evaluator();
                    let base = match row.block {
                        Some(b) => eval.block(&row.path, b),
                        None => eval.page(&row.path),
                    };
                    match eval.evaluate(&self.formulas[i], &base, &Vec::new()) {
                        Err(m) => {
                            let t = m.text(&*tr);
                            Cell {
                                markdown: t.clone(),
                                text: t,
                                error: true,
                                empty: false,
                                ..Cell::default()
                            }
                        }
                        Ok(v) => self.cells.value_cell(&v),
                    }
                }
                _ => self.cells.builtin_cell(row, kind),
            };
            // An empty property column takes its type from the first value it shows.
            let c = &self.columns[i];
            let col = &mut self.out.columns[i];
            if c.kind == QueryColumnKind::Property
                && !cell.empty
                && !self.key_info.contains_key(&c.property)
                && col.type_name == "text"
                && row.block.is_some()
            {
                match cell.value {
                    Value::Double(_) => col.type_name = "number".to_owned(),
                    Value::Bool(_) => col.type_name = "checkbox".to_owned(),
                    Value::StringList(_) => col.type_name = "list".to_owned(),
                    _ => {}
                }
            }
            row.cells.push(cell);
        }
        if matches!(self.out.kind, ViewKind::Gallery | ViewKind::Board) {
            self.cells.cover(row);
        }
    }

    fn row_date(&mut self, row: &Row) -> Option<Date> {
        match self.date_kind {
            "due" | "scheduled" | "start" => {
                let task = row.task.as_ref()?;
                let d = match self.date_kind {
                    "due" => task.due,
                    "scheduled" => task.scheduled,
                    _ => task.start,
                };
                d.map(|d| d.date)
            }
            "property" => {
                let p = self.date_property.clone();
                let c = self.cells.property_cell(row, &p);
                let v = c.value.to_qstring();
                let v = v.trim();
                if brulion_util::strings::utf16_len(v) >= 10 {
                    date_from_iso(brulion_qt::left(v, 10))
                } else {
                    None
                }
            }
            _ => self.index.note(&row.path).and_then(|n| n.journal_date),
        }
    }

    fn calendar(&mut self) {
        // The days come from the `group:` date, else (tasks) the due date, else a date column,
        // else the journal date.
        match self.query.group {
            QueryGroupKey::Due => self.date_kind = "due",
            QueryGroupKey::Scheduled => self.date_kind = "scheduled",
            QueryGroupKey::Date => self.date_kind = "journal",
            QueryGroupKey::Property => {
                self.date_kind = "property";
                self.date_property = self.query.group_property.clone();
            }
            _ => {
                if self.query.kind == QueryType::Tasks {
                    self.date_kind = "due";
                } else {
                    for (i, c) in self.out.columns.iter().enumerate() {
                        if c.kind == QueryColumnKind::Property
                            && (c.type_name == "date" || c.type_name == "datetime")
                        {
                            self.date_kind = "property";
                            self.date_property = self.columns[i].property.clone();
                            break;
                        }
                        if c.kind == QueryColumnKind::Due {
                            self.date_kind = "due";
                            break;
                        }
                    }
                    if self.date_kind.is_empty() {
                        self.date_kind = "journal";
                    }
                }
            }
        }
        for (i, c) in self.columns.iter().enumerate() {
            if (self.date_kind == "property"
                && c.kind == QueryColumnKind::Property
                && c.property == self.date_property)
                || (self.date_kind == "due" && c.kind == QueryColumnKind::Due)
                || (self.date_kind == "scheduled" && c.kind == QueryColumnKind::Scheduled)
                || (self.date_kind == "journal" && c.kind == QueryColumnKind::Date)
            {
                self.out.date_column = Some(i);
            }
        }
        self.out.group_kind = match self.date_kind {
            "journal" => "",
            "property" => "date",
            _ => "taskdate",
        }
        .to_owned();
        if self.date_kind == "property" {
            self.out.group_property = match self.key_info.get(&self.date_property) {
                Some(info) if self.query.kind == QueryType::Pages => info.key.clone(),
                _ => self.query.group_property_name.clone(),
            };
            if self.out.group_property.is_empty()
                && let Some(d) = self.out.date_column
            {
                self.out.group_property = self.out.columns[d].property.clone();
            }
        } else if self.out.group_kind == "taskdate" {
            self.out.group_property = self.date_kind.to_owned();
        }
    }

    fn build_groups(&mut self) {
        let tr = self.options.translate.clone();
        let mut group = self.query.group;
        let board = self.out.kind == ViewKind::Board;
        if board && group == QueryGroupKey::None && self.query.kind == QueryType::Tasks {
            group = QueryGroupKey::Status;
        }
        if group == QueryGroupKey::None || self.out.kind == ViewKind::Calendar {
            return;
        }
        match group {
            QueryGroupKey::Status => self.out.group_kind = "status".to_owned(),
            QueryGroupKey::Priority => self.out.group_kind = "priority".to_owned(),
            QueryGroupKey::Property => {
                self.out.group_kind = "property".to_owned();
                self.out.group_property = match self.key_info.get(&self.query.group_property) {
                    Some(info) if self.query.kind == QueryType::Pages => info.key.clone(),
                    _ => self.query.group_property_name.clone(),
                };
                if self.query.kind != QueryType::Pages
                    && !is_block_property_key(&self.out.group_property)
                {
                    // (block rows write `key::` lines: an ASCII key)
                    self.out.group_kind.clear();
                }
            }
            QueryGroupKey::Due | QueryGroupKey::Scheduled => {
                self.out.group_kind = "taskdate".to_owned();
                self.out.group_property = if group == QueryGroupKey::Due {
                    "due"
                } else {
                    "scheduled"
                }
                .to_owned();
            }
            _ => {} // page, tag, journal date: no edit moves a row there
        }
        if self.query.kind != QueryType::Tasks
            && matches!(
                self.out.group_kind.as_str(),
                "status" | "priority" | "taskdate"
            )
        {
            self.out.group_kind.clear();
        }

        // The groups of the result (built from the items the view shows), by key.
        let mut groups: Vec<QGroup> = self
            .result
            .groups
            .iter()
            .map(|g| QGroup {
                key: g.key.clone(),
                label: match &g.label_tr {
                    Some(t) => messages::tr_text(&*tr, t),
                    None => g.label.clone(),
                },
                items: g.items.clone(),
                value: g.value.clone(),
            })
            .collect();
        if groups.is_empty() && group == QueryGroupKey::Status {
            // A board of tasks without `group:`: by status, as group:status would group them.
            let mut at: HashMap<&'static str, usize> = HashMap::new();
            for item in &self.result.items {
                let Some(task) = &item.task else {
                    continue;
                };
                let key = status_name(task.status);
                let i = *at.entry(key).or_insert_with(|| {
                    groups.push(QGroup {
                        key: key.to_owned(),
                        label: messages::tr_text(&*tr, &query_status_label(task.status)),
                        items: Vec::new(),
                        value: String::new(),
                    });
                    groups.len() - 1
                });
                groups[i].items.push(item.clone());
            }
        }
        // A status board always has to do, in progress and done; deferred and cancelled when they
        // hold cards.
        if board && group == QueryGroupKey::Status {
            let order = [
                TaskStatus::Todo,
                TaskStatus::Doing,
                TaskStatus::Done,
                TaskStatus::Deferred,
                TaskStatus::Cancelled,
            ];
            let mut sorted = Vec::new();
            for s in order {
                let key = status_name(s);
                if let Some(pos) = groups.iter().position(|g| g.key == key) {
                    let g = &groups[pos];
                    sorted.push(QGroup {
                        key: g.key.clone(),
                        label: g.label.clone(),
                        items: g.items.clone(),
                        value: g.value.clone(),
                    });
                } else if matches!(s, TaskStatus::Todo | TaskStatus::Doing | TaskStatus::Done) {
                    sorted.push(QGroup {
                        key: key.to_owned(),
                        label: messages::tr_text(&*tr, &query_status_label(s)),
                        items: Vec::new(),
                        value: String::new(),
                    });
                }
            }
            groups = sorted;
        }
        // A board by a property also shows the notebook's other values of it (a few: a category,
        // not a free text), so a card can go where no card is yet; "No value" stays last.
        if board && group == QueryGroupKey::Property && self.query.kind == QueryType::Pages {
            let known = self.index.property_values(&self.out.group_property, "", 13);
            if !known.is_empty() && known.len() <= 12 {
                let mut present: HashSet<String> = groups
                    .iter()
                    .map(|g| {
                        brulion_text::fold_key(if g.value.is_empty() {
                            &g.label
                        } else {
                            &g.value
                        })
                    })
                    .collect();
                let mut insert_at = groups.len();
                if groups.last().is_some_and(|g| g.key.is_empty()) {
                    insert_at = groups.len() - 1;
                }
                for v in &known {
                    let folded = brulion_text::fold_key(&v.value);
                    if present.contains(&folded) {
                        continue;
                    }
                    present.insert(folded.clone());
                    groups.insert(
                        insert_at,
                        QGroup {
                            key: format!("new:{folded}"),
                            label: v.value.clone(),
                            items: Vec::new(),
                            value: v.value.clone(),
                        },
                    );
                    insert_at += 1;
                }
            }
            if !groups.iter().any(|g| g.key.is_empty()) {
                groups.push(QGroup {
                    key: String::new(),
                    label: messages::no_value(&*tr),
                    items: Vec::new(),
                    value: String::new(),
                });
            }
        }
        // Rows by (path, block): where each item of a group is in out.rows.
        let mut row_at: HashMap<(String, Option<usize>), usize> = HashMap::new();
        for (i, r) in self.out.rows.iter().enumerate() {
            row_at.insert((r.path.clone(), r.block), i);
        }
        for g in &groups {
            let mut out = Group {
                key: g.key.clone(),
                label: g.label.clone(),
                ..Group::default()
            };
            match group {
                QueryGroupKey::Status
                | QueryGroupKey::Priority
                | QueryGroupKey::Due
                | QueryGroupKey::Scheduled => out.value = g.key.clone(),
                QueryGroupKey::Property => out.value = g.value.clone(),
                _ => {}
            }
            out.droppable = !self.out.group_kind.is_empty()
                && !(group == QueryGroupKey::Status && g.key.is_empty());
            for item in &g.items {
                let Some(&r) = row_at.get(&(item.path.to_string(), item.block)) else {
                    continue;
                };
                if out.rows.contains(&r) {
                    continue;
                }
                out.rows.push(r);
                if self.out.rows[r].group.is_none() {
                    self.out.rows[r].group = Some(self.out.groups.len());
                }
            }
            self.out.groups.push(out);
        }
        for (i, c) in self.columns.iter().enumerate() {
            if (group == QueryGroupKey::Property
                && c.kind == QueryColumnKind::Property
                && c.property == self.query.group_property)
                || (group == QueryGroupKey::Status && c.kind == QueryColumnKind::Status)
                || (group == QueryGroupKey::Priority && c.kind == QueryColumnKind::Priority)
                || (group == QueryGroupKey::Due && c.kind == QueryColumnKind::Due)
                || (group == QueryGroupKey::Scheduled && c.kind == QueryColumnKind::Scheduled)
            {
                self.out.group_column = Some(i);
            }
        }
    }

    fn summaries(&mut self) {
        let tr = self.options.translate.clone();
        for s in &self.query.summaries {
            let Some(column) = (0..self.columns.len()).find(|&i| {
                let c = &self.columns[i];
                query_property_key(&c.name) == s.column
                    || (!c.label.is_empty() && query_property_key(&c.label) == s.column)
                    || (c.kind == QueryColumnKind::Property && c.property == s.column)
                    || query_property_key(&self.out.columns[i].label) == s.column
                    || self.out.columns[i].id == s.column
            }) else {
                continue; // reported by build()
            };
            let values: Vec<Value> = self
                .out
                .rows
                .iter()
                .map(|r| r.cells[column].value.clone())
                .collect();
            let text = summarize(&s.function, &values, &*tr, &self.options.time_zone);
            let col = &mut self.out.columns[column];
            col.summary = s.function.clone();
            col.summary_label = summary_label(&s.function, &*tr);
            col.summary_text = text;
            let n = self.out.columns.len();
            for gi in 0..self.out.groups.len() {
                let values: Vec<Value> = self.out.groups[gi]
                    .rows
                    .iter()
                    .map(|&r| self.out.rows[r].cells[column].value.clone())
                    .collect();
                let text = summarize(&s.function, &values, &*tr, &self.options.time_zone);
                let g = &mut self.out.groups[gi];
                while g.summary_texts.len() < n {
                    g.summary_texts.push(String::new());
                }
                g.summary_texts[column] = text;
            }
        }
    }

    fn new_row(&mut self) {
        let n = &mut self.out.new_row;
        if matches!(self.query.kind, QueryType::Blocks | QueryType::Reminders) {
            return;
        }
        n.possible = true;
        n.task = self.query.kind == QueryType::Tasks;
        n.task_page = self.options.current_path.clone();
        if n.task && n.task_page.is_empty() {
            n.possible = false;
        }
        for f in &self.query.filters {
            if f.negate {
                continue;
            }
            match f.kind {
                QueryFilterKind::Path => {
                    if f.values.len() == 1 && !f.values[0].contains('*') && n.folder.is_empty() {
                        let mut folder = f.values[0].trim();
                        while let Some(f) = folder.strip_suffix('/') {
                            folder = f;
                        }
                        // A path that names a note's file names that note's folder.
                        let mut folder = folder.to_owned();
                        if self.index.contains(&format!("{folder}.md")) {
                            folder = paths::dirname(&folder).to_owned();
                        }
                        n.folder = folder;
                    }
                }
                QueryFilterKind::Tag => {
                    if f.values.len() == 1 {
                        n.tags.push(f.values[0].clone());
                    }
                }
                QueryFilterKind::Property
                    if f.conditions.len() == 1
                        && f.conditions[0].op == QueryPropertyOp::Equals
                        && !f.conditions[0].value.contains('*') =>
                {
                    n.properties
                        .push((f.property_name.clone(), f.conditions[0].value.clone()));
                }
                _ => {}
            }
        }
        if n.folder.is_empty() {
            n.folder = self.options.new_pages_folder.clone();
        }
    }

    fn build(mut self) -> Result<ViewResult, String> {
        let tr = self.options.translate.clone();
        self.out.kind = match self.query.view {
            QueryView::None | QueryView::List => ViewKind::List,
            QueryView::Table => ViewKind::Table,
            QueryView::Board => ViewKind::Board,
            QueryView::Gallery => ViewKind::Gallery,
            QueryView::Calendar => ViewKind::Calendar,
        };
        self.out.rows_type = self.result.kind;
        self.out.total = self.result.total;
        let columns = if self.query.columns.is_empty() {
            self.default_columns()
        } else {
            self.query.columns.clone()
        };
        self.add_columns(columns)?;
        for s in &self.query.summaries {
            let found = self.columns.iter().any(|c| {
                query_property_key(&c.name) == s.column
                    || (!c.label.is_empty() && query_property_key(&c.label) == s.column)
                    || (c.kind == QueryColumnKind::Property && c.property == s.column)
            }) || self
                .out
                .columns
                .iter()
                .any(|c| query_property_key(&c.label) == s.column || c.id == s.column);
            if !found {
                return Err(messages::summary_without_column(&*tr, &s.column));
            }
        }
        if self.out.kind == ViewKind::Calendar {
            self.calendar();
            let month = self.options.month.unwrap_or(self.options.today);
            self.out.month = Some(month.first_of_month());
        }
        let (from, to) = calendar_range(
            self.out.month.unwrap_or(self.options.today),
            self.options.week_start,
        );
        let limit = self.query.limit.unwrap_or(self.options.default_limit);
        let mut shown = 0;
        for item in &self.result.items {
            let mut row = self.row_of(item);
            if self.out.kind == ViewKind::Calendar {
                row.date = self.row_date(&row);
                match row.date {
                    Some(d) if d >= from && d <= to => {}
                    _ => continue,
                }
            }
            if shown >= limit {
                self.out.limited = true;
                break;
            }
            shown += 1;
            self.fill_cells(&mut row);
            self.out.rows.push(row);
        }
        self.out.limited = self.out.limited || self.result.total > self.result.items.len();
        if self.out.kind == ViewKind::Calendar {
            self.out.total = self.out.rows.len() + usize::from(self.out.limited);
        }
        self.build_groups();
        self.summaries();
        self.new_row();
        Ok(self.out)
    }
}

fn label_or(c: &QueryColumn, tr: &dyn brulion_dataview::Translate) -> String {
    if c.label.is_empty() {
        messages::column_label(tr, c.kind)
    } else {
        c.label.clone()
    }
}

/// `QDate::fromString(text, Qt::ISODate)`.
pub(crate) fn date_from_iso(text: &str) -> Option<Date> {
    let (y, m, d) = brulion_qt::date_from_iso(text)?;
    Date::new(y as i16, m as i8, d as i8).ok()
}

/// The view of a query's results (`query.view` set; `QueryView::None` is shown as a list):
/// columns (`columns:`, else a default — pages: the title and the page properties most results
/// have; tasks: the task, status, due date, priority and page; blocks: the text and page), cells,
/// groups (a board's columns: `group:`, for tasks the status by default; a status board always
/// shows to do, in progress and done), summaries (`summary:`), the new row. `result` is
/// `run_query`'s (with `options.default_limit`; a calendar keeps only the rows of its month's grid,
/// so give it the query run with `MAX_QUERY_LIMIT`). A translated message for a view that cannot
/// be built (a summary of a column the view does not show, a formula that does not parse).
pub fn build_query_view(
    query: &Query,
    result: &QueryResult,
    index: &VaultIndex,
    options: &ViewOptions,
) -> Result<ViewResult, String> {
    Builder {
        query,
        result,
        index,
        options,
        cells: CellReader::new(index, options),
        out: ViewResult {
            rows_type: QueryType::Pages,
            ..ViewResult::default()
        },
        columns: Vec::new(),
        formulas: Vec::new(),
        key_info: HashMap::new(),
        date_kind: "",
        date_property: String::new(),
    }
    .build()
}
