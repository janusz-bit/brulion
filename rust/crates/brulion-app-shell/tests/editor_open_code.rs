//! Fenced code typed into a list item and not closed yet: the rows after it stay rows, in the file
//! too, and the line that closes it there is none of the row's text. An editor that stays open and
//! saves again goes on in the code, whatever happened to the row or the note meanwhile.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EditorBlock, EditorStateResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde_json::{Value, json};

const NOTE: &str = "/vault/Plan.md";

struct Editor {
    shell: AppShell,
    fs: MemFs,
}

impl Editor {
    fn open(note: &str) -> Editor {
        let fs = MemFs::new();
        fs.mkdir_p("/vault");
        fs.write_file(NOTE, note.as_bytes(), None);
        let dt = jiff::civil::date(2026, 12, 7).at(10, 30, 0, 0);
        let shell = AppShell::new(
            Arc::new(fs.clone()),
            Arc::new(FixedClock::new(dt, 1_796_639_400_000)),
            ShellConfig {
                platform: PlatformKind::Linux,
                language: UiLanguage::Pl,
                vault_path: Some("/vault".to_string()),
                ..ShellConfig::default()
            },
        );
        Editor { shell, fs }
    }

    fn state(&mut self) -> EditorStateResult {
        let open = self
            .shell
            .handle_rpc("editor.open", json!({ "pageId": "Plan.md" }));
        serde_json::from_value(open.unwrap()).unwrap()
    }

    fn run(&mut self, command: Value) -> EditorStateResult {
        let params = json!({ "pageId": "Plan.md", "command": command });
        let state = self.shell.handle_rpc("editor.command", params);
        serde_json::from_value(state.unwrap()).unwrap()
    }

    /// An editor of row `id` that began from `base` saves `text`.
    fn save(&mut self, id: &str, text: &str, base: &str) -> EditorStateResult {
        let update =
            json!({ "type": "updateBlock", "blockId": id, "text": text, "baseText": base });
        self.run(update)
    }

    fn file(&self) -> String {
        String::from_utf8(self.fs.file(NOTE).unwrap()).unwrap()
    }
}

/// The id of the row whose text begins with `start`.
fn row<'a>(state: &'a EditorStateResult, start: &str) -> &'a EditorBlock {
    let found = state.blocks.iter().find(|b| b.text.starts_with(start));
    found.unwrap_or_else(|| panic!("no row {start:?}: {:?}", texts(state)))
}

fn texts(state: &EditorStateResult) -> Vec<(u32, &str)> {
    (state.blocks.iter())
        .map(|b| (b.indent, b.text.as_str()))
        .collect()
}

#[test]
fn a_row_left_in_the_middle_of_its_code_keeps_the_rows_after_it() {
    let mut editor = Editor::open("- Żółw\n\t- dziecko ąę\n- Ryba\n");
    let id = editor.state().blocks[0].id.clone();
    let rows = |first: &str| format!("- Żółw\n{first}\t- dziecko ąę\n- Ryba\n");

    // The row stays open, so each save goes over the text typed before it.
    let steps = [
        ("Żółw\n```js", "  ```js\n  ```\n"),
        ("Żółw\n```js\nlet a = 1;", "  ```js\n  let a = 1;\n  ```\n"),
        ("Żółw\n```js\nlet a = 1;", "  ```js\n  let a = 1;\n  ```\n"),
        (
            "Żółw\n```js\nlet a = 1;\n```",
            "  ```js\n  let a = 1;\n  ```\n",
        ),
        (
            "Żółw\n```js\nlet a = 1;\n```\nż",
            "  ```js\n  let a = 1;\n  ```\n  ż\n",
        ),
    ];
    let mut base = "Żółw";
    for (typed, saved) in steps {
        let state = editor.save(&id, typed, base);
        base = typed;
        assert_eq!(editor.file(), rows(saved), "{typed:?}");
        assert_eq!(
            texts(&state),
            [(0, typed), (1, "dziecko ąę"), (0, "Ryba")],
            "{typed:?}"
        );
        assert_eq!(state.draft_kept_as, None, "{typed:?}");
    }

    // A save that changed nothing is no step to undo; closing the code by hand is one.
    for saved in [steps[3].1, steps[1].1, steps[0].1, ""] {
        editor.run(json!({ "type": "undo" }));
        assert_eq!(editor.file(), rows(saved));
    }
}

