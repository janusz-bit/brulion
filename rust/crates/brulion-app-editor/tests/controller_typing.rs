//! `tst_editor_typing.cpp`: typing costs the edited block, not the page — the model's typing fast
//! path against the full refresh of every row, and the controller's dirty check while one block is
//! typed in against the comparison of the whole text.
//!
//! Two editors open the same page, one with the model's fast path off
//! (`set_typing_fast_path(false)`); scripted and random edits go to both, and after every step the
//! rows a view looks at must have the same value in every role in both, and every value that
//! changed since the step before must have been told (a `Changed` event naming its role, or all
//! roles). The dirty flag must say whether the text differs from the file's.
//!
//! The random steps come from the tests' own generator (the C++'s `QRandomGenerator` sequence is
//! not reproduced; the seeds are the same), positions counted in characters.

mod common;

use std::collections::HashMap;
use std::rc::Rc;

use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::{BlockListModel, ModelEvent, Role, Roles};
use common::{VIEW_ROLES, role_value};

const PAGE: &str = "Notatki/Pisanie.md";

/// A page with everything that follows other blocks: a task's subtask progress, references to a
/// block of this page, an inline calculation over the frontmatter, a calc block, a table with a
/// formula, a chart of it, an embed of this page's section.
const CONTENT: &str = "---\ntytuł: Próba\nbudżet: 100\n---\n# Pisanie w miejscu\n\n\
- [ ] Zadanie główne\n  - [ ] Podzadanie pierwsze\n  - [x] Podzadanie drugie ^abc\n\
  - Zwykły punkt z #tagiem\n- Odwołanie do ((abc)) i [[#^abc]]\n\
- Koszt: `= budżet * 2` zł\n- ![[#Plan]]\n\n## Plan\n\n- Krok pierwszy\n- Krok drugi\n\
  - Głębiej: żółć\n\n```calc\na = 5\nb = a * 2\n```\n\n\
| Pozycja | Cena |\n|---|---|\n| Chleb | 4 |\n| Masło | 7 |\n| Suma | =sum(above) |\n\n\
```chart\ntype: bar\nx: Pozycja\ny: Cena\n```\n\n\
Akapit zwykły z [[Inna strona]] i ==zaznaczeniem==.\n";

struct Editor {
    host: Rc<FakeEditorHost>,
    page: PageController,
    /// The model events looked at so far.
    seen: usize,
    /// Told since the last look: row -> the roles of each `Changed`.
    told: HashMap<usize, Vec<Roles>>,
    structure_changed: bool,
}

impl Editor {
    fn new(content: &str, fast: bool) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(PAGE, content);
        let mut page = PageController::new();
        page.set_now("2026-11-18 10:00");
        page.set_save_delay(1_000_000); // saved by the tests only
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(PAGE);
        page.blocks_mut().set_typing_fast_path(fast);
        let seen = page.blocks().events().len();
        Editor {
            host,
            page,
            seen,
            told: HashMap::new(),
            structure_changed: false,
        }
    }

    fn model(&self) -> &BlockListModel {
        self.page.blocks()
    }

    fn count(&self) -> usize {
        self.model().count()
    }

    /// Takes in the model's events since the last look.
    fn listen(&mut self) {
        let events = self.page.blocks().events();
        if self.seen > events.len() {
            self.seen = 0;
        }
        for e in &events[self.seen..] {
            match *e {
                ModelEvent::Changed { first, last, roles } => {
                    for r in first..=last {
                        self.told.entry(r).or_default().push(roles);
                    }
                }
                ModelEvent::Inserted { .. }
                | ModelEvent::Removed { .. }
                | ModelEvent::Moved { .. }
                | ModelEvent::Reset => self.structure_changed = true,
                _ => {}
            }
        }
        self.seen = events.len();
    }

    fn was_told(&self, row: usize, role: Role) -> bool {
        self.told
            .get(&row)
            .is_some_and(|all| all.iter().any(|roles| roles.contains(role)))
    }
}

/// The roles of the rows a view looks at, by row.
type Look = HashMap<usize, Vec<String>>;

fn look_at(m: &BlockListModel, rows: &[usize]) -> Look {
    rows.iter()
        .map(|&r| {
            let d = m.row(r).unwrap();
            (
                r,
                VIEW_ROLES
                    .iter()
                    .map(|role| role_value(&d, *role))
                    .collect(),
            )
        })
        .collect()
}

