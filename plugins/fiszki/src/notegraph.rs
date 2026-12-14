//! The link weighting of whole-note reviews, ported from Obsidian Spaced Repetition (1.15.4):
//! `OsrNoteGraph` (the notes' link graph and its PageRank, `pagerank.js`) and
//! `SrsAlgorithmOsr.noteCalcNewSchedule` (a new note's ease from the eases of the notes it links
//! to and that link to it, weighted by their links and PageRank, then averaged with the note's own
//! cards' ease). docs/SYNTAX.md §15 "Notes to review".
//!
//! Everything is ordered by path (`BTreeMap`), so two devices rank and weigh a notebook alike.

use std::collections::{BTreeMap, HashMap};

use brulion_plugin_sdk::Value;
use brulion_plugin_sdk::brulion::NoteLink;

use crate::parser::{in_folders, is_log_page};
use crate::settings::Settings;

/// `links[source][target]`: how many times the note `source` links to the note `target`.
pub type Links = BTreeMap<String, BTreeMap<String, f64>>;

/// `pagerank.js`'s damping factor and stop as Obsidian Spaced Repetition calls it
/// (`graph.rank(0.85, 0.000001, …)`).
const ALPHA: f64 = 0.85;
const EPSILON: f64 = 0.000_001;
/// A bound `pagerank.js` has not; it converges long before (each step shrinks the change by α).
const MAX_STEPS: usize = 10_000;
/// The plugin's `maxLinkFactor` (Settings: "Maximum link contribution", default 1.0).
const MAX_LINK_FACTOR: f64 = 1.0;

/// `pagerank.js` (`link` + `rank`): every note that links or is linked is a node; an edge's weight
/// is its link count over its source's outgoing count; a note linking nowhere spreads its rank
/// over all nodes. Returns each node's rank (they sum to 1).
pub fn page_rank(links: &Links) -> BTreeMap<String, f64> {
    let mut outbound: BTreeMap<&str, f64> = BTreeMap::new();
    for (source, targets) in links {
        for (target, &count) in targets {
            *outbound.entry(source.as_str()).or_insert(0.0) += count;
            outbound.entry(target.as_str()).or_insert(0.0);
        }
    }
    if outbound.is_empty() {
        return BTreeMap::new();
    }
    let nodes: Vec<&str> = outbound.keys().copied().collect();
    let index: BTreeMap<&str, usize> = nodes.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    let n = nodes.len();
    let inverse = 1.0 / n as f64;

    // Normalised edges by source index.
    let mut edges: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for (source, targets) in links {
        let Some(&s) = index.get(source.as_str()) else {
            continue;
        };
        let out = outbound[source.as_str()];
        for (target, &count) in targets {
            if out > 0.0 {
                edges[s].push((index[target.as_str()], count / out));
            }
        }
    }

    let mut prob = vec![inverse; n];
    let mut delta = 1.0;
    let mut steps = 0;
    while delta > EPSILON && steps < MAX_STEPS {
        steps += 1;
        let before = prob.clone();
        let mut leak = 0.0;
        for (i, &p) in before.iter().enumerate() {
            if edges[i].is_empty() {
                leak += p;
            }
        }
        leak *= ALPHA;
        prob.iter_mut().for_each(|p| *p = 0.0);
        for (s, out) in edges.iter().enumerate() {
            for &(t, w) in out {
                prob[t] += ALPHA * before[s] * w;
            }
            prob[s] += (1.0 - ALPHA) * inverse + leak * inverse;
        }
        delta = prob
            .iter()
            .zip(before.iter())
            .map(|(a, b)| (a - b).abs())
            .sum();
    }
    nodes
        .into_iter()
        .zip(prob)
        .map(|(k, p)| (k.to_string(), p))
        .collect()
}

/// The notes' link graph and its PageRank (`OsrNoteGraph`).
#[derive(Debug, Default)]
pub struct NoteGraph {
    outgoing: Links,
    /// `incoming[target]`: `(source, count)` of every note linking to it.
    incoming: BTreeMap<String, Vec<(String, f64)>>,
    ranks: BTreeMap<String, f64>,
}

impl NoteGraph {
    pub fn new(outgoing: Links) -> Self {
        let mut incoming: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
        for (source, targets) in &outgoing {
            for (target, &count) in targets {
                incoming
                    .entry(target.clone())
                    .or_default()
                    .push((source.clone(), count));
            }
        }
        let ranks = page_rank(&outgoing);
        Self {
            outgoing,
            incoming,
            ranks,
        }
    }

