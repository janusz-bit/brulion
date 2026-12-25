//! Integration tests for Advanced Canvas portals (`canvas.read` / `canvas.save` with portal
//! previews, interdimensionalEdges, cycle/missing/path-traversal guards, and lossless round-trip)
//! and Bases `map` view (`bases.evaluate` coordinate extraction, markers, Polish diacritics).

use std::sync::Arc;

use brulion_app_shell::protocol::{
    BasesEvaluateResult, CanvasDocument, CanvasPortalStatus, CanvasSaveParams, CanvasSaveResult,
    PageRichBlocksResult,
};
use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_host::Clock;
use brulion_vault::memfs::MemFs;
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;
use serde_json::json;

struct FixedClock {
    utc_ms: i64,
    local: DateTime,
}

impl Clock for FixedClock {
    fn now_utc_ms(&self) -> i64 {
        self.utc_ms
    }

    fn now_local(&self) -> DateTime {
        self.local
    }

    fn monotonic_ms(&self) -> u64 {
        42_000
    }
}

fn open_shell_with_files(files: &[(&str, &str)]) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    let root = "/vault";
    fs.mkdir_p(root);
    for (rel, content) in files {
        let full = format!("{root}/{rel}");
        if let Some((parent, _)) = full.rsplit_once('/') {
            fs.mkdir_p(parent);
        }
        fs.write_file(&full, content.as_bytes(), None);
    }
    let clock = Arc::new(FixedClock {
        utc_ms: 1_797_328_800_000,
        local: date(2026, 12, 15).at(10, 0, 0, 0),
    });
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(root.to_string()),
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

