//! `tst_planning_graph` (without `GraphItem`): ForceLayout (seeded determinism, convergence,
//! Barnes–Hut close to the exact forces, pinned nodes, tick estimates, pinned numbers), GraphModel
//! (kinds, toggles for tags / missing pages / journals / orphans, local graph depth 1 and 2 — read
//! from the focus's neighbourhood, equal to the whole graph cut, skipping changes elsewhere, stale
//! while hidden —, the node cap, positions kept across index changes, search with Polish letters),
//! the simulation (runs equal to manual steps, fast cooling, pause / resume, dragging during a
//! run, rebuilds mid-run, reduced motion), the scene-graph geometry (discs, rings, segments,
//! chunks of 16-bit indices, label placement) and the frame (camera maths, hit-testing, labels).
//! Property tests: no NaN, bounded, deterministic for a seed.

mod common;

use std::collections::HashSet;
use std::rc::Rc;

use brulion_app_planning::fake_host::FakePlanningHost;
use brulion_app_planning::graph::forcelayout::ForceLayout;
use brulion_app_planning::graph::frame::{
    Camera, Fit, Tap, fit_camera, frame_of, labels_of, node_at, tap_of, wheel_factor, zoomed_at,
};
use brulion_app_planning::graph::geometry::{
    LabelCandidate, MeshChunks, append_disc, append_line, append_ring, append_rounded_rect,
    append_segment, disc_segments, place_labels, rgba,
};
use brulion_app_planning::graph::model::{GraphEvent, GraphModel, Kind};
use brulion_app_planning::graph::simulation::{
    GraphSimulation, SimCommand, SimCommandKind, SimRun,
};
use brulion_index::VaultIndex;
use brulion_qt::geom::{Point, Rect, Size};
use common::{Rng, host};
use proptest::prelude::*;

type Host = Rc<FakePlanningHost>;

fn small_vault() -> Vec<(String, String)> {
    [
        ("A.md", "Link do [[B]] i [[C]] #projekt\n"),
        ("B.md", "Wraca do [[A]], dalej [[D]]\n"),
        ("C.md", "Tylko [[A]] i [[Nieistniejąca strona]] #projekt\n"),
        ("D.md", "Na końcu łańcucha, [[E]]\n"),
        ("E.md", "Ostatnia\n"),
        ("Samotna.md", "Bez linków\n"),
        ("journals/2026-10-15.md", "- Dziś o [[A]]\n"),
        ("Żółw.md", "Strona o żółwiu, link do [[A]]\n"),
    ]
    .iter()
    .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
    .collect()
}

/// A random-ish vault of `pages` pages with about `links_per_page` links each (deterministic).
fn big_vault(pages: usize, links_per_page: usize) -> Vec<(String, String)> {
    let mut s: u32 = 12345;
    let mut next = move || {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        s
    };
    let mut files = Vec::new();
    for p in 0..pages {
        let mut content = format!("Strona {p}\n");
        for _ in 0..links_per_page {
            // Mostly local links (clusters), some long ones.
            let target = if next().is_multiple_of(4) {
                (next() as usize) % pages
            } else {
                (p + 1 + (next() % 12) as usize) % pages
            };
            content.push_str(&format!("- [[Strona {target}]]\n"));
        }
        files.push((format!("Strona {p}.md"), content));
    }
    files
}

/// A vault for local graphs: links, block references, tags naming pages or not, aliases,
/// templates, daily notes, attachments and missing pages (deterministic for `seed`).
fn local_vault(seed: u32) -> Vec<(String, String)> {
    let mut rng = Rng::new(seed);
    let pages = 40_usize;
    let mut files = Vec::new();
    for p in 0..pages {
        let mut content = if p.is_multiple_of(7) {
            format!("---\naliases: [Alias {p}]\ntags: projekt\n---\n")
        } else {
            String::new()
        };
        content.push_str(&format!("- blok strony {p} ^b{p}\n"));
        for _ in 0..rng.bounded(5) {
            let target = if rng.bounded(3) == 0 {
                rng.bounded(pages)
            } else {
                (p + 1 + rng.bounded(4)) % pages
            };
            match rng.bounded(9) {
                0 => content.push_str(&format!("- odsyłacz ((b{target}))\n")),
                1 => content.push_str("- #projekt i #żółw\n"),
                2 => content.push_str(&format!("- tag strony #[[Strona {target}]]\n")),
                3 => content.push_str(&format!(
                    "- przez alias [[Alias {}]]\n",
                    target - target % 7
                )),
                4 => content.push_str(&format!(
                    "- [[Nieistniejąca {}]] i ![[obraz.png]]\n",
                    target % 3
                )),
                5 => content.push_str(&format!("- [markdown](Strona%20{target}.md)\n")),
                _ => content.push_str(&format!("- [[Strona {target}]]\n")),
            }
        }
        files.push((format!("Strona {p}.md"), content));
    }
    files.push((
        "journals/2026-10-15.md".into(),
        "- dziś o [[Strona 1]] #dziennik\n".into(),
    ));
    files.push((
        "journals/2026-10-16.md".into(),
        "- jutro o [[Strona 2]] i [[Strona 1]]\n".into(),
    ));
    files.push((
        "templates/journal.md".into(),
        "- [[Strona 1]] #dziennik\n- [[Strona 3]]\n".into(),
    ));
    files.push((
        "Żółw.md".into(),
        "- strona, którą nazywa #żółw, o [[Strona 5]]\n".into(),
    ));
    files.push(("Samotna.md".into(), "Bez linków\n".into()));
    files
}

fn host_of(files: &[(String, String)]) -> Host {
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    host(&refs)
}

fn inactive(h: &Host) -> GraphModel {
    let mut m = GraphModel::new(h.clone(), false);
    m.set_active(false);
    m.vault_index_changed();
    m
}

fn edit(h: &FakePlanningHost, m: &mut GraphModel, f: impl FnOnce(&mut VaultIndex)) {
    if h.edit(f) {
        m.index_changed();
    }
}

fn ring(n: i32) -> Vec<(i32, i32)> {
    (0..n).map(|i| (i, (i + 1) % n)).collect()
}

fn ids(m: &GraphModel) -> Vec<String> {
    m.nodes().iter().map(|n| n.id.clone()).collect()
}