    /// The note's PageRank, 0 for a note without links.
    pub fn rank(&self, path: &str) -> f64 {
        self.ranks.get(path).copied().unwrap_or(0.0)
    }

    /// `calcNoteLinkStat`: over the notes linking to `path` and those it links to that have an
    /// ease, Σ links × rank × ease, Σ links × rank and Σ links.
    fn link_stat(&self, path: &str, eases: &BTreeMap<String, f64>) -> (f64, f64, f64) {
        let (mut total, mut pg_total, mut count) = (0.0, 0.0, 0.0);
        let mut add = |other: &str, links: f64| {
            if let Some(&ease) = eases.get(other).filter(|e| **e != 0.0) {
                let rank = self.rank(other);
                total += links * rank * ease;
                pg_total += rank * links;
                count += links;
            }
        };
        for (source, links) in self.incoming.get(path).map(Vec::as_slice).unwrap_or(&[]) {
            add(source, *links);
        }
        if let Some(targets) = self.outgoing.get(path) {
            for (target, &links) in targets {
                add(target, links);
            }
        }
        (total, pg_total, count)
    }

    /// A new note's ease (`noteCalcNewSchedule`): `(1 − c) × base + c × Σ(links × rank × ease) /
    /// Σ(links × rank)` with `c = min(1, ln(links + 0.5) / ln 64)` (`c × base` when no linked note
    /// has an ease), averaged with the note's own ease (its cards') when it has one, rounded.
    pub fn new_note_ease(&self, path: &str, eases: &BTreeMap<String, f64>, base_ease: f64) -> f64 {
        let (total, pg_total, count) = self.link_stat(path, eases);
        let c = MAX_LINK_FACTOR * ((count + 0.5).ln() / 64f64.ln()).min(1.0);
        let linked = if count > 0.0 && pg_total > 0.0 {
            c * total / pg_total
        } else {
            c * base_ease
        };
        let mut ease = (1.0 - c) * base_ease + linked;
        if let Some(&own) = eases.get(path).filter(|e| **e != 0.0) {
            ease = (ease + own) / 2.0;
        }
        crate::fsrs::js_round(ease) as f64
    }
}

/// `NoteEaseList.setEaseForPath`: a second ease of a note is averaged with the first (a note to
/// review that has cards: its `sr-ease` and its cards' average).
pub fn add_ease(eases: &mut BTreeMap<String, f64>, path: &str, ease: f64) {
    let e = eases.entry(path.to_string()).or_insert(ease);
    if *e != ease {
        *e = (*e + ease) / 2.0;
    }
}

/// Minimal host surface needed to build [`NoteGraph`] for whole-note review weighting.
pub trait GraphHost {
    fn links(&mut self) -> Result<Vec<NoteLink>, String>;
    fn query_pages(&mut self, limit: usize, offset: usize) -> Result<Value, String>;
    fn page_path(&mut self, name: &str) -> Result<Option<String>, String>;
    fn read_note(&mut self, path: &str) -> Result<Option<String>, String>;
}

const LEGACY_MAX_PAGES: usize = 5000;

/// Converts resolved host links (`brulion.links`) into the weighted adjacency map for
/// [`NoteGraph`], leaving out ignored folders and review-log pages (`OsrNoteGraph.processLinks`).
pub fn links_from_resolved(resolved: &[NoteLink], st: &Settings) -> Links {
    let mut links = Links::new();
    for edge in resolved {
        if edge.count == 0
            || in_folders(&st.folders_to_ignore, &edge.source)
            || is_log_page(&edge.source)
        {
            continue;
        }
        *links
            .entry(edge.source.clone())
            .or_default()
            .entry(edge.target.clone())
            .or_insert(0.0) += edge.count as f64;
    }
    links
}

