//! Access to the index's internals for tests and the module's own tools (`IndexAccess` of
//! `vaultindex_p.h`): build counts of the derived lists and the whole state as sorted lines.

use std::sync::Arc;

use brulion_util::strings::utf16_cmp;

use crate::vaultindex::{Entry, VaultIndex, content_key};

/// How often a derived list was built from scratch: "sorted", "byRelevance", "paths",
/// "attachments", "tags", "tasks", "reminders", "journals", "missing", "tagTargets", "queryNotes",
/// "propertyKeys"; `None` for another name.
pub fn build_count(index: &VaultIndex, list: &str) -> Option<usize> {
    let b = index.builds.borrow();
    Some(match list {
        "sorted" => b.sorted,
        "byRelevance" => b.by_relevance,
        "paths" => b.paths,
        "attachments" => b.attachments,
        "tags" => b.tags,
        "tasks" => b.tasks,
        "reminders" => b.reminders,
        "journals" => b.journals,
        "missing" => b.missing,
        "tagTargets" => b.tag_targets,
        "queryNotes" => b.query_notes,
        "propertyKeys" => b.property_keys,
        _ => return None,
    })
}

/// A note's record.
pub fn entry(index: &VaultIndex, path: &str) -> Option<Arc<Entry>> {
    index.shared_entry(path)
}

/// Every note's record, by path.
pub fn sorted_entries(index: &VaultIndex) -> Arc<Vec<Arc<Entry>>> {
    index.sorted_entries()
}

/// One note's link plans: the indices of its path-based links that resolve to nothing, and of
/// the links whose plans the note keeps (`None`: it keeps no list; the C++'s null pointer), each
/// with whether the link has a key (tests: the kept plans are exactly the unresolved links').
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPlans {
    pub path: Arc<str>,
    pub unresolved: Vec<usize>,
    pub kept: Option<Vec<(usize, bool)>>,
}

/// [`LinkPlans`] of every note, by path.
pub fn link_plans(index: &VaultIndex) -> Vec<LinkPlans> {
    let mut out: Vec<LinkPlans> = index
        .entries
        .values()
        .map(|slot| LinkPlans {
            path: slot.entry.path.clone(),
            unresolved: (0..slot.links.len())
                .filter(|&i| slot.links[i].target.is_none() && !slot.links[i].key.is_empty())
                .collect(),
            kept: slot.unresolved_plans.as_ref().map(|kept| {
                kept.iter()
                    .map(|(i, _)| (*i, !slot.links[*i].key.is_empty()))
                    .collect()
            }),
        })
        .collect();
    out.sort_by(|a, b| utf16_cmp(&a.path, &b.path));
    out
}

/// The keys a note's path-based links are filed under, in order (the index keeps one string per
/// distinct key: tests compare them with `Arc::ptr_eq`).
pub fn link_keys(index: &VaultIndex, path: &str) -> Vec<Arc<str>> {
    index
        .slot(path)
        .map(|s| s.links.iter().map(|l| l.key.clone()).collect())
        .unwrap_or_default()
}

/// Everything the index keeps about its notes but the change log, the full-text index and the
/// derived lists, as sorted lines (tests: two indexes hold the same state). The lines are the
/// C++'s `describeState()`.
pub fn describe_state(index: &VaultIndex) -> Vec<String> {
    let mut out = Vec::new();
    for (path, slot) in &index.entries {
        let e = &slot.entry;
        let links: Vec<String> = slot
            .links
            .iter()
            .map(|l| format!("{}:{}>{}", l.link, l.key, l.target.as_deref().unwrap_or("")))
            .collect();
        let refs: Vec<String> = e.refs.iter().map(|r| r.to_string()).collect();
        let names: Vec<String> = e
            .names
            .iter()
            .map(|n| format!("{}/{}", n.folded, n.alias))
            .collect();
        out.push(format!(
            "note {} seq {} key {} links [{}] refs [{}] names [{}] folded {}",
            path,
            e.seq,
            e.content_key,
            links.join(" "),
            refs.join(" "),
            names.join(" "),
            e.folded_path
        ));
    }
    for a in &index.attachment_set {
        out.push(format!("attachment {a}"));
    }
    for (p, text) in &index.canvas_sources {
        out.push(format!("canvas {} {}", p, content_key(text)));
    }
    for line in index.names.describe() {
        out.push(format!("name {line}"));
    }
    let sets = |out: &mut Vec<String>,
                what: &str,
                map: &mut dyn Iterator<Item = (&str, &crate::smallsets::PathSet)>| {
        for (k, set) in map {
            let sorted = set.sorted();
            let items: Vec<&str> = sorted.iter().map(|p| &**p).collect();
            out.push(format!("{what} {k} -> {}", items.join("|")));
        }
    };
    let counts =
        |out: &mut Vec<String>,
         what: &str,
         map: &mut dyn Iterator<Item = (&str, &crate::smallsets::PathCounts)>| {
            for (k, c) in map {
                let items: Vec<String> = c
                    .keys()
                    .iter()
                    .map(|p| format!("{}*{}", p, c.value(p)))
                    .collect();
                out.push(format!("{what} {k} -> {}", items.join("|")));
            }
        };
    sets(
        &mut out,
        "sourcesByKey",
        &mut index.sources_by_key.iter().map(|(k, v)| (&**k, v)),
    );
    counts(
        &mut out,
        "incoming",
        &mut index.incoming.iter().map(|(k, v)| (&**k, v)),
    );
    counts(
        &mut out,
        "unresolved",
        &mut index.unresolved.iter().map(|(k, v)| (&**k, v)),
    );
    sets(
        &mut out,
        "blockOwners",
        &mut index.block_owners.iter().map(|(k, v)| (k.as_str(), v)),
    );
    sets(
        &mut out,
        "blockRefSources",
        &mut index.block_ref_sources.iter().map(|(k, v)| (k.as_str(), v)),
    );
    counts(
        &mut out,
        "tag",
        &mut index.tag_index.iter().map(|(k, v)| (k.as_str(), v)),
    );
    sets(
        &mut out,
        "taskIdOwners",
        &mut index.task_id_owners.iter().map(|(k, v)| (k.as_str(), v)),
    );
    sets(
        &mut out,
        "taskDependents",
        &mut index.task_dependents.iter().map(|(k, v)| (k.as_str(), v)),
    );
    for (k, f) in &index.note_folders {
        let others: Vec<String> = f.others.iter().map(|(s, n)| format!("{s}*{n}")).collect();
        out.push(format!(
            "folder {} -> {}*{} [{}]",
            k,
            f.spelled,
            f.notes,
            others.join("|")
        ));
    }
    out.push(format!("seq {}", index.current_seq()));
    out.sort_by(|a, b| utf16_cmp(a, b));
    out
}
