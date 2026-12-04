//! Property tests of saving: random sequences of typing, new blocks, saves, background saves
//! (written at once or deferred, completed one by one), failing writes, timers, and another
//! program's writes (reported or not yet), with or without a three-way merge, keep the file
//! holding either a text the editor sent or the other program's — never a mix — and lose no text:
//! every line either side ever wrote is still in the file, in the editor or (an unresolved
//! conflict when the page goes) in its conflict copy; a clean page shows the file.
//!
//! Every line carries a tag ("L3:" typed here, "R5:" written by the other program); neither side
//! deletes lines, so no tag may ever disappear from the file once there.

mod common;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use brulion_app_editor::controller::{PageController, SourceEditResult};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{
    AsyncWrite, BlockSuggestion, EditorHost, PageSuggestion, TagSuggestion, TemplateInfo, ValueMap,
    WriteResult,
};
use common::{PAGE, merge3};
use proptest::prelude::*;

/// The fake host, every change of the page's file recorded: deferred writes are completed one by
/// one (before anything the fake would complete them in), so that each change is seen.
struct LoggingHost {
    fake: FakeEditorHost,
    /// Every text the editor sent for the page.
    sent: RefCell<BTreeSet<String>>,
    /// The page's file after each change: (text, by the editor).
    changes: RefCell<Vec<(String, bool)>>,
}

impl LoggingHost {
    fn new(content: &str) -> Rc<Self> {
        let fake = FakeEditorHost::new();
        fake.set_file(PAGE, content);
        Rc::new(LoggingHost {
            fake,
            sent: RefCell::default(),
            changes: RefCell::default(),
        })
    }

    fn record(&self, before: &str, by_editor: bool) {
        let after = self.fake.file(PAGE);
        if after != before {
            self.changes.borrow_mut().push((after, by_editor));
        }
    }

    /// Completes up to `count` deferred writes (`None`: all), one by one.
    fn complete(&self, count: Option<usize>) {
        let mut left = count.unwrap_or(usize::MAX);
        while left > 0 && self.fake.pending_writes() > 0 {
            let before = self.fake.file(PAGE);
            self.fake.complete_writes(Some(1));
            self.record(&before, true);
            left -= 1;
        }
    }

    /// Another program writes the page (`reported`: the host tells the editors).
    fn external(&self, content: &str, reported: bool) {
        self.complete(None);
        let before = self.fake.file(PAGE);
        if reported {
            self.fake.external_write(PAGE, content);
        } else {
            self.fake.set_file(PAGE, content);
        }
        self.record(&before, false);
    }

    fn sent(&self, path: &str, content: &str) {
        if path == PAGE {
            self.sent.borrow_mut().insert(content.to_owned());
        }
    }
}

impl EditorHost for LoggingHost {
    fn read(&self, path: &str) -> Option<String> {
        self.complete(None);
        self.fake.read(path)
    }
    fn write(&self, path: &str, content: &str) -> bool {
        self.complete(None);
        self.sent(path, content);
        let before = self.fake.file(PAGE);
        let ok = self.fake.write(path, content);
        self.record(&before, true);
        ok
    }
    fn write_if_unchanged(&self, path: &str, content: &str, expected: &str) -> WriteResult {
        self.complete(None);
        self.sent(path, content);
        let before = self.fake.file(PAGE);
        let r = self.fake.write_if_unchanged(path, content, expected);
        self.record(&before, true);
        r
    }
    fn write_if_unchanged_async(&self, path: &str, content: &str, expected: &str) -> AsyncWrite {
        self.sent(path, content);
        let before = self.fake.file(PAGE);
        let r = self.fake.write_if_unchanged_async(path, content, expected);
        self.record(&before, true);
        r
    }
    fn take_write_result(&self, ticket: u64) -> Option<WriteResult> {
        self.fake.take_write_result(ticket)
    }
    fn wait_for_writes(&self) {
        self.complete(None);
    }
    fn suggest_pages(&self, prefix: &str, limit: usize) -> Vec<PageSuggestion> {
        self.fake.suggest_pages(prefix, limit)
    }
    fn suggest_blocks(&self, text: &str, limit: usize) -> Vec<BlockSuggestion> {
        self.fake.suggest_blocks(text, limit)
    }
    fn suggest_tags(&self, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
        self.fake.suggest_tags(prefix, limit)
    }
    fn resolve_link(&self, target: &str, from_path: &str) -> String {
        self.fake.resolve_link(target, from_path)
    }
    fn block_text(&self, block_id: &str) -> String {
        self.fake.block_text(block_id)
    }
    fn ensure_block_id(&self, path: &str, line: usize) -> String {
        self.fake.ensure_block_id(path, line)
    }
    fn templates(&self) -> Vec<TemplateInfo> {
        self.fake.templates()
    }
    fn asset_url(&self, path: &str) -> String {
        self.fake.asset_url(path)
    }
    fn save_attachment(&self, file_name: &str, data: &[u8]) -> String {
        self.fake.save_attachment(file_name, data)
    }
    fn now(&self) -> jiff::civil::DateTime {
        self.fake.now()
    }
    fn vault_config(&self) -> ValueMap {
        self.fake.vault_config()
    }
    fn navigate(&self, route: &ValueMap, new_pane: bool) {
        self.fake.navigate(route, new_pane)
    }
    fn open_url(&self, url: &str) {
        self.fake.open_url(url)
    }
}