/// Legacy full-vault link scan used only as a fallback when running against an older host that
/// does not implement `brulion.links`.
fn collect_links_by_reading<H: GraphHost>(host: &mut H, st: &Settings) -> Result<Links, String> {
    let mut names: Vec<String> = Vec::new();
    let mut offset = 0usize;
    loop {
        let res = host.query_pages(1000, offset)?;
        let items = res
            .get("items")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let total = res.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
        for item in items {
            if let Some(page) = item.get("page").and_then(Value::as_str)
                && names.len() < LEGACY_MAX_PAGES
            {
                names.push(page.to_string());
            }
        }
        offset += items.len();
        if items.is_empty() || offset >= total || names.len() >= LEGACY_MAX_PAGES {
            break;
        }
    }
    let mut resolved: HashMap<String, Option<String>> = HashMap::new();
    let mut resolve = |host: &mut H, name: &str| -> Result<Option<String>, String> {
        if let Some(hit) = resolved.get(name) {
            return Ok(hit.clone());
        }
        let path = host.page_path(name)?.filter(|p| {
            let lower = p.to_ascii_lowercase();
            lower.ends_with(".md") || lower.ends_with(".markdown")
        });
        resolved.insert(name.to_string(), path.clone());
        Ok(path)
    };
    let mut links = Links::new();
    for name in names {
        let Some(source) = resolve(host, &name)? else {
            continue;
        };
        if in_folders(&st.folders_to_ignore, &source) || is_log_page(&source) {
            continue;
        }
        let Some(text) = host.read_note(&source)? else {
            continue;
        };
        for (target, count) in link_targets(&text) {
            if let Some(path) = resolve(host, &target)? {
                *links
                    .entry(source.clone())
                    .or_default()
                    .entry(path)
                    .or_insert(0.0) += count;
            }
        }
    }
    Ok(links)
}

/// Every note's resolved links to other notes, by path (`OsrNoteGraph.processLinks`). Uses
/// `brulion.links` from the host index so large vaults avoid reading every Markdown file; falls
/// back to full-vault note scanning only when talking to an older host without `brulion.links`.
pub fn collect_links<H: GraphHost>(host: &mut H, st: &Settings) -> Result<Links, String> {
    match host.links() {
        Ok(resolved) => Ok(links_from_resolved(&resolved, st)),
        Err(err) if err.contains("unknown host operation") => collect_links_by_reading(host, st),
        Err(err) => Err(err),
    }
}

