//! `GraphModel` (`graphmodel.h`): the link graph of the vault for the graph view — nodes (pages,
//! daily notes, #tags, pages that do not exist yet) and undirected edges from
//! `VaultIndex::graph()`, laid out by [`ForceLayout`] through a [`GraphSimulation`].
//!
//! * Toggles: `show_tags`, `show_missing` (links to pages that do not exist), `show_journals`,
//!   `show_orphans` (nodes without edges), `show_templates` (pages in the vault's templates folder,
//!   off by default: templates link to everything they will be used for; tags and missing pages
//!   only templates link to go with them). The local graph's centre is shown even when it is a
//!   template.
//! * Local graph: with `focus_path` set (a node id: a page path) only the nodes within `depth`
//!   (1–3) links of it are kept. For a note's local graph without missing pages only that
//!   neighbourhood is read from the index (outgoing links, backlinks, tags naming the pages, the
//!   notes carrying a #tag node) instead of the whole notebook's `graph()` — the same nodes and
//!   edges as `graph()` cut to it.
//! * `max_nodes` caps the graph (the best connected nodes win, the focus always stays):
//!   `truncated` / `total_node_count` tell the view.
//! * The simulation runs while `active` and stops when it has cooled down (`running`). The model
//!   keeps a mirror of the newest positions (`xs()`, `ys()`, `position()`, `bounds()`: what the
//!   renderer draws and hit-tests) that the simulation's frames update; the host drives the
//!   simulation: it calls `fire_run_timer()` on each tick of `run_timer_interval_ms()` (or
//!   `pump()` after anything that may have published a frame). A run unfolds over about a second
//!   (pacing); a run whose first steps are slow cools down in ~100 steps instead of ~300
//!   (`fast_cooling`). Hidden (`active` false) the run pauses and resumes where it was.
//! * With `reduced_motion` the run cools down fast and only its final layout is shown; a layout
//!   that starts from fresh positions is `settling` until then.
//! * Dragging (`begin_drag` / `drag_to` / `end_drag`): the dragged node follows the pointer at
//!   once (the mirror), the simulation pins it and keeps itself warm.
//! * Index changes (`index_changed()`) are applied after `refresh_delay` ms (the host's timer:
//!   `refresh_timer_active()` / `fire_refresh_timer()`): nodes keep their positions, new ones start
//!   next to a neighbour, and the simulation is reheated a little. A local graph skips a change
//!   that touches none of its notes and links none of the changed notes to it; names changing
//!   anywhere rebuild it. While `shown` is false an index change only marks the graph stale: it is
//!   built again when `shown` is true again.
//! * Deterministic: the same index, settings and `seed` give the same layout, whatever the frame
//!   timing.
//!
//! Differences from the C++: signals are [`GraphEvent`]s (`take_events()`); the index is the
//! host's (`PlanningHost::with_index`); the templates folder and the clocks are the host's;
//! `QPointF` is `brulion_qt::geom::Point`; node ids are compared and sorted as the C++ does (UTF-16
//! order where it sorts).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use brulion_dates::UiLocale;
use brulion_index::{GraphData, GraphEdge, GraphNode, VaultIndex};
use brulion_markdown::ParsedNote;
use brulion_qt::geom::{Point, Rect};
use brulion_util::strings::utf16_cmp;
use jiff::civil::Date;

use super::forcelayout::ForceLayout;
use super::simulation::{GraphSimulation, SimCommand, SimCommandKind, SimEvent, SimFrame, SimRun};
use crate::host::{PlanningHost, read_index};

const NORMAL_ALPHA_DECAY: f64 = 0.0228; // ~300 ticks
const REDUCED_ALPHA_DECAY: f64 = 0.109; // ~60 ticks

/// What kind of thing a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Page,
    Journal,
    Tag,
    Missing,
}

impl Kind {
    /// "page" | "journal" | "tag" | "missing".
    pub fn name(self) -> &'static str {
        match self {
            Kind::Page => "page",
            Kind::Journal => "journal",
            Kind::Tag => "tag",
            Kind::Missing => "missing",
        }
    }
}

/// A node of the graph.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    /// Note path, "#tag", or the missing page's name.
    pub id: String,
    pub title: String,
    /// Notes: the path; missing pages and tags: "".
    pub path: String,
    pub kind: Kind,
    pub degree: usize,
    /// World units.
    pub radius: f64,
    /// A daily note's day (`None` for any other node).
    pub date: Option<Date>,
}

/// A search hit (`find`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundNode {
    pub id: String,
    pub title: String,
    pub path: String,
    pub kind: Kind,
    pub degree: usize,
}

/// What `node_info` tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeInfo {
    pub id: String,
    pub title: String,
    pub path: String,
    pub kind: Kind,
    pub degree: usize,
    /// A page or a daily note (not a tag or a missing page).
    pub exists: bool,
}

/// What the model tells its owner (the C++'s signals).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub enum GraphEvent {
    VaultIndexChanged,
    SettingsChanged,
    ActiveChanged,
    ShownChanged,
    ReducedMotionChanged,
    FrameIntervalChanged,
    RefreshDelayChanged,
    RunningChanged,
    FastCoolingChanged,
    SettlingChanged,
    /// The nodes or edges changed (positions too).
    StructureChanged,
    /// Positions changed (a simulation step, a drag).
    PositionsChanged,
}

fn node_radius(kind: Kind, degree: usize) -> f64 {
    let r = 4.0 + (degree as f64).sqrt() * 1.7;
    match kind {
        Kind::Tag => (r * 0.9).min(18.0),
        Kind::Missing => (3.0 + (degree as f64).sqrt()).min(10.0),
        _ => r.min(22.0),
    }
}

fn starts_with_ignoring_case(text: &str, prefix: &str) -> bool {
    brulion_util::unicode::to_lower(text).starts_with(&brulion_util::unicode::to_lower(prefix))
}

/// The local graph of a note read from the index around it: the nodes within `depth` links of the
/// focus and the edges among them, exactly those of `graph()` (without missing pages) that the
/// model's own cut keeps — pages hidden by the filters (templates, journals) are not passed
/// through, as the model drops them before it walks the graph.
struct Neighbourhood<'a> {
    index: &'a VaultIndex,
    focus: &'a str,
    templates_prefix: &'a str,
    show_tags: bool,
    show_journals: bool,
    show_templates: bool,
    out: HashMap<String, Vec<String>>,
    tag_notes: HashMap<String, Vec<String>>,
    tags_read: bool,
}

struct LocalResult {
    graph: GraphData,
    /// Every node reached (the focus included).
    ids: HashSet<String>,
    /// Those closer than `depth` to the focus.
    inner: HashSet<String>,
    /// More nodes than the cap: every node's degree in the whole (filtered) graph, which decides
    /// which of them stay.
    degree: HashMap<String, usize>,
}