fn strs(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// The model's nodes (in order) and undirected edges ("a|b", a < b).
fn graph_of(m: &GraphModel) -> (Vec<String>, HashSet<String>) {
    let nodes = ids(m);
    let mut edges = HashSet::new();
    for &(a, b) in m.edges() {
        let (x, y) = (&nodes[a as usize], &nodes[b as usize]);
        edges.insert(format!("{}|{}", x.min(y), x.max(y)));
    }
    (nodes, edges)
}

/// Fires the run's timer until the model stops running (a cap keeps a bug from hanging).
fn run_to_end(m: &mut GraphModel) {
    for _ in 0..100_000 {
        if !m.running() {
            return;
        }
        m.fire_run_timer();
    }
    panic!("the run never ended");
}

// ---- ForceLayout ---------------------------------------------------------------------------

#[test]
fn layout_is_deterministic() {
    let (mut a, mut b, mut c) = (ForceLayout::new(), ForceLayout::new(), ForceLayout::new());
    a.reset(60, &ring(60), 7);
    b.reset(60, &ring(60), 7);
    c.reset(60, &ring(60), 8);
    a.tick_n(120);
    b.tick_n(120);
    c.tick_n(120);
    let mut different = false;
    for i in 0..60 {
        assert_eq!(a.x(i), b.x(i));
        assert_eq!(a.y(i), b.y(i));
        different |= a.x(i) != c.x(i);
    }
    assert!(different);
    // The edge order of the input does not matter.
    let mut reversed = ring(60);
    reversed.reverse();
    for e in &mut reversed {
        *e = (e.1, e.0);
    }
    let mut d = ForceLayout::new();
    d.reset(60, &reversed, 7);
    d.tick_n(120);
    for i in 0..60 {
        assert_eq!(d.x(i), a.x(i));
    }
}

#[test]
fn layout_converges() {
    let mut l = ForceLayout::new();
    // Two triangles joined by one edge, plus an isolated node.
    l.reset(
        7,
        &[
            (0, 1),
            (1, 2),
            (2, 0),
            (3, 4),
            (4, 5),
            (5, 3),
            (2, 3),
            (1, 1),
            (0, 99),
        ],
        3,
    );
    assert_eq!(l.edge_count(), 7); // self-loop and out-of-range edge dropped
    let mut ticks = 0;
    while l.running() && ticks < 1000 {
        l.tick();
        ticks += 1;
    }
    assert!(ticks > 250 && ticks < 350, "{ticks}");
    assert!(!l.running());
    let dist = |i: usize, j: usize| (l.x(i) - l.x(j)).hypot(l.y(i) - l.y(j));
    // Linked nodes sit near the spring length; the isolated node stays in reach.
    assert!(dist(0, 1) > 15.0 && dist(0, 1) < 90.0);
    assert!(dist(0, 5) > dist(0, 1));
    assert!(l.x(6).hypot(l.y(6)) < 400.0);
    for i in 0..7 {
        assert!(l.x(i).is_finite() && l.y(i).is_finite());
    }
}

#[test]
fn barnes_hut_approximates_exact_forces() {
    let (mut bh, mut exact) = (ForceLayout::new(), ForceLayout::new());
    bh.reset(300, &ring(300), 5);
    exact.reset(300, &ring(300), 5);
    exact.set_exact_repulsion(true);
    bh.tick_n(1);
    exact.tick_n(1);
    let (mut max_error, mut max_speed) = (0.0f64, 0.0f64);
    for i in 0..300 {
        max_error = max_error.max((bh.vx(i) - exact.vx(i)).hypot(bh.vy(i) - exact.vy(i)));
        max_speed = max_speed.max(exact.vx(i).hypot(exact.vy(i)));
    }
    assert!(max_error < 0.1 * max_speed, "{max_error} vs {max_speed}");
}

#[test]
fn coincident_nodes_separate() {
    let mut l = ForceLayout::new();
    l.reset(5, &[], 1);
    for i in 0..5 {
        l.set_position(i, 10.0, 10.0);
    }
    l.tick_n(30);
    assert!((l.x(0) - l.x(1)).hypot(l.y(0) - l.y(1)) > 0.5);
    for i in 0..5 {
        assert!(l.x(i).is_finite());
    }
}

#[test]
fn pinned_nodes_stay() {
    let mut l = ForceLayout::new();
    l.reset(10, &ring(10), 2);
    l.fix(3, 500.0, -200.0);
    l.tick_n(50);
    assert_eq!(l.x(3), 500.0);
    assert_eq!(l.y(3), -200.0);
    l.unfix(3);
    l.set_alpha(0.5);
    l.tick_n(20);
    assert!(l.x(3) < 500.0);
}

#[test]
fn tick_estimates() {
    let mut l = ForceLayout::new();
    l.reset(40, &ring(40), 9);
    let expected = l.expected_ticks();
    assert_eq!(expected, ForceLayout::ticks_to_cool(1.0, 0.001, 0.0228));
    let mut ticks = 0;
    while l.running() {
        l.tick();
        ticks += 1;
    }
    assert_eq!(ticks, expected);
    assert_eq!(l.expected_ticks(), 0);
    l.set_alpha_target(0.3);
    assert_eq!(l.expected_ticks(), -1); // warm until the target is lowered
    assert_eq!(ForceLayout::ticks_to_cool(0.5, 0.001, 0.109), 54);
    assert_eq!(ForceLayout::ticks_to_cool(0.0005, 0.001, 0.0228), 0);
    assert_eq!(ForceLayout::ticks_to_cool(f64::NAN, 0.001, 0.0228), 0);
    assert_eq!(ForceLayout::ticks_to_cool(1.0, 0.001, 0.0), -1);
}

#[test]
fn set_positions_keeps_alpha_and_pins() {
    let mut l = ForceLayout::new();
    l.reset(4, &ring(4), 2);
    l.tick_n(5);
    l.fix(1, 10.0, 20.0);
    let alpha = l.alpha();
    l.set_positions(&[1.0, 2.0, 3.0, 4.0], &[-1.0, -2.0, -3.0, -4.0]);
    assert_eq!(l.alpha(), alpha);
    assert_eq!(l.x(2), 3.0);
    assert_eq!(l.vx(2), 0.0);
    assert!(l.is_fixed(1));
    l.tick();
    assert_eq!(l.x(1), 2.0); // pinned where set_positions put it
    assert_eq!(l.y(1), -2.0);
    l.set_positions(&[1.0, 2.0], &[3.0, 4.0]); // wrong size: nothing happens
    assert_eq!(l.node_count(), 4);
    assert_eq!(l.x(1), 2.0);
}

/// The numbers the C++ computes (d3's LCG, the seeded hash, the phyllotaxis start), pinned from an
/// independent computation of the same formulas.
#[test]
fn start_numbers_are_pinned() {
    let mut l = ForceLayout::new();
    l.reset(20, &[], 1);
    // d3's LCG: the first draws of seed 1.
    let expected = [
        0.23645552527159452,
        0.3692706737201661,
        0.5042420323006809,
        0.7048832636792213,
    ];
    for e in expected {
        assert_eq!(l.random(), e);
    }
    let close = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
    assert!(close(
        l.start_position(0),
        (-1.1663587663065207, -6.13825535664523)
    ));
    assert!(close(
        l.start_position(5),
        (-18.386846408312586, -14.23674326387762)
    ));
    let mut seven = ForceLayout::new();
    seven.reset(20, &[], 7);
    assert!(close(
        seven.start_position(17),
        (-23.227707772581194, -32.96807217077485)
    ));
    // A seed of 0 is the seed 1.
    let mut zero = ForceLayout::new();
    zero.reset(20, &[], 0);
    assert!(close(zero.start_position(5), l.start_position(5)));
}

proptest! {
    #[test]
    fn layout_has_no_nan_stays_bounded_and_repeats(
        n in 0usize..40,
        raw_edges in proptest::collection::vec((0i32..45, 0i32..45), 0..80),
        seed in any::<u32>(),
        ticks in 0usize..120,
        pinned in proptest::option::of((0usize..40, -2000.0f64..2000.0, -2000.0f64..2000.0)),
    ) {
        let run = |seed: u32| {
            let mut l = ForceLayout::new();
            l.reset(n, &raw_edges, seed);
            if let Some((i, x, y)) = pinned
                && i < n
            {
                l.fix(i as i32, x, y);
            }
            l.tick_n(ticks);
            l
        };
        let (a, b) = (run(seed), run(seed));
        for i in 0..n {
            prop_assert!(a.x(i).is_finite() && a.y(i).is_finite());
            prop_assert!(a.x(i).abs() < 1.0e5 && a.y(i).abs() < 1.0e5);
            prop_assert_eq!(a.x(i).to_bits(), b.x(i).to_bits());
            prop_assert_eq!(a.y(i).to_bits(), b.y(i).to_bits());
        }
        let bounds = a.bounds();
        prop_assert!(bounds.w >= 0.0 && bounds.h >= 0.0);
    }

    #[test]
    fn fit_and_zoom_keep_the_point_under_the_pointer(
        cx in -1000.0f64..1000.0, cy in -1000.0f64..1000.0,
        zoom in 0.05f64..6.0, new_zoom in 0.01f64..10.0,
        sx in 0.0f64..800.0, sy in 0.0f64..600.0,
    ) {
        let size = Size::new(800.0, 600.0);
        let cam = Camera { cx, cy, zoom };
        let fit = Fit::default();
        let screen = Point::new(sx, sy);
        let world = cam.to_world(screen, size);
        let zoomed = zoomed_at(&cam, new_zoom, world, screen, size, &fit);
        prop_assert!((fit.min_zoom..=fit.max_zoom).contains(&zoomed.zoom));
        let back = zoomed.to_screen(world.x, world.y, size);
        prop_assert!((back.x - sx).abs() < 1e-6 && (back.y - sy).abs() < 1e-6);
        prop_assert!(wheel_factor(120) > 1.0 && wheel_factor(-120) < 1.0);
    }

    #[test]
    fn meshes_are_finite_and_in_range(
        x in -1000.0f64..1000.0, y in -1000.0f64..1000.0,
        r in 0.0f64..200.0, w in 0.0f64..10.0, fringe in 0.0f64..4.0,
        segments in 0usize..100,
    ) {
        let mut chunks = MeshChunks::new();
        let c = rgba(10, 20, 30, 200);
        append_disc(&mut chunks, Point::new(x, y), r, c, fringe, segments);
        append_ring(&mut chunks, Point::new(x, y), r, w, c, fringe, segments);
        append_segment(&mut chunks, Point::new(x, y), Point::new(y, x), w, c, fringe);
        append_line(&mut chunks, Point::new(x, y), Point::new(-y, x), w, c, fringe);
        append_rounded_rect(&mut chunks, &Rect::new(x, y, r, w * 3.0), 5.0, c, fringe);
        append_disc(&mut chunks, Point::new(f64::NAN, y), r, c, fringe, segments);
        for mesh in chunks.chunks() {
            for v in &mesh.vertices {
                prop_assert!(v.x.is_finite() && v.y.is_finite());
            }
            for &i in &mesh.indices {
                prop_assert!((i as usize) < mesh.vertices.len());
            }
            prop_assert_eq!(mesh.indices.len() % 3, 0);
        }
    }
}

// ---- GraphModel ----------------------------------------------------------------------------

#[test]
fn model_kinds_and_toggles() {
    let h = host_of(&small_vault());
    let mut m = inactive(&h);
    assert_eq!(m.page_count(), 8);
    assert_eq!(m.node_count(), 8);
    // A-B (both ways = one edge), A-C, B-D, D-E, journal-A, Żółw-A.
    assert_eq!(m.edge_count(), 6);
    assert_eq!(m.node_info("A.md").unwrap().degree, 4);
    assert_eq!(
        m.node_info("journals/2026-10-15.md").unwrap().kind,
        Kind::Journal
    );
    // Daily notes are labelled with their date in the UI language.
    assert!(
        m.node_info("journals/2026-10-15.md")
            .unwrap()
            .title
            .contains("15 paź")
    );
    m.set_locale("en");
    assert!(
        m.node_info("journals/2026-10-15.md")
            .unwrap()
            .title
            .contains("Oct 15")
    );
    assert_eq!(m.find("2026-10-15", 8).len(), 1); // found by its path too
    // A daily note's day, none for a page.
    let journal = m.index_of("journals/2026-10-15.md").unwrap();
    assert_eq!(
        m.nodes()[journal].date,
        Some(jiff::civil::date(2026, 10, 15))
    );
    assert!(m.nodes()[m.index_of("A.md").unwrap()].date.is_none());
    assert_eq!(m.node_info("A.md").unwrap().kind, Kind::Page);
    assert_eq!(m.neighbors("D.md"), strs(&["B.md", "E.md"]));

    m.set_show_tags(true);
    assert_eq!(m.node_info("#projekt").unwrap().kind, Kind::Tag);
    assert_eq!(m.node_info("#projekt").unwrap().degree, 2);
    m.set_show_missing(true);
    let missing = m.node_info("Nieistniejąca strona").unwrap();
    assert_eq!(missing.kind, Kind::Missing);
    assert!(!missing.exists);
    assert_eq!(m.node_count(), 10);
    m.set_show_journals(false);
    assert!(m.node_info("journals/2026-10-15.md").is_none());
    assert_eq!(m.node_info("A.md").unwrap().degree, 4); // B, C, Żółw, #projekt
    m.set_show_orphans(false);
    assert!(m.node_info("Samotna.md").is_none());
    assert_eq!(m.node_count(), 8);
}

#[test]
fn templates_are_hidden_by_default() {
    // Templates link to what they will be used for ([[Zakupy]], #dziennik, pages to write): left
    // out unless asked for, with the tags and missing pages only they link to.
    let mut files = small_vault();
    files.push((
        "templates/journal.md".into(),
        "## Plan dnia\n- [[A]] #dziennik\n- [[Przyszła strona]]\n".into(),
    ));
    files.push(("Templates/Zakupy.md".into(), "- [[B]] #zakupy\n".into())); // another device's capitals
    files.push(("Notatki/templates.md".into(), "- [[E]]\n".into())); // a page named so, not the folder
    let h = host_of(&files);
    let mut m = GraphModel::new(h.clone(), false);
    m.set_active(false);
    m.set_show_tags(true);
    m.set_show_missing(true);
    assert!(!m.show_templates());
    assert!(m.node_info("templates/journal.md").is_none());
    assert!(m.node_info("Templates/Zakupy.md").is_none());
    assert!(m.node_info("Notatki/templates.md").is_some());
    assert!(m.node_info("#dziennik").is_none());
    assert!(m.node_info("#zakupy").is_none());
    assert!(m.node_info("Przyszła strona").is_none());
    assert_eq!(m.node_info("A.md").unwrap().degree, 5); // B, C, journal, Żółw, #projekt
    m.set_show_templates(true);
    assert!(m.node_info("templates/journal.md").is_some());
    assert!(m.node_info("Templates/Zakupy.md").is_some());
    assert!(m.node_info("#dziennik").is_some());
    assert_eq!(m.node_info("A.md").unwrap().degree, 6);
    // The local graph of a template shows it, whatever the toggle.
    m.set_show_templates(false);
    m.set_focus_path("templates/journal.md");
    assert!(!m.focus_missing());
    assert!(m.node_info("templates/journal.md").is_some());
    assert!(m.node_info("A.md").is_some());
}

#[test]
fn local_graph() {
    let h = host_of(&small_vault());
    let mut m = inactive(&h);
    m.set_focus_path("D.md");
    m.set_depth(1);
    assert_eq!(ids(&m), strs(&["B.md", "D.md", "E.md"]));
    m.set_depth(2);
    assert_eq!(m.node_count(), 4); // + A
    assert!(m.index_of("A.md").is_some());
    assert!(!m.focus_missing());
    // An orphan is its own local graph.
    m.set_focus_path("Samotna.md");
    assert_eq!(m.node_count(), 1);
    m.set_show_orphans(false);
    assert_eq!(m.node_count(), 1); // the focus always stays
    // Unknown focus: the whole graph, flagged.
    m.set_focus_path("Nie ma.md");
    assert!(m.focus_missing());
    assert_eq!(m.node_count(), 7);
}

/// The local graph as the model cut it from the whole `graph()`: nodes (after the filters, in
/// `graph()`'s order) within `depth` of `focus`, the best connected `max_nodes` of them, and the
/// undirected edges among them ("a|b", a < b).
fn local_by_whole_graph(
    h: &FakePlanningHost,
    focus: &str,
    depth: i32,
    tags: bool,
    journals: bool,
    max_nodes: usize,
) -> (Vec<String>, HashSet<String>) {
    h.read(|index| {
        let g = index.graph(tags, false);
        let mut ids: Vec<String> = Vec::new();
        let mut at: std::collections::HashMap<String, usize> = Default::default();
        for n in &g.nodes {
            if !n.is_tag && n.id != focus && n.id.to_lowercase().starts_with("templates/") {
                continue;
            }
            if !journals
                && index
                    .note(&n.id)
                    .is_some_and(|note| note.journal_date.is_some())
            {
                continue;
            }
            at.insert(n.id.clone(), ids.len());
            ids.push(n.id.clone());
        }
        let mut adj: Vec<HashSet<usize>> = vec![HashSet::new(); ids.len()];
        for e in &g.edges {
            if let (Some(&a), Some(&b)) = (at.get(&e.source), at.get(&e.target))
                && a != b
            {
                adj[a].insert(b);
                adj[b].insert(a);
            }
        }
        let f = at[focus];
        let mut dist = vec![-1i32; ids.len()];
        let mut queue = vec![f];
        dist[f] = 0;
        let mut qi = 0;
        while qi < queue.len() {
            let u = queue[qi];
            qi += 1;
            if dist[u] >= depth {
                continue;
            }
            for &v in &adj[u] {
                if dist[v] < 0 {
                    dist[v] = dist[u] + 1;
                    queue.push(v);
                }
            }
        }
        let mut kept: Vec<usize> = (0..ids.len()).filter(|&i| dist[i] >= 0).collect();
        if kept.len() > max_nodes {
            let mut order = kept.clone();
            order.sort_by(|&a, &b| {
                if (a == f) != (b == f) {
                    return if a == f {
                        std::cmp::Ordering::Less
                    } else {
                        std::cmp::Ordering::Greater
                    };
                }
                adj[b].len().cmp(&adj[a].len())
            });
            order.truncate(max_nodes);
            order.sort_unstable();
            kept = order;
        }
        let kept_set: HashSet<usize> = kept.iter().copied().collect();
        let mut nodes = Vec::new();
        let mut edges = HashSet::new();
        for &i in &kept {
            nodes.push(ids[i].clone());
            for &j in &adj[i] {
                if kept_set.contains(&j) {
                    edges.insert(format!(
                        "{}|{}",
                        ids[i].clone().min(ids[j].clone()),
                        ids[i].clone().max(ids[j].clone())
                    ));
                }
            }
        }
        (nodes, edges)
    })
    .expect("an index")
}

// A note's local graph is read from its neighbourhood (not the whole graph()), and equals graph()
// cut by the filters, the depth and the cap: the same nodes in the same order, the same edges —
// links, block references, tags naming pages, #tag nodes, aliases; templates and hidden daily
// notes not passed through.
#[test]
fn local_graph_equals_the_whole_graph_cut() {
    for (name, seed, tags, journals, max_nodes) in [
        ("plain", 1u32, false, true, 4000usize),
        ("tags", 2, true, true, 4000),
        ("no journals", 3, false, false, 4000),
        ("tags, no journals", 4, true, false, 4000),
        ("capped", 5, false, true, 6),
        ("tags, capped", 6, true, true, 5),
    ] {
        let h = host_of(&local_vault(seed));
        let mut m = GraphModel::new(h.clone(), false);
        m.set_active(false);
        m.set_show_tags(tags);
        m.set_show_journals(journals);
        m.set_max_nodes(max_nodes);
        m.vault_index_changed();
        let mut focuses: Vec<String> = vec![
            "Żółw.md".into(),
            "Samotna.md".into(),
            "templates/journal.md".into(),
        ];
        if journals {
            focuses.push("journals/2026-10-15.md".into());
        }
        for p in (0..40).step_by(3) {
            focuses.push(format!("Strona {p}.md"));
        }
        let mut cut = 0;
        for focus in &focuses {
            for depth in 1..=3 {
                m.set_focus_path(focus);
                m.set_depth(depth);
                let ctx = format!("{name}: {focus} depth {depth}");
                assert!(m.local_build(), "{ctx}");
                assert!(!m.focus_missing(), "{ctx}");
                let (nodes, edges) =
                    local_by_whole_graph(&h, focus, depth, tags, journals, max_nodes);
                let (shown_nodes, shown_edges) = graph_of(&m);
                assert_eq!(shown_nodes, nodes, "{ctx}");
                assert_eq!(shown_edges, edges, "{ctx}");
                if m.truncated() {
                    cut += 1;
                }
            }
        }
        assert_eq!(cut > 0, max_nodes < 100, "{name}");
        // A hidden daily note, missing pages or no focus: the whole graph, as before.
        m.set_focus_path("Strona 1.md");
        m.set_show_missing(true);
        assert!(!m.local_build(), "{name}");
        m.set_show_missing(false);
        m.set_focus_path("");
        assert!(!m.local_build(), "{name}");
    }
}

// Typing in a page outside the local graph builds nothing; a change of one of its notes, a note
// that links to it and a name changing anywhere build it again. Hidden (`shown` false), a change
// only marks it stale: it is built when shown again.
#[test]
fn local_graph_skips_changes_elsewhere() {
    let h = host_of(&small_vault());
    let mut m = GraphModel::new(h.clone(), false);
    m.set_active(false);
    m.set_refresh_delay(0);
    m.set_focus_path("D.md");
    m.vault_index_changed();
    assert!(m.local_build());
    assert_eq!(graph_of(&m).0, strs(&["B.md", "D.md", "E.md"]));
    let built = m.rebuild_count();
    edit(&h, &mut m, |i| {
        i.update("Samotna.md", "Bez linków, zmieniona\n")
    });
    assert_eq!(m.rebuild_count(), built);
    // A links on to E, a node of the graph's edge: nothing of D's depth 1 changes.
    edit(&h, &mut m, |i| {
        i.update("A.md", "Link do [[B]] i [[C]] oraz [[E]] #projekt\n")
    });
    assert_eq!(m.rebuild_count(), built);
    // A note that now links to the focus joins it.
    edit(&h, &mut m, |i| i.update("Samotna.md", "Teraz o [[D]]\n"));
    assert_eq!(m.rebuild_count(), built + 1);
    assert_eq!(
        graph_of(&m).0,
        strs(&["B.md", "D.md", "E.md", "Samotna.md"])
    );
    // One of its notes changes (E links to B now): an edge more.
    edit(&h, &mut m, |i| i.update("E.md", "Ostatnia, o [[B]]\n"));
    assert_eq!(m.rebuild_count(), built + 2);
    assert!(graph_of(&m).1.contains("B.md|E.md"));
    // A new page anywhere (names changed): built again.
    edit(&h, &mut m, |i| i.update("Nowa.md", "Nic\n"));
    assert_eq!(m.rebuild_count(), built + 3);
    // Hidden: stale until shown.
    m.take_events();
    m.set_shown(false);
    assert_eq!(
        m.take_events()
            .iter()
            .filter(|e| **e == GraphEvent::ShownChanged)
            .count(),
        1
    );
    edit(&h, &mut m, |i| i.update("Nowa.md", "Też o [[D]]\n"));
    assert_eq!(m.rebuild_count(), built + 3);
    assert!(m.is_stale());
    assert!(m.index_of("Nowa.md").is_none());
    m.set_shown(true);
    assert!(!m.is_stale());
    assert_eq!(m.rebuild_count(), built + 4);
    assert!(m.index_of("Nowa.md").is_some());
    // Hidden with a change elsewhere: shown again, nothing is built.
    m.set_shown(false);
    edit(&h, &mut m, |i| i.update("C.md", "Tylko [[A]], zmieniona\n"));
    m.set_shown(true);
    assert_eq!(m.rebuild_count(), built + 4);
    // The whole graph (no focus) follows every change as before.
    m.set_focus_path("");
    let whole = m.rebuild_count();
    edit(&h, &mut m, |i| i.update("C.md", "Tylko [[A]], znowu\n"));
    assert_eq!(m.rebuild_count(), whole + 1);
}

#[test]
fn node_cap() {
    let h = host_of(&small_vault());
    let mut m = GraphModel::new(h.clone(), false);
    m.set_active(false);
    m.vault_index_changed();
    m.set_max_nodes(3);
    assert!(m.truncated());
    assert_eq!(m.total_node_count(), 8);
    assert_eq!(m.node_count(), 3);
    assert!(m.index_of("A.md").is_some()); // best connected
    m.set_focus_path("E.md");
    m.set_depth(3);
    assert!(m.index_of("E.md").is_some()); // the focus always stays
    m.set_max_nodes(100);
    assert!(!m.truncated());
}

#[test]
fn positions_survive_index_changes() {
    let h = host_of(&small_vault());
    let mut m = GraphModel::new(h.clone(), false);
    m.set_active(false);
    m.set_refresh_delay(0);
    m.vault_index_changed();
    m.step(400);
    assert!(!m.layout().running());
    let a = m.position(m.index_of("A.md").unwrap());
    let e = m.position(m.index_of("E.md").unwrap());
    edit(&h, &mut m, |i| i.update("F.md", "Nowa strona o [[A]]\n"));
    assert!(m.index_of("F.md").is_some());
    assert!(m.position(m.index_of("A.md").unwrap()).same(a));
    assert!(m.position(m.index_of("E.md").unwrap()).same(e));
    let f = m.position(m.index_of("F.md").unwrap());
    assert!((f.x - a.x).hypot(f.y - a.y) < 40.0); // starts next to its neighbour
    assert!(m.layout().running()); // reheated
    assert!(m.alpha() <= 0.36);
    // Content edits that change no links keep the layout cold.
    m.step(400);
    edit(&h, &mut m, |i| i.update("E.md", "Ostatnia, zmieniona\n"));
    assert!(!m.layout().running());
}

#[test]
fn model_determinism() {
    let h = host_of(&big_vault(120, 3));
    let build = |seed: i32| {
        let mut m = GraphModel::new(h.clone(), false);
        m.set_active(false);
        m.set_seed(seed);
        m.vault_index_changed();
        m.step(80);
        m
    };
    let (a, mut b) = (build(42), build(42));
    assert_eq!(a.node_count(), 120);
    for i in 0..a.node_count() {
        assert!(a.position(i).same(b.position(i)));
    }
    b.set_seed(43);
    b.step(80);
    assert!(!a.position(0).same(b.position(0)));
}

#[test]
fn find_nodes() {
    let h = host_of(&small_vault());
    let mut m = GraphModel::new(h.clone(), false);
    m.set_active(false);
    m.set_show_tags(true);
    m.vault_index_changed();
    let hits = m.find("zolw", 8);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "Żółw.md");
    assert_eq!(m.find("proj", 8)[0].id, "#projekt");
    assert_eq!(m.find("a", 8)[0].id, "A.md"); // exact first
    assert!(m.find("", 8).is_empty());
    assert_eq!(m.find("e", 2).len(), 2);
}