/// The notes a note's text links to, as written (`[[Target]]`, `![[Target|alias]]`,
/// `[[Target#Heading]]`, `[text](Target.md)`), each with its count; outside code fences and inline
/// code. A wiki link's target is its part before `|`, `#` or `^`; a Markdown link's is its
/// URL-decoded path (`%20`) when it ends in `.md` and has no scheme.
pub fn link_targets(text: &str) -> BTreeMap<String, f64> {
    let mut out: BTreeMap<String, f64> = BTreeMap::new();
    let mut fence: Option<String> = None;
    for raw in crate::parser::split_content_lines(text) {
        let trimmed = raw.trim_start();
        if let Some(ref f) = fence {
            if trimmed.starts_with(f.as_str()) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = crate::parser::is_fence(trimmed) {
            fence = Some(f);
            continue;
        }
        let line = without_inline_code(raw);
        let mut rest = line.as_str();
        while let Some(a) = rest.find("[[") {
            let after = &rest[a + 2..];
            let Some(z) = after.find("]]") else {
                break;
            };
            let inner = &after[..z];
            let end = inner.find(['|', '#', '^']).unwrap_or(inner.len());
            let target = inner[..end].trim();
            if !target.is_empty() && !target.contains('[') {
                *out.entry(target.to_string()).or_insert(0.0) += 1.0;
            }
            rest = &after[z + 2..];
        }
        let mut rest = line.as_str();
        while let Some(a) = rest.find("](") {
            let after = &rest[a + 2..];
            let Some(z) = after.find(')') else {
                break;
            };
            let url = after[..z].trim();
            let path = url.split('#').next().unwrap_or("");
            if path.to_ascii_lowercase().ends_with(".md") && !path.contains("://") {
                let decoded = percent_decode(path);
                let decoded = decoded.trim_start_matches("./");
                *out.entry(decoded.to_string()).or_insert(0.0) += 1.0;
            }
            rest = &after[z + 1..];
        }
    }
    out
}

fn without_inline_code(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(a) = rest.find('`') {
        let after = &rest[a + 1..];
        let Some(z) = after.find('`') else {
            break;
        };
        out.push_str(&rest[..a]);
        rest = &after[z + 1..];
    }
    out.push_str(rest);
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && b[i + 1].is_ascii_hexdigit()
            && b[i + 2].is_ascii_hexdigit()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(edges: &[(&str, &str, f64)]) -> Links {
        let mut l = Links::new();
        for &(s, t, c) in edges {
            *l.entry(s.to_string())
                .or_default()
                .entry(t.to_string())
                .or_insert(0.0) += c;
        }
        l
    }

    fn eases(list: &[(&str, f64)]) -> BTreeMap<String, f64> {
        list.iter().map(|&(p, e)| (p.to_string(), e)).collect()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn page_rank_of_a_cycle_is_even_and_sums_to_one() {
        let r = page_rank(&links(&[
            ("a.md", "b.md", 1.0),
            ("b.md", "c.md", 1.0),
            ("c.md", "a.md", 1.0),
        ]));
        assert_eq!(r.len(), 3);
        for v in r.values() {
            assert!(close(*v, 1.0 / 3.0), "{r:?}");
        }
        assert!(close(r.values().sum::<f64>(), 1.0));
    }

    #[test]
    fn page_rank_matches_pagerank_js_on_a_star_with_a_dangling_hub() {
        // pagerank.js: link(a,hub) link(b,hub) link(c,hub); rank(0.85, 1e-6).
        // The hub links nowhere: its rank leaks evenly. Fixed point: leaves x, hub y,
        // x = 0.15/4 + 0.85·y/4, y = 0.15/4 + 0.85·(3x + y/4) → y ≈ 0.54198, x ≈ 0.15267.
        let r = page_rank(&links(&[
            ("a.md", "hub.md", 1.0),
            ("b.md", "hub.md", 1.0),
            ("c.md", "hub.md", 1.0),
        ]));
        assert!(close(r["hub.md"], 0.541_98), "{r:?}");
        assert!(close(r["a.md"], 0.152_67), "{r:?}");
        assert!(close(r.values().sum::<f64>(), 1.0));
    }

    #[test]
    fn a_note_without_linked_eases_starts_at_the_base_ease() {
        let g = NoteGraph::new(links(&[("nowa.md", "inna.md", 2.0)]));
        // Linked, but the other note has no ease: c × base + (1 − c) × base.
        assert_eq!(g.new_note_ease("nowa.md", &eases(&[]), 250.0), 250.0);
        // Not in the graph at all (a disconnected note).
        assert_eq!(g.new_note_ease("sama.md", &eases(&[]), 250.0), 250.0);
    }

    #[test]
    fn linked_eases_pull_a_new_note_by_links_and_rank() {
        // nowa → łatwa (×3), trudna → nowa: two linked notes with eases 300 and 150.
        let g = NoteGraph::new(links(&[
            ("nowa.md", "łatwa.md", 3.0),
            ("trudna.md", "nowa.md", 1.0),
            ("łatwa.md", "trudna.md", 1.0),
        ]));
        let e = eases(&[("łatwa.md", 300.0), ("trudna.md", 150.0)]);
        let (rl, rt) = (g.rank("łatwa.md"), g.rank("trudna.md"));
        let avg = (3.0 * rl * 300.0 + 1.0 * rt * 150.0) / (3.0 * rl + 1.0 * rt);
        let c = (4.5f64).ln() / 64f64.ln();
        let expected = ((1.0 - c) * 250.0 + c * avg).round();
        assert_eq!(g.new_note_ease("nowa.md", &e, 250.0), expected);
        assert!(expected > 250.0, "more links to the easy note: {expected}");
    }

    #[test]
    fn many_links_give_the_linked_notes_whole_weight() {
        // 64 links or more: c = 1, the base ease no longer counts.
        let g = NoteGraph::new(links(&[("nowa.md", "znana.md", 70.0)]));
        let e = eases(&[("znana.md", 190.0)]);
        assert_eq!(g.new_note_ease("nowa.md", &e, 250.0), 190.0);
    }

    #[test]
    fn the_notes_own_card_ease_is_averaged_in() {
        let g = NoteGraph::new(links(&[("nowa.md", "znana.md", 70.0)]));
        let e = eases(&[("znana.md", 190.0), ("nowa.md", 270.0)]);
        assert_eq!(g.new_note_ease("nowa.md", &e, 250.0), 230.0);
        // Without links: the base and the cards' ease, halved.
        let lone = NoteGraph::new(Links::new());
        assert_eq!(lone.new_note_ease("nowa.md", &e, 250.0), 260.0);
    }

    #[test]
    fn cyclic_and_disconnected_graphs_are_deterministic() {
        let edges = [
            ("Zażółć/gęślą.md", "jaźń.md", 1.0),
            ("jaźń.md", "Zażółć/gęślą.md", 2.0),
            ("jaźń.md", "jaźń.md", 1.0),
            ("wyspa/ą.md", "wyspa/ę.md", 1.0),
        ];
        let e = eases(&[("jaźń.md", 210.0), ("wyspa/ę.md", 290.0)]);
        let first = NoteGraph::new(links(&edges));
        let mut reversed = edges;
        reversed.reverse();
        let second = NoteGraph::new(links(&reversed));
        for p in ["Zażółć/gęślą.md", "jaźń.md", "wyspa/ą.md", "wyspa/ę.md"] {
            assert_eq!(first.rank(p).to_bits(), second.rank(p).to_bits(), "{p}");
            assert_eq!(
                first.new_note_ease(p, &e, 250.0),
                second.new_note_ease(p, &e, 250.0)
            );
        }
        // The island's new note follows its one neighbour, the cycle's its own.
        assert!(first.new_note_ease("wyspa/ą.md", &e, 250.0) > 250.0);
        assert!(first.new_note_ease("Zażółć/gęślą.md", &e, 250.0) < 250.0);
        assert!(close(
            ["Zażółć/gęślą.md", "jaźń.md", "wyspa/ą.md", "wyspa/ę.md"]
                .iter()
                .map(|p| first.rank(p))
                .sum::<f64>(),
            1.0
        ));
    }

    #[test]
    fn add_ease_averages_a_second_ease() {
        let mut e = BTreeMap::new();
        add_ease(&mut e, "a.md", 250.0);
        add_ease(&mut e, "a.md", 200.0);
        assert_eq!(e["a.md"], 225.0);
    }

    #[test]
    fn link_targets_reads_wiki_and_markdown_links_outside_code() {
        let text = "---\ntags: [review]\n---\n\
            Zob. [[Łódź]], [[Łódź|miasto]] i ![[Kraków#Wawel]].\n\
            `[[nie]]` [[Gdańsk^blok]] [tu](Notatki/Żółw%20morski.md) [www](https://x.pl/a.md)\n\
            ```\n[[w kodzie]]\n```\n";
        let t = link_targets(text);
        assert_eq!(t.get("Łódź"), Some(&2.0));
        assert_eq!(t.get("Kraków"), Some(&1.0));
        assert_eq!(t.get("Gdańsk"), Some(&1.0));
        assert_eq!(t.get("Notatki/Żółw morski.md"), Some(&1.0));
        assert!(!t.contains_key("nie"));
        assert!(!t.contains_key("w kodzie"));
        assert_eq!(t.len(), 4, "{t:?}");
    }

    struct MockGraphHost {
        resolved: Result<Vec<NoteLink>, String>,
        notes: BTreeMap<String, String>,
        by_name: BTreeMap<String, String>,
        links_calls: usize,
        query_calls: usize,
        page_calls: usize,
        read_calls: usize,
    }

    impl MockGraphHost {
        fn new(resolved: Result<Vec<NoteLink>, String>, files: &[(&str, &str, &str)]) -> Self {
            let mut notes = BTreeMap::new();
            let mut by_name = BTreeMap::new();
            for &(name, path, text) in files {
                notes.insert(path.to_string(), text.to_string());
                by_name.insert(name.to_string(), path.to_string());
                by_name.insert(path.to_string(), path.to_string());
            }
            Self {
                resolved,
                notes,
                by_name,
                links_calls: 0,
                query_calls: 0,
                page_calls: 0,
                read_calls: 0,
            }
        }
    }

    impl GraphHost for MockGraphHost {
        fn links(&mut self) -> Result<Vec<NoteLink>, String> {
            self.links_calls += 1;
            self.resolved.clone()
        }

        fn query_pages(&mut self, limit: usize, offset: usize) -> Result<Value, String> {
            self.query_calls += 1;
            let all: Vec<Value> = self
                .notes
                .keys()
                .map(|path| brulion_plugin_sdk::json!({ "page": path }))
                .collect();
            let total = all.len();
            let items: Vec<Value> = all.into_iter().skip(offset).take(limit).collect();
            Ok(brulion_plugin_sdk::json!({ "total": total, "items": items }))
        }

        fn page_path(&mut self, name: &str) -> Result<Option<String>, String> {
            self.page_calls += 1;
            Ok(self.by_name.get(name).cloned())
        }

        fn read_note(&mut self, path: &str) -> Result<Option<String>, String> {
            self.read_calls += 1;
            Ok(self.notes.get(path).cloned())
        }
    }

    #[test]
    fn collect_links_uses_brulion_links_with_zero_note_reads_and_matches_pagerank() {
        let mut params = brulion_plugin_sdk::Map::new();
        params.insert(
            "foldersToIgnore".into(),
            brulion_plugin_sdk::json!(["Archiwum"]),
        );
        let st = crate::settings::settings_of(&params);

        let files = [
            ("Łatwa", "Łatwa.md", "#review\n\nŁatwa\n"),
            (
                "Śniadanie",
                "Żółć/Śniadanie.md",
                "#review\n\n[[Łatwa]], [[Łatwa|ta]] i ![[Łatwa#Wstęp]]\n",
            ),
            ("Ala", "Ala.md", "#review\n\nBez linków\n"),
            ("Spis", "Spis.md", "[[Śniadanie]] [[Śniadanie]] `[[Ala]]`\n"),
            ("Stare", "Archiwum/Stare.md", "[[Ala]] [[Ala]] [[Ala]]\n"),
            (
                "Powtórki 2026-11",
                "Fiszki/Powtórki 2026-11.md",
                "- [[Ala]]\n",
            ),
        ];
        let resolved = vec![
            NoteLink {
                source: "Archiwum/Stare.md".into(),
                target: "Ala.md".into(),
                count: 3,
            },
            NoteLink {
                source: "Fiszki/Powtórki 2026-11.md".into(),
                target: "Ala.md".into(),
                count: 1,
            },
            NoteLink {
                source: "Spis.md".into(),
                target: "Żółć/Śniadanie.md".into(),
                count: 2,
            },
            NoteLink {
                source: "Żółć/Śniadanie.md".into(),
                target: "Łatwa.md".into(),
                count: 3,
            },
        ];

        // Primary path via `brulion.links`: zero reads, zero page queries/lookups.
        let mut fast_host = MockGraphHost::new(Ok(resolved), &files);
        let fast_links = collect_links(&mut fast_host, &st).expect("fast links");
        assert_eq!(fast_host.links_calls, 1);
        assert_eq!(fast_host.read_calls, 0);
        assert_eq!(fast_host.query_calls, 0);
        assert_eq!(fast_host.page_calls, 0);

        // Fallback path for an older host lacking `brulion.links`.
        let mut legacy_host =
            MockGraphHost::new(Err("unknown host operation: links".into()), &files);
        let legacy_links = collect_links(&mut legacy_host, &st).expect("legacy links");
        assert_eq!(legacy_host.links_calls, 1);
        assert!(legacy_host.read_calls > 0);
        assert_eq!(fast_links, legacy_links);

        // PageRank and starting ease match bit-for-bit across both graphs.
        let fast_graph = NoteGraph::new(fast_links);
        let legacy_graph = NoteGraph::new(legacy_links);
        let e = eases(&[("Łatwa.md", 300.0)]);
        for p in ["Żółć/Śniadanie.md", "Łatwa.md", "Ala.md", "Spis.md"] {
            assert_eq!(
                fast_graph.rank(p).to_bits(),
                legacy_graph.rank(p).to_bits(),
                "{p}"
            );
            assert_eq!(
                fast_graph.new_note_ease(p, &e, 250.0),
                legacy_graph.new_note_ease(p, &e, 250.0),
                "{p}"
            );
        }
        assert!(fast_graph.rank("Żółć/Śniadanie.md") > fast_graph.rank("Ala.md"));
        assert_eq!(
            fast_graph.new_note_ease("Żółć/Śniadanie.md", &e, 250.0),
            265.0
        );
        assert_eq!(fast_graph.new_note_ease("Ala.md", &e, 250.0), 250.0);
    }

    #[test]
    fn collect_links_handles_empty_vault_and_propagates_errors() {
        let st = crate::settings::settings_of(&brulion_plugin_sdk::Map::new());
        let mut empty = MockGraphHost::new(Ok(Vec::new()), &[]);
        let links = collect_links(&mut empty, &st).expect("empty vault");
        assert!(links.is_empty());
        assert_eq!(empty.links_calls, 1);
        assert_eq!(empty.read_calls, 0);

        let mut failing = MockGraphHost::new(Err("host timeout".into()), &[]);
        let err = collect_links(&mut failing, &st).expect_err("unexpected host error");
        assert!(err.contains("host timeout"), "{err}");
        assert_eq!(failing.read_calls, 0);
    }
}