/// Both editors after a step, looking at `rows`: the same values, every change told.
struct Pair {
    fast: Editor,
    full: Editor,
    last_look: Look,
    full_look: Look,
    last_uids: Vec<u64>,
    step: String,
}

impl Pair {
    fn new(content: &str) -> Self {
        Pair {
            fast: Editor::new(content, true),
            full: Editor::new(content, false),
            last_look: Look::new(),
            full_look: Look::new(),
            last_uids: Vec::new(),
            step: String::new(),
        }
    }

    fn both(&mut self, mut op: impl FnMut(&mut Editor)) {
        op(&mut self.fast);
        op(&mut self.full);
    }

    fn uids(&self) -> Vec<u64> {
        (0..self.fast.count())
            .map(|r| self.fast.model().uid_at(r))
            .collect()
    }

    /// Compares, then starts the next step. Panics with what differs.
    fn check(&mut self, rows: &[usize]) {
        let step = self.step.clone();
        assert_eq!(self.fast.count(), self.full.count(), "{step}: rows");
        assert_eq!(
            self.fast.page.text(),
            self.full.page.text(),
            "{step}: the texts differ"
        );
        for e in [&self.fast, &self.full] {
            let dirty = e.page.text() != e.page.saved_text();
            assert_eq!(
                e.page.dirty(),
                dirty,
                "{step}: dirty {}, the text differs: {dirty}",
                e.page.dirty()
            );
        }
        let shown: Vec<usize> = rows
            .iter()
            .copied()
            .filter(|&r| r < self.fast.count())
            .collect();
        let a = look_at(self.fast.model(), &shown);
        let b = look_at(self.full.model(), &shown);
        for r in &shown {
            for (k, role) in VIEW_ROLES.iter().enumerate() {
                assert_eq!(a[r][k], b[r][k], "{step}: row {r}, role {role:?}");
            }
        }
        // What a view kept from the step before is told when it changed (the rows kept their place).
        let now = self.uids();
        self.fast.listen();
        self.full.listen();
        for (e, before, after, name) in [
            (&self.fast, &self.last_look, &a, "fast"),
            (&self.full, &self.full_look, &b, "full"),
        ] {
            if e.structure_changed || now != self.last_uids {
                continue;
            }
            for (row, values) in before {
                let Some(new) = after.get(row) else { continue };
                for (k, role) in VIEW_ROLES.iter().enumerate() {
                    assert!(
                        new[k] == values[k] || e.was_told(*row, *role),
                        "{step}: {name} model, row {row}: role {role:?} changed untold ({} -> {})",
                        values[k],
                        new[k]
                    );
                }
            }
        }
        for e in [&mut self.fast, &mut self.full] {
            e.told.clear();
            e.structure_changed = false;
        }
        self.last_look = a;
        self.full_look = b;
        self.last_uids = now;
    }
}

fn all_rows(n: usize) -> Vec<usize> {
    (0..n).collect()
}

fn row_starting(e: &Editor, prefix: &str) -> usize {
    (0..e.count())
        .find(|&r| e.model().edit_text_at(r).starts_with(prefix))
        .expect(prefix)
}

/// A page of `blocks` list items in nested groups (the benchmarks' outline).
fn outline(blocks: usize) -> String {
    let mut out = String::new();
    for i in 0..blocks {
        let depth = if i % 5 == 0 {
            0
        } else if i % 5 == 4 {
            2
        } else {
            1
        };
        out += &format!(
            "{}- Punkt {i} z tekstem: zażółć gęślą jaźń #tag{}\n",
            " ".repeat(depth * 2),
            i % 7
        );
    }
    out
}