#[test]
fn dragging() {
    let h = host_of(&small_vault());
    let mut m = inactive(&h);
    let a = m.index_of("A.md").unwrap() as i32;
    m.begin_drag(a);
    assert!(m.layout().is_fixed(a as usize));
    assert_eq!(m.layout().alpha_target(), 0.3);
    m.drag_to(a, Point::new(300.0, 300.0));
    m.step(5);
    assert!(m.position(a as usize).same(Point::new(300.0, 300.0)));
    m.end_drag(a);
    assert!(!m.layout().is_fixed(a as usize));
    assert_eq!(m.layout().alpha_target(), 0.0);
}

#[test]
fn empty_vault() {
    let h = host(&[]);
    let mut m = GraphModel::new(h.clone(), false);
    m.vault_index_changed();
    assert_eq!(m.page_count(), 0);
    assert_eq!(m.node_count(), 0);
    assert!(!m.running());
    assert!(m.bounds().is_null());
    h.close();
    m.refresh();
    assert_eq!(m.node_count(), 0);
}

// ---- the simulation ------------------------------------------------------------------------

#[test]
fn runs_and_stops() {
    let h = host_of(&small_vault());
    let mut m = GraphModel::new(h.clone(), false);
    m.set_min_run_ms(200);
    m.vault_index_changed();
    assert!(m.running());
    assert!(m.run_active());
    // (The fake clock stands still: the pacing allows a step per timer event.)
    run_to_end(&mut m);
    assert!(m.frames_applied() >= 2);
    assert!(!m.layout().running()); // the final state came back from the simulation
    assert!(
        m.position(0)
            .same(Point::new(m.layout().x(0), m.layout().y(0)))
    );
    m.reheat(0.5);
    assert!(m.running());
    m.set_active(false); // paused at once
    assert!(!m.running());
    m.set_active(true);
    assert!(m.running());
    run_to_end(&mut m);
    assert!(m.alpha() < m.layout().params().alpha_min);
    // Stepping by hand takes the layout back from the simulation.
    m.reheat(0.4);
    m.step(1);
    assert!(m.run_active()); // and hands it over again (still warm)
    run_to_end(&mut m);
}

