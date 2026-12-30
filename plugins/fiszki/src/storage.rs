//! Revision-aware notebook scanning, caching, review queue, deck aggregation, statistics,
//! review log reading/writing, and state persistence/undo for both flashcards and whole-note reviews.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use brulion_plugin_sdk::{Value, brulion, json};

use crate::fsrs::{Memory, fnv1a32, fnv1a32_update, fnv1a32_usize, js_round, osr_schedule, review};
use crate::i18n::{
    WRITTEN_EN, WRITTEN_PL, date_of, fold, format_note_number, grade_word, is_lua_space, lower,
    minutes_of, month_of, recent_months, stamp_of, state_word, trim, trim_end, written,
};
use crate::notegraph::{GraphHost, Links, NoteGraph, add_ease, collect_links};
use crate::occlusion::{MAX_OCCLUSION_IMAGES, Mask, collect_note_images};
use crate::parser::{
    Card, Heading, LOGSEQ_KEYS, Line, MAX_CARDS, NEW_SEGMENT, NOTE_KEYS, NoteRow, NoteState,
    cards_of_found, clean_side, comment_of, context_of, find_cards, folder_of, format_fsrs,
    from_iso, front_of, hex_rc, in_folders, indent_of, is_bullet_line, is_card_tag,
    is_display_math_open, is_fence, is_log_page, logseq_clozes, logseq_memory, logseq_properties,
    parts_of, split_content_lines, split_trailing_block_id, state_of, strip_trailing_tags, tag_in,
    tags_of, with_comment, without_comment,
};
use crate::settings::Settings;
use crate::tracked::{CardKey, ItemState, Store as TrackedStore, iso_of_utc_ms};

const MAX_PAGES: usize = 5000;
const LEARN_AHEAD: i64 = 20;
const NOTE_MAX_SHOWN: usize = 100_000;
const NOTE_CHUNK: usize = 3_000;

#[derive(Debug, Clone)]
pub struct Entry {
    pub at: i64,
    pub grade: i32,
    pub state: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Line {
        r#ref: String,
        text: String,
    },
    Remove {
        r#ref: String,
    },
    Props {
        r#ref: String,
        props: Vec<(String, String)>,
    },
    Write {
        r#ref: String,
        text: String,
    },
}

/// A picture alone on its line in a deck note, collected for the picture occlusion editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteImage {
    pub page: String,
    pub path: String,
    pub image: String,
    pub image_line: usize,
    pub masks: Vec<Mask>,
}

#[derive(Debug, Clone)]
struct PageCacheEntry {
    text: String,
    tags: String,
    cards: Vec<Rc<Card>>,
    images: Vec<NoteImage>,
}

#[derive(Debug)]
pub struct CardsStore {
    rev: i64,
    tags: String,
    cards: Vec<Rc<Card>>,
    images: Vec<NoteImage>,
    by_id: HashMap<Rc<str>, usize>,
    page_cache: HashMap<String, PageCacheEntry>,
}

impl Default for CardsStore {
    fn default() -> Self {
        Self {
            rev: -1,
            tags: String::new(),
            cards: Vec::new(),
            images: Vec::new(),
            by_id: HashMap::new(),
            page_cache: HashMap::new(),
        }
    }
}

#[derive(Debug)]
pub struct LogStore {
    rev: i64,
    months: String,
    entries: Vec<Entry>,
}

