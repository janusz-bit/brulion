//! Where the C++ engine was found to differ from this port by the block editor's differential test
//! (brulion-app-editor's `tests/vim_oracle.rs`): the C++'s answers pinned.

use brulion_vim::{Buffer, Engine, Position, Register, Shared, TextBuffer};

fn run(text: &str, start: Position, keys: &str) -> (String, Position) {
    let mut b = TextBuffer::new(text);
    let mut s = Shared::default();
    let mut e = Engine::new();
    b.set_cursor(start);
    for k in brulion_vim::keys_from_notation(keys) {
        e.feed(&mut b, &mut s, &k);
    }
    (b.text(), b.cursor())
}

/// j / k onto a shorter line ending in a ZWJ sequence of characters outside the BMP: the C++'s
/// column (`len - 1`) stands on the last pair's second unit, clampNormal() walks back over the
/// whole sequence — the caret lands on its start, not on its last emoji.
#[test]
fn vertical_motion_onto_a_zwj_sequence() {
    let family = "👨\u{200d}👩\u{200d}👧";
    let text = format!("2026-11-23\n{family}\nx");
    assert_eq!(run(&text, Position::new(0, 10), "j").1, Position::new(1, 0));
    assert_eq!(run(&text, Position::new(2, 0), "$k").1, Position::new(1, 0));
    // A short line ending in a BMP letter: its start, as before.
    assert_eq!(
        run("Zażółć gęślą\nżółw\n", Position::new(0, 20), "j").1,
        Position::new(1, 6)
    );
    // An emoji alone: its start.
    assert_eq!(
        run("abcdef\na😀\n", Position::new(0, 5), "j").1,
        Position::new(1, 1)
    );
}

/// "Ayy after a charwise "a: the C++ joins the text first and takes that joined text as the
/// blocks of a register that had none — the appended line comes twice in the blocks.
#[test]
fn appending_lines_to_a_charwise_register() {
    let mut s = Shared::default();
    s.yanked(
        Some('a'),
        &Register {
            text: "a".into(),
            ..Register::default()
        },
    );
    s.yanked(
        Some('A'),
        &Register {
            text: "b".into(),
            linewise: true,
            blocks: "- b".into(),
            blockwise: false,
        },
    );
    let r = s.get(Some('a'));
    assert_eq!(r.text, "a\nb");
    assert!(r.linewise);
    assert_eq!(r.blocks, "a\nb\n- b");
}