// Pacing, coalescing and threads change when frames are shown, never the layout: the run ends
// exactly where the same ForceLayout steps end (3 with the normal cooling, then the fast one when
// the first steps were "slow").
#[test]
fn run_matches_manual_steps() {
    for (pages, seed, slow_tick_ms) in [
        (0usize, 1i32, 1e9f64),
        (0, 7, -1.0),
        (400, 12345, -1.0),
        (400, 7, 1e9),
        (400, 1, 1e9),
    ] {
        let files = if pages == 0 {
            small_vault()
        } else {
            big_vault(pages, 3)
        };
        let h = host_of(&files);
        let mut m = GraphModel::new(h.clone(), false);
        m.set_seed(seed);
        m.set_slow_tick_ms(slow_tick_ms);
        m.set_min_run_ms(0);
        m.vault_index_changed();
        assert!(m.running());
        assert!(!m.fast_cooling());
        run_to_end(&mut m);
        let fast = slow_tick_ms < 0.0;
        assert_eq!(m.fast_cooling(), fast, "{pages} {seed}");

        let mut manual = GraphModel::new(h.clone(), false);
        manual.set_active(false);
        manual.set_seed(seed);
        manual.vault_index_changed();
        let layout = manual.layout_mut();
        let mut steps = 0;
        while layout.running() {
            if steps == 3 && fast {
                layout.params_mut().alpha_decay = 0.067;
            }
            layout.tick();
            steps += 1;
        }
        assert!(
            if fast {
                steps > 80 && steps < 120
            } else {
                steps > 280 && steps < 320
            },
            "{steps}"
        );
        assert_eq!(m.run_ticks(), steps);
        assert_eq!(manual.node_count(), m.node_count());
        for i in 0..m.node_count() {
            assert_eq!(
                m.position(i).x,
                manual.layout().x(i),
                "{pages} {seed} node {i}"
            );
            assert_eq!(m.position(i).y, manual.layout().y(i));
        }
        // A new run decides again, starting with the normal cooling.
        m.reheat(0.5);
        assert!(!m.fast_cooling());
        run_to_end(&mut m);
        assert_eq!(m.fast_cooling(), fast);
    }
}