impl Default for LogStore {
    fn default() -> Self {
        Self {
            rev: -1,
            months: String::new(),
            entries: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub struct NotesStore {
    rev: i64,
    key: String,
    rows: Vec<NoteRow>,
    /// The revision and settings the rows were last weighed at (`Store::weighed_notes`).
    weighed: Option<(i64, String)>,
}

impl Default for NotesStore {
    fn default() -> Self {
        Self {
            rev: -1,
            key: String::new(),
            rows: Vec::new(),
            weighed: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Store {
    pub cards: CardsStore,
    pub log: LogStore,
    pub notes: NotesStore,
}

impl Store {
    pub fn new() -> Self {
        Self::default()
    }

    /// The notes to review, each with its PageRank and, when new, its starting ease from the
    /// notebook's links and its cards (Obsidian Spaced Repetition's `OsrNoteGraph` and
    /// `noteCalcNewSchedule`; docs/SYNTAX.md §15 "Notes to review"). Uses the index's resolved
    /// links (`brulion.links`) rather than reading every note, and caches the result until the
    /// notebook revision changes.
    pub fn weighed_notes(&mut self, st: &Settings) -> Result<&[NoteRow], String> {
        self.notes.collect(st)?;
        let key = format!("{}\n{}", self.notes.key, st.base_ease);
        if self.notes.weighed.as_ref() == Some(&(self.notes.rev, key.clone())) {
            return Ok(&self.notes.rows);
        }
        if self.notes.rows.is_empty() {
            self.notes.weighed = Some((self.notes.rev, key));
            return Ok(&self.notes.rows);
        }
        // The eases the links carry: a reviewed note's `sr-ease`, a note's cards' average (both:
        // halved, as `NoteEaseList.setEaseForPath`).
        let mut eases: BTreeMap<String, f64> = BTreeMap::new();
        for r in &self.notes.rows {
            if let Some(ref s) = r.state {
                add_ease(&mut eases, &r.path, s.ease);
            }
        }
        for (path, ease) in card_eases(self.cards.collect(st)?) {
            add_ease(&mut eases, &path, ease);
        }
        let graph = NoteGraph::new(notebook_links(st)?);
        let base = st.base_ease as f64;
        for r in &mut self.notes.rows {
            r.rank = graph.rank(&r.path);
            r.start_ease = r
                .state
                .is_none()
                .then(|| graph.new_note_ease(&r.path, &eases, base));
        }
        self.notes.weighed = Some((self.notes.rev, key));
        Ok(&self.notes.rows)
    }
}

/// A card's ease as SM-2 counts it (× 100) from its FSRS difficulty — the conversion Brulion writes
/// to Logseq's `card-ease-factor` (1.3 … 3.0) —, for the cards reviewed at least once.
fn card_ease(m: &Memory) -> Option<f64> {
    (m.state != 0 && m.d > 0.0).then(|| (1.3 + (10.0 - m.d) / 9.0 * 1.7) * 100.0)
}

/// The average ease of each note's reviewed cards (`NoteEaseCalculator`), by path.
fn card_eases(cards: &[Rc<Card>]) -> BTreeMap<String, f64> {
    let mut sums: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for c in cards {
        if let Some(e) = card_ease(&c.memory) {
            let s = sums.entry(c.path.to_string()).or_insert((0.0, 0.0));
            s.0 += e;
            s.1 += 1.0;
        }
    }
    sums.into_iter().map(|(p, (sum, n))| (p, sum / n)).collect()
}

struct SdkGraphHost;

impl GraphHost for SdkGraphHost {
    fn links(&mut self) -> Result<Vec<brulion::NoteLink>, String> {
        brulion::links()
    }

    fn query_pages(&mut self, limit: usize, offset: usize) -> Result<Value, String> {
        brulion::query("type:pages", Some(limit), Some(offset))
    }

    fn page_path(&mut self, name: &str) -> Result<Option<String>, String> {
        Ok(fetch_page_info(name)?.map(|i| i.path))
    }

    fn read_note(&mut self, path: &str) -> Result<Option<String>, String> {
        brulion::read(path)
    }
}

/// Every note's links to other notes, by path (`OsrNoteGraph.processLinks`: notes only, a folder
/// to ignore and the review log's pages left out). Uses the index's resolved links via
/// `brulion.links` without reading every note in the vault.
fn notebook_links(st: &Settings) -> Result<Links, String> {
    collect_links(&mut SdkGraphHost, st)
}

impl CardsStore {
    pub fn card_by_id(&self, id: &str) -> Option<&Rc<Card>> {
        self.by_id.get(id).and_then(|&idx| self.cards.get(idx))
    }

    pub fn cards_slice(&self) -> &[Rc<Card>] {
        &self.cards
    }

    pub fn images(&self) -> &[NoteImage] {
        &self.images
    }

    pub fn collect(&mut self, st: &Settings) -> Result<&[Rc<Card>], String> {
        let rev = brulion::revision()?;
        if self.rev == rev && self.tags == st.parse_key {
            return Ok(&self.cards);
        }

        let mut logseq_out: Vec<Rc<Card>> = Vec::new();
        let mut skip: HashMap<String, HashSet<usize>> = HashMap::new();
        collect_logseq_cards(st, &mut logseq_out, &mut skip)?;

        let mut names: HashSet<String> = HashSet::new();
        let mut list: Vec<String> = Vec::new();
        for tag in &st.tags {
            let mut offset = 0usize;
            loop {
                let res = brulion::query(
                    &format!("type:pages tag:\"{tag}\""),
                    Some(1000),
                    Some(offset),
                )?;
                let items = res
                    .get("items")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let total = res.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
                for item in items {
                    if let Some(page) = item.get("page").and_then(Value::as_str)
                        && !names.contains(page)
                        && list.len() < MAX_PAGES
                    {
                        names.insert(page.to_string());
                        list.push(page.to_string());
                    }
                }
                offset += items.len();
                if items.is_empty() || offset >= total || list.len() >= MAX_PAGES {
                    break;
                }
            }
        }

        let mut page_info_cache: HashMap<String, PageInfo> = HashMap::new();

        if st.folders_as_decks {
            let mut offset = 0usize;
            loop {
                let res = brulion::query("type:pages", Some(1000), Some(offset))?;
                let items = res
                    .get("items")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let total = res.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
                for item in items {
                    if let Some(page) = item.get("page").and_then(Value::as_str)
                        && !names.contains(page)
                        && list.len() < MAX_PAGES
                        && let Some(info) = fetch_page_info(page)?
                    {
                        let path = info.path.clone();
                        page_info_cache.insert(page.to_string(), info);
                        if !folder_of(&path).is_empty() && !is_log_page(&path) {
                            names.insert(page.to_string());
                            list.push(page.to_string());
                        }
                    }
                }
                offset += items.len();
                if items.is_empty() || offset >= total || list.len() >= MAX_PAGES {
                    break;
                }
            }
        }

        let mut by_path: Vec<(String, String, PageInfo)> = Vec::with_capacity(list.len());
        for name in list {
            let info = match page_info_cache.remove(&name) {
                Some(i) => Some(i),
                None => fetch_page_info(&name)?,
            };
            if let Some(info) = info
                && !ignored_page(st, &info, &st.tags_to_ignore)?
            {
                by_path.push((info.path.clone(), name, info));
            }
        }
        by_path.sort_by(|x, y| x.0.cmp(&y.0));

        let mut page_cards_out: Vec<Rc<Card>> = Vec::new();
        let mut images_out: Vec<NoteImage> = Vec::new();
        let mut kept: HashMap<String, PageCacheEntry> = HashMap::with_capacity(by_path.len());
        for (path, name, info) in by_path {
            if page_cards_out.len() + logseq_out.len() >= MAX_CARDS {
                break;
            }
            let skipped = skip.get(&path);
            let text = brulion::read(&name)?;
            let (cards_of_page, images_of_page) = if skipped.is_none()
                && let Some(ref txt) = text
                && let Some(hit) = self.page_cache.remove(&path)
                && hit.text == *txt
                && hit.tags == st.parse_key
            {
                (hit.cards, hit.images)
            } else {
                let mut parsed = Vec::new();
                let mut parsed_images = Vec::new();
                if let Some(ref txt) = text {
                    let empty_skip = HashSet::new();
                    parse_page_cards(
                        st,
                        &info,
                        txt,
                        skipped.unwrap_or(&empty_skip),
                        &mut parsed,
                        &mut parsed_images,
                    );
                }
                (parsed, parsed_images)
            };
            page_cards_out.extend(cards_of_page.iter().cloned());
            if images_out.len() < MAX_OCCLUSION_IMAGES {
                let room = MAX_OCCLUSION_IMAGES - images_out.len();
                images_out.extend(images_of_page.iter().take(room).cloned());
            }
            if skipped.is_none()
                && let Some(txt) = text
            {
                kept.insert(
                    path,
                    PageCacheEntry {
                        text: txt,
                        tags: st.parse_key.clone(),
                        cards: cards_of_page,
                        images: images_of_page,
                    },
                );
            }
        }
        self.page_cache = kept;
        if let Some(store) = st.tracked.as_deref() {
            apply_tracked(st, store, &self.page_cache, &mut page_cards_out);
        }

        if !logseq_out.is_empty() {
            page_cards_out.extend(logseq_out);
            page_cards_out.sort_by(|x, y| {
                x.path
                    .cmp(&y.path)
                    .then_with(|| x.line.cmp(&y.line))
                    .then_with(|| x.sibling.cmp(&y.sibling))
            });
        }

        let mut by_id: HashMap<Rc<str>, usize> = HashMap::with_capacity(page_cards_out.len());
        for (idx, c) in page_cards_out.iter_mut().enumerate() {
            if !by_id.contains_key(&c.base_id) {
                if c.id != c.base_id {
                    let base = c.base_id.clone();
                    Rc::make_mut(c).id = base;
                }
                by_id.insert(c.id.clone(), idx);
            } else {
                let base_h = fnv1a32_update(fnv1a32_usize(c.key_hash, c.sibling), b"\n");
                let mut n = 2usize;
                let mut id = hex_rc(fnv1a32_usize(base_h, n));
                while by_id.contains_key(&id) {
                    n += 1;
                    id = hex_rc(fnv1a32_usize(base_h, n));
                }
                if c.id != id {
                    Rc::make_mut(c).id = id.clone();
                }
                by_id.insert(id, idx);
            }
        }

        self.rev = brulion::revision()?;
        self.tags = st.parse_key.clone();
        self.cards = page_cards_out;
        self.images = images_out;
        self.by_id = by_id;
        Ok(&self.cards)
    }
}

impl LogStore {
    pub fn entries(&mut self, months: &[String]) -> Result<&[Entry], String> {
        let key = months.join(",");
        let rev = brulion::revision()?;
        if self.rev == rev && self.months == key {
            return Ok(&self.entries);
        }

        let mut out = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for month in months {
            for w in [&WRITTEN_PL, &WRITTEN_EN] {
                let name = format!("{}/{}{month}", w.log_folder, w.log_page_prefix);
                if !seen.insert(name.clone()) {
                    continue;
                }
                if let Some(content) = brulion::read(&name)? {
                    parse_log_page(&content, &mut out);
                }
            }
        }
        out.sort_by_key(|e| e.at);
        self.rev = brulion::revision()?;
        self.months = key;
        self.entries = out;
        Ok(&self.entries)
    }

    pub fn new_today(&mut self, today: i64) -> Result<i64, String> {
        let month = month_of(today);
        let entries = self.entries(&[month])?;
        let mut n = 0;
        for e in entries {
            if e.state == 0 && e.at.div_euclid(1440) == today {
                n += 1;
            }
        }
        Ok(n)
    }
}

impl NotesStore {
    pub fn collect(&mut self, st: &Settings) -> Result<&[NoteRow], String> {
        let key = format!(
            "{}\n{}\n{}",
            st.review_tags.join(","),
            st.note_tags_to_ignore.join(","),
            st.folders_to_ignore.join(",")
        );
        let rev = brulion::revision()?;
        if self.rev == rev && self.key == key {
            return Ok(&self.rows);
        }

        let mut names: HashSet<String> = HashSet::new();
        let mut list: Vec<String> = Vec::new();
        for tag in &st.review_tags {
            let mut offset = 0usize;
            loop {
                let res = brulion::query(
                    &format!("type:pages tag:\"{tag}\""),
                    Some(1000),
                    Some(offset),
                )?;
                let items = res
                    .get("items")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let total = res.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
                for item in items {
                    if let Some(page) = item.get("page").and_then(Value::as_str)
                        && !names.contains(page)
                        && list.len() < MAX_PAGES
                    {
                        names.insert(page.to_string());
                        list.push(page.to_string());
                    }
                }
                offset += items.len();
                if items.is_empty() || offset >= total || list.len() >= MAX_PAGES {
                    break;
                }
            }
        }

        let mut rows = Vec::new();
        for name in list {
            if let Some(info) = fetch_page_info(&name)?
                && !is_log_page(&info.path)
                && !ignored_page(st, &info, &st.note_tags_to_ignore)?
            {
                let texts: Vec<String> = match brulion::read(&info.path)? {
                    Some(content) => split_content_lines(&content)
                        .into_iter()
                        .take(1000)
                        .map(str::to_string)
                        .collect(),
                    None => Vec::new(),
                };
                let (state, sig) = state_of(&texts);
                rows.push(NoteRow {
                    name,
                    path: info.path,
                    state,
                    sig,
                    rank: 0.0,
                    start_ease: None,
                });
            }
        }
        rows.sort_by(|x, y| x.path.cmp(&y.path));
        self.rev = brulion::revision()?;
        self.key = key;
        self.rows = rows;
        Ok(&self.rows)
    }
}

struct PageInfo {
    name: String,
    path: String,
    tags: Vec<String>,
}

fn fetch_page_info(name: &str) -> Result<Option<PageInfo>, String> {
    let Some(v) = brulion::page(name)? else {
        return Ok(None);
    };
    let p_name = v
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(name)
        .to_string();
    let path = v
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let tags = v
        .get("tags")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(PageInfo {
        name: p_name,
        path,
        tags,
    }))
}

pub fn fetch_lines(name: &str) -> Result<Vec<Line>, String> {
    let Some(raw) = brulion::lines(name)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(raw.len());
    for mut item in raw {
        if let Some(obj) = item.as_object_mut() {
            let text = match obj.remove("text") {
                Some(Value::String(s)) => s,
                _ => String::new(),
            };
            let r#ref = match obj.remove("ref") {
                Some(Value::String(s)) => s,
                _ => String::new(),
            };
            out.push(Line { text, r#ref });
        }
    }
    Ok(out)
}

/// Resolves a card's real host line ref on demand (Logseq cards already carry `block_ref`).
pub fn resolve_state_ref(
    c: &Card,
    lines_cache: &mut HashMap<String, Vec<Line>>,
) -> Result<String, String> {
    if !c.state_ref.is_empty() {
        return Ok(c.state_ref.clone());
    }
    if !lines_cache.contains_key(&*c.path) {
        let fetched = fetch_lines(&c.page)?;
        lines_cache.insert(c.path.to_string(), fetched);
    }
    Ok(lines_cache
        .get(&*c.path)
        .and_then(|ls| ls.get(c.state_line.saturating_sub(1)))
        .map(|l| l.r#ref.clone())
        .unwrap_or_default())
}

pub fn resolve_card_ref(c: &Card) -> Result<String, String> {
    if !c.state_ref.is_empty() {
        return Ok(c.state_ref.clone());
    }
    let fetched = fetch_lines(&c.page)?;
    Ok(fetched
        .get(c.state_line.saturating_sub(1))
        .map(|l| l.r#ref.clone())
        .unwrap_or_default())
}

fn ignored_page(st: &Settings, info: &PageInfo, tags: &[String]) -> Result<bool, String> {
    if in_folders(&st.folders_to_ignore, &info.path) {
        return Ok(true);
    }
    for t in &info.tags {
        if tag_in(tags, t) {
            return Ok(true);
        }
    }
    if tags.is_empty() {
        return Ok(false);
    }
    if let Some(content) = brulion::read(&info.path)? {
        for line in split_content_lines(&content) {
            if line.contains('#') {
                for t in tags_of(line) {
                    if tag_in(tags, &t) {
                        return Ok(true);
                    }
                }
            }
        }
    }
    Ok(false)
}

fn parse_page_cards(
    st: &Settings,
    info: &PageInfo,
    content: &str,
    skip: &HashSet<usize>,
    out: &mut Vec<Rc<Card>>,
    out_images: &mut Vec<NoteImage>,
) {
    let lines = split_content_lines(content);
    if lines.is_empty() {
        return;
    }
    let path = &info.path;
    let mut from = 1usize;
    if trim(lines[0]) == "---" {
        for (idx, line) in lines.iter().enumerate().skip(1) {
            if trim(line) == "---" {
                from = idx + 2;
                break;
            }
        }
    }
    let skip_zero: HashSet<usize> = skip.iter().filter_map(|&i| i.checked_sub(1)).collect();
    let mut raw_images = Vec::new();
    collect_note_images(&lines, from.saturating_sub(1), &skip_zero, &mut raw_images);
    for (image_line, image, masks) in raw_images {
        out_images.push(NoteImage {
            page: info.name.clone(),
            path: info.path.clone(),
            image,
            image_line,
            masks,
        });
    }
    let mut front_decks = Vec::new();
    for t in &info.tags {
        let tl = lower(t);
        if is_card_tag(st, &tl) {
            front_decks.push(tl);
        }
    }

    let found = find_cards(st, &lines, from, skip);
    if found.is_empty() {
        return;
    }
    let mut in_card = vec![false; lines.len() + 1];
    for f in &found {
        for flag in &mut in_card[f.first..=f.last.min(lines.len())] {
            *flag = true;
        }
    }

    let mut tag_lines: Vec<(usize, Rc<Vec<String>>)> = Vec::new();
    let mut headings: Vec<Heading> = Vec::new();
    let mut first_tag: Option<String> = front_decks.first().cloned();
    let mut fence: Option<String> = None;
    let mut in_math = false;
    let mut in_comment = false;

    for i in from..=lines.len() {
        let text = lines[i - 1];
        let trimmed = trim(text);
        if in_comment {
            if text.contains("-->") {
                in_comment = false;
            }
            continue;
        }
        if in_math {
            if text.contains("$$") {
                in_math = false;
            }
            continue;
        }
        let f = is_fence(text);
        if let Some(ref cur) = fence {
            if f.is_some() && text.starts_with(cur.as_str()) {
                fence = None;
            }
            continue;
        } else if f.is_some() {
            fence = f;
            continue;
        }
        if is_display_math_open(trimmed) {
            in_math = true;
            continue;
        }
        if text.starts_with("<!--") && !text.starts_with("<!--SR:") {
            if !text.contains("-->") {
                in_comment = true;
            }
            continue;
        }
        if text.starts_with('#') {
            let b = text.as_bytes();
            let mut hashes = 0;
            while hashes < b.len() && b[hashes] == b'#' {
                hashes += 1;
            }
            if (1..=6).contains(&hashes) && hashes < b.len() && is_lua_space(b[hashes]) {
                let mut tstart = hashes;
                while tstart < b.len() && is_lua_space(b[tstart]) {
                    tstart += 1;
                }
                let title = trim(&without_comment(&text[tstart..])).to_string();
                headings.push(Heading {
                    level: hashes,
                    text: title,
                    line: i,
                });
            }
        }
        if !text.as_bytes().contains(&b'#') {
            continue;
        }
        let card_tags: Vec<String> = tags_of(text)
            .into_iter()
            .filter(|t| is_card_tag(st, t))
            .collect();
        if !card_tags.is_empty() {
            if first_tag.is_none() {
                first_tag = card_tags.first().cloned();
            }
            if !in_card[i] {
                tag_lines.push((i, Rc::new(card_tags)));
            }
        }
    }

    let page_rc: Rc<str> = Rc::from(info.name.as_str());
    let path_rc: Rc<str> = Rc::from(path.as_str());
    let folder_str = folder_of(path);
    let folder_deck = st.folders_as_decks && !folder_str.is_empty();
    let folder_decks_rc: Option<Rc<Vec<String>>> = if folder_deck {
        Some(Rc::new(vec![lower(&folder_str)]))
    } else {
        None
    };
    let folder_rc: Rc<str> = Rc::from(folder_str.as_str());
    let front_decks_rc: Rc<Vec<String>> = Rc::new(front_decks);
    let fallback_decks_rc: Rc<Vec<String>> = Rc::new(match first_tag {
        Some(t) => vec![t],
        None => vec![st.tags[0].clone()],
    });

    for f in &found {
        let decks = if let Some(ref fd) = folder_decks_rc {
            fd.clone()
        } else {
            let mut chosen: Option<&Rc<Vec<String>>> = None;
            for (line_no, tags) in tag_lines.iter().rev() {
                if *line_no < f.first {
                    chosen = Some(tags);
                    break;
                }
            }
            match chosen {
                Some(d) => d.clone(),
                None if !front_decks_rc.is_empty() => front_decks_rc.clone(),
                None => fallback_decks_rc.clone(),
            }
        };
        let ctx: Rc<str> = if headings.is_empty() {
            page_rc.clone()
        } else {
            Rc::from(context_of(&info.name, &headings, f.first).as_str())
        };
        cards_of_found(
            st,
            &page_rc,
            &path_rc,
            &folder_rc,
            &lines,
            f,
            decks,
            folder_deck,
            &ctx,
            out,
        );
    }
}

fn collect_logseq_cards(
    st: &Settings,
    out: &mut Vec<Rc<Card>>,
    skip_by_page: &mut HashMap<String, HashSet<usize>>,
) -> Result<(), String> {
    let blocks = brulion::blocks(json!({ "tag": "card" }))?;
    let mut content_of: HashMap<String, String> = HashMap::new();
    for block in blocks {
        if out.len() >= MAX_CARDS {
            return Ok(());
        }
        let path = block
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let page = block
            .get("page")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let block_ref = block
            .get("ref")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let first = block.get("line").and_then(Value::as_u64).unwrap_or(0) as usize;
        if !content_of.contains_key(&path) {
            let txt = brulion::read(&page)?.unwrap_or_default();
            content_of.insert(path.clone(), txt);
        }
        let ls = split_content_lines(&content_of[&path]);
        if first < 1 || first > ls.len() {
            continue;
        }
        let base = indent_of(ls[first - 1]);
        let item = is_bullet_line(ls[first - 1]);
        let mut own_end = first;
        let mut last = first;
        let mut in_children = false;
        for i in (first + 1)..=ls.len() {
            let t = ls[i - 1];
            if trim(t).is_empty() {
                if !item {
                    break;
                }
                continue;
            }
            let deeper = indent_of(t) > base;
            if item && !deeper {
                break;
            }
            if item && is_bullet_line(t) {
                in_children = true;
            }
            if !in_children {
                own_end = i;
            }
            last = i;
        }
        let skip = skip_by_page.entry(path.clone()).or_default();
        for i in first..=last {
            skip.insert(i);
        }
        let mut own: Vec<String> = ls[first - 1..own_end]
            .iter()
            .map(|&l| l.to_string())
            .collect();
        let children: Vec<String> = if own_end < last {
            ls[own_end..last].iter().map(|&l| l.to_string()).collect()
        } else {
            Vec::new()
        };
        if let Some(first_own) = own.first_mut() {
            *first_own = strip_trailing_tags(first_own);
        }
        let question = clean_side(st, &own);
        let answer = clean_side(st, &children);
        let has_cloze = question.contains("{{cloze ");
        let q = logseq_clozes(&question, false);
        let a = if has_cloze {
            let cloze_a = logseq_clozes(&question, true);
            if !answer.is_empty() {
                format!("{cloze_a}\n\n{answer}")
            } else {
                cloze_a
            }
        } else {
            answer
        };
        let mut decks = vec!["card".to_string()];
        if let Some(tags) = block.get("tags").and_then(Value::as_array) {
            for t in tags {
                if let Some(ts) = t.as_str()
                    && ts != "card"
                {
                    decks.push(ts.to_string());
                }
            }
        }
        let mut props = HashMap::new();
        if let Some(obj) = block.get("props").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(vs) = v.as_str() {
                    props.insert(k.clone(), vs.to_string());
                }
            }
        }
        let key_hash = fnv1a32_update(
            fnv1a32_update(fnv1a32_update(fnv1a32(&path), b"\n"), question.as_bytes()),
            b"\n",
        );
        let id = hex_rc(fnv1a32_usize(key_hash, 1));
        let mem = logseq_memory(st, &props);
        let page_rc: Rc<str> = Rc::from(page.as_str());
        let folder_rc: Rc<str> = Rc::from(folder_of(&path).as_str());
        let path_rc: Rc<str> = Rc::from(path.as_str());
        out.push(Rc::new(Card {
            id: id.clone(),
            base_id: id,
            key_hash,
            kind: "logseq",
            sibling: 1,
            siblings: 1,
            question: q,
            answer: a,
            context: page_rc.clone(),
            page: page_rc,
            path: path_rc,
            line: first,
            last_line: last,
            decks: Rc::new(decks),
            folder_deck: false,
            folder: folder_rc,
            memory: mem,
            state_ref: block_ref.clone(),
            state_text: ls[first - 1].to_string(),
            state_line: first,
            state_own: false,
            segments: Vec::new(),
            logseq: true,
            block_ref: Some(block_ref),
            props: Some(props),
            occlusion: None,
        }));
    }
    Ok(())
}

/// Appends every review-log entry of one `Powtórki YYYY-MM` page to `out`, skipping lines that
/// are not log entries (malformed, hand-edited or written in another script).
fn parse_log_page(content: &str, out: &mut Vec<Entry>) {
    out.extend(
        split_content_lines(content)
            .into_iter()
            .filter_map(parse_log_line),
    );
}

fn parse_log_line(line: &str) -> Option<Entry> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() && is_lua_space(b[i]) {
        i += 1;
    }
    if i >= b.len() || (b[i] != b'-' && b[i] != b'*') {
        return None;
    }
    i += 1;
    let ws0 = i;
    while i < b.len() && is_lua_space(b[i]) {
        i += 1;
    }
    if i == ws0 || i + 11 > b.len() {
        return None;
    }
    // Check the ASCII separators before slicing: `i + 10` can fall inside a multi-byte
    // character (`- 2026-12-1ą …`), and a slice there would panic and trap the whole plugin.
    if b[i + 4] != b'-' || b[i + 7] != b'-' || b[i + 10] != b' ' {
        return None;
    }
    let date = line.get(i..i + 10)?;
    i += 11;
    let rest = line.get(i..)?;
    let sp = rest.find(' ')?;
    let time = &rest[..sp];
    let tb = time.as_bytes();
    let time_ok = (tb.len() == 4
        && tb[1] == b':'
        && tb[0].is_ascii_digit()
        && tb[2].is_ascii_digit()
        && tb[3].is_ascii_digit())
        || (tb.len() == 5
            && tb[2] == b':'
            && tb[0].is_ascii_digit()
            && tb[1].is_ascii_digit()
            && tb[3].is_ascii_digit()
            && tb[4].is_ascii_digit());
    if !time_ok {
        return None;
    }
    let after_time = &rest[sp + 1..];
    let mut g_end = 0;
    for (idx, ch) in after_time.char_indices() {
        if (ch.is_ascii() && is_lua_space(ch as u8)) || ch == '·' {
            break;
        }
        g_end = idx + ch.len_utf8();
    }
    if g_end == 0 {
        return None;
    }
    let grade_str = &after_time[..g_end];
    let mut rem = &after_time[g_end..];
    rem = rem.trim_start_matches(|c: char| c.is_ascii() && is_lua_space(c as u8));
    rem = rem.strip_prefix('·')?;
    rem = rem.trim_start_matches(|c: char| c.is_ascii() && is_lua_space(c as u8));
    let next_dot = rem.find('·')?;
    let state_str = trim_end(&rem[..next_dot]);

    let at = minutes_of(&format!("{date} {time}"))?;
    let g = grade_word(&lower(grade_str))?;
    let stt = state_word(&lower(trim(state_str)))?;
    Some(Entry {
        at,
        grade: g,
        state: stt,
    })
}

// ---- Decks, queues, counts, statistics ---------------------------------------------------------

pub fn in_deck(c: &Card, deck: &str) -> bool {
    if deck.is_empty() || deck == "all" {
        return true;
    }
    let Some(colon) = deck.find(':') else {
        return false;
    };
    let kind = &deck[..colon];
    let value = &deck[colon + 1..];
    match kind {
        "tag" => {
            let v = lower(value);
            c.decks.iter().any(|d| {
                *d == v
                    || (d.len() > v.len()
                        && d.starts_with(v.as_str())
                        && d.as_bytes()[v.len()] == b'/')
            })
        }
        "page" => &*c.page == value || fold(&c.page) == fold(value),
        "folder" => {
            &*c.folder == value
                || (c.folder.len() > value.len()
                    && c.folder.starts_with(value)
                    && c.folder.as_bytes()[value.len()] == b'/')
        }
        _ => false,
    }
}

pub struct Queue {
    pub learning: Vec<usize>,
    pub review: Vec<usize>,
    pub new: Vec<usize>,
    pub soon: Vec<usize>,
}

pub fn queue_of(
    log: &mut LogStore,
    st: &Settings,
    cards: &[Rc<Card>],
    deck: &str,
    now: i64,
    ahead: i64,
    more: i64,
) -> Result<Queue, String> {
    queue_of_opt(log, st, cards, deck, now, ahead, more, false)
}

#[allow(clippy::too_many_arguments)]
pub fn queue_of_opt(
    log: &mut LogStore,
    st: &Settings,
    cards: &[Rc<Card>],
    deck: &str,
    now: i64,
    ahead: i64,
    more: i64,
    uncapped: bool,
) -> Result<Queue, String> {
    let today = now.div_euclid(1440);
    let mut learning = Vec::new();
    let mut review_cards = Vec::new();
    let mut new_cards = Vec::new();
    let mut soon = Vec::new();

    for (idx, c) in cards.iter().enumerate() {
        if !in_deck(c, deck) {
            continue;
        }
        let m = &c.memory;
        if m.state == 0 {
            new_cards.push(idx);
        } else if m.is_learning() {
            if m.due <= now {
                learning.push(idx);
            } else if m.due <= now + LEARN_AHEAD {
                soon.push(idx);
            }
        } else if m.due.div_euclid(1440) <= today + ahead {
            review_cards.push(idx);
        }
    }

    let by_due = |&a: &usize, &b: &usize| {
        let x = &cards[a];
        let y = &cards[b];
        x.memory
            .due
            .cmp(&y.memory.due)
            .then_with(|| x.path.cmp(&y.path))
            .then_with(|| x.line.cmp(&y.line))
    };
    learning.sort_by(by_due);
    soon.sort_by(by_due);
    review_cards.sort_by(|&a, &b| {
        let x = &cards[a];
        let y = &cards[b];
        x.memory
            .due
            .div_euclid(1440)
            .cmp(&y.memory.due.div_euclid(1440))
            .then_with(|| x.path.cmp(&y.path))
            .then_with(|| x.line.cmp(&y.line))
            .then_with(|| x.sibling.cmp(&y.sibling))
    });

    if !uncapped {
        let new_left = (st.new_per_day + more - log.new_today(today)?).max(0);
        let take_n = (new_left as usize).min(new_cards.len());
        new_cards.truncate(take_n);
    }

    Ok(Queue {
        learning,
        review: review_cards,
        new: new_cards,
        soon,
    })
}

pub struct Counts {
    pub due: i64,
    pub review: i64,
    pub learning_due: i64,
    pub new: i64,
    pub new_total: i64,
    pub learning: i64,
    pub total: i64,
}

impl Counts {
    pub fn to_json(&self) -> Value {
        json!({
            "due": self.due,
            "review": self.review,
            "learningDue": self.learning_due,
            "new": self.new,
            "newTotal": self.new_total,
            "learning": self.learning,
            "total": self.total,
        })
    }
}

pub fn counts_of(
    log: &mut LogStore,
    st: &Settings,
    cards: &[Rc<Card>],
    deck: &str,
    now: i64,
) -> Result<Counts, String> {
    let today = now.div_euclid(1440);
    let mut review_due = 0i64;
    let mut learning_due = 0i64;
    let mut total = 0i64;
    let mut new_total = 0i64;
    let mut learning = 0i64;

    for c in cards {
        if !in_deck(c, deck) {
            continue;
        }
        total += 1;
        let m = &c.memory;
        if m.state == 0 {
            new_total += 1;
        } else if m.is_learning() {
            learning += 1;
            if m.due <= now {
                learning_due += 1;
            }
        } else if m.due.div_euclid(1440) <= today {
            review_due += 1;
        }
    }
    let new_left = (st.new_per_day - log.new_today(today)?).max(0);
    Ok(Counts {
        due: review_due + learning_due,
        review: review_due,
        learning_due,
        new: new_total.min(new_left),
        new_total,
        learning,
        total,
    })
}

/// Computes remaining due/learning/new cards in `deck` immediately after grading `graded_id`
/// from `before` to `after` at `now`, avoiding an extra host vault rescan.
#[allow(clippy::too_many_arguments)]
pub fn remaining_after_grade(
    st: &Settings,
    cards: &[Rc<Card>],
    deck: &str,
    graded_id: &str,
    before: &Memory,
    after: &Memory,
    now: i64,
    new_today_before: i64,
    uncapped: bool,
) -> i64 {
    let today = now.div_euclid(1440);
    let mut due = 0i64;
    let mut new_total = 0i64;
    for c in cards {
        if !in_deck(c, deck) {
            continue;
        }
        let m = if &*c.id == graded_id {
            after
        } else {
            &c.memory
        };
        if m.state == 0 {
            new_total += 1;
        } else if m.is_learning() {
            if m.due <= now {
                due += 1;
            }
        } else if m.due.div_euclid(1440) <= today {
            due += 1;
        }
    }
    if uncapped {
        due + new_total
    } else {
        let new_today_after = new_today_before + i64::from(before.state == 0);
        let new_left = (st.new_per_day - new_today_after).max(0);
        due + new_total.min(new_left)
    }
}

pub fn next_card<'a>(cards: &'a [Rc<Card>], q: &Queue, last: Option<&str>) -> Option<&'a Card> {
    let iter = q.learning.iter().chain(q.review.iter()).chain(q.new.iter());
    if let Some(&idx) = iter.clone().find(|&&i| Some(&*cards[i].id) != last) {
        return Some(&cards[idx]);
    }
    iter.clone()
        .next()
        .or_else(|| q.soon.first())
        .map(|&i| cards[i].as_ref())
}

pub struct DeckInfo {
    pub deck: String,
    pub title: String,
    pub depth: usize,
    pub counts: DeckCount,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DeckCount {
    pub due: i64,
    pub new: i64,
    pub total: i64,
}

fn intern_deck(
    entries: &mut Vec<Option<DeckInfo>>,
    keys: &mut Vec<String>,
    index_by_key: &mut HashMap<String, usize>,
    key_buf: &str,
    title_fn: impl FnOnce() -> String,
    depth: usize,
    card_indices: &mut Vec<usize>,
) {
    let idx = if let Some(&existing) = index_by_key.get(key_buf) {
        existing
    } else {
        let idx = entries.len();
        let owned = key_buf.to_string();
        keys.push(owned.clone());
        index_by_key.insert(owned.clone(), idx);
        entries.push(Some(DeckInfo {
            deck: owned,
            title: title_fn(),
            depth,
            counts: DeckCount::default(),
        }));
        idx
    };
    if !card_indices.contains(&idx) {
        card_indices.push(idx);
    }
}

/// Computes sorted decks and their due/new/total counts in a single pass over `cards`,
/// reusing resolved deck indices across sibling cards that share the same `Rc` page/folder/decks.
pub fn decks_with_counts(
    log: &mut LogStore,
    st: &Settings,
    cards: &[Rc<Card>],
    group: &str,
    root_label: &str,
    now: i64,
) -> Result<Vec<DeckInfo>, String> {
    decks_with_counts_opt(log, st, cards, group, root_label, now, false)
}

pub fn decks_with_counts_opt(
    log: &mut LogStore,
    st: &Settings,
    cards: &[Rc<Card>],
    group: &str,
    root_label: &str,
    now: i64,
    uncapped: bool,
) -> Result<Vec<DeckInfo>, String> {
    let today = now.div_euclid(1440);
    let new_left = if uncapped {
        None
    } else {
        Some((st.new_per_day - log.new_today(today)?).max(0))
    };

    let mut entries: Vec<Option<DeckInfo>> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    let mut key_buf = String::with_capacity(64);
    let mut card_indices: Vec<usize> = Vec::with_capacity(4);

    let mut last_str: Option<Rc<str>> = None;
    let mut last_decks: Option<(Rc<Vec<String>>, bool)> = None;

    for c in cards {
        let hit = if group == "page" {
            last_str.as_ref().is_some_and(|p| Rc::ptr_eq(p, &c.page))
        } else if group == "folder" {
            last_str.as_ref().is_some_and(|f| Rc::ptr_eq(f, &c.folder))
        } else {
            last_decks
                .as_ref()
                .is_some_and(|(d, fd)| *fd == c.folder_deck && Rc::ptr_eq(d, &c.decks))
        };

        if !hit {
            card_indices.clear();
            if group == "page" {
                last_str = Some(c.page.clone());
                key_buf.clear();
                key_buf.push_str("page:");
                key_buf.push_str(&c.page);
                intern_deck(
                    &mut entries,
                    &mut keys,
                    &mut index_by_key,
                    &key_buf,
                    || c.page.to_string(),
                    0,
                    &mut card_indices,
                );
            } else if group == "folder" {
                last_str = Some(c.folder.clone());
                if c.folder.is_empty() {
                    intern_deck(
                        &mut entries,
                        &mut keys,
                        &mut index_by_key,
                        "folder:",
                        || root_label.to_string(),
                        0,
                        &mut card_indices,
                    );
                } else {
                    key_buf.clear();
                    key_buf.push_str("folder:");
                    for (k, part) in c.folder.split('/').enumerate() {
                        if k > 0 {
                            key_buf.push('/');
                        }
                        key_buf.push_str(part);
                        intern_deck(
                            &mut entries,
                            &mut keys,
                            &mut index_by_key,
                            &key_buf,
                            || part.to_string(),
                            k,
                            &mut card_indices,
                        );
                    }
                }
            } else {
                last_decks = Some((c.decks.clone(), c.folder_deck));
                for d in c.decks.iter() {
                    key_buf.clear();
                    key_buf.push_str("tag:");
                    for (k, part) in d.split('/').enumerate() {
                        if k > 0 {
                            key_buf.push('/');
                        }
                        key_buf.push_str(part);
                        intern_deck(
                            &mut entries,
                            &mut keys,
                            &mut index_by_key,
                            &key_buf,
                            || {
                                if k == 0 && !c.folder_deck {
                                    format!("#{part}")
                                } else {
                                    part.to_string()
                                }
                            },
                            k,
                            &mut card_indices,
                        );
                    }
                }
            }
        }

        let m = &c.memory;
        let due =
            (m.is_learning() && m.due <= now) || (m.state == 2 && m.due.div_euclid(1440) <= today);
        for &idx in &card_indices {
            if let Some(ref mut info) = entries[idx] {
                info.counts.total += 1;
                if m.state == 0 {
                    info.counts.new += 1;
                } else if due {
                    info.counts.due += 1;
                }
            }
        }
    }

    let sorted_keys = brulion::sorted(&keys)?;
    let mut out = Vec::with_capacity(sorted_keys.len());
    for k in sorted_keys {
        if let Some(&idx) = index_by_key.get(&k)
            && let Some(mut info) = entries[idx].take()
        {
            if let Some(cap) = new_left {
                info.counts.new = info.counts.new.min(cap);
            }
            out.push(info);
        }
    }
    Ok(out)
}

pub struct DayReviewStat {
    pub date: String,
    pub correct: i64,
    pub again: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayGradeStat {
    pub date: String,
    pub again: i64,
    pub hard: i64,
    pub good: i64,
    pub easy: i64,
}

pub struct ForecastStat {
    pub date: String,
    pub count: i64,
}

pub struct Stats {
    pub total: i64,
    pub new: i64,
    pub learning: i64,
    pub young: i64,
    pub mature: i64,
    pub due: i64,
    pub reviewed_today: i64,
    pub retention: Option<f64>,
    pub retention_30d_pct: f64,
    pub total_reviews_30d: i64,
    pub streak_days: u32,
    pub reviews: i64,
    pub per_day: Vec<DayReviewStat>,
    pub daily_reviews: Vec<DayGradeStat>,
    pub forecast: Vec<ForecastStat>,
}

pub struct LogStats {
    pub per_day: Vec<DayReviewStat>,
    pub daily_reviews: Vec<DayGradeStat>,
    pub reviewed_today: i64,
    pub retention: Option<f64>,
    pub retention_30d_pct: f64,
    pub total_reviews_30d: i64,
    pub streak_days: u32,
}

/// Computes 30-day 2-bucket `per_day`, 14-day 4-grade `daily_reviews`, review streak, and
/// retention metrics from parsed review-log entries (matching `brulion-app-shell`'s `study.rs`).
pub fn compute_log_stats(entries: &[Entry], today: i64) -> LogStats {
    let mut per_day: Vec<DayReviewStat> = (0..30)
        .rev()
        .map(|k| DayReviewStat {
            date: date_of(today - k),
            correct: 0,
            again: 0,
        })
        .collect();
    let mut daily_reviews: Vec<DayGradeStat> = (0..14)
        .rev()
        .map(|k| DayGradeStat {
            date: date_of(today - k),
            again: 0,
            hard: 0,
            good: 0,
            easy: 0,
        })
        .collect();
    let mut active_days: HashSet<i64> = HashSet::new();
    let mut recalled = 0i64;
    let mut reviews = 0i64;
    let mut reviewed_today = 0i64;
    let mut total_reviews_30d = 0i64;
    let mut passed_30d = 0i64;

    for e in entries {
        let day = e.at.div_euclid(1440);
        active_days.insert(day);
        let k = day - (today - 29);
        if !(0..=29).contains(&k) {
            continue;
        }
        total_reviews_30d += 1;
        let d = &mut per_day[k as usize];
        if e.grade == 1 {
            d.again += 1;
        } else {
            d.correct += 1;
            passed_30d += 1;
        }
        let dk = day - (today - 13);
        if (0..=13).contains(&dk) {
            let g4 = &mut daily_reviews[dk as usize];
            match e.grade {
                1 => g4.again += 1,
                2 => g4.hard += 1,
                3 => g4.good += 1,
                4 => g4.easy += 1,
                _ => {}
            }
        }
        if day == today {
            reviewed_today += 1;
        }
        if e.state == 2 {
            reviews += 1;
            if e.grade > 1 {
                recalled += 1;
            }
        }
    }

    let retention_30d_pct = if total_reviews_30d > 0 {
        ((passed_30d as f64 / total_reviews_30d as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let mut streak_days = 0u32;
    let mut cursor = if active_days.contains(&today) {
        today
    } else {
        today - 1
    };
    while active_days.contains(&cursor) {
        streak_days = streak_days.saturating_add(1);
        cursor -= 1;
    }

    LogStats {
        per_day,
        daily_reviews,
        reviewed_today,
        retention: if reviews > 0 {
            Some(recalled as f64 / reviews as f64)
        } else {
            None
        },
        retention_30d_pct,
        total_reviews_30d,
        streak_days,
    }
}

pub fn stats_of(
    log: &mut LogStore,
    st: &Settings,
    cards: &[Rc<Card>],
    deck: &str,
    now: i64,
) -> Result<Stats, String> {
    let today = now.div_euclid(1440);
    let counts = counts_of(log, st, cards, deck, now)?;
    let mut young = 0i64;
    let mut mature = 0i64;
    let mut forecast: Vec<ForecastStat> = (0..30)
        .map(|k| ForecastStat {
            date: date_of(today + k),
            count: 0,
        })
        .collect();
    for c in cards {
        if !in_deck(c, deck) {
            continue;
        }
        let m = &c.memory;
        if m.state == 2 {
            if m.ivl >= 21 {
                mature += 1;
            } else {
                young += 1;
            }
        }
        if m.state != 0 {
            let k = (m.due.div_euclid(1440) - today).max(0);
            if k < 30 {
                forecast[k as usize].count += 1;
            }
        }
    }

    let months = recent_months(today);
    let entries = log.entries(&months)?;
    let ls = compute_log_stats(entries, today);

    Ok(Stats {
        total: counts.total,
        new: counts.new_total,
        learning: counts.learning,
        young,
        mature,
        due: counts.due,
        reviewed_today: ls.reviewed_today,
        retention: ls.retention,
        retention_30d_pct: ls.retention_30d_pct,
        total_reviews_30d: ls.total_reviews_30d,
        streak_days: ls.streak_days,
        reviews: ls.total_reviews_30d,
        per_day: ls.per_day,
        daily_reviews: ls.daily_reviews,
        forecast,
    })
}

// ---- Whole-note queue & scheduling -------------------------------------------------------------

pub struct NoteQueue {
    pub due: Vec<NoteRow>,
    pub new: Vec<NoteRow>,
    pub scheduled: i64,
    pub histogram: HashMap<i64, i64>,
}

pub fn note_queue(rows: &[NoteRow], today: i64, skipped: Option<&HashSet<String>>) -> NoteQueue {
    let mut due = Vec::new();
    let mut new = Vec::new();
    let mut scheduled = 0i64;
    let mut histogram: HashMap<i64, i64> = HashMap::new();
    for r in rows {
        if let Some(ref s) = r.state {
            scheduled += 1;
            let days = s.due - today;
            *histogram.entry(days).or_insert(0) += 1;
        }
        if skipped.is_some_and(|sk| sk.contains(&r.path)) {
            continue;
        }
        match r.state {
            None => new.push(r.clone()),
            Some(ref s) if s.due <= today => due.push(r.clone()),
            _ => {}
        }
    }
    // As the plugin's `NoteReviewDeck.sortNotes`: the earliest day first, a day's notes and the
    // new notes by PageRank, highest first (then by path, so every device agrees).
    let by_rank =
        |x: &NoteRow, y: &NoteRow| y.rank.total_cmp(&x.rank).then_with(|| x.path.cmp(&y.path));
    due.sort_by(|x, y| {
        let dx = x.state.as_ref().map_or(0, |s| s.due);
        let dy = y.state.as_ref().map_or(0, |s| s.due);
        dx.cmp(&dy).then_with(|| by_rank(x, y))
    });
    new.sort_by(by_rank);
    NoteQueue {
        due,
        new,
        scheduled,
        histogram,
    }
}

pub struct NoteCounts {
    pub due: i64,
    pub new: i64,
    pub total: i64,
}

pub fn note_counts(rows: &[NoteRow], today: i64) -> NoteCounts {
    let q = note_queue(rows, today, None);
    NoteCounts {
        due: q.due.len() as i64,
        new: q.new.len() as i64,
        total: rows.len() as i64,
    }
}

pub fn note_review(
    st: &Settings,
    row: &NoteRow,
    response: i32,
    today: i64,
    histogram: &HashMap<i64, i64>,
) -> NoteState {
    let (interval, ease, late) = match row.state {
        Some(ref s) => (s.interval, s.ease, (today - s.due) as f64),
        None => (1.0, row.start_ease.unwrap_or(st.base_ease as f64), 0.0),
    };
    let (ivl, ez) = osr_schedule(st, response, interval, ease, late, Some(histogram));
    NoteState {
        due: today + js_round(ivl),
        interval: ivl,
        ease: ez,
    }
}

pub fn next_note<'a>(
    st: &Settings,
    list: &'a [NoteRow],
    today: i64,
    steps: i64,
) -> Option<&'a NoteRow> {
    if list.is_empty() {
        return None;
    }
    if !st.open_random_note {
        return list.first();
    }
    let idx = (fnv1a32(&format!("{today}:{steps}")) as usize) % list.len();
    list.get(idx)
}

// ---- The recall fork's tracked_files.json -------------------------------------------------------

/// The item of the recall fork's store that is `c`'s side, `lines` its page's lines.
pub fn tracked_item_of(store: &TrackedStore, c: &Card, lines: &[&str]) -> Option<usize> {
    if c.logseq || c.line == 0 || c.last_line > lines.len() || c.line > c.last_line {
        return None;
    }
    let raw = lines[c.line - 1..c.last_line].join("\n");
    let last = without_comment(lines[c.last_line - 1]);
    let block_id =
        split_trailing_block_id(&last).map(|(_, id)| trim(id).trim_start_matches('^').to_string());
    let key = CardKey {
        path: &c.path,
        line: c.line - 1,
        text: &raw,
        block_id: block_id.as_deref(),
    };
    store
        .card_items(&key)
        .get(c.sibling.saturating_sub(1))
        .copied()
}

/// An item's state as the plugin's memory (local minutes through the host).
pub fn tracked_memory(st: &Settings, item: &ItemState) -> Option<Memory> {
    let due = from_iso(&iso_of_utc_ms(item.due_ms))?;
    let last = from_iso(&iso_of_utc_ms(item.last_ms));
    let ivl = i64::from(item.interval_days);
    let (s, d) = match (item.stability, item.difficulty) {
        (Some(s), Some(d)) => (s, d),
        _ => st
            .weights
            .memory_from_sm2(item.ease.unwrap_or(250.0) / 100.0, ivl.max(1) as f64),
    };
    Some(Memory {
        state: 2,
        step: 0,
        s,
        d,
        due,
        last,
        reps: i64::from(item.reps.max(1)),
        lapses: 0,
        ivl,
    })
}

/// Gives each card the recall fork's state of it when that was reviewed later than its note's.
fn apply_tracked(
    st: &Settings,
    store: &TrackedStore,
    pages: &HashMap<String, PageCacheEntry>,
    cards: &mut [Rc<Card>],
) {
    let mut lines_of: HashMap<&str, Vec<&str>> = HashMap::new();
    for c in cards.iter_mut() {
        if c.logseq {
            continue;
        }
        let Some(page) = pages.get(&*c.path) else {
            continue;
        };
        let lines = lines_of
            .entry(page.text.as_str())
            .or_insert_with(|| split_content_lines(&page.text));
        let Some(item) = tracked_item_of(store, c, lines) else {
            continue;
        };
        let Some(m) = store.state(item).and_then(|s| tracked_memory(st, &s)) else {
            continue;
        };
        if c.memory.state == 0 || c.memory.last.unwrap_or(i64::MIN) < m.last.unwrap_or(i64::MIN) {
            Rc::make_mut(c).memory = m;
        }
    }
}

// ---- Writing card & note state, review logs, and undo ------------------------------------------

pub fn write_state(c: &Card, m: Option<&Memory>, g: i32, now: i64) -> Result<Vec<Step>, String> {
    if c.logseq {
        let pairs = match m {
            Some(mem) => logseq_properties(mem, g, now)?,
            None => LOGSEQ_KEYS
                .iter()
                .map(|k| ((*k).to_string(), String::new()))
                .collect(),
        };
        let props = c.props.as_ref();
        let before: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, _)| {
                let prev = props.and_then(|p| p.get(k)).cloned().unwrap_or_default();
                (k.clone(), prev)
            })
            .collect();
        let args_ref: Vec<(&str, Option<&str>)> = pairs
            .iter()
            .map(|(k, v)| (k.as_str(), Some(v.as_str())))
            .collect();
        let block_ref = c.block_ref.as_deref().unwrap_or(&c.state_ref);
        let new_ref = brulion::set_properties(block_ref, &args_ref)?;
        return Ok(vec![Step::Props {
            r#ref: new_ref,
            props: before,
        }]);
    }

    let mut segments = c.segments.clone();
    while segments.len() < c.siblings {
        segments.push(NEW_SEGMENT.to_string());
    }
    segments.truncate(c.siblings);
    segments[c.sibling - 1] = match m {
        Some(mem) => format!("fsrs,{}", format_fsrs(mem)?),
        None => NEW_SEGMENT.to_string(),
    };
    let all_new = segments.iter().all(|s| s == NEW_SEGMENT);
    let state_ref = resolve_card_ref(c)?;
    let line = &c.state_text;
    let comment = format!("<!--SR:!{}-->", segments.join("!"));
    if all_new && !c.state_own {
        let new_ref = brulion::replace_line(&state_ref, &without_comment(line))?;
        return Ok(vec![Step::Line {
            r#ref: new_ref,
            text: line.clone(),
        }]);
    }
    if comment_of(line).is_none() && is_fence(trim(line)).is_some() && c.last_line > c.line {
        let new_ref = brulion::insert_line(&state_ref, &comment, Some("after"))?;
        return Ok(vec![Step::Remove { r#ref: new_ref }]);
    }
    let new_ref = brulion::replace_line(&state_ref, &with_comment(line, &comment))?;
    Ok(vec![Step::Line {
        r#ref: new_ref,
        text: line.clone(),
    }])
}

fn collapse_ascii_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = false;
    for ch in s.chars() {
        if ch.is_ascii() && is_lua_space(ch as u8) {
            if !in_ws {
                out.push(' ');
                in_ws = true;
            }
        } else {
            out.push(ch);
            in_ws = false;
        }
    }
    out
}

pub fn write_log(c: &Card, g: i32, state: i32, now: i64) -> Result<Option<Step>, String> {
    let w = written();
    let day = now.div_euclid(1440);
    let month = month_of(day);
    let page = format!("{}/{}{month}", w.log_folder, w.log_page_prefix);
    let collapsed = collapse_ascii_ws(&c.question)
        .replace("**", "")
        .replace("==", "");
    let trimmed = trim(&collapsed);
    let words = if trimmed.chars().count() > 80 {
        let cut: String = trimmed.chars().take(79).collect();
        format!("{cut}…")
    } else {
        trimmed.to_string()
    };
    let text = format!(
        "- {} {} · {} · {} <!--{}-->",
        stamp_of(now),
        w.grades[(g - 1) as usize],
        w.states[state as usize],
        words,
        c.id
    );
    if brulion::page(&page)?.is_none() {
        let content = format!(
            "{}{month}{}\n\n{text}\n",
            w.log_title_prefix, w.log_title_suffix
        );
        brulion::write(&page, &content)?;
    } else {
        brulion::append_to_page(&page, &text)?;
    }
    let lines = fetch_lines(&page)?;
    for line in lines.iter().rev() {
        if line.text == text {
            return Ok(Some(Step::Remove {
                r#ref: line.r#ref.clone(),
            }));
        }
    }
    Ok(None)
}

pub trait UndoHost {
    fn replace_line(&mut self, reference: &str, text: &str) -> Result<(), String>;
    fn remove_line(&mut self, reference: &str) -> Result<(), String>;
    fn set_properties(&mut self, reference: &str, props: &[(String, String)])
    -> Result<(), String>;
    fn write(&mut self, path: &str, text: &str) -> Result<(), String>;
}

pub struct SdkUndoHost;

impl UndoHost for SdkUndoHost {
    fn replace_line(&mut self, reference: &str, text: &str) -> Result<(), String> {
        brulion::replace_line(reference, text).map(|_| ())
    }

    fn remove_line(&mut self, reference: &str) -> Result<(), String> {
        brulion::remove_line(reference)
    }

    fn set_properties(
        &mut self,
        reference: &str,
        props: &[(String, String)],
    ) -> Result<(), String> {
        let pairs: Vec<(&str, Option<&str>)> = props
            .iter()
            .map(|(k, v)| (k.as_str(), Some(v.as_str())))
            .collect();
        brulion::set_properties(reference, &pairs).map(|_| ())
    }

    fn write(&mut self, path: &str, text: &str) -> Result<(), String> {
        brulion::write(path, text).map(|_| ())
    }
}

pub fn undo_steps_with_host(host: &mut impl UndoHost, steps: &[Step]) -> Result<(), String> {
    for s in steps.iter().rev() {
        match s {
            Step::Line { r#ref, text } => {
                host.replace_line(r#ref, text)?;
            }
            Step::Remove { r#ref } => {
                host.remove_line(r#ref)?;
            }
            Step::Props { r#ref, props } => {
                host.set_properties(r#ref, props)?;
            }
            Step::Write { r#ref, text } => {
                host.write(r#ref, text)?;
            }
        }
    }
    Ok(())
}

pub fn undo_steps(steps: &[Step]) -> Result<(), String> {
    undo_steps_with_host(&mut SdkUndoHost, steps)
}

pub fn grade_card(
    st: &Settings,
    c: &Card,
    g: i32,
    now: i64,
) -> Result<(Memory, Vec<Step>), String> {
    let before = &c.memory;
    let after = review(st, before, g, now, &c.id);
    let mut steps = write_state(c, Some(&after), g, now)?;
    if let Some(logged) = write_log(c, g, before.state, now)? {
        steps.push(logged);
    }
    Ok((after, steps))
}

pub fn write_note_state(path: &str, state: &NoteState) -> Result<Vec<Step>, String> {
    let values: HashMap<&str, String> = HashMap::from([
        ("sr-due", date_of(state.due)),
        ("sr-interval", format_note_number(state.interval)),
        ("sr-ease", format_note_number(state.ease)),
    ]);
    let mut steps = Vec::new();
    let lines = fetch_lines(path)?;
    let texts: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
    if front_of(&texts).is_none() {
        let header = [
            "---".to_string(),
            format!("sr-due: {}", values["sr-due"]),
            format!("sr-interval: {}", values["sr-interval"]),
            format!("sr-ease: {}", values["sr-ease"]),
            "---".to_string(),
        ];
        if lines.is_empty() {
            brulion::write(path, &format!("{}\n", header.join("\n")))?;
            return Ok(vec![Step::Write {
                r#ref: path.to_string(),
                text: String::new(),
            }]);
        }
        let mut r = brulion::insert_line(&lines[0].r#ref, &header[0], Some("before"))?;
        steps.push(Step::Remove { r#ref: r.clone() });
        for h in &header[1..] {
            r = brulion::insert_line(&r, h, Some("after"))?;
            steps.push(Step::Remove { r#ref: r.clone() });
        }
        return Ok(steps);
    }

    for &key in &NOTE_KEYS {
        let lines = fetch_lines(path)?;
        let texts: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
        let Some((first, last)) = front_of(&texts) else {
            break;
        };
        let mut at: Option<usize> = None;
        let mut last_key = 0usize;
        for i in (first + 1)..last {
            for &k in &NOTE_KEYS {
                if parts_of(&texts[i - 1], k).is_some() {
                    last_key = i;
                    if k == key && at.is_none() {
                        at = Some(i);
                    }
                }
            }
        }
        if let Some(line_no) = at {
            let old = &texts[line_no - 1];
            if let Some(p) = parts_of(old, key) {
                let new_line = format!("{}{}{}{}{}", p.head, p.quote, values[key], p.quote, p.tail);
                if new_line != *old {
                    let r = brulion::replace_line(&lines[line_no - 1].r#ref, &new_line)?;
                    steps.push(Step::Line {
                        r#ref: r,
                        text: old.clone(),
                    });
                }
            }
        } else {
            let before = if last_key > 0 { last_key + 1 } else { last };
            let r = brulion::insert_line(
                &lines[before - 1].r#ref,
                &format!("{key}: {}", values[key]),
                Some("before"),
            )?;
            steps.push(Step::Remove { r#ref: r });
        }
    }
    Ok(steps)
}

pub fn note_body(path: &str) -> Result<(Vec<String>, bool), String> {
    let content = brulion::read(path)?.unwrap_or_default();
    let texts: Vec<String> = split_content_lines(&content)
        .into_iter()
        .map(str::to_string)
        .collect();
    let start = front_of(&texts).map_or(0, |(_, last)| last);

    let mut chunks = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut size = 0usize;
    let mut total = 0usize;
    let mut fence: Option<String> = None;

    let flush = |chunks: &mut Vec<String>, current: &mut Vec<&str>, size: &mut usize| {
        let text = current.join("\n");
        if !trim(&text).is_empty() {
            chunks.push(text);
        }
        current.clear();
        *size = 0;
    };

    for (idx, line) in texts.iter().enumerate().skip(start) {
        if let Some(mark) = is_fence(line) {
            if fence.is_none() {
                fence = Some(mark);
            } else if fence.as_deref() == Some(mark.as_str()) {
                fence = None;
            }
        }
        current.push(line.as_str());
        size += line.len() + 1;
        total += line.len() + 1;
        if total > NOTE_MAX_SHOWN && fence.is_none() {
            flush(&mut chunks, &mut current, &mut size);
            return Ok((chunks, idx + 1 < texts.len()));
        }
        if fence.is_none() && trim(line).is_empty() && size >= NOTE_CHUNK {
            flush(&mut chunks, &mut current, &mut size);
        }
    }
    flush(&mut chunks, &mut current, &mut size);
    Ok((chunks, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::settings_of;
    use brulion_plugin_sdk::Map;

    fn row(path: &str, due: Option<i64>, rank: f64, start_ease: Option<f64>) -> NoteRow {
        NoteRow {
            name: path.trim_end_matches(".md").to_string(),
            path: path.to_string(),
            state: due.map(|due| NoteState {
                due,
                interval: 3.0,
                ease: 250.0,
            }),
            sig: String::new(),
            rank,
            start_ease,
        }
    }

    #[test]
    fn a_days_notes_and_the_new_ones_go_by_pagerank_then_path() {
        let rows = vec![
            row("a.md", Some(10), 0.1, None),
            row("ą.md", Some(10), 0.3, None),
            row("b.md", Some(9), 0.0, None),
            row("ż.md", None, 0.4, None),
            row("c.md", None, 0.2, None),
            row("d.md", None, 0.2, None),
        ];
        let q = note_queue(&rows, 10, None);
        let due: Vec<&str> = q.due.iter().map(|r| r.path.as_str()).collect();
        let new: Vec<&str> = q.new.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(due, ["b.md", "ą.md", "a.md"]);
        assert_eq!(new, ["ż.md", "c.md", "d.md"]);
    }

    #[test]
    fn a_new_note_starts_from_its_weighed_ease() {
        let st = settings_of(&Map::new());
        let h = HashMap::new();
        let plain = note_review(&st, &row("n.md", None, 0.0, None), 3, 100, &h);
        assert_eq!(plain.ease, 250.0);
        let weighed = note_review(&st, &row("n.md", None, 0.0, Some(290.0)), 3, 100, &h);
        assert_eq!(weighed.ease, 290.0);
        // Good: 1 × 290 / 100 = 2.9 days, rounded by the load balancing.
        assert_eq!(weighed.interval, 3.0);
        // A reviewed note keeps its own ease.
        let old = note_review(&st, &row("o.md", Some(100), 0.0, Some(290.0)), 3, 100, &h);
        assert_eq!(old.ease, 250.0);
    }
    fn entry(line: &str) -> Option<(i64, i32, i32)> {
        parse_log_line(line).map(|e| (e.at, e.grade, e.state))
    }

    #[test]
    fn a_log_line_with_polish_letters_near_the_start_is_skipped_not_a_panic() {
        for line in [
            "- 2026-12-1ą 18:30 dobrze · nowa · x",
            "- aąąąąąą",
            "- żżżżżżżżżżżż",
            "-\tąćęłńóśźż ąćę",
            "- 2026-12-1ą 18:30 dobrze\r\n",
            "- 2026-12-1ą 18:30 dobrze\r",
            "* ą026-12-15 18:30 dobrze · nowa · x",
            "- 2026-ą2-15 18:30 dobrze · nowa · x",
            "- 2026-12-15ą18:30 dobrze · nowa · x",
            "- 2026-12-15 ąą:30 dobrze · nowa · x",
            "- 2026-12-15 18:30 ąćę",
            "- 2026-12-15 18:30 dobrze ·ą",
            "- 2026-12-15 18:30 dobrze · nowaą",
            "- 2026-12-15 18:30 · nowa · x",
            "-",
            "- ",
            "",
        ] {
            assert_eq!(entry(line), None, "{line:?}");
        }
    }

    #[test]
    fn a_valid_log_line_parses_the_same_with_any_line_ending() {
        let want = entry("- 2026-12-15 18:30 dobrze · nowa · Pytanie: ąćęłńóśźż");
        let (at, grade, state) = want.expect("a valid log line parses");
        assert_eq!(at, minutes_of("2026-12-15 18:30").unwrap());
        assert_eq!(grade, grade_word("dobrze").unwrap());
        assert_eq!(state, state_word("nowa").unwrap());
        for line in [
            "- 2026-12-15 18:30 dobrze · nowa · Pytanie: ąćęłńóśźż\r\n",
            "- 2026-12-15 18:30 dobrze · nowa · Pytanie: ąćęłńóśźż\r",
            "- 2026-12-15 18:30 dobrze · nowa · Pytanie: ąćęłńóśźż\n",
            "  * 2026-12-15 18:30 dobrze · nowa · Pytanie: ąćęłńóśźż",
            "-\t2026-12-15 18:30 dobrze·nowa·Pytanie: ąćęłńóśźż",
        ] {
            assert_eq!(entry(line), want, "{line:?}");
        }
        assert_eq!(
            entry("- 2026-12-15 8:05 dobrze · nowa · x").map(|e| e.0),
            Some(minutes_of("2026-12-15 08:05").unwrap())
        );
    }

    #[test]
    fn a_log_page_mixing_valid_and_malformed_polish_lines_keeps_the_valid_ones() {
        let page = "# Powtórki 2026-12\r\n\
                    - 2026-12-1ą 18:30 dobrze · nowa · x\r\n\
                    - 2026-12-15 18:30 dobrze · nowa · Żółw\r\n\
                    - aąąąąąą\n\
                    - żżżżżżżżżżżż\n\
                    -\tąćęłńóśźż ąćę\r\n\
                    - 2026-12-16 07:05 dobrze · nowa · Gęś\n";
        let mut out = Vec::new();
        parse_log_page(page, &mut out);
        let got: Vec<(i64, i32, i32)> = out.iter().map(|e| (e.at, e.grade, e.state)).collect();
        assert_eq!(
            got,
            [
                entry("- 2026-12-15 18:30 dobrze · nowa · Żółw").unwrap(),
                entry("- 2026-12-16 07:05 dobrze · nowa · Gęś").unwrap(),
            ]
        );
    }

    #[test]
    fn parse_page_cards_collects_occlusion_images_even_without_cards_and_skips_logseq_lines() {
        let st = settings_of(&Map::new());
        let info = PageInfo {
            name: "Anatomia".to_string(),
            path: "Nauka/Anatomia.md".to_string(),
            tags: vec!["fiszki".to_string()],
        };
        let content = "\
---
tags: [fiszki]
---
![[Serce.png]]
![[W_bloku_logseq.png]]
```
![[W_kodzie.png]]
```
";
        let mut skip = HashSet::new();
        skip.insert(5); // 1-based line of `![[W_bloku_logseq.png]]`
        let mut cards = Vec::new();
        let mut images = Vec::new();
        parse_page_cards(&st, &info, content, &skip, &mut cards, &mut images);
        assert!(cards.is_empty());
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].page, "Anatomia");
        assert_eq!(images[0].path, "Nauka/Anatomia.md");
        assert_eq!(images[0].image, "Serce.png");
        assert_eq!(images[0].image_line, 3); // 0-based line
        assert!(images[0].masks.is_empty());
    }

    #[test]
    fn compute_log_stats_computes_4_grade_daily_reviews_streak_and_retention() {
        let today = minutes_of("2026-12-30 12:00").unwrap().div_euclid(1440);
        let mk = |days_ago: i64, grade: i32, state: i32| Entry {
            at: (today - days_ago) * 1440 + 600,
            grade,
            state,
        };
        let entries = vec![
            mk(35, 3, 2), // outside 30d window
            mk(14, 1, 2), // inside 30d, outside 14d
            mk(2, 3, 0),  // 2 days ago (streak day 3)
            mk(1, 2, 2),  // yesterday (streak day 2)
            mk(1, 4, 2),  // yesterday
            mk(0, 1, 2),  // today (streak day 1)
            mk(0, 2, 1),  // today
            mk(0, 3, 2),  // today
            mk(0, 4, 0),  // today
        ];
        let ls = compute_log_stats(&entries, today);
        assert_eq!(ls.per_day.len(), 30);
        assert_eq!(ls.daily_reviews.len(), 14);
        assert_eq!(ls.reviewed_today, 4);
        assert_eq!(ls.total_reviews_30d, 8);
        // Passed in 30d = 6 (grades > 1) / 8 = 75.0%
        assert_eq!(ls.retention_30d_pct, 75.0);
        // State==2 in 30d: 5 total (mk(14,1,2), mk(1,2,2), mk(1,4,2), mk(0,1,2), mk(0,3,2)), 3 recalled -> 0.6
        assert!((ls.retention.unwrap() - 0.6).abs() < 1e-9);
        assert_eq!(ls.streak_days, 3);
        let last = ls.daily_reviews.last().unwrap();
        assert_eq!(last.date, date_of(today));
        assert_eq!((last.again, last.hard, last.good, last.easy), (1, 1, 1, 1));
        let prev = &ls.daily_reviews[12];
        assert_eq!(prev.date, date_of(today - 1));
        assert_eq!((prev.again, prev.hard, prev.good, prev.easy), (0, 1, 0, 1));
        assert_eq!(ls.per_day[29].again, 1);
        assert_eq!(ls.per_day[29].correct, 3);
        // Outside 14d (days_ago == 14) still counted in per_day[15]
        assert_eq!(ls.per_day[15].again, 1);

        // Streak survives when today has 0 reviews and yesterday + day-before have reviews.
        let y_entries = vec![mk(2, 3, 0), mk(1, 3, 0)];
        let y_ls = compute_log_stats(&y_entries, today);
        assert_eq!(y_ls.reviewed_today, 0);
        assert_eq!(y_ls.streak_days, 2);

        // Empty log -> 0 streak, 0.0% retention_30d_pct, None retention.
        let empty = compute_log_stats(&[], today);
        assert_eq!(empty.streak_days, 0);
        assert_eq!(empty.retention_30d_pct, 0.0);
        assert_eq!(empty.retention, None);

        // Broken streak (only 2 days ago) -> 0 streak.
        let broken = compute_log_stats(&[mk(2, 4, 2)], today);
        assert_eq!(broken.streak_days, 0);
        assert_eq!(broken.retention_30d_pct, 100.0);
    }

    #[test]
    fn remaining_after_grade_respects_capped_and_uncapped_limits() {
        let mut args = Map::new();
        args.insert("newPerDay".into(), json!(2));
        let st = settings_of(&args);
        let now = minutes_of("2026-12-30 10:00").unwrap();
        let mk_card = |id: &str, mem: Memory| {
            Rc::new(Card {
                id: Rc::from(id),
                base_id: Rc::from(id),
                key_hash: 0,
                kind: "basic",
                sibling: 1,
                siblings: 1,
                question: id.to_string(),
                answer: "a".to_string(),
                context: Rc::from("p"),
                page: Rc::from("p"),
                path: Rc::from("p.md"),
                line: 1,
                last_line: 1,
                decks: Rc::new(vec!["fiszki".to_string()]),
                folder_deck: false,
                folder: Rc::from(""),
                memory: mem,
                state_ref: String::new(),
                state_text: String::new(),
                state_line: 1,
                state_own: false,
                segments: Vec::new(),
                logseq: false,
                block_ref: None,
                props: None,
                occlusion: None,
            })
        };
        let due_mem = Memory {
            state: 2,
            due: now - 10,
            ..Memory::default()
        };
        let cards = vec![
            mk_card("c1", Memory::default()),
            mk_card("c2", Memory::default()),
            mk_card("c3", Memory::default()),
            mk_card("c4", due_mem),
        ];
        let after_learning = Memory {
            state: 1,
            due: now + 10,
            reps: 1,
            ..Memory::default()
        };
        // Capped (newPerDay = 2, 0 reviewed today): before grading c1 -> 1 due + min(3, 2) = 3;
        // after grading c1 (now in learning, due +10m) -> 1 due + min(2, 1) = 2.
        assert_eq!(
            remaining_after_grade(
                &st,
                &cards,
                "",
                "c1",
                &Memory::default(),
                &after_learning,
                now,
                0,
                false
            ),
            2
        );
        // Uncapped: 1 due + 2 remaining new = 3.
        assert_eq!(
            remaining_after_grade(
                &st,
                &cards,
                "",
                "c1",
                &Memory::default(),
                &after_learning,
                now,
                0,
                true
            ),
            3
        );
    }

    #[derive(Default)]
    struct MockUndoHost {
        ops: Vec<String>,
        fail_on: Option<String>,
    }

    impl UndoHost for MockUndoHost {
        fn replace_line(&mut self, reference: &str, text: &str) -> Result<(), String> {
            if self.fail_on.as_deref() == Some(reference) {
                return Err(format!("encrypted: {reference}"));
            }
            self.ops.push(format!("line:{reference}={text}"));
            Ok(())
        }
        fn remove_line(&mut self, reference: &str) -> Result<(), String> {
            if self.fail_on.as_deref() == Some(reference) {
                return Err(format!("encrypted: {reference}"));
            }
            self.ops.push(format!("remove:{reference}"));
            Ok(())
        }
        fn set_properties(
            &mut self,
            reference: &str,
            props: &[(String, String)],
        ) -> Result<(), String> {
            self.ops.push(format!("props:{reference}={}", props.len()));
            Ok(())
        }
        fn write(&mut self, path: &str, text: &str) -> Result<(), String> {
            if self.fail_on.as_deref() == Some(path) {
                return Err(format!("encrypted: {path}"));
            }
            self.ops.push(format!("write:{path}={}", text.len()));
            Ok(())
        }
    }

    #[test]
    fn undo_steps_with_host_runs_in_reverse_order_and_propagates_errors() {
        let mut host = MockUndoHost::default();
        let steps = vec![
            Step::Line {
                r#ref: "note.md:3".to_string(),
                text: "żółw::turtle".to_string(),
            },
            Step::Props {
                r#ref: "blk-1".to_string(),
                props: vec![("card-repeats".to_string(), "1".to_string())],
            },
            Step::Write {
                r#ref: "log.md".to_string(),
                text: "a\r\nb".to_string(),
            },
            Step::Remove {
                r#ref: "log.md:4".to_string(),
            },
        ];
        undo_steps_with_host(&mut host, &steps).unwrap();
        assert_eq!(
            host.ops,
            vec![
                "remove:log.md:4",
                "write:log.md=4",
                "props:blk-1=1",
                "line:note.md:3=żółw::turtle",
            ]
        );

        let mut failing = MockUndoHost {
            ops: Vec::new(),
            fail_on: Some("secret.mdenc".to_string()),
        };
        let err = undo_steps_with_host(
            &mut failing,
            &[Step::Write {
                r#ref: "secret.mdenc".to_string(),
                text: "x".to_string(),
            }],
        )
        .unwrap_err();
        assert!(err.contains("encrypted"));
    }
}