#[test]
fn canvas_read_resolves_portal_preview_interdimensional_edges_and_guards() {
    let sub_canvas = r##"{
	"nodes":[
		{"id":"k1","type":"text","text":"# Blat dębowy\nOlejowanie","x":0,"y":0,"width":200,"height":90,"color":"4"},
		{"id":"k2","type":"text","text":"Oświetlenie LED","x":280,"y":0,"width":200,"height":90,"color":"3"}
	],
	"edges":[
		{"id":"ke1","fromNode":"k1","toNode":"k2"}
	]
}"##;

    let main_canvas = r#"{
	"metadata":{"advancedCanvas":true},
	"nodes":[
		{"id":"p-ok","type":"file","file":"Plany/Kuchnia.canvas","portal":true,"x":40,"y":40,"width":460,"height":300,"interdimensionalEdges":[{"id":"ie1","fromNode":"acportal||p-ok||k2","fromSide":"right","toNode":"n1","toSide":"left","label":"materiały — żółć"}]},
		{"id":"p-missing","type":"file","file":"Plany/NieMa.canvas","portal":true,"x":560,"y":40,"width":240,"height":120},
		{"id":"p-self","type":"file","file":"Projekt.canvas","portal":true,"x":560,"y":180,"width":240,"height":120},
		{"id":"p-traversal","type":"file","file":"../../etc/passwd.canvas","portal":true,"x":560,"y":320,"width":240,"height":120},
		{"id":"p-hidden","type":"file","file":".obsidian/secret.canvas","portal":true,"x":560,"y":460,"width":240,"height":120},
		{"id":"p-broken","type":"file","file":"Plany/Uszkodzona.canvas","portal":true,"x":560,"y":600,"width":240,"height":120},
		{"id":"n1","type":"text","text":"Lista zakupów","x":900,"y":40,"width":220,"height":110}
	],
	"edges":[]
}"#;

    let (mut shell, fs) = open_shell_with_files(&[
        ("Plany/Kuchnia.canvas", sub_canvas),
        ("Plany/Uszkodzona.canvas", "{not valid json"),
        ("Projekt.canvas", main_canvas),
    ]);

    let doc: CanvasDocument = serde_json::from_value(
        shell
            .handle_rpc("canvas.read", json!({ "canvasId": "Projekt.canvas" }))
            .expect("canvas.read"),
    )
    .expect("deserialize CanvasDocument");

    let node = |id: &str| doc.nodes.iter().find(|n| n.id == id).expect(id);

    // 1. Valid portal resolves miniature preview
    let p_ok = node("p-ok").portal.as_ref().expect("p-ok portal");
    assert_eq!(p_ok.status, CanvasPortalStatus::Ok);
    assert_eq!(p_ok.target_path, "Plany/Kuchnia.canvas");
    let preview = p_ok.preview.as_ref().expect("preview");
    assert_eq!(preview.title, "Kuchnia");
    assert_eq!(preview.node_count, 2);
    assert_eq!(preview.edge_count, 1);
    assert!(!preview.truncated);
    assert!(!preview.cycle_detected);
    assert_eq!(preview.nodes[0].label, "Blat dębowy");
    assert_eq!(preview.nodes[1].label, "Oświetlenie LED");

    // 2. Interdimensional edge resolved to host portal node + inner node
    assert_eq!(doc.interdimensional_edges.len(), 1);
    let ie = &doc.interdimensional_edges[0];
    assert_eq!(ie.id, "ie1");
    assert_eq!(ie.from_portal_node_id.as_deref(), Some("p-ok"));
    assert_eq!(ie.from_inner_node_id.as_deref(), Some("k2"));
    assert_eq!(ie.to_portal_node_id, None);
    assert_eq!(ie.to_node, "n1");
    assert_eq!(ie.label.as_deref(), Some("materiały — żółć"));

    // 3. Missing target guard
    let p_missing = node("p-missing").portal.as_ref().expect("p-missing");
    assert_eq!(p_missing.status, CanvasPortalStatus::Missing);
    assert!(p_missing.preview.is_none());

    // 4. Direct self-cycle guard
    let p_self = node("p-self").portal.as_ref().expect("p-self");
    assert_eq!(p_self.status, CanvasPortalStatus::Cycle);
    assert!(p_self.preview.is_none());

    // 5. Path traversal and hidden folder guards
    let p_trav = node("p-traversal").portal.as_ref().expect("p-traversal");
    assert_eq!(p_trav.status, CanvasPortalStatus::InvalidPath);
    assert!(p_trav.preview.is_none());
    let p_hidden = node("p-hidden").portal.as_ref().expect("p-hidden");
    assert_eq!(p_hidden.status, CanvasPortalStatus::InvalidPath);
    assert!(p_hidden.preview.is_none());

    // 6. Corrupt target canvas guard
    let p_broken = node("p-broken").portal.as_ref().expect("p-broken");
    assert_eq!(p_broken.status, CanvasPortalStatus::InvalidCanvas);
    assert!(p_broken.preview.is_none());

    // 7. Save after moving the portal preserves `"portal":true`, `"interdimensionalEdges"`,
    //    and root `"metadata"` losslessly AND returns refreshed portal previews.
    let mut moved_doc = doc.clone();
    moved_doc
        .nodes
        .iter_mut()
        .find(|n| n.id == "p-ok")
        .unwrap()
        .x = 120.0;
    let CanvasSaveResult { canvas: saved, .. } = serde_json::from_value(
        shell
            .handle_rpc(
                "canvas.save",
                serde_json::to_value(CanvasSaveParams {
                    canvas: moved_doc,
                    base: None,
                    from_view: false,
                    vault_path: None,
                })
                .unwrap(),
            )
            .expect("canvas.save"),
    )
    .expect("deserialize saved");

    let saved_portal = saved
        .nodes
        .iter()
        .find(|n| n.id == "p-ok")
        .unwrap()
        .portal
        .as_ref()
        .expect("portal survives save");
    assert_eq!(saved_portal.status, CanvasPortalStatus::Ok);
    assert!(saved_portal.preview.is_some());
    assert_eq!(saved.interdimensional_edges.len(), 1);

    let disk_raw = String::from_utf8(fs.file("/vault/Projekt.canvas").unwrap()).unwrap();
    assert!(disk_raw.contains("\"metadata\":{\"advancedCanvas\":true}"));
    assert!(disk_raw.contains("\"portal\":true"));
    assert!(disk_raw.contains("\"interdimensionalEdges\":[{\"id\":\"ie1\""));
    assert!(disk_raw.contains("\"x\":120"));
}