#[test]
fn scripted_typing_matches_full_refresh() {
    let mut p = Pair::new(CONTENT);
    p.check(&all_rows(p.fast.count()));
    let sub = row_starting(&p.fast, "Podzadanie pierwsze");
    let reference = row_starting(&p.fast, "Odwołanie");
    let step1 = row_starting(&p.fast, "Krok pierwszy");
    let calc = row_starting(&p.fast, "a = 5");
    let table = row_starting(&p.fast, "| Pozycja");
    let para = row_starting(&p.fast, "Akapit");
    assert!(
        sub > 0
            && reference > sub
            && step1 > reference
            && calc > step1
            && table > calc
            && para > table
    );
    let all = all_rows(p.fast.count());
    let typ = |p: &mut Pair, row: usize, text: &str, what: &str| {
        p.step = what.to_owned();
        p.both(|e| {
            if e.page.editing_row() != row as isize {
                e.page.start_editing(row as isize, 0);
            }
            e.page
                .set_edit_text(row as isize, text, text.len() as isize);
        });
        p.check(&all);
    };
    // Typing in the referenced block: the references follow it.
    typ(
        &mut p,
        sub + 1,
        "Podzadanie drugie ąę ^abc",
        "referenced block",
    );
    // A subtask done and undone by its text: the parent's progress follows.
    typ(&mut p, sub, "[x] Podzadanie pierwsze", "subtask done");
    typ(&mut p, sub, "Podzadanie pierwsze ść", "subtask text");
    // A plain item made a task by its text, a subtask ticked: the parent's "1/3".
    typ(
        &mut p,
        sub + 2,
        "[ ] Zwykły punkt z #tagiem",
        "item made a task",
    );
    p.step = "subtask ticked".into();
    p.both(|e| e.page.toggle_task(sub as isize));
    p.check(&all);
    // The embedded section's text.
    typ(
        &mut p,
        step1,
        "Krok pierwszy, ale łatwiejszy",
        "embedded section",
    );
    // A calc block's definition: the inline calculation and the table do not use it, the chart
    // follows the page.
    typ(&mut p, calc, "a = 7\nb = a * 2", "calc definition");
    typ(
        &mut p,
        table,
        "| Pozycja | Cena |\n|---|---|\n| Chleb | 5 |\n| Masło | 7 |\n| Suma | =sum(above) |",
        "table cell",
    );
    // A paragraph turned into a heading (another kind: the full way), and back.
    typ(&mut p, para, "# Akapit zwykły", "paragraph to heading");
    typ(&mut p, para, "Akapit zwykły znowu", "heading to paragraph");
    // A line break: the lines after it move.
    typ(&mut p, step1, "Krok pierwszy\ndruga linia", "line break");
    typ(&mut p, step1, "Krok pierwszy", "line break gone");
    // The frontmatter: the inline calculation over its number.
    typ(&mut p, 0, "tytuł: Próba\nbudżet: 250", "frontmatter");
    // Undo and redo of all that, a structural edit, typing after it.
    for k in 0..4 {
        p.step = format!("undo {k}");
        p.both(|e| e.page.undo());
        p.check(&all_rows(p.fast.count()));
    }
    p.step = "split".into();
    p.both(|e| {
        e.page.split(reference as isize, 3);
    });
    p.check(&all_rows(p.fast.count()));
    let all = all_rows(p.fast.count());
    p.step = "typing after a split".into();
    p.both(|e| {
        let row = reference as isize + 1;
        if e.page.editing_row() != row {
            e.page.start_editing(row, 0);
        }
        let text = "wołanie do ((abc)) dalej";
        e.page.set_edit_text(row, text, text.len() as isize);
    });
    p.check(&all);
}

/// A small generator (xorshift64*), seeded as the C++ rows are.
struct Rng(u64);