#[derive(Debug, Clone)]
enum Op {
    /// Type a character at the end of the `n`th block typed here.
    Type(usize, char),
    /// A new block after the last.
    NewBlock,
    Save,
    SaveInBackground,
    FireSaveTimer,
    RunQueued,
    FireRetryTimer,
    /// The other program changes its `n`th line (adds a character) or appends a line, reported
    /// or not.
    ExternalEdit(usize, char, bool),
    ExternalAppend(bool),
    CompleteWrites(Option<usize>),
    Pump,
    DeferWrites(bool),
    FailWrites(bool),
    /// The app leaves the front.
    Suspend,
    SourceMode(bool),
}

fn op() -> impl Strategy<Value = Op> {
    let ch = prop::sample::select(vec!['a', 'ż', ' ', '🦕', 'ł']);
    prop_oneof![
        4 => (0usize..4, ch.clone()).prop_map(|(n, c)| Op::Type(n, c)),
        1 => Just(Op::NewBlock),
        1 => Just(Op::Save),
        2 => Just(Op::SaveInBackground),
        1 => Just(Op::FireSaveTimer),
        1 => Just(Op::RunQueued),
        1 => Just(Op::FireRetryTimer),
        2 => (0usize..4, ch, any::<bool>()).prop_map(|(n, c, r)| Op::ExternalEdit(n, c, r)),
        2 => any::<bool>().prop_map(Op::ExternalAppend),
        2 => prop::option::of(1usize..3).prop_map(Op::CompleteWrites),
        3 => Just(Op::Pump),
        1 => any::<bool>().prop_map(Op::DeferWrites),
        1 => prop::bool::weighted(0.2).prop_map(Op::FailWrites),
        1 => Just(Op::Suspend),
        1 => any::<bool>().prop_map(Op::SourceMode),
    ]
}

/// The tags ("L3:", "R5:") of a text's lines.
fn tags(text: &str) -> BTreeSet<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim_start_matches(['-', ' ']);
            let colon = l.find(':')?;
            let tag = &l[..colon];
            (tag.len() > 1
                && tag[1..].chars().all(|c| c.is_ascii_digit())
                && matches!(&tag[..1], "L" | "R"))
            .then(|| tag.to_owned())
        })
        .collect()
}

fn pump(host: &LoggingHost, page: &mut PageController) {
    loop {
        let events = host.fake.take_events();
        if events.is_empty() {
            return;
        }
        for e in &events {
            page.handle_host_event(e);
        }
    }
}

