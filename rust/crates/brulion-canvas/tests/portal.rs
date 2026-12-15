//! Tests for Obsidian Advanced Canvas portal extraction, interdimensional edges, and lossless
//! round-trip serialization of all portal and unknown JSON fields.

use std::collections::HashSet;

use brulion_canvas::*;
use brulion_qt::geom::Point;

fn set(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn parses_standard_portal_and_interdimensional_edges() {
    let raw = r#"{"nodes":[{"id":"p1","type":"file","file":"Plany/Kuchnia.canvas","portal":true,"x":0,"y":0,"width":520,"height":340,"interdimensionalEdges":[{"id":"ie1","fromNode":"acportal||p1||k1","fromSide":"right","toNode":"n2","toSide":"left","color":"4","label":"materiały — żółć"}]},{"id":"n2","type":"text","text":"Lista zakupów","x":620,"y":40,"width":220,"height":100}],"edges":[]}"#;
    let c = read_canvas(raw).expect("valid canvas");

    let p = node_portal(&c.nodes[0]).expect("portal node");
    assert!(p.is_portal);
    assert_eq!(p.target_file, "Plany/Kuchnia.canvas");
    assert_eq!(p.portal_id, "p1");
    assert!(!p.closed);
    assert_eq!(p.interdimensional_edges.len(), 1);

    let ie = &p.interdimensional_edges[0];
    assert_eq!(ie.id, "ie1");
    assert_eq!(ie.portal_node_id, "p1");
    assert_eq!(ie.from_portal, Some(("p1".into(), "k1".into())));
    assert_eq!(ie.to_portal, None);
    assert_eq!(ie.to_node, "n2");
    assert_eq!(ie.from_side, "right");
    assert_eq!(ie.to_side, "left");
    assert_eq!(ie.color, "4");
    assert_eq!(ie.label, "materiały — żółć");

    assert!(node_portal(&c.nodes[1]).is_none());

    let all_edges = canvas_interdimensional_edges(&c);
    assert_eq!(all_edges.len(), 1);
    assert_eq!(all_edges[0].id, "ie1");
}

#[test]
fn parses_is_portal_portal_to_file_portal_id_and_closed() {
    let raw = r#"{"nodes":[{"id":"node-a","type":"file","file":"Fallback.canvas","isPortal":true,"portalToFile":"Podtablice/Łódź.canvas","portalId":"custom-portal-9","closed":true,"x":10,"y":20,"width":400,"height":300,"interdimensionalEdges":[{"fromNode":"inner-1","toNode":"host-1","label":"bez prefiksu"}]},{"id":"host-1","type":"text","text":"Host","x":500,"y":20,"width":200,"height":80}],"edges":[{"id":"top-ie","fromNode":"host-1","toNode":"acportal||custom-portal-9||inner-2","label":"górna"}]}"#;
    let c = read_canvas(raw).expect("valid canvas");

    let p = node_portal(&c.nodes[0]).expect("portal node");
    assert!(p.is_portal);
    assert_eq!(p.target_file, "Podtablice/Łódź.canvas");
    assert_eq!(p.portal_id, "custom-portal-9");
    assert!(p.closed);

    let all = canvas_interdimensional_edges(&c);
    assert_eq!(all.len(), 2);
    // Bare inner node id inferred against host_ids
    assert_eq!(
        all[0].from_portal,
        Some(("custom-portal-9".into(), "inner-1".into()))
    );
    assert_eq!(all[0].to_portal, None);
    assert!(!all[0].id.is_empty());
    // Top-level acportal|| edge collected too
    assert_eq!(all[1].id, "top-ie");
    assert_eq!(
        all[1].to_portal,
        Some(("custom-portal-9".into(), "inner-2".into()))
    );
}

#[test]
fn ignores_non_portal_and_malformed_interdimensional_edges() {
    let raw = r#"{"nodes":[{"id":"f1","type":"file","file":"Other.canvas","portal":false,"isPortal":false,"x":0,"y":0,"width":300,"height":200},{"id":"p2","type":"file","file":"Real.canvas","portal":true,"x":350,"y":0,"width":300,"height":200,"interdimensionalEdges":"not-an-array"},{"id":"p3","type":"file","file":"Real2.canvas","portal":true,"x":700,"y":0,"width":300,"height":200,"interdimensionalEdges":[123,{"id":"missing-ends"},{"id":"ok","fromNode":"acportal||p3||x","toNode":"f1"}]}],"edges":[]}"#;
    let c = read_canvas(raw).expect("valid canvas");

    assert!(node_portal(&c.nodes[0]).is_none());
    let p2 = node_portal(&c.nodes[1]).expect("p2 is portal");
    assert!(p2.interdimensional_edges.is_empty());

    let p3 = node_portal(&c.nodes[2]).expect("p3 is portal");
    assert_eq!(p3.interdimensional_edges.len(), 1);
    assert_eq!(p3.interdimensional_edges[0].id, "ok");

    assert_eq!(
        parse_portal_node_ref("acportal||p1||k1"),
        Some(("p1".into(), "k1".into()))
    );
    assert_eq!(
        parse_portal_node_ref("acportal||p1||acportal||p2||k2"),
        Some(("p1".into(), "acportal||p2||k2".into()))
    );
    assert_eq!(parse_portal_node_ref("acportal||||k1"), None);
    assert_eq!(parse_portal_node_ref("acportal||p1||"), None);
    assert_eq!(parse_portal_node_ref("plain-node"), None);
}

#[test]
fn lossless_round_trip_preserves_advanced_canvas_portal_and_unknown_fields() {
    let raw = "{\n\t\"metadata\":{\"advancedCanvas\":true,\"version\":\"1.0\"},\n\t\"nodes\":[\n\t\t{\"id\":\"p1\",\"type\":\"file\",\"file\":\"Plany/Kuchnia.canvas\",\"portal\":true,\"isPortal\":true,\"portalToFile\":\"Plany/Kuchnia.canvas\",\"portalId\":\"pid-1\",\"closed\":false,\"styleAttributes\":{\"shape\":\"pill\",\"border\":\"dashed\"},\"x\":10,\"y\":20,\"width\":480,\"height\":320,\"interdimensionalEdges\":[{\"id\":\"e1\",\"fromNode\":\"acportal||pid-1||k1\",\"fromSide\":\"right\",\"toNode\":\"n2\",\"toSide\":\"left\",\"customMeta\":42}],\"zIndex\":7},\n\t\t{\"id\":\"n2\",\"type\":\"text\",\"text\":\"Notatka\",\"x\":600,\"y\":40,\"width\":220,\"height\":100}\n\t],\n\t\"edges\":[]\n}\n";
    let c = read_canvas(raw).expect("valid canvas");
    assert_eq!(write_canvas(&c), raw);

    // Move portal node + edit sibling card text + recolor: all Advanced Canvas & unknown fields survive
    let edited = move_nodes(c, &set(&["p1"]), Point::new(30.0, -10.0));
    let edited = set_node_text(edited, "n2", "Zażółć gęślą jaźń");
    let edited = set_color(edited, &set(&["p1"]), &HashSet::new(), "6");
    let written = write_canvas(&edited);

    assert!(written.contains("\"metadata\":{\"advancedCanvas\":true,\"version\":\"1.0\"}"));
    assert!(written.contains("\"portal\":true"));
    assert!(written.contains("\"isPortal\":true"));
    assert!(written.contains("\"portalToFile\":\"Plany/Kuchnia.canvas\""));
    assert!(written.contains("\"portalId\":\"pid-1\""));
    assert!(written.contains("\"closed\":false"));
    assert!(written.contains("\"styleAttributes\":{\"shape\":\"pill\",\"border\":\"dashed\"}"));
    assert!(written.contains("\"interdimensionalEdges\":[{\"id\":\"e1\",\"fromNode\":\"acportal||pid-1||k1\",\"fromSide\":\"right\",\"toNode\":\"n2\",\"toSide\":\"left\",\"customMeta\":42}]"));
    assert!(written.contains("\"zIndex\":7"));
    assert!(written.contains("\"x\":40,\"y\":10"));
    assert!(written.contains("\"color\":\"6\""));
    assert!(written.contains("Zażółć gęślą jaźń"));

    // Reading written output parses back identically
    let reparsed = read_canvas(&written).expect("reparsed");
    let p = node_portal(reparsed.node("p1").expect("p1")).expect("portal");
    assert_eq!(p.portal_id, "pid-1");
    assert_eq!(p.target_file, "Plany/Kuchnia.canvas");
    assert_eq!(p.interdimensional_edges.len(), 1);
}