#[test]
fn slow_steps_decide_fast_cooling_by_the_clock() {
    // Every reading of the fake clock costs 10 ms: the first steps are "slow" (> 5 ms).
    let h = host_of(&small_vault());
    h.set_clock_step_ns(10_000_000);
    let mut m = GraphModel::new(h.clone(), false);
    m.set_min_run_ms(0);
    m.vault_index_changed();
    run_to_end(&mut m);
    assert!(m.fast_cooling());
    assert!(m.tick_cost_ms() > 5.0);
    assert!(m.run_ticks() < 150);
}

#[test]
fn pause_resume_keeps_determinism() {
    let h = host_of(&big_vault(300, 3));
    let mut straight = GraphModel::new(h.clone(), false);
    straight.set_seed(3);
    straight.set_slow_tick_ms(1e9);
    straight.set_min_run_ms(0);
    straight.vault_index_changed();
    run_to_end(&mut straight);

    let mut m = GraphModel::new(h.clone(), false);
    m.set_seed(3);
    m.set_slow_tick_ms(1e9);
    m.set_min_run_ms(600);
    m.vault_index_changed();
    for _ in 0..5 {
        m.fire_run_timer();
    }
    assert!(m.frames_applied() >= 3);
    m.set_active(false); // the view is hidden mid-run
    assert!(!m.running());
    assert!(m.run_timer_interval_ms().is_none());
    let ticks = m.run_ticks();
    let p = m.position(0);
    m.fire_run_timer(); // nothing runs while hidden
    assert_eq!(m.run_ticks(), ticks);
    assert!(m.position(0).same(p));
    assert!(ticks < 300);
    m.set_active(true);
    assert!(m.running());
    run_to_end(&mut m);
    assert_eq!(m.run_ticks(), straight.run_ticks());
    for i in 0..m.node_count() {
        assert!(m.position(i).same(straight.position(i)));
    }
}