#[test]
fn canvas_read_detects_mutual_portal_cycle_without_infinite_recursion() {
    let a = r#"{"nodes":[{"id":"pa","type":"file","file":"B.canvas","portal":true,"x":0,"y":0,"width":300,"height":200}],"edges":[]}"#;
    let b = r#"{"nodes":[{"id":"pb","type":"file","file":"A.canvas","portal":true,"x":0,"y":0,"width":300,"height":200},{"id":"tb","type":"text","text":"Karta w B","x":340,"y":0,"width":180,"height":80}],"edges":[]}"#;

    let (mut shell, _) = open_shell_with_files(&[("A.canvas", a), ("B.canvas", b)]);
    let doc: CanvasDocument = serde_json::from_value(
        shell
            .handle_rpc("canvas.read", json!({ "canvasId": "A.canvas" }))
            .expect("canvas.read A"),
    )
    .expect("deserialize");

    let portal = doc.nodes[0].portal.as_ref().expect("portal");
    assert_eq!(portal.status, CanvasPortalStatus::Ok);
    let preview = portal.preview.as_ref().expect("preview of B");
    assert!(preview.cycle_detected, "mutual A <-> B cycle flagged");
    let nested_portal_node = preview.nodes.iter().find(|n| n.id == "pb").unwrap();
    assert!(nested_portal_node.is_portal);
    assert!(nested_portal_node.portal_cycle);
}

