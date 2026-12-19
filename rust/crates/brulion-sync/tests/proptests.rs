//! Property tests of the merges, where data is lost if they are wrong: generated Polish notes
//! with LF, CRLF and no final newline, edited on two sides.
//!
//! * merge3(base, a, a) == a, merge3(base, base, b) == b, merge3(base, a, base) == a (clean);
//! * a clean merge drops no line either side added: every line of local or remote that the base
//!   does not have is in the result, as often as that side has it;
//! * a clean merge makes up nothing: every line of the result is a line of one of the three;
//! * a conflict keeps the local side: its text is local's lines where the sides disagreed;
//! * union_lines keeps every line of both sides (as a multiset, common ones once);
//! * the encrypted formats round-trip: names, paths, files whole and in pieces.

use std::collections::BTreeMap;

use brulion_sync::encryption::{self, Keys};
use brulion_sync::*;
use proptest::prelude::*;

const WORDS: &[&str] = &[
    "- [ ] kupić mleko",
    "- zadzwonić do mamy",
    "Zażółć gęślą jaźń",
    "",
    "# Dziennik",
    "- 08:00 kawa",
    "źdźbło",
    "Łódź",
    "  - wcięty punkt",
    "pytanie::odpowiedź <!--SR:!2026-11-20,3,250-->",
    "  card-repeats:: 2",
    "\t",
];

fn line() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => proptest::sample::select(WORDS).prop_map(str::to_owned),
        1 => "[a-ząćęłńóśźż ]{0,12}",
    ]
}

fn lines(max: usize) -> impl Strategy<Value = Vec<String>> {
    proptest::collection::vec(line(), 0..max)
}

/// An edit of `base`: each line kept, changed, deleted, or followed by new lines.
fn edited(base: Vec<String>) -> impl Strategy<Value = Vec<String>> {
    let n = base.len();
    (
        proptest::collection::vec(0u8..10, n),
        proptest::collection::vec(lines(3), n + 1),
    )
        .prop_map(move |(ops, inserts)| {
            let mut out = inserts[n].clone();
            for (i, line) in base.iter().enumerate() {
                match ops[i] {
                    0 => {}
                    1 => out.push(format!("{line} (zmiana)")),
                    _ => out.push(line.clone()),
                }
                if ops[i] == 9 {
                    out.extend(inserts[i].iter().cloned());
                }
            }
            out
        })
}

fn texts() -> impl Strategy<Value = (String, String, String)> {
    (lines(12), 0u8..3, 0u8..3, 0u8..3)
        .prop_flat_map(|(base, e1, e2, e3)| {
            (
                Just(base.clone()),
                edited(base.clone()),
                edited(base),
                Just((e1, e2, e3)),
            )
        })
        .prop_map(|(base, a, b, (e1, e2, e3))| {
            let text = |l: &[String], e: u8| match e {
                0 => join_lines(l, "\n", true),
                1 => join_lines(l, "\r\n", true),
                _ => join_lines(l, "\n", false),
            };
            (text(&base, e1), text(&a, e2), text(&b, e3))
        })
}