#[test]
fn drag_during_a_run() {
    let h = host_of(&small_vault());
    let mut m = GraphModel::new(h.clone(), false);
    m.set_min_run_ms(800);
    m.vault_index_changed();
    assert!(m.running());
    let a = m.index_of("A.md").unwrap() as i32;
    m.begin_drag(a);
    assert!(m.layout().is_fixed(a as usize));
    m.drag_to(a, Point::new(300.0, 300.0));
    assert!(m.position(a as usize).same(Point::new(300.0, 300.0))); // at once, not with the next frame
    let frames = m.frames_applied();
    for _ in 0..5 {
        m.fire_run_timer();
    }
    assert!(m.frames_applied() >= frames + 3);
    assert!(m.position(a as usize).same(Point::new(300.0, 300.0))); // and in the simulation's frames
    assert!(m.running()); // kept warm while dragging
    m.end_drag(a);
    assert!(!m.layout().is_fixed(a as usize));
    for _ in 0..3 {
        m.fire_run_timer();
    }
    assert!(!m.position(a as usize).same(Point::new(300.0, 300.0))); // released: it moves on
    run_to_end(&mut m);
    assert!(!m.layout().is_fixed(a as usize));
    assert_eq!(m.layout().alpha_target(), 0.0);

    // A drag on a settled graph warms it up again.
    m.begin_drag(a);
    assert!(m.running());
    m.drag_to(a, Point::new(-200.0, 50.0));
    for _ in 0..10 {
        m.fire_run_timer();
    }
    assert!(m.position(a as usize).same(Point::new(-200.0, 50.0)));
    m.end_drag(a);
    run_to_end(&mut m);
}

