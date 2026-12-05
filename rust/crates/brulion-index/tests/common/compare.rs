//! `compare_indexes()` (`tests/common/indexcompare.h`): everything a VaultIndex derives compared
//! between two indexes holding the same files — the oracle of the index's incremental upkeep.

use brulion_index::*;
use brulion_markdown::Task;

pub fn describe_backlinks(links: &[Backlink]) -> Vec<String> {
    links
        .iter()
        .map(|b| format!("{}@{}#{:?}", b.path, b.link.from, b.block))
        .collect()
}

pub fn describe_outgoing(links: &[ResolvedLink]) -> Vec<String> {
    links
        .iter()
        .map(|l| format!("{}->{}", l.link.from, l.target.as_deref().unwrap_or("")))
        .collect()
}

pub fn describe_tags(tags: &[TagCount]) -> Vec<String> {
    tags.iter()
        .map(|t| {
            let paths: Vec<&str> = t.paths.iter().map(|p| &**p).collect();
            format!("{}({})={}:{}", t.tag, t.display, t.count, paths.join(","))
        })
        .collect()
}

pub fn describe_missing(missing: &[MissingPage]) -> Vec<String> {
    missing
        .iter()
        .map(|m| {
            let s: Vec<&str> = m.sources.iter().map(|p| &**p).collect();
            format!("{}:{}", m.name, s.join(","))
        })
        .collect()
}

pub fn describe_graph(g: &GraphData) -> Vec<String> {
    let mut out: Vec<String> = g
        .nodes
        .iter()
        .map(|n| {
            format!(
                "{}|{}|{}|{}{}",
                n.id,
                n.title,
                n.degree,
                u8::from(n.is_tag),
                u8::from(n.is_missing)
            )
        })
        .collect();
    out.extend(
        g.edges
            .iter()
            .map(|e| format!("{}->{}", e.source, e.target)),
    );
    out.sort();
    out
}

pub fn describe_task(t: &Task) -> String {
    format!(
        "{}|{:?}|{:?}|{}|{:?}|{}",
        t.line, t.status, t.priority, t.text, t.due, t.recurrence
    )
}

pub fn describe_tasks(tasks: &[TaskRef]) -> Vec<String> {
    tasks
        .iter()
        .map(|t| format!("{}#{}:{}", t.path, t.block, describe_task(&t.task)))
        .collect()
}

pub fn describe_reminders(reminders: &[ReminderRef]) -> Vec<String> {
    reminders
        .iter()
        .map(|r| {
            format!(
                "{}#{}:{:?}|{}|{}|{}|{}",
                r.path,
                r.block,
                r.reminder.at,
                u8::from(r.reminder.alarm),
                r.reminder.text,
                r.reminder.recurrence,
                r.task.as_ref().map_or("-".to_owned(), |t| describe_task(t))
            )
        })
        .collect()
}

pub fn describe_property_keys(keys: &[PropertyKeyInfo]) -> Vec<String> {
    keys.iter()
        .map(|k| format!("{}({}):{}", k.key, k.type_name, k.count))
        .collect()
}

pub fn describe_property_values(values: &[PropertyValueCount]) -> Vec<String> {
    values
        .iter()
        .map(|v| format!("{}:{}", v.value, v.count))
        .collect()
}

pub fn describe_search(hits: &[SearchHit]) -> Vec<String> {
    hits.iter()
        .map(|h| {
            format!(
                "{}:{}:{}",
                h.path,
                h.line.map_or(-1, |l| l as i64),
                h.excerpt
            )
        })
        .collect()
}

fn strs<T: AsRef<str>>(v: &[T]) -> Vec<String> {
    v.iter().map(|p| p.as_ref().to_owned()).collect()
}

/// Compares everything derived by `a` and `b` (which must hold the same files).
pub fn compare_indexes(a: &VaultIndex, b: &VaultIndex, step: &str) {
    assert_eq!(strs(&a.paths()), strs(&b.paths()), "{step}");
    for i in [a, b] {
        assert_eq!(i.note_count(), i.paths().len(), "{step}");
        assert_eq!(i.journal_count(), i.journals().len(), "{step}");
    }
    assert_eq!(strs(&a.attachments()), strs(&b.attachments()), "{step}");
    let mut all = strs(&a.paths());
    all.extend(strs(&a.attachments()));
    for p in &all {
        assert_eq!(
            describe_outgoing(&a.outgoing_links(p)),
            describe_outgoing(&b.outgoing_links(p)),
            "{step}: outgoing {p}"
        );
        assert_eq!(
            describe_backlinks(&a.backlinks(p)),
            describe_backlinks(&b.backlinks(p)),
            "{step}: backlinks {p}"
        );
        assert_eq!(a.links_to(p), b.links_to(p), "{step}: links to {p}");
        assert_eq!(
            a.unlinked_references(p).len(),
            b.unlinked_references(p).len(),
            "{step}: unlinked {p}"
        );
    }
    assert_eq!(
        describe_missing(&a.missing_pages()),
        describe_missing(&b.missing_pages()),
        "{step}"
    );
    assert_eq!(describe_tags(&a.tags()), describe_tags(&b.tags()), "{step}");
    assert_eq!(
        describe_tasks(&a.tasks()),
        describe_tasks(&b.tasks()),
        "{step}"
    );
    assert_eq!(
        describe_reminders(&a.reminders()),
        describe_reminders(&b.reminders()),
        "{step}"
    );
    assert_eq!(*a.journals(), *b.journals(), "{step}");
    assert_eq!(
        strs(&a.notes_with_queries()),
        strs(&b.notes_with_queries()),
        "{step}"
    );
    assert_eq!(
        describe_property_keys(&a.property_keys()),
        describe_property_keys(&b.property_keys()),
        "{step}"
    );
    for k in a.property_keys().iter() {
        assert_eq!(
            describe_property_values(&a.property_values(&k.key, "", 100)),
            describe_property_values(&b.property_values(&k.key, "", 100)),
            "{step}: values of {}",
            k.key
        );
    }
    for id in ["id1", "id2"] {
        assert_eq!(a.block_by_id(id), b.block_by_id(id), "{step}: block {id}");
    }
    for t in [
        "A", "a", "b", "C", "D", "E", "Ż", "img.png", "Brak", "x/A", "sub/A", "W", "q", "c",
    ] {
        assert_eq!(
            a.resolve_link(t, "x/Q.md"),
            b.resolve_link(t, "x/Q.md"),
            "{step}: resolve {t}"
        );
    }
    assert_eq!(
        describe_graph(&a.graph(true, true)),
        describe_graph(&b.graph(true, true)),
        "{step}"
    );
    for q in ["zolw", "zadanie", "tekst inne", "nagl"] {
        assert_eq!(
            describe_search(&a.search(q, DEFAULT_SEARCH_LIMIT)),
            describe_search(&b.search(q, DEFAULT_SEARCH_LIMIT)),
            "{step}: search {q}"
        );
    }
}

/// The note paths of `suggest_pages("")` (recently updated first): the update order.
pub fn describe_recency(index: &VaultIndex) -> Vec<String> {
    index
        .suggest_pages("", 100000)
        .iter()
        .map(|s| s.path.to_string())
        .collect()
}

/// A small deterministic generator for the random edit sequences (the C++ uses
/// `QRandomGenerator(seed)`: other sequences, the same properties).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9e37_79b9_7f4a_7c15)
    }
    pub fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// A number in `0..n`.
    pub fn bounded(&mut self, n: usize) -> usize {
        (((self.next() >> 32) * n as u64) >> 32) as usize
    }
}