/// Outside lists code left open goes on to the end of the note, as Markdown has it.
#[test]
fn a_paragraph_left_in_the_middle_of_its_code_is_saved_as_typed() {
    let mut editor = Editor::open("# Plan\r\n\r\nŻółw\r\n\r\n- Ryba\r\n");
    let id = row(&editor.state(), "Żółw").id.clone();
    let state = editor.save(&id, "~~~~ py\nif ż:", "Żółw");
    assert_eq!(
        editor.file(),
        "# Plan\r\n\r\n~~~~ py\r\nif ż:\r\n\r\n- Ryba\r\n"
    );
    assert_eq!(row(&state, "~~~~ py").text, "~~~~ py\nif ż:");
    let state = editor.save(&id, "~~~~ py\nif ż:\n    kod()\n~~~~", "~~~~ py\nif ż:");
    assert_eq!(state.draft_kept_as, None);
    assert_eq!(
        editor.file(),
        "# Plan\r\n\r\n~~~~ py\r\nif ż:\r\n    kod()\r\n~~~~\r\n\r\n- Ryba\r\n"
    );
}

/// What is typed on after a command on the row, or a change of the note, goes on in the code: the
/// row's text is what was typed, and the file has one line that closes it.
#[test]
fn typing_goes_on_in_the_code_after_anything_that_happens_to_the_row() {
    type Meanwhile = fn(&mut Editor, &str) -> EditorStateResult;
    let on_the_row: [(&str, Meanwhile, &str); 9] = [
        (
            "nothing",
            |e, _| e.state(),
            "- Kot\n- Żółw\nCODE\n\t- dziecko\n- Ryba\n",
        ),
        (
            "Tab",
            |e, id| e.run(json!({ "type": "indentBlock", "blockId": id })),
            "- Kot\n\t- Żółw\n\tCODE\n\t\t- dziecko\n- Ryba\n",
        ),
        (
            "Tab and Shift+Tab",
            |e, id| {
                e.run(json!({ "type": "indentBlock", "blockId": id }));
                e.run(json!({ "type": "outdentBlock", "blockId": id }))
            },
            "- Kot\n- Żółw\nCODE\n\t- dziecko\n- Ryba\n",
        ),
        (
            "Alt+Up",
            |e, id| e.run(json!({ "type": "moveBlock", "blockId": id, "direction": "up" })),
            "- Żółw\nCODE\n\t- dziecko\n- Kot\n- Ryba\n",
        ),
        (
            "a checkbox",
            |e, id| e.run(json!({ "type": "toggleBlockTask", "blockId": id })),
            "- Kot\n- [ ] Żółw\nCODE\n\t- dziecko\n- Ryba\n",
        ),
        (
            "a new row at the end",
            |e, _| e.run(json!({ "type": "appendBlock", "text": "Ptak" })),
            "- Kot\n- Żółw\nCODE\n\t- dziecko\n- Ryba\n- Ptak\n",
        ),
        (
            "the row after it deleted",
            |e, _| {
                let id = row(&e.state(), "Ryba").id.clone();
                e.run(json!({ "type": "deleteBlock", "blockId": id }))
            },
            "- Kot\n- Żółw\nCODE\n\t- dziecko\n",
        ),
        (
            "another view of the note",
            |e, _| e.run(json!({ "type": "setMode", "mode": "document" })),
            "---\nbrulion: document\n---\n- Kot\n- Żółw\nCODE\n\t- dziecko\n- Ryba\n",
        ),
        (
            "the file changed by another program",
            |e, _| {
                let changed = e.file().replace("- Kot", "- Kotek\n- Mysz");
                e.fs.write_file(NOTE, changed.as_bytes(), None);
                e.state()
            },
            "- Kotek\n- Mysz\n- Żółw\nCODE\n\t- dziecko\n- Ryba\n",
        ),
    ];
    for (what, meanwhile, file) in on_the_row {
        let mut editor = Editor::open("- Kot\n- Żółw\n\t- dziecko\n- Ryba\n");
        let id = row(&editor.state(), "Żółw").id.clone();
        let typed = "Żółw\n```js\nlet ą = 1;";
        editor.save(&id, typed, "Żółw");
        let state = meanwhile(&mut editor, &id);
        assert_eq!(row(&state, "Żółw").text, typed, "{what}");
        let with = |code: &str| {
            let line = |line: &str| match line.strip_suffix("CODE") {
                Some(indent) => code.lines().map(|l| format!("{indent}  {l}\n")).collect(),
                None => format!("{line}\n"),
            };
            file.lines().map(line).collect::<String>()
        };
        assert_eq!(editor.file(), with("```js\nlet ą = 1;\n```"), "{what}");

        let on = "Żółw\n```js\nlet ą = 1;\nlet ż = 2;";
        let state = editor.save(&id, on, typed);
        assert_eq!(state.draft_kept_as, None, "{what}");
        assert_eq!(row(&state, "Żółw").text, on, "{what}");
        let longer = with("```js\nlet ą = 1;\nlet ż = 2;\n```");
        assert_eq!(editor.file(), longer, "{what}");
    }
}