#[test]
fn bases_evaluate_returns_map_view_with_coordinates_and_config() {
    let base_yaml = "\
filters:
  and:
    - file.hasTag(\"podróż\")
views:
  - type: map
    name: Mapa podróży
    markerColor: note.kolor
    markerIcon: note.ikona
    defaultZoom: 5
    defaultCenter: [52.0, 19.5]
    order:
      - file.name
      - opis
";
    let (mut shell, _) = open_shell_with_files(&[
        ("Podróże.base", base_yaml),
        (
            "Miejsca/Warszawa.md",
            "---\ntags: [podróż]\ncoordinates: [52.2297, 21.0122]\nkolor: \"#ff7a66\"\nikona: star\nopis: Stolica nad Wisłą\n---\n# Warszawa\n",
        ),
        (
            "Miejsca/Łódź.md",
            "---\ntags: [podróż]\nlatitude: 51.7592\nlongitude: 19.4560\nopis: Ulica Piotrkowska\n---\n# Łódź\n",
        ),
        (
            "Miejsca/BezWspółrzędnych.md",
            "---\ntags: [podróż]\ncoordinates: \"niepoprawne\"\nopis: Brak\n---\n# Bez\n",
        ),
    ]);

    let res: BasesEvaluateResult = serde_json::from_value(
        shell
            .handle_rpc("bases.evaluate", json!({ "path": "Podróże.base" }))
            .expect("bases.evaluate"),
    )
    .expect("deserialize BasesEvaluateResult");

    assert_eq!(res.result.kind, "map");
    assert!(res.result.notice.is_none());
    let cfg = res.result.map_config.as_ref().expect("map_config");
    assert_eq!(cfg.default_zoom, Some(5.0));
    let center = cfg.default_center.expect("default_center");
    assert!((center.lat - 52.0).abs() < 1e-6);
    assert!((center.lon - 19.5).abs() < 1e-6);

    let warszawa = res
        .result
        .rows
        .iter()
        .find(|r| r.path == "Miejsca/Warszawa.md")
        .expect("Warszawa");
    let wc = warszawa.coordinates.expect("Warszawa coordinates");
    assert!((wc.lat - 52.2297).abs() < 1e-6);
    assert!((wc.lon - 21.0122).abs() < 1e-6);
    assert_eq!(warszawa.marker_color.as_deref(), Some("#ff7a66"));
    assert_eq!(warszawa.marker_icon.as_deref(), Some("star"));

    let lodz = res
        .result
        .rows
        .iter()
        .find(|r| r.path == "Miejsca/Łódź.md")
        .expect("Łódź");
    let lc = lodz.coordinates.expect("Łódź coordinates");
    assert!((lc.lat - 51.7592).abs() < 1e-6);
    assert!((lc.lon - 19.456).abs() < 1e-6);

    let bad = res
        .result
        .rows
        .iter()
        .find(|r| r.path == "Miejsca/BezWspółrzędnych.md")
        .expect("BezWspółrzędnych");
    assert!(bad.coordinates.is_none());
}

#[test]
fn canvas_alternate_portal_schema_and_inline_base_map_block_work() {
    let sub = r#"{"nodes":[{"id":"s1","type":"text","text":"Podtablica","x":0,"y":0,"width":180,"height":80}],"edges":[]}"#;
    let main = r#"{"nodes":[{"id":"p1","type":"portal","isPortal":true,"portalToFile":"Sub.canvas","portalId":"pid-1","closed":true,"x":10,"y":20,"width":320,"height":220,"customExt":{"keep":1}}],"edges":[]}"#;
    let note = "---\ntags: [mapa]\n---\n# Podsumowanie\n\n```base\nviews:\n  - type: map\n    name: Miasta\n    coordinates: note.coords\n    order:\n      - file.name\n```\n";
    let city = "---\ntags: [mapa]\ncoords: \"50.0647, 19.9450\"\n---\n# Kraków\n";

    let (mut shell, fs) = open_shell_with_files(&[
        ("Sub.canvas", sub),
        ("Alt.canvas", main),
        ("Podsumowanie.md", note),
        ("Kraków.md", city),
    ]);

    let doc: CanvasDocument = serde_json::from_value(
        shell
            .handle_rpc("canvas.read", json!({ "canvasId": "Alt.canvas" }))
            .expect("canvas.read Alt"),
    )
    .expect("deserialize Alt");
    let portal = doc.nodes[0].portal.as_ref().expect("alt portal");
    assert_eq!(portal.status, CanvasPortalStatus::Ok);
    assert_eq!(portal.portal_id, "pid-1");
    assert!(portal.closed);
    assert_eq!(portal.preview.as_ref().unwrap().node_count, 1);

    let mut moved = doc.clone();
    moved.nodes[0].y = 80.0;
    shell
        .handle_rpc(
            "canvas.save",
            serde_json::to_value(CanvasSaveParams {
                canvas: moved,
                base: None,
                from_view: false,
                vault_path: None,
            })
            .unwrap(),
        )
        .expect("canvas.save Alt");
    let disk = String::from_utf8(fs.file("/vault/Alt.canvas").unwrap()).unwrap();
    assert!(disk.contains("\"type\":\"portal\""));
    assert!(disk.contains("\"isPortal\":true"));
    assert!(disk.contains("\"portalToFile\":\"Sub.canvas\""));
    assert!(disk.contains("\"portalId\":\"pid-1\""));
    assert!(disk.contains("\"closed\":true"));
    assert!(disk.contains("\"customExt\":{\"keep\":1}"));

    let rich: PageRichBlocksResult = serde_json::from_value(
        shell
            .handle_rpc("page.richBlocks", json!({ "pageId": "Podsumowanie.md" }))
            .expect("page.richBlocks"),
    )
    .expect("deserialize richBlocks");
    assert_eq!(rich.bases.len(), 1);
    assert_eq!(rich.bases[0].kind, "map");
    let krakow = rich.bases[0]
        .rows
        .iter()
        .find(|r| r.path == "Kraków.md")
        .expect("Kraków row");
    let c = krakow.coordinates.expect("Kraków coords");
    assert!((c.lat - 50.0647).abs() < 1e-6);
    assert!((c.lon - 19.945).abs() < 1e-6);
}