#[test]
fn rebuild_during_a_run_drops_stale_frames() {
    let h = host_of(&big_vault(200, 3));
    let mut m = GraphModel::new(h.clone(), false);
    m.set_refresh_delay(0);
    m.set_min_run_ms(1000);
    m.vault_index_changed();
    for _ in 0..4 {
        m.fire_run_timer();
    }
    assert!(m.frames_applied() >= 2);
    let nodes = m.node_count();
    edit(&h, &mut m, |i| {
        i.update("Nowa strona.md", "Łączy [[Strona 1]] i [[Strona 2]]\n")
    });
    assert_eq!(m.node_count(), nodes + 1);
    assert!(m.running());
    for _ in 0..3 {
        m.fire_run_timer();
        assert_eq!(m.xs().len(), m.node_count());
        assert_eq!(m.ys().len(), m.node_count());
    }
    run_to_end(&mut m);
    assert_eq!(m.layout().node_count(), m.node_count());
    let p = m.position(m.index_of("Nowa strona.md").unwrap());
    assert!(p.x.is_finite() && p.y.is_finite());
}

#[test]
fn reduced_motion_shows_only_the_final_layout() {
    let h = host_of(&big_vault(120, 3));
    let mut m = GraphModel::new(h.clone(), false);
    m.set_reduced_motion(true);
    m.vault_index_changed();
    assert!(m.running());
    assert!(m.settling()); // nothing to show until it has settled
    let frames = m.frames_applied();
    run_to_end(&mut m);
    assert_eq!(m.frames_applied(), frames + 1); // only the final frame
    assert!(!m.settling());
    assert!(!m.fast_cooling());
    assert!(m.layout().alpha() < m.layout().params().alpha_min);
    assert!(m.run_ticks() < 100); // the reduced cooling: ~60 steps
}

// The simulation alone: commands, frames and the idle final frame.
#[test]
fn simulation_commands_and_frames() {
    let mut layout = ForceLayout::new();
    layout.reset(30, &ring(30), 4);
    let clock = Rc::new(std::cell::Cell::new(0i64));
    let c = Rc::clone(&clock);
    let mut sim = GraphSimulation::new(Rc::new(move || c.get()), false);
    // Nothing runs: nothing to command.
    sim.command(SimCommand::of(SimCommandKind::Pause));
    assert!(sim.timer_interval_ms().is_none());
    let mut run = SimRun::new(1, layout);
    run.min_run_ms = 0;
    sim.start(run);
    assert_eq!(sim.timer_interval_ms(), Some(16));
    sim.command(SimCommand::of(SimCommandKind::Pause));
    assert!(sim.timer_interval_ms().is_none());
    sim.step(); // paused: nothing
    assert!(sim.take_frame().is_none());
    sim.command(SimCommand::of(SimCommandKind::Resume));
    sim.step();
    let frame = sim.take_frame().expect("the final frame");
    assert!(!frame.running);
    assert_eq!(frame.generation, 1);
    assert!(frame.state.is_some());
    assert_eq!(frame.x.len(), 30);
    assert!(sim.take_frame().is_none());
    // Cancel drops the run: no more frames.
    sim.command(SimCommand::of(SimCommandKind::Cancel));
    sim.step();
    assert!(sim.take_frame().is_none());
}

// ---- geometry ------------------------------------------------------------------------------

#[test]
fn disc_segment_counts() {
    assert_eq!(disc_segments(f64::NAN), 8);
    assert_eq!(disc_segments(-3.0), 8);
    assert_eq!(disc_segments(1.0), 8);
    assert_eq!(disc_segments(10.0), 21);
    assert_eq!(disc_segments(100.0), 64);
    assert_eq!(disc_segments(1e300), 64);
}