/// The note changed by another program so that nothing needs the line which closed the code: it
/// is the row's, and stays in the file when another row is edited.
#[test]
fn a_line_another_program_left_in_the_file_is_shown_and_kept() {
    let mut editor = Editor::open("- Żółw\n\t- dziecko\n- Ryba\n");
    let id = editor.state().blocks[0].id.clone();
    editor.save(&id, "Żółw\n```js\nlet ą = 1;", "Żółw");
    let without_child = editor.file().replace("\t- dziecko\n", "");
    assert_eq!(
        without_child,
        "- Żółw\n  ```js\n  let ą = 1;\n  ```\n- Ryba\n"
    );
    (editor.fs).write_file(NOTE, without_child.as_bytes(), None);

    let state = editor.state();
    assert_eq!(state.blocks[0].text, "Żółw\n```js\nlet ą = 1;\n```");
    let fish = row(&state, "Ryba").id.clone();
    editor.save(&fish, "Rybka", "Ryba");
    assert_eq!(editor.file(), without_child.replace("Ryba", "Rybka"));
}

/// Enter in code that is not closed is a line break in it, and the line that closes it for the rows
/// after it goes below; typing goes on in the new line, and one undo takes the break back.
#[test]
fn enter_in_open_code_is_a_line_break_in_it() {
    const CODE: &str = "Żółw\n```js\nlet ą = 1;";
    let cases = [
        (
            "- Żółw\n\t- dziecko\n",
            "let ą = 1;",
            "- Żółw\n  ```js\n  let ą = 1;\n\n  ```\n\t- dziecko\n",
        ),
        (
            "- Żółw\n\t- dziecko\n",
            "let ą",
            "- Żółw\n  ```js\n  let ą\n   = 1;\n  ```\n\t- dziecko\n",
        ),
        // (Nothing below needs a line that closes the code.)
        (
            "- Żółw\n- Ryba\n",
            "let ą = 1;",
            "- Żółw\n  ```js\n  let ą = 1;\n\n- Ryba\n",
        ),
    ];
    for (note, before, file) in cases {
        let what = format!("{note:?} at {before:?}");
        let mut editor = Editor::open(note);
        let id = row(&editor.state(), "Żółw").id.clone();
        let after = editor.save(&id, CODE, "Żółw").blocks[1].clone();
        let saved = editor.file();
        let offset = "Żółw\n```js\n".chars().count() + before.chars().count();
        let split = json!({ "type": "splitBlock", "blockId": id, "offset": offset });
        let state = editor.run(split.clone());
        assert_eq!(editor.file(), file, "{what}");

        // The caret is in the new line, and the row after the code is what it was.
        let (head, tail) = CODE.split_at("Żółw\n```js\n".len() + before.len());
        let broken = format!("{head}\n{tail}");
        let rows = [(0, broken.as_str()), (after.indent, after.text.as_str())];
        assert_eq!(texts(&state), rows, "{what}");
        let focus = state.focus.expect("the caret goes on in the code");
        assert_eq!(
            (focus.block_id.as_str(), focus.offset),
            (id.as_str(), offset + 1)
        );

        // Another reader of the file sees the same rows. (The closing line is code's own there.)
        let mut reader = Editor::open(&editor.file());
        let read = reader.state();
        assert_eq!(read.blocks.len(), 2, "{what}");
        assert!(read.blocks[0].text.starts_with(broken.trim_end()), "{what}");
        assert_eq!(texts(&read)[1], rows[1], "{what}");

        editor.run(json!({ "type": "undo" }));
        assert_eq!(editor.file(), saved, "{what}");

        // A letter typed at the caret is in the code.
        editor.run(split);
        let typed = format!("{head}\nż{tail}");
        let state = editor.save(&id, &typed, &broken);
        assert_eq!(state.draft_kept_as, None, "{what}");
        assert_eq!(texts(&state), [(0, typed.as_str()), rows[1]], "{what}");
        let mut reader = Editor::open(&editor.file());
        let read = reader.state();
        assert!(read.blocks[0].text.starts_with(&typed), "{what}");
        assert_eq!(texts(&read)[1], rows[1], "{what}");
    }
}