impl Rng {
    fn new(seed: u32) -> Self {
        Rng(u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn bounded(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        if n == 0 {
            0
        } else {
            (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
        }
    }
}

/// `text` with `c` inserted before its `at`-th character.
fn insert_char(text: &str, at: usize, c: char) -> String {
    let byte = text.char_indices().nth(at).map_or(text.len(), |(b, _)| b);
    let mut out = text.to_owned();
    out.insert(byte, c);
    out
}

#[test]
fn random_typing_matches_full_refresh() {
    for (content, seed) in [
        (CONTENT.to_owned(), 1u32),
        (CONTENT.replace('\n', "\r\n"), 2),
        (outline(120), 3),
    ] {
        let mut rng = Rng::new(seed);
        let mut p = Pair::new(&content);
        p.check(&all_rows(p.fast.count()));
        // (no ` : a fence is saved closed)
        let letters: Vec<char> = "abcząęłóśżź ńĆ#[]()^=*-:|0123456789".chars().collect();
        for step in 0..1500 {
            let n = p.fast.count();
            let mut row = p.fast.page.editing_row();
            if row < 0 || rng.bounded(12) == 0 {
                row = rng.bounded(n) as isize;
                p.both(|e| e.page.start_editing(row, 0));
            }
            let text = p.fast.model().edit_text_at(row as usize);
            let chars = text.chars().count();
            let what = rng.bounded(100);
            let mut now = text.clone();
            p.step = format!("seed {seed} step {step} ({what}) row {row}");
            if what < 55 {
                now = insert_char(
                    &now,
                    rng.bounded(chars + 1),
                    letters[rng.bounded(letters.len())],
                );
            } else if what < 80 {
                if chars > 0 {
                    let at = rng.bounded(chars);
                    now = now
                        .chars()
                        .enumerate()
                        .filter(|(k, _)| *k != at)
                        .map(|(_, c)| c)
                        .collect();
                }
            } else if what < 83 {
                now = insert_char(&now, rng.bounded(chars + 1), '\n');
            } else if what < 86 {
                p.both(|e| e.page.undo());
            } else if what < 88 {
                p.both(|e| e.page.redo());
            } else if what < 90 {
                p.both(|e| {
                    e.page.split(row, 0);
                });
            } else if what < 92 {
                p.both(|e| {
                    e.page.indent(row);
                });
            } else if what < 94 {
                p.both(|e| e.page.toggle_task(row));
            } else if what < 96 {
                p.both(|e| assert!(e.page.save()));
            } else {
                // A letter typed and taken back: the text as it was (the file's after a save).
                let typed = insert_char(&text, rng.bounded(chars + 1), 'ł');
                p.both(|e| {
                    let r = if e.page.editing_row() >= 0 {
                        e.page.editing_row()
                    } else {
                        row
                    };
                    e.page.set_edit_text(r, &typed, typed.len() as isize);
                });
            }
            if now != text {
                p.both(|e| {
                    let r = if e.page.editing_row() >= 0 {
                        e.page.editing_row()
                    } else {
                        row
                    };
                    e.page.set_edit_text(r, &now, now.len() as isize);
                });
            }
            // A window of rows a view shows, now and then all of them.
            let count = p.fast.count();
            let rows = if rng.bounded(10) == 0 {
                all_rows(count)
            } else {
                let first = rng.bounded(count);
                (first..count.min(first + 12)).collect()
            };
            p.check(&rows);
        }
        let _ = &p.fast.host;
    }
}

#[test]
fn typed_back_is_clean() {
    // Dirty while the block differs from the file, clean when typed back — also after another
    // block was edited and saved, and while another block is dirty.
    let mut e = Editor::new(&outline(50), true);
    let set = |e: &mut Editor, row: isize, text: &str| {
        e.page.set_edit_text(row, text, text.len() as isize)
    };
    e.page.start_editing(3, 0);
    let was = e.model().edit_text_at(3);
    set(&mut e, 3, &format!("{was}ą"));
    assert!(e.page.dirty());
    set(&mut e, 3, &format!("{was}ąę"));
    assert!(e.page.dirty());
    set(&mut e, 3, &format!("{was}ą"));
    set(&mut e, 3, &was);
    assert!(!e.page.dirty());
    set(&mut e, 3, &format!("{was}ż"));
    assert!(e.page.save());
    assert!(!e.page.dirty());
    set(&mut e, 3, &was);
    assert!(e.page.dirty());
    set(&mut e, 3, &format!("{was}ż"));
    assert!(!e.page.dirty());
    // Another block dirty: typing here never makes the page clean.
    e.page.start_editing(10, 0);
    let other = e.model().edit_text_at(10);
    set(&mut e, 10, &format!("{other}x"));
    e.page.start_editing(3, 0);
    set(&mut e, 3, &format!("{was}żó"));
    assert!(e.page.dirty());
    set(&mut e, 3, &format!("{was}ż"));
    assert!(e.page.dirty());
    e.page.start_editing(10, 0);
    set(&mut e, 10, &other);
    assert!(!e.page.dirty());
}

#[test]
fn keystroke_costs_the_block() {
    // A keystroke in a 5000-block outline with the fast paths and with the model's off: the median
    // keystroke of each way (compared, not judged against a budget).
    let mut times = [std::time::Duration::ZERO; 2];
    for fast in [false, true] {
        let mut e = Editor::new(&outline(5000), fast);
        let row = 2500;
        e.page.start_editing(row, 0);
        let mut text = e.model().edit_text_at(row as usize);
        let mut keystrokes = Vec::new();
        for k in 0..200 {
            text.push(if k % 10 == 9 { ' ' } else { 'ą' });
            let clock = std::time::Instant::now();
            e.page.set_edit_text(row, &text, text.len() as isize);
            keystrokes.push(clock.elapsed());
        }
        keystrokes.sort();
        times[usize::from(fast)] = keystrokes[keystrokes.len() / 2];
        assert!(e.page.dirty());
    }
    eprintln!(
        "keystroke in 5000 blocks: {:?} with the full refresh, {:?} with the fast path",
        times[0], times[1]
    );
    assert!(times[1] < times[0]);
}