#[test]
fn mesh_sizes() {
    let c = rgba(255, 0, 0, 255);
    let mut chunks = MeshChunks::new();
    append_disc(&mut chunks, Point::new(0.0, 0.0), 5.0, c, 1.0, 12);
    assert_eq!(chunks.vertex_count(), 1 + 2 * 12);
    assert_eq!(chunks.index_count(), 12 * 3 + 12 * 6);
    chunks.clear();
    assert!(chunks.is_empty());
    append_segment(
        &mut chunks,
        Point::new(0.0, 0.0),
        Point::new(10.0, 0.0),
        2.0,
        c,
        1.0,
    );
    assert_eq!((chunks.vertex_count(), chunks.index_count()), (8, 18));
    chunks.clear();
    append_line(
        &mut chunks,
        Point::new(0.0, 0.0),
        Point::new(10.0, 0.0),
        1.0,
        c,
        1.0,
    );
    assert_eq!((chunks.vertex_count(), chunks.index_count()), (4, 6));
    // A zero-length segment and a non-finite disc add nothing.
    chunks.clear();
    append_segment(
        &mut chunks,
        Point::new(1.0, 1.0),
        Point::new(1.0, 1.0),
        2.0,
        c,
        1.0,
    );
    append_disc(&mut chunks, Point::new(f64::NAN, 0.0), 5.0, c, 1.0, 8);
    assert!(chunks.is_empty());
    // A line thinner than the fringe fades: its colour carries the coverage.
    append_line(
        &mut chunks,
        Point::new(0.0, 0.0),
        Point::new(10.0, 0.0),
        0.5,
        c,
        1.0,
    );
    assert!(chunks.chunks()[0].vertices[0].a < 255);
    chunks.clear();
    append_ring(&mut chunks, Point::new(0.0, 0.0), 10.0, 2.0, c, 1.0, 16);
    assert_eq!(chunks.vertex_count(), 4 * 16);
}

#[test]
fn chunks_split_at_65535_vertices() {
    let mut chunks = MeshChunks::new();
    let c = rgba(0, 0, 0, 255);
    // 9 vertices a disc of 4 segments: 8000 of them overflow one chunk.
    for k in 0..8000 {
        append_disc(&mut chunks, Point::new(f64::from(k), 0.0), 3.0, c, 1.0, 4);
    }
    assert!(chunks.chunks().len() >= 2);
    for m in chunks.chunks() {
        assert!(m.vertices.len() <= MeshChunks::MAX_VERTICES);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
    }
    assert_eq!(chunks.vertex_count(), 8000 * 9);
    let used = chunks.chunks().len();
    chunks.clear();
    append_disc(&mut chunks, Point::new(0.0, 0.0), 3.0, c, 1.0, 4);
    assert_eq!(chunks.chunks().len(), 1);
    assert!(used >= 2);
}

fn candidate(node: i32, x: f64, y: f64, always: bool) -> LabelCandidate {
    LabelCandidate {
        node,
        centre: Point::new(x, y),
        radius: 5.0,
        text: Size::new(40.0, 12.0),
        always,
    }
}

#[test]
fn label_placement() {
    // Below the node first; the next label that would overlap goes above.
    let rects = place_labels(
        &[
            candidate(0, 100.0, 100.0, false),
            candidate(1, 100.0, 108.0, false),
        ],
        10,
        &Rect::default(),
    );
    assert!(rects[0].top() > 100.0); // below
    assert!(!rects[1].intersects(&rects[0]));
    // The highlighted node's label takes the first place even over others.
    let over = place_labels(
        &[
            candidate(0, 100.0, 100.0, false),
            candidate(1, 100.0, 100.0, true),
        ],
        10,
        &Rect::default(),
    );
    assert!(over[1].intersects(&over[0]) || over[1] == over[0]);
    // At most `max` labels; a node twice, a negative node and a non-finite centre are skipped.
    let limited = place_labels(
        &[
            candidate(0, 0.0, 0.0, false),
            candidate(0, 500.0, 0.0, false),
            candidate(-1, 0.0, 300.0, false),
            candidate(2, f64::NAN, 0.0, false),
            candidate(3, 0.0, 600.0, false),
        ],
        1,
        &Rect::default(),
    );
    assert!(!limited[0].is_null());
    assert!(limited[1..].iter().all(|r| r.is_null()));
}

#[test]
fn labels_stay_inside_the_view() {
    let inside = Rect::new(0.0, 0.0, 200.0, 100.0);
    let rects = place_labels(&[candidate(0, 5.0, 5.0, false)], 5, &inside);
    let r = rects[0];
    assert!(r.left() >= 0.0 && r.top() >= 0.0 && r.right() <= 200.0 && r.bottom() <= 100.0);
}

// ---- the frame -----------------------------------------------------------------------------

#[test]
fn camera_and_hit_testing() {
    let h = host_of(&small_vault());
    let mut m = inactive(&h);
    m.step(300);
    let size = Size::new(800.0, 600.0);
    let cam = fit_camera(&m.bounds(), size, &Fit::default());
    assert!(cam.zoom > 0.05 && cam.zoom <= 2.2);
    let f = frame_of(&m, &cam, size, -1, -1);
    assert_eq!(f.n, 8);
    assert!(f.visible.iter().all(|v| *v)); // the fit shows them all
    assert!(!f.dimming);
    // The node under its own centre; none on the background corner.
    let a = m.index_of("A.md").unwrap();
    assert_eq!(node_at(&m, &cam, size, f.pos[a], 5.0), a as i32);
    assert_eq!(
        node_at(&m, &cam, size, Point::new(-5000.0, -5000.0), 5.0),
        -1
    );
    // A hovered node is highlighted with its neighbours.
    let lit = frame_of(&m, &cam, size, a as i32, -1);
    assert_eq!(lit.hl, a as i32);
    assert!(lit.dimming);
    assert!(lit.hood[a]);
    assert!(lit.hood[m.index_of("B.md").unwrap()]);
    assert!(!lit.hood[m.index_of("E.md").unwrap()]);
    // Labels: every visible node at a close zoom, never more than the node count.
    let labels = labels_of(
        &m,
        &f,
        cam.zoom,
        0.0,
        false,
        &|_| Size::new(30.0, 12.0),
        &Rect::default(),
    );
    assert!(!labels.is_empty() && labels.len() <= 8);
    // Taps.
    assert_eq!(tap_of(-1, 3, false), Tap::Clear);
    assert_eq!(tap_of(2, 3, true), Tap::Select);
    assert_eq!(tap_of(3, 3, true), Tap::Open);
    assert_eq!(tap_of(2, 3, false), Tap::Open);
}