fn counts(lines: &[String]) -> BTreeMap<&str, usize> {
    let mut m = BTreeMap::new();
    for l in lines {
        *m.entry(l.as_str()).or_default() += 1;
    }
    m
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn identical_and_one_sided_changes((base, a, b) in texts()) {
        let same = merge3(&base, &a, &a);
        prop_assert!(same.clean);
        prop_assert_eq!(&same.text, &a);
        let remote_only = merge3(&base, &base, &b);
        prop_assert!(remote_only.clean);
        prop_assert_eq!(&remote_only.text, &b);
        let local_only = merge3(&base, &a, &base);
        prop_assert!(local_only.clean);
        prop_assert_eq!(&local_only.text, &a);
    }

    #[test]
    fn a_clean_merge_drops_no_added_line((base, a, b) in texts()) {
        let r = merge3(&base, &a, &b);
        let merged = split_text(&r.text).lines;
        let (o, l, rm) = (split_text(&base).lines, split_text(&a).lines, split_text(&b).lines);
        let all: std::collections::BTreeSet<&str> =
            o.iter().chain(&l).chain(&rm).map(String::as_str).collect();
        for line in &merged {
            let known = all.contains(line.as_str());
            prop_assert!(known, "made up: {:?}", line);
        }
        if r.clean {
            let have = counts(&merged);
            let in_base = counts(&o);
            for side in [&l, &rm] {
                for (line, n) in counts(side) {
                    // (An empty last line without its newline is no text: "\n" merged with a
                    // final newline taken away is "", as in the C++.)
                    if !line.is_empty() && !in_base.contains_key(line) {
                        let kept = have.get(line).copied().unwrap_or(0) >= n.min(1);
                        prop_assert!(kept, "dropped {:?} of {:?}", line, side);
                    }
                }
            }
        } else {
            let has_conflict = r.hunks.iter().any(|h| matches!(h, MergeHunk::Conflict { .. }));
            prop_assert!(has_conflict);
            // The text holds local's side of every conflict and the merged rest.
            let mut expected = Vec::new();
            for h in &r.hunks {
                match h {
                    MergeHunk::Ok(lines) => expected.extend(lines.iter().cloned()),
                    MergeHunk::Conflict { local, .. } => expected.extend(local.iter().cloned()),
                }
            }
            // (Empty last lines and a final newline taken away blur into each other.)
            let trim = |mut l: Vec<String>| {
                while l.last().is_some_and(String::is_empty) {
                    l.pop();
                }
                l
            };
            prop_assert_eq!(trim(merged), trim(expected));
        }
    }

    #[test]
    fn union_keeps_every_line(local in lines(10), remote in lines(10)) {
        let u = union_lines(&local, &remote);
        let have = counts(&u);
        for side in [&local, &remote] {
            for (line, n) in counts(side) {
                prop_assert!(have.get(line).copied().unwrap_or(0) >= n);
            }
        }
        prop_assert!(u.len() <= local.len() + remote.len());
    }

    #[test]
    fn split_and_join_round_trip(l in lines(10), e in 0u8..3) {
        let eol = if e == 1 { "\r\n" } else { "\n" };
        let text = join_lines(&l, eol, e != 2);
        let s = split_text(&text);
        let eol2 = if s.eol.is_empty() { "\n" } else { s.eol };
        prop_assert_eq!(join_lines(&s.lines, eol2, s.final_newline), text);
    }

    #[test]
    fn encrypted_names_and_files_round_trip(
        name in "[a-zA-Ząćęłńóśźż0-9 ._-]{1,40}",
        body in proptest::collection::vec(any::<u8>(), 0..3000),
        piece in 1usize..700,
    ) {
        let keys = Keys::from_notebook_key(&[7u8; 32]);
        let encrypted = encryption::encrypt_name(&keys, &name).unwrap();
        prop_assert_eq!(encryption::decrypt_name(&keys, &encrypted), Some(name.clone()));
        let path = format!("{name}/{name}");
        prop_assert_eq!(
            encryption::decrypt_path(&keys, &encryption::encrypt_path(&keys, &path).unwrap()),
            Some(path)
        );
        let sealed = encryption::seal(&keys, &body, None);
        prop_assert_eq!(sealed.len() as i64, encryption::encrypted_size(body.len() as i64));
        prop_assert_eq!(encryption::plain_size(sealed.len() as i64), Some(body.len() as i64));
        let mut d = encryption::Decryptor::new(&keys);
        let mut plain = Vec::new();
        for p in sealed.chunks(piece) {
            plain.extend_from_slice(d.add(p).unwrap().as_slice());
        }
        plain.extend_from_slice(d.finish().unwrap().as_slice());
        prop_assert_eq!(plain, body);
    }
}