impl<'a> Neighbourhood<'a> {
    fn new(
        index: &'a VaultIndex,
        focus: &'a str,
        templates_prefix: &'a str,
        show_tags: bool,
        show_journals: bool,
        show_templates: bool,
    ) -> Self {
        Neighbourhood {
            index,
            focus,
            templates_prefix,
            show_tags,
            show_journals,
            show_templates,
            out: HashMap::new(),
            tag_notes: HashMap::new(),
            tags_read: false,
        }
    }

    fn build(&mut self, depth: i32, max_nodes: usize) -> LocalResult {
        let mut r = LocalResult {
            graph: GraphData::default(),
            ids: HashSet::new(),
            inner: HashSet::new(),
            degree: HashMap::new(),
        };
        let mut dist: HashMap<String, i32> = HashMap::from([(self.focus.to_owned(), 0)]);
        let mut queue: Vec<String> = vec![self.focus.to_owned()];
        let mut qi = 0;
        while qi < queue.len() {
            let u = queue[qi].clone();
            qi += 1;
            let d = dist[&u];
            if d >= depth {
                continue;
            }
            r.inner.insert(u.clone());
            for v in self.neighbours(&u) {
                if !dist.contains_key(&v) {
                    dist.insert(v.clone(), d + 1);
                    queue.push(v);
                }
            }
        }
        r.ids = queue.iter().cloned().collect();
        // Nodes in graph()'s order: notes by path, then #tags as first met (the first note by
        // path carrying the tag, the tag's place in it).
        let mut pages: Vec<String> = Vec::new();
        let mut tags: Vec<((String, usize), String)> = Vec::new();
        for id in &queue {
            if self.index.note(id).is_some() {
                pages.push(id.clone());
            } else {
                let tag = id.get(1..).unwrap_or_default().to_owned();
                let carriers = self.tag_notes_of(&tag);
                let first = carriers.first().and_then(|p| self.index.note(p));
                let pos = first
                    .and_then(|n| n.tags.iter().position(|t| *t == tag))
                    .unwrap_or(0);
                tags.push((
                    (carriers.first().cloned().unwrap_or_default(), pos),
                    id.clone(),
                ));
            }
        }
        pages.sort_by(|a, b| utf16_cmp(a, b));
        tags.sort_by(|a, b| {
            utf16_cmp(&a.0.0, &b.0.0)
                .then(a.0.1.cmp(&b.0.1))
                .then_with(|| utf16_cmp(&a.1, &b.1))
        });
        for path in &pages {
            let title = self
                .index
                .note(path)
                .map(|n| n.title.clone())
                .unwrap_or_default();
            r.graph.nodes.push(GraphNode {
                id: path.clone(),
                title,
                degree: 0,
                is_tag: false,
                is_missing: false,
            });
        }
        for tag in &tags {
            r.graph.nodes.push(GraphNode {
                id: tag.1.clone(),
                title: tag.1.clone(),
                degree: 0,
                is_tag: true,
                is_missing: false,
            });
        }
        for path in &pages {
            for target in self.out_of(path) {
                if r.ids.contains(&target) {
                    r.graph.edges.push(GraphEdge {
                        source: path.clone(),
                        target,
                    });
                }
            }
        }
        if queue.len() > max_nodes {
            for id in &queue {
                let n = self.neighbours(id).len();
                r.degree.insert(id.clone(), n);
            }
        }
        r
    }

    /// A node the model keeps before it walks the graph: a note (not a hidden template or daily
    /// note) or a #tag node.
    fn visible(&self, id: &str) -> bool {
        let Some(note) = self.index.note(id) else {
            return self.show_tags && id.starts_with('#');
        };
        if !self.show_templates
            && !self.templates_prefix.is_empty()
            && id != self.focus
            && starts_with_ignoring_case(id, self.templates_prefix)
        {
            return false;
        }
        self.show_journals || note.journal_date.is_none()
    }

    /// `graph()`'s edges from note `path`: the notes its links and block references resolve to,
    /// the notes its tags name, its other tags as #tag nodes (with `show_tags`).
    fn out_of(&mut self, path: &str) -> Vec<String> {
        if let Some(v) = self.out.get(path) {
            return v.clone();
        }
        let mut targets: Vec<String> = Vec::new();
        if let Some(note) = self.index.note(path) {
            for l in self.index.outgoing_links(path) {
                if let Some(target) = &l.target
                    && !target.is_empty()
                    && &**target != path
                    && self.index.note(target).is_some()
                {
                    targets.push(target.to_string());
                }
            }
            for tag in &note.tags {
                if let Some(page) = self.index.resolve_tag(tag) {
                    if &*page != path {
                        targets.push(page.to_string());
                    }
                } else if self.show_tags {
                    targets.push(format!("#{tag}"));
                }
            }
        }
        self.out.insert(path.to_owned(), targets.clone());
        targets
    }

    /// The notes carrying `tag` (`VaultIndex::tags()`), sorted.
    fn tag_notes_of(&mut self, tag: &str) -> Vec<String> {
        if !self.tags_read {
            for t in self.index.tags().iter() {
                self.tag_notes.insert(
                    t.tag.clone(),
                    t.paths.iter().map(|p| p.to_string()).collect(),
                );
            }
            self.tags_read = true;
        }
        self.tag_notes.get(tag).cloned().unwrap_or_default()
    }

    /// The visible nodes sharing an edge with `id` (either way), without `id` itself.
    fn neighbours(&mut self, id: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::from([id.to_owned()]);
        let note = self.index.note(id).is_some();
        if note {
            for v in self.out_of(id) {
                if seen.insert(v.clone()) && self.visible(&v) {
                    out.push(v);
                }
            }
        }
        // Notes with an edge to `id`: candidates from the backlinks and the tags naming it (or,
        // for a #tag node, the notes carrying it), each confirmed by its own edges.
        let mut sources: Vec<String> = Vec::new();
        if note {
            for b in self.index.backlinks(id) {
                sources.push(b.path.to_string());
            }
            sources.extend(self.index.tags_to(id).iter().map(|p| p.to_string()));
        } else if let Some(tag) = id.strip_prefix('#') {
            sources = self.tag_notes_of(tag);
        }
        for v in sources {
            if seen.contains(&v) || !self.visible(&v) {
                continue;
            }
            if self.out_of(&v).iter().any(|t| t == id) {
                seen.insert(v.clone());
                out.push(v);
            }
        }
        out
    }
}