fn run(ops: Vec<Op>, merge: bool, save_delay: u32) {
    let initial = "- R0: z innej strony\n- L0: tu pisane\n";
    let host = LoggingHost::new(initial);
    let mut page = PageController::new();
    page.set_now(common::NOW);
    page.set_save_delay(save_delay);
    if merge {
        page.set_merge_function(Some(Box::new(merge3)));
    }
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path(PAGE);
    let mut created: BTreeSet<String> = tags(initial);
    let (mut next_local, mut next_remote) = (1, 1);
    let mut unreported = false;

    for (step, op) in ops.iter().enumerate() {
        match op {
            Op::Type(n, c) if page.source_mode() => {
                // The source editor: a character at the end of an "L" line.
                let source = page.source_text();
                let ends: Vec<usize> = source
                    .match_indices("- L")
                    .filter_map(|(i, _)| source[i..].find('\n').map(|e| i + e))
                    .collect();
                if !ends.is_empty() {
                    page.edit_source_text(ends[n % ends.len()], 0, &c.to_string());
                }
            }
            Op::Type(n, c) => {
                let rows: Vec<usize> = (0..page.blocks().count())
                    .filter(|&r| page.blocks().edit_text_at(r).starts_with('L'))
                    .collect();
                if !rows.is_empty() {
                    let row = rows[n % rows.len()];
                    let text = format!("{}{c}", page.blocks().edit_text_at(row));
                    page.start_editing(row as isize, -1);
                    page.set_edit_text(row as isize, &text, text.len() as isize);
                }
            }
            Op::NewBlock if page.source_mode() => {
                let source = page.source_text();
                let line = format!(
                    "{}- L{next_local}: nowy ąę\n",
                    if source.ends_with('\n') || source.is_empty() {
                        ""
                    } else {
                        "\n"
                    }
                );
                if page.edit_source_text(source.len(), 0, &line) == SourceEditResult::Applied {
                    created.insert(format!("L{next_local}"));
                    next_local += 1;
                }
            }
            Op::NewBlock => {
                let last = page.blocks().count() as isize - 1;
                let body = format!("L{next_local}: nowy ąę");
                if page.insert_block_after(last, &body) >= 0 {
                    created.insert(format!("L{next_local}"));
                    next_local += 1;
                }
            }
            Op::Save => {
                page.save();
            }
            Op::SaveInBackground => page.save_in_background(),
            Op::FireSaveTimer => page.fire_save_timer(),
            Op::RunQueued => {
                page.run_queued();
            }
            Op::FireRetryTimer => page.fire_retry_timer(),
            Op::ExternalEdit(n, c, reported) => {
                host.complete(None);
                let file = host.fake.file(PAGE);
                let mut lines: Vec<String> =
                    file.split_inclusive('\n').map(str::to_owned).collect();
                let remote: Vec<usize> = (0..lines.len())
                    .filter(|&i| lines[i].starts_with("- R"))
                    .collect();
                if !remote.is_empty() {
                    let i = remote[n % remote.len()];
                    let line = &mut lines[i];
                    let at = line.trim_end_matches('\n').len();
                    line.insert(at, *c);
                    host.external(&lines.concat(), *reported);
                    unreported = !reported;
                }
            }
            Op::ExternalAppend(reported) => {
                host.complete(None);
                let mut file = host.fake.file(PAGE);
                if !file.is_empty() && !file.ends_with('\n') {
                    file.push('\n');
                }
                file += &format!("- R{next_remote}: od agenta żółw\n");
                created.insert(format!("R{next_remote}"));
                next_remote += 1;
                host.external(&file, *reported);
                unreported = !reported;
            }
            Op::CompleteWrites(count) => host.complete(*count),
            Op::Pump => pump(&host, &mut page),
            Op::DeferWrites(on) => host.fake.set_defer_writes(*on),
            Op::FailWrites(on) => host.fake.set_fail_writes(*on),
            Op::Suspend => page.suspend(),
            Op::SourceMode(on) => page.set_source_mode(*on),
        }
        page.take_events();

        // Never a mix: the file holds a text the editor sent or the other program's.
        for (text, by_editor) in host.changes.borrow().iter() {
            if *by_editor {
                assert!(
                    host.sent.borrow().contains(text),
                    "step {step}: the file holds a text never sent"
                );
            }
        }
        // No text lost: a tag once in the file stays there.
        let changes = host.changes.borrow();
        let mut seen = tags(initial);
        for (text, by_editor) in changes.iter() {
            let now = tags(text);
            let lost: Vec<&String> = seen.difference(&now).collect();
            assert!(
                lost.is_empty(),
                "step {step} ({op:?}): {lost:?} lost by {} in {text:?}",
                if *by_editor {
                    "the editor"
                } else {
                    "the other program"
                }
            );
            seen = now;
        }
        drop(changes);
        // The editor's own lines are never lost: those not saved yet are in the editor.
        let shown = tags(&page.source_text());
        for tag in created.iter().filter(|t| t.starts_with('L')) {
            let file = host.fake.file(PAGE);
            assert!(
                shown.contains(tag) || tags(&file).contains(tag),
                "step {step}: {tag} neither in the editor nor in the file"
            );
        }
        // The editor knows the file again (it read or wrote it).
        if page.saved_text() == host.fake.file(PAGE) {
            unreported = false;
        }
        // A clean page, with everything reported (and handed over) and written, shows the file.
        if matches!(op, Op::Pump)
            && !unreported
            && !page.dirty()
            && !page.conflict()
            && !page.write_in_flight()
            && host.fake.pending_writes() == 0
        {
            assert_eq!(
                page.source_text(),
                host.fake.file(PAGE),
                "step {step}: a clean page differs from its file"
            );
        }
    }

    // The page goes: everything is written, an unresolved conflict to its conflict copy.
    host.fake.set_fail_writes(false);
    host.fake.set_defer_writes(false);
    host.complete(None);
    pump(&host, &mut page);
    page.close();
    host.complete(None);
    let mut kept = tags(&host.fake.file(PAGE));
    for path in host.fake.files() {
        if path.contains(".conflict-") {
            kept.extend(tags(&host.fake.file(&path)));
        }
    }
    let lost: Vec<&String> = created.difference(&kept).collect();
    assert!(lost.is_empty(), "lost at the end: {lost:?}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn saving_never_mixes_or_loses_text(
        ops in prop::collection::vec(op(), 1..60),
        merge in prop::bool::weighted(0.75),
        save_delay in prop::sample::select(vec![0u32, 400]),
    ) {
        run(ops, merge, save_delay);
    }
}