/// Small deterministic offset for a node placed next to a neighbour.
fn offset_for(id: &str, seed: u32) -> (f64, f64) {
    let h = brulion_text::fnv1a64(id.as_bytes())
        ^ (u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let a = (h % 6283) as f64 / 1000.0;
    let r = 18.0 + ((h >> 16) % 14) as f64;
    (a.cos() * r, a.sin() * r)
}

/// A graph's node as the model keeps it (its kind; a daily note — `note` with a day — titled by
/// its date in `locale`'s words and with its day).
fn node_of(gn: &GraphNode, note: Option<&ParsedNote>, locale: UiLocale, this_year: i32) -> Node {
    let mut n = Node {
        id: gn.id.clone(),
        title: gn.title.clone(),
        radius: 4.0,
        ..Node::default()
    };
    if gn.is_tag || gn.is_missing {
        n.kind = if gn.is_tag { Kind::Tag } else { Kind::Missing };
        return n;
    }
    n.path = gn.id.clone();
    n.kind = if note.is_some_and(|n| n.journal_date.is_some()) {
        Kind::Journal
    } else {
        Kind::Page
    };
    if n.kind == Kind::Journal
        && let Some(day) = note.and_then(|n| n.journal_date)
    {
        n.title = brulion_dates::format_date_short(day, locale, Some(this_year));
        n.date = Some(day);
    }
    n
}

/// The model of the graph view.
pub struct GraphModel {
    host: Rc<dyn PlanningHost>,
    show_tags: bool,
    show_missing: bool,
    show_journals: bool,
    show_orphans: bool,
    show_templates: bool,
    focus: String,
    depth: i32,
    seed: u32,
    locale: String,
    max_nodes: usize,
    active: bool,
    shown: bool,
    reduced_motion: bool,
    frame_interval: i32,

    nodes: Vec<Node>,
    index_of: HashMap<String, usize>,
    adjacency: Vec<Vec<usize>>,
    layout: ForceLayout,
    total_nodes: usize,
    truncated: bool,
    focus_missing: bool,
    page_count: usize,
    running: bool,
    /// The node being dragged, -1 none.
    dragging: i32,
    drag_pos: Point,
    /// The positions are start positions that never moved (a fresh build, `relayout()`; kept by a
    /// rebuild that carries them over): `settling` with reduced motion.
    fresh: bool,

    // The run on the simulation.
    sim: GraphSimulation,
    generation: u64,
    sim_owned: bool,
    sim_running: bool,
    /// The mirror: positions of the newest frame.
    x: Vec<f64>,
    y: Vec<f64>,
    alpha: f64,
    fast_cooling: bool,
    settling: bool,
    tick_ms: f64,
    slow_tick_ms: f64,
    min_run_ms: i32,
    run_ticks: i32,
    frames_applied: i32,
    stale_frames: i32,

    refresh_delay: i32,
    refresh_timer_active: bool,
    stale: bool,
    rebuilds: i32,
    /// What the last build read: the index (serial, version), whether it was a neighbourhood, its
    /// notes and #tags, and those a changed note must link to to join it.
    built_serial: u64,
    built_version: i64,
    local_build: bool,
    local_ids: HashSet<String>,
    join_ids: HashSet<String>,
    /// The local graph was cut by the node cap (its nodes depend on whole-graph degrees).
    local_capped: bool,
    events: Vec<GraphEvent>,
}

impl std::fmt::Debug for GraphModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphModel")
            .field("nodes", &self.nodes.len())
            .field("running", &self.running)
            .finish()
    }
}

impl GraphModel {
    /// A model of the host's index; set the properties, then `refresh()` (or any setter) builds
    /// the graph.
    pub fn new(host: Rc<dyn PlanningHost>, threaded: bool) -> Self {
        let clock_host = Rc::clone(&host);
        let sim = GraphSimulation::new(Rc::new(move || clock_host.monotonic_ns()), threaded);
        GraphModel {
            host,
            show_tags: false,
            show_missing: false,
            show_journals: true,
            show_orphans: true,
            show_templates: false,
            focus: String::new(),
            depth: 1,
            seed: 1,
            locale: "pl".to_owned(),
            max_nodes: 4000,
            active: true,
            shown: true,
            reduced_motion: false,
            frame_interval: 16,
            nodes: Vec::new(),
            index_of: HashMap::new(),
            adjacency: Vec::new(),
            layout: ForceLayout::new(),
            total_nodes: 0,
            truncated: false,
            focus_missing: false,
            page_count: 0,
            running: false,
            dragging: -1,
            drag_pos: Point::default(),
            fresh: false,
            sim,
            generation: 0,
            sim_owned: false,
            sim_running: false,
            x: Vec::new(),
            y: Vec::new(),
            alpha: 0.0,
            fast_cooling: false,
            settling: false,
            tick_ms: 0.0,
            slow_tick_ms: 5.0,
            min_run_ms: 1000,
            run_ticks: 0,
            frames_applied: 0,
            stale_frames: 0,
            refresh_delay: 300,
            refresh_timer_active: false,
            stale: false,
            rebuilds: 0,
            built_serial: 0,
            built_version: -1,
            local_build: false,
            local_ids: HashSet::new(),
            join_ids: HashSet::new(),
            local_capped: false,
            events: Vec::new(),
        }
    }

    /// The signals since the last call, in order.
    pub fn take_events(&mut self) -> Vec<GraphEvent> {
        std::mem::take(&mut self.events)
    }

    fn emit(&mut self, e: GraphEvent) {
        self.events.push(e);
    }

    /// The open vault's index changed (a new index per vault, none while closed).
    pub fn vault_index_changed(&mut self) {
        self.emit(GraphEvent::VaultIndexChanged);
        self.rebuild();
    }

    fn settings_edited(&mut self) {
        self.emit(GraphEvent::SettingsChanged);
        self.rebuild();
    }

    pub fn show_tags(&self) -> bool {
        self.show_tags
    }

    pub fn set_show_tags(&mut self, on: bool) {
        if std::mem::replace(&mut self.show_tags, on) != on {
            self.settings_edited();
        }
    }

    pub fn show_missing(&self) -> bool {
        self.show_missing
    }

    pub fn set_show_missing(&mut self, on: bool) {
        if std::mem::replace(&mut self.show_missing, on) != on {
            self.settings_edited();
        }
    }

    pub fn show_journals(&self) -> bool {
        self.show_journals
    }

    pub fn set_show_journals(&mut self, on: bool) {
        if std::mem::replace(&mut self.show_journals, on) != on {
            self.settings_edited();
        }
    }

    pub fn show_orphans(&self) -> bool {
        self.show_orphans
    }

    pub fn set_show_orphans(&mut self, on: bool) {
        if std::mem::replace(&mut self.show_orphans, on) != on {
            self.settings_edited();
        }
    }

    pub fn show_templates(&self) -> bool {
        self.show_templates
    }

    pub fn set_show_templates(&mut self, on: bool) {
        if std::mem::replace(&mut self.show_templates, on) != on {
            self.settings_edited();
        }
    }

    pub fn focus_path(&self) -> &str {
        &self.focus
    }

    /// The local graph's centre (a node id — a page path); "" = the whole graph.
    pub fn set_focus_path(&mut self, path: &str) {
        if self.focus == path {
            return;
        }
        self.focus = path.to_owned();
        self.settings_edited();
    }

    pub fn depth(&self) -> i32 {
        self.depth
    }

    /// The local graph's depth (1–3).
    pub fn set_depth(&mut self, depth: i32) {
        let depth = depth.clamp(1, 3);
        if std::mem::replace(&mut self.depth, depth) == depth {
            return;
        }
        if self.focus.is_empty() {
            self.emit(GraphEvent::SettingsChanged); // the whole graph has no depth: nothing to rebuild
        } else {
            self.settings_edited();
        }
    }

    pub fn seed(&self) -> i32 {
        self.seed as i32
    }

    pub fn set_seed(&mut self, seed: i32) {
        let s = seed as u32;
        if std::mem::replace(&mut self.seed, s) == s {
            return;
        }
        self.emit(GraphEvent::SettingsChanged);
        self.relayout();
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// "pl" (default) | "en" | "de": daily notes are labelled with their date.
    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_owned();
        self.settings_edited();
    }

    pub fn max_nodes(&self) -> usize {
        self.max_nodes
    }

    pub fn set_max_nodes(&mut self, max: usize) {
        let max = max.max(1);
        if std::mem::replace(&mut self.max_nodes, max) != max {
            self.settings_edited();
        }
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// Run the simulation (bind to the view's visibility).
    pub fn set_active(&mut self, active: bool) {
        if std::mem::replace(&mut self.active, active) == active {
            return;
        }
        self.emit(GraphEvent::ActiveChanged);
        if self.sim_owned {
            self.sim.command(SimCommand::of(if active {
                SimCommandKind::Resume
            } else {
                SimCommandKind::Pause
            }));
        } else if active {
            self.ensure_running();
        }
        self.update_running();
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    /// The graph is on screen and follows the index (false: an index change only marks it stale;
    /// it is built again when this is true again). Default true.
    pub fn set_shown(&mut self, shown: bool) {
        if std::mem::replace(&mut self.shown, shown) == shown {
            return;
        }
        self.emit(GraphEvent::ShownChanged);
        if !self.shown {
            // A rebuild on its way waits for the graph to be shown.
            if self.refresh_timer_active {
                self.refresh_timer_active = false;
                self.stale = true;
            }
            return;
        }
        if self.stale {
            self.rebuild_from_index();
        }
    }

    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    pub fn set_reduced_motion(&mut self, on: bool) {
        if std::mem::replace(&mut self.reduced_motion, on) == on {
            return;
        }
        // The run starts over with the other cooling (and the other way of showing it).
        self.take_back();
        self.layout.params_mut().alpha_decay = self.alpha_decay();
        self.emit(GraphEvent::ReducedMotionChanged);
        self.ensure_running();
        self.update_running();
    }

    pub fn frame_interval(&self) -> i32 {
        self.frame_interval
    }

    /// Least milliseconds between two frames of a moving layout (default 16; the browser 33).
    pub fn set_frame_interval(&mut self, msec: i32) {
        let msec = msec.clamp(1, 1000);
        if std::mem::replace(&mut self.frame_interval, msec) == msec {
            return;
        }
        // Also for the run in progress (the view sets it after its first build has started one).
        if self.sim_owned {
            self.sim.command(SimCommand::with_value(
                SimCommandKind::FrameInterval,
                f64::from(msec),
            ));
        }
        self.emit(GraphEvent::FrameIntervalChanged);
    }

    pub fn refresh_delay(&self) -> i32 {
        self.refresh_delay
    }

    /// The debounce of rebuilds after index changes, ms (default 300).
    pub fn set_refresh_delay(&mut self, msec: i32) {
        let msec = msec.max(0);
        if self.refresh_delay == msec {
            return;
        }
        self.refresh_delay = msec;
        self.emit(GraphEvent::RefreshDelayChanged);
    }

    pub fn fast_cooling(&self) -> bool {
        self.fast_cooling
    }

    /// Reduced motion and a layout from fresh positions: nothing to show until it has settled.
    pub fn settling(&self) -> bool {
        self.settling
    }

    pub fn threaded(&self) -> bool {
        self.sim.threaded()
    }

    /// Average step cost (ms) above which a run cools down fast (default 5; tests: 0 = always, a
    /// huge value = never). Applies to runs started afterwards.
    pub fn slow_tick_ms(&self) -> f64 {
        self.slow_tick_ms
    }

    pub fn set_slow_tick_ms(&mut self, ms: f64) {
        self.slow_tick_ms = ms;
    }

    /// A normal run unfolds over at least this long, ms (default 1000; 0 = as fast as it can).
    pub fn min_run_ms(&self) -> i32 {
        self.min_run_ms
    }

    pub fn set_min_run_ms(&mut self, ms: i32) {
        self.min_run_ms = ms.max(0);
    }

    /// Average cost of the current run's first steps, ms.
    pub fn tick_cost_ms(&self) -> f64 {
        self.tick_ms
    }

    /// A run is on the simulation (the mirror holds the positions; `layout()` its start state).
    pub fn run_active(&self) -> bool {
        self.sim_owned
    }

    /// Steps of the current run as of the newest frame (diagnostics, tests).
    pub fn run_ticks(&self) -> i32 {
        self.run_ticks
    }

    /// Frames applied / dropped because they belonged to an older run (tests).
    pub fn frames_applied(&self) -> i32 {
        self.frames_applied
    }

    pub fn stale_frames_dropped(&self) -> i32 {
        self.stale_frames
    }

    /// An index change came while hidden: the graph is built when shown again.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Builds of the graph (tests: a change elsewhere builds nothing).
    pub fn rebuild_count(&self) -> i32 {
        self.rebuilds
    }

    /// The last build read only the focus's neighbourhood (not the whole notebook's `graph()`).
    pub fn local_build(&self) -> bool {
        self.local_build
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn alpha(&self) -> f64 {
        if self.sim_owned {
            self.alpha
        } else {
            self.layout.alpha()
        }
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.layout.edge_count()
    }

    /// Nodes before the cap (and before the local-graph cut).
    pub fn total_node_count(&self) -> usize {
        self.total_nodes
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// `focus_path` is set but not part of the graph (deleted page, filtered out).
    pub fn focus_missing(&self) -> bool {
        self.focus_missing
    }

    /// Notes in the vault (0 = an empty vault: the view shows its empty state).
    pub fn page_count(&self) -> usize {
        self.page_count
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn edges(&self) -> &[(i32, i32)] {
        self.layout.edges()
    }

    pub fn adjacency(&self) -> &[Vec<usize>] {
        &self.adjacency
    }

    /// The authoritative layout while `run_active()` is false (an inactive model, tests stepping
    /// it with `step()`); during a run it holds the run's start state.
    pub fn layout(&self) -> &ForceLayout {
        &self.layout
    }

    pub fn layout_mut(&mut self) -> &mut ForceLayout {
        &mut self.layout
    }

    /// Node index of an id, `None` when not in the graph.
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.index_of.get(id).copied()
    }

    /// Positions as drawn (world units): the newest frame during a run, else `layout()`.
    pub fn xs(&self) -> &[f64] {
        if self.sim_owned {
            &self.x
        } else {
            self.layout.xs()
        }
    }

    pub fn ys(&self) -> &[f64] {
        if self.sim_owned {
            &self.y
        } else {
            self.layout.ys()
        }
    }

    pub fn position(&self, node: usize) -> Point {
        let (x, y) = (self.xs(), self.ys());
        if node >= x.len() || node >= y.len() {
            return Point::default();
        }
        Point::new(x[node], y[node])
    }

    // ---- queries ------------------------------------------------------------------------

    /// Nodes whose title (or path) matches `query` (case- and diacritic-insensitive): exact, then
    /// prefix, then word prefix, then substring; best connected first.
    pub fn find(&self, query: &str, limit: usize) -> Vec<FoundNode> {
        let q = brulion_text::fold_key(query.trim());
        if q.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut hits: Vec<(usize, u8)> = Vec::new();
        for (i, n) in self.nodes.iter().enumerate() {
            let mut title = brulion_text::fold_key(&n.title);
            if n.kind == Kind::Tag && title.starts_with('#') && !q.starts_with('#') {
                title.remove(0);
            }
            let rank = if title == q {
                Some(0)
            } else if title.starts_with(&q) {
                Some(1)
            } else {
                match title.find(&q) {
                    Some(at) if at > 0 => {
                        let prev = title[..at].chars().next_back().unwrap_or(' ');
                        Some(if brulion_text::is_word_char(prev) {
                            3
                        } else {
                            2
                        })
                    }
                    _ => {
                        if !n.path.is_empty() && brulion_text::fold_key(&n.path).contains(&q) {
                            Some(4)
                        } else {
                            None
                        }
                    }
                }
            };
            if let Some(rank) = rank {
                hits.push((i, rank));
            }
        }
        hits.sort_by(|a, b| {
            a.1.cmp(&b.1)
                .then(self.nodes[b.0].degree.cmp(&self.nodes[a.0].degree))
        });
        hits.into_iter()
            .take(limit)
            .map(|(i, _)| {
                let n = &self.nodes[i];
                FoundNode {
                    id: n.id.clone(),
                    title: n.title.clone(),
                    path: n.path.clone(),
                    kind: n.kind,
                    degree: n.degree,
                }
            })
            .collect()
    }

    pub fn node_info(&self, id: &str) -> Option<NodeInfo> {
        let n = &self.nodes[self.index_of(id)?];
        Some(NodeInfo {
            id: n.id.clone(),
            title: n.title.clone(),
            path: n.path.clone(),
            kind: n.kind,
            degree: n.degree,
            exists: matches!(n.kind, Kind::Page | Kind::Journal),
        })
    }

    /// Ids of the neighbours of a node.
    pub fn neighbors(&self, id: &str) -> Vec<String> {
        self.index_of(id).map_or_else(Vec::new, |i| {
            self.adjacency[i]
                .iter()
                .map(|&j| self.nodes[j].id.clone())
                .collect()
        })
    }

    /// World bounds of the nodes (radii included); the empty rect without a placed node.
    pub fn bounds(&self) -> Rect {
        let (xv, yv) = (self.xs(), self.ys());
        let n = self.nodes.len().min(xv.len()).min(yv.len());
        let mut any = false;
        let (mut x0, mut y0, mut x1, mut y1) = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        for i in 0..n {
            let (x, y) = (xv[i], yv[i]);
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            let r = self.nodes[i].radius;
            x0 = x0.min(x - r);
            y0 = y0.min(y - r);
            x1 = x1.max(x + r);
            y1 = y1.max(y + r);
            any = true;
        }
        if !any {
            return Rect::default();
        }
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    // ---- simulation ---------------------------------------------------------------------

    fn alpha_decay(&self) -> f64 {
        if self.reduced_motion {
            REDUCED_ALPHA_DECAY
        } else {
            NORMAL_ALPHA_DECAY
        }
    }

    /// Hands the layout to the simulation when active, not empty and not cooled down yet.
    fn ensure_running(&mut self) {
        if self.active && !self.sim_owned && !self.nodes.is_empty() && self.layout.running() {
            self.start_run();
        }
    }

    fn start_run(&mut self) {
        self.generation += 1;
        self.layout.params_mut().alpha_decay = self.alpha_decay();
        self.x = self.layout.xs().to_vec();
        self.y = self.layout.ys().to_vec();
        self.alpha = self.layout.alpha();
        self.sim_owned = true;
        self.sim_running = true;
        self.tick_ms = 0.0;
        self.run_ticks = 0;
        self.set_fast_cooling(false);
        self.set_settling(self.reduced_motion && self.fresh);
        let run = SimRun {
            generation: self.generation,
            layout: self.layout.clone(),
            reduced_motion: self.reduced_motion,
            alpha_decay: self.alpha_decay(),
            slow_tick_ms: self.slow_tick_ms,
            frame_interval_ms: self.frame_interval,
            min_run_ms: self.min_run_ms,
        };
        self.sim.start(run);
    }

    /// Ends the simulation's run; `layout()` continues from the newest frame (velocities 0).
    fn take_back(&mut self) {
        if !self.sim_owned {
            return;
        }
        self.sim.command(SimCommand::of(SimCommandKind::Cancel));
        self.generation += 1; // frames still on their way belong to no run
        self.sim_owned = false;
        if self.sim_running {
            // Mid-run: continue from the newest frame (a final frame already handed the full state).
            self.layout.set_positions(&self.x, &self.y);
            self.layout.set_alpha(self.alpha);
        }
        self.sim_running = false;
        self.set_settling(false);
    }

    /// The pacing timer's interval while the host should call `fire_run_timer()`.
    pub fn run_timer_interval_ms(&self) -> Option<i32> {
        self.sim.timer_interval_ms()
    }

    /// One tick of the simulation's pacing timer, then its frame (if any) applied.
    pub fn fire_run_timer(&mut self) {
        self.sim.step();
        self.pump();
    }

    /// Takes what the simulation published and applies it (`frameReady`).
    pub fn pump(&mut self) {
        let ready = self.sim.take_events().contains(&SimEvent::FrameReady);
        if ready {
            self.on_frame_ready();
        }
    }

    fn on_frame_ready(&mut self) {
        let Some(frame) = self.sim.take_frame() else {
            return;
        };
        self.apply_frame(frame);
    }

    fn apply_frame(&mut self, frame: SimFrame) {
        if !self.sim_owned
            || frame.generation != self.generation
            || frame.x.len() != self.nodes.len()
            || frame.y.len() != frame.x.len()
        {
            self.stale_frames += 1;
            return;
        }
        self.frames_applied += 1;
        self.fresh = false; // these positions have moved (and are shown)
        self.x = frame.x;
        self.y = frame.y;
        self.alpha = frame.alpha;
        self.tick_ms = frame.tick_ms;
        self.run_ticks = frame.ticks;
        if self.dragging >= 0 && (self.dragging as usize) < self.x.len() {
            // The dragged node is where the pointer is, also in frames computed before its last
            // move.
            self.x[self.dragging as usize] = self.drag_pos.x;
            self.y[self.dragging as usize] = self.drag_pos.y;
        }
        self.sim_running = frame.running;
        if let Some(state) = frame.state {
            self.layout = state;
            if self.dragging >= 0 {
                self.layout
                    .fix(self.dragging, self.drag_pos.x, self.drag_pos.y);
                self.layout
                    .set_alpha_target(if self.reduced_motion { 0.0 } else { 0.3 });
            }
        }
        if !frame.running {
            self.set_settling(false);
        }
        self.set_fast_cooling(frame.fast_cooling);
        self.emit(GraphEvent::PositionsChanged);
        self.update_running();
    }

    fn set_fast_cooling(&mut self, on: bool) {
        if std::mem::replace(&mut self.fast_cooling, on) != on {
            self.emit(GraphEvent::FastCoolingChanged);
        }
    }

    fn set_settling(&mut self, on: bool) {
        if std::mem::replace(&mut self.settling, on) != on {
            self.emit(GraphEvent::SettlingChanged);
        }
    }

    /// Warms the simulation up again (alpha at least `alpha`; the C++'s default 0.3).
    pub fn reheat(&mut self, alpha: f64) {
        if self.sim_owned {
            self.sim
                .command(SimCommand::with_value(SimCommandKind::ReheatTo, alpha));
            let a = self.layout.alpha().max(alpha);
            self.layout.set_alpha(a);
            self.alpha = self.alpha.max(alpha); // what the simulation makes of it
            if self.alpha >= self.layout.params().alpha_min {
                self.sim_running = true;
            }
            self.set_fast_cooling(false); // a new run decides again
        } else {
            let a = self.layout.alpha().max(alpha);
            self.layout.set_alpha(a);
            self.layout.params_mut().alpha_decay = self.alpha_decay();
            self.ensure_running();
        }
        self.update_running();
    }

    /// Starts over from fresh positions.
    pub fn relayout(&mut self) {
        self.take_back();
        let edges: Vec<(i32, i32)> = self.layout.edges().to_vec();
        self.layout.reset(self.nodes.len(), &edges, self.seed);
        self.layout.params_mut().alpha_decay = self.alpha_decay();
        self.dragging = -1;
        self.fresh = !self.nodes.is_empty();
        self.ensure_running();
        self.emit(GraphEvent::PositionsChanged);
        self.update_running();
    }

    /// Runs `ticks` simulation steps now, on this thread (tests, warm-up): a run on the
    /// simulation is cancelled and the steps continue from its newest positions (velocities 0).
    pub fn step(&mut self, ticks: usize) {
        self.take_back();
        self.fresh = false;
        for _ in 0..ticks {
            self.layout.tick();
        }
        self.ensure_running();
        self.emit(GraphEvent::PositionsChanged);
        self.update_running();
    }

    /// Dragging a node: pin it.
    pub fn begin_drag(&mut self, node: i32) {
        if node < 0 || node as usize >= self.nodes.len() {
            return;
        }
        self.dragging = node;
        self.drag_pos = self.position(node as usize);
        let target = if self.reduced_motion { 0.0 } else { 0.3 };
        self.layout.fix(node, self.drag_pos.x, self.drag_pos.y);
        self.layout.set_alpha_target(target);
        if self.sim_owned {
            self.sim.command(SimCommand::at_node(
                SimCommandKind::Fix,
                node,
                self.drag_pos.x,
                self.drag_pos.y,
            ));
            self.sim
                .command(SimCommand::with_value(SimCommandKind::AlphaTarget, target));
            if target > 0.0 {
                self.sim_running = true;
            }
        } else {
            self.ensure_running();
        }
        self.update_running();
    }

    /// Moves the dragged node.
    pub fn drag_to(&mut self, node: i32, world: Point) {
        if node < 0 || node as usize >= self.nodes.len() {
            return;
        }
        if node == self.dragging {
            self.drag_pos = world;
        }
        self.layout.fix(node, world.x, world.y);
        if self.sim_owned {
            // The node follows the pointer now, not when the simulation's next frame comes.
            let n = node as usize;
            if n < self.x.len() {
                self.x[n] = world.x;
                self.y[n] = world.y;
            }
            self.sim.command(SimCommand::at_node(
                SimCommandKind::Fix,
                node,
                world.x,
                world.y,
            ));
        }
        self.emit(GraphEvent::PositionsChanged);
    }

    /// Releases the dragged node.
    pub fn end_drag(&mut self, node: i32) {
        let valid = node >= 0 && (node as usize) < self.nodes.len();
        if valid {
            self.layout.unfix(node);
        }
        self.dragging = -1;
        self.layout.set_alpha_target(0.0);
        if self.sim_owned {
            if valid {
                self.sim
                    .command(SimCommand::at_node(SimCommandKind::Unfix, node, 0.0, 0.0));
            }
            self.sim
                .command(SimCommand::with_value(SimCommandKind::AlphaTarget, 0.0));
            if self.reduced_motion {
                // Settle the neighbours without animating them: one final frame.
                self.sim
                    .command(SimCommand::with_value(SimCommandKind::ReheatTo, 0.1));
                self.alpha = self.alpha.max(0.1);
                self.sim_running = true;
            } else {
                self.sim_running = self.alpha >= self.layout.params().alpha_min;
            }
        } else {
            if self.reduced_motion {
                let a = self.layout.alpha().max(0.1);
                self.layout.set_alpha(a);
            }
            self.layout.params_mut().alpha_decay = self.alpha_decay();
            self.ensure_running();
        }
        self.update_running();
    }

    fn update_running(&mut self) {
        let run = self.active && self.sim_owned && self.sim_running;
        if self.running != run {
            self.running = run;
            self.emit(GraphEvent::RunningChanged);
        }
    }

    // ---- building -----------------------------------------------------------------------

    /// Rebuilds the graph from the index now.
    pub fn refresh(&mut self) {
        self.refresh_timer_active = false;
        self.rebuild();
    }

    /// The index changed (`VaultIndex::changed`): rebuild after the debounce.
    pub fn index_changed(&mut self) {
        if !self.shown {
            self.stale = true;
            return;
        }
        if self.refresh_delay == 0 {
            self.rebuild_from_index();
        } else {
            self.refresh_timer_active = true;
        }
    }

    pub fn refresh_timer_active(&self) -> bool {
        self.refresh_timer_active
    }

    /// The debounce timer fired.
    pub fn fire_refresh_timer(&mut self) {
        if self.refresh_timer_active {
            self.rebuild_from_index();
        }
    }

    fn rebuild_from_index(&mut self) {
        self.refresh_timer_active = false;
        self.stale = false;
        if !self.unaffected_by_index_changes() {
            self.rebuild();
        }
    }

    /// The local graph cannot differ after the index's changes since it was built (see the
    /// module docs); then it counts as built at the index's current version.
    fn unaffected_by_index_changes(&mut self) -> bool {
        let host = Rc::clone(&self.host);
        let (local, capped, serial, version) = (
            self.local_build,
            self.local_capped,
            self.built_serial,
            self.built_version,
        );
        let local_ids = &self.local_ids;
        let join_ids = &self.join_ids;
        let now_version = read_index(&*host, |index| {
            let index = index?;
            if !local || serial != index.serial() || version < 0 {
                return None;
            }
            if version == index.version() {
                return Some(version);
            }
            // Cut by the node cap: which nodes stay depends on their degrees in the whole graph,
            // which a note outside the neighbourhood changes too (a link to a leaf taken out) —
            // built again.
            if capped {
                return None;
            }
            let changes = index.changes_since(version);
            if !changes.complete || changes.names {
                return None;
            }
            for path in &changes.notes {
                if local_ids.contains(&**path) {
                    return None; // one of its notes: its links or title may differ
                }
                let Some(note) = index.note(path) else {
                    continue;
                };
                // A note outside it joins it with an edge to one of its inner nodes.
                for l in index.outgoing_links(path) {
                    if l.target.as_ref().is_some_and(|t| join_ids.contains(&**t)) {
                        return None;
                    }
                }
                for tag in &note.tags {
                    let key = match index.resolve_tag(tag) {
                        Some(page) => page.to_string(),
                        None => format!("#{tag}"),
                    };
                    if join_ids.contains(&key) {
                        return None;
                    }
                }
            }
            Some(index.version())
        });
        match now_version {
            Some(v) => {
                self.built_version = v;
                true
            }
            None => false,
        }
    }

    fn rebuild(&mut self) {
        self.refresh_timer_active = false;
        self.stale = false;
        self.rebuilds += 1;
        // Positions to carry over (the newest ones: the simulation's frame during a run).
        let mut old_pos: HashMap<String, (f64, f64)> = HashMap::with_capacity(self.nodes.len());
        {
            let (x, y) = (self.xs(), self.ys());
            for (i, n) in self.nodes.iter().enumerate() {
                if i < x.len() && i < y.len() {
                    old_pos.insert(n.id.clone(), (x[i], y[i]));
                }
            }
        }
        let old_edges: Vec<(i32, i32)> = self.layout.edges().to_vec();
        let old_alpha = self.alpha();
        // The run on the simulation belongs to the old graph.
        if self.sim_owned {
            self.sim.command(SimCommand::of(SimCommandKind::Cancel));
            self.generation += 1;
            self.sim_owned = false;
            self.sim_running = false;
        }

        // The templates folder ("templates/…", case-insensitive like the journals folder).
        let host = Rc::clone(&self.host);
        let templates_prefix = {
            let folder = brulion_util::paths::normalize(&host.templates_folder());
            if folder.is_empty() {
                String::new()
            } else {
                format!("{folder}/")
            }
        };
        let this_year = i32::from(host.today().year());
        let built = read_index(&*host, |index| {
            self.collect(index, &templates_prefix, this_year)
        });
        let Built {
            nodes,
            index_of,
            adjacency,
            edges,
        } = built;

        // 7. Positions: carried over, next to a known neighbour, or fresh.
        let n = nodes.len();
        let mut start_x = vec![0.0; n];
        let mut start_y = vec![0.0; n];
        let mut known = vec![false; n];
        let mut carried = 0;
        for (i, node) in nodes.iter().enumerate() {
            if let Some(&(x, y)) = old_pos.get(&node.id) {
                start_x[i] = x;
                start_y[i] = y;
                known[i] = true;
                carried += 1;
            }
        }
        if carried > 0 {
            for i in 0..n {
                if known[i] {
                    continue;
                }
                for &j in &adjacency[i] {
                    if known[j] {
                        let (dx, dy) = offset_for(&nodes[i].id, self.seed);
                        start_x[i] = start_x[j] + dx;
                        start_y[i] = start_y[j] + dy;
                        known[i] = true;
                        break;
                    }
                }
            }
        }

        let same_ids = nodes.len() == self.nodes.len()
            && nodes.iter().zip(&self.nodes).all(|(a, b)| a.id == b.id);
        self.nodes = nodes;
        self.index_of = index_of;
        self.adjacency = adjacency;
        self.dragging = -1;
        self.layout
            .reset_from(n, &edges, self.seed, &start_x, &start_y, &known);
        self.layout.params_mut().alpha_decay = self.alpha_decay();
        let changed = !same_ids || self.layout.edges() != old_edges.as_slice();
        if carried > 0 {
            let a = if changed {
                old_alpha.max(if carried == n { 0.15 } else { 0.35 })
            } else {
                old_alpha
            };
            self.layout.set_alpha(a);
        }
        // Fresh start positions, or carried ones that never moved yet (the spiral of a build
        // whose run has not published a frame: the bindings of a view that opens set several
        // settings one by one, an index change or a filter while a reduced-motion layout
        // settles).
        self.fresh = n > 0 && (carried == 0 || self.fresh);
        self.set_settling(false);
        self.ensure_running();
        self.emit(GraphEvent::StructureChanged);
        self.emit(GraphEvent::PositionsChanged);
        self.update_running();
    }

    /// Steps 1–6 of a build: the nodes and edges the settings leave of the index's graph.
    fn collect(
        &mut self,
        index: Option<&VaultIndex>,
        templates_prefix: &str,
        this_year: i32,
    ) -> Built {
        let mut g = GraphData::default();
        let mut whole_degree: HashMap<String, usize> = HashMap::new(); // a local build's degrees (only when capped)
        self.page_count = 0;
        self.local_build = false;
        self.local_capped = false;
        self.local_ids.clear();
        self.join_ids.clear();
        self.built_serial = index.map_or(0, |i| i.serial());
        self.built_version = index.map_or(-1, |i| i.version());
        if let Some(index) = index {
            // A note's local graph without missing pages: only its neighbourhood (a daily note
            // hidden with the journals shows the whole graph, as graph() cut by step 1 would).
            let focus_note = if self.focus.is_empty() {
                None
            } else {
                index.note(&self.focus)
            };
            if let Some(fnote) = focus_note
                && !self.show_missing
                && (self.show_journals || fnote.journal_date.is_none())
            {
                let focus = self.focus.clone();
                let mut around = Neighbourhood::new(
                    index,
                    &focus,
                    templates_prefix,
                    self.show_tags,
                    self.show_journals,
                    self.show_templates,
                );
                let local = around.build(self.depth, self.max_nodes);
                g = local.graph;
                whole_degree = local.degree;
                self.local_capped = !whole_degree.is_empty();
                self.join_ids = if whole_degree.is_empty() {
                    local.inner
                } else {
                    local.ids.clone()
                };
                self.local_ids = local.ids;
                self.local_build = true;
            } else {
                g = index.graph(self.show_tags, self.show_missing);
            }
            self.page_count = index.paths().len();
        }

        // 1. Candidate nodes (kind, journals and templates filtered).
        let mut all: Vec<Node> = Vec::with_capacity(g.nodes.len());
        let mut all_index: HashMap<String, usize> = HashMap::new();
        let locale = brulion_dates::ui_locale_or(&self.locale);
        let mut template_ids: HashSet<String> = HashSet::new(); // template pages left out
        for gn in &g.nodes {
            if !self.show_templates
                && !templates_prefix.is_empty()
                && !gn.is_tag
                && !gn.is_missing
                && gn.id != self.focus
                && starts_with_ignoring_case(&gn.id, templates_prefix)
            {
                template_ids.insert(gn.id.clone());
                continue;
            }
            let note = if gn.is_tag || gn.is_missing {
                None
            } else {
                index.and_then(|i| i.note(&gn.id))
            };
            let n = node_of(gn, note, locale, this_year);
            if n.kind == Kind::Journal && !self.show_journals {
                continue;
            }
            all_index.insert(n.id.clone(), all.len());
            all.push(n);
        }
        // 2. Undirected edges among them.
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); all.len()];
        let mut linked_from_template = vec![false; all.len()];
        {
            let mut seen: HashSet<u64> = HashSet::new();
            for e in &g.edges {
                let a = all_index.get(&e.source).copied();
                let b = all_index.get(&e.target).copied();
                if let (Some(a), None) = (a, b)
                    && template_ids.contains(&e.target)
                {
                    linked_from_template[a] = true;
                }
                if let (Some(b), None) = (b, a)
                    && template_ids.contains(&e.source)
                {
                    linked_from_template[b] = true;
                }
                let (Some(a), Some(b)) = (a, b) else { continue };
                if a == b {
                    continue;
                }
                let key = ((a.min(b) as u64) << 32) | a.max(b) as u64;
                if !seen.insert(key) {
                    continue;
                }
                adj[a].push(b);
                adj[b].push(a);
            }
        }
        let mut keep = vec![true; all.len()];
        // Tags and missing pages that only hidden templates link to ("{{title}}", the template's
        // #tags) go with them.
        for i in 0..all.len() {
            let tag_or_missing = matches!(all[i].kind, Kind::Tag | Kind::Missing);
            if linked_from_template[i] && adj[i].is_empty() && tag_or_missing {
                keep[i] = false;
            }
        }
        // 3. Local graph.
        let focus = if self.focus.is_empty() {
            None
        } else {
            all_index.get(&self.focus).copied()
        };
        self.focus_missing = !self.focus.is_empty() && focus.is_none();
        if let Some(focus) = focus {
            let mut dist: Vec<i32> = vec![-1; all.len()];
            let mut queue: Vec<usize> = vec![focus];
            dist[focus] = 0;
            let mut qi = 0;
            while qi < queue.len() {
                let u = queue[qi];
                qi += 1;
                if dist[u] >= self.depth {
                    continue;
                }
                for &v in &adj[u] {
                    if dist[v] < 0 {
                        dist[v] = dist[u] + 1;
                        queue.push(v);
                    }
                }
            }
            for (k, d) in keep.iter_mut().zip(&dist) {
                *k = *d >= 0;
            }
        }
        // 4. Orphans.
        if !self.show_orphans {
            for i in 0..all.len() {
                if keep[i] && Some(i) != focus && adj[i].is_empty() {
                    keep[i] = false;
                }
            }
        }
        self.total_nodes = keep.iter().filter(|k| **k).count();
        // 5. Cap: the best connected nodes stay (and the focus).
        self.truncated = self.total_nodes > self.max_nodes;
        if self.truncated {
            let mut order: Vec<usize> = (0..all.len()).filter(|&i| keep[i]).collect();
            let degree = |i: usize| {
                if whole_degree.is_empty() {
                    adj[i].len()
                } else {
                    whole_degree
                        .get(&all[i].id)
                        .copied()
                        .unwrap_or(adj[i].len())
                }
            };
            order.sort_by(|&a, &b| {
                let (fa, fb) = (Some(a) == focus, Some(b) == focus);
                if fa != fb {
                    return if fa {
                        std::cmp::Ordering::Less
                    } else {
                        std::cmp::Ordering::Greater
                    };
                }
                degree(b).cmp(&degree(a))
            });
            for &i in order.iter().skip(self.max_nodes) {
                keep[i] = false;
            }
        }

        // 6. Final nodes in index order, edges among them.
        let mut nodes: Vec<Node> = Vec::new();
        let mut index_of: HashMap<String, usize> = HashMap::new();
        let mut new_index: Vec<Option<usize>> = vec![None; all.len()];
        for (i, n) in all.iter().enumerate() {
            if !keep[i] {
                continue;
            }
            new_index[i] = Some(nodes.len());
            index_of.insert(n.id.clone(), nodes.len());
            nodes.push(n.clone());
        }
        let mut edges: Vec<(i32, i32)> = Vec::new();
        let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        for i in 0..all.len() {
            let Some(ni) = new_index[i] else { continue };
            for &j in &adj[i] {
                if j <= i {
                    continue;
                }
                let Some(nj) = new_index[j] else { continue };
                edges.push((ni as i32, nj as i32));
                adjacency[ni].push(nj);
                adjacency[nj].push(ni);
            }
        }
        for (i, n) in nodes.iter_mut().enumerate() {
            n.degree = adjacency[i].len();
            n.radius = node_radius(n.kind, n.degree);
        }
        Built {
            nodes,
            index_of,
            adjacency,
            edges,
        }
    }
}

/// What a build makes of the index (before the positions are decided).
struct Built {
    nodes: Vec<Node>,
    index_of: HashMap<String, usize>,
    adjacency: Vec<Vec<usize>>,
    edges: Vec<(i32, i32)>,
}
