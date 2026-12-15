//! Obsidian Advanced Canvas portals (`portal`, `isPortal`, `portalToFile`, `portalId`, `closed`,
//! `interdimensionalEdges`): read-only metadata extraction from a node's preserved [`Origin`]
//! JSON members. Writing the canvas back stays lossless through [`Origin`] and [`Layout`]
//! (`docs/SYNTAX.md` §2 "Canvases").

use std::collections::HashSet;

use crate::canvas::{Canvas, MAX_EDGES, Member, Node};
use crate::json::{JsonKind, JsonValue, parse_json};

const PORTAL_REF_PREFIX: &str = "acportal||";

/// An Advanced Canvas interdimensional edge connecting a node inside a portal
/// (`acportal||<portalId>||<innerNodeId>`, or a bare inner node id declared on a portal node)
/// to a node on the host canvas (or another portal).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InterdimensionalEdge {
    pub id: String,
    /// Host canvas node id of the portal that declared this edge (`""` for top-level edges).
    pub portal_node_id: String,
    pub from_node: String,
    pub to_node: String,
    /// When `from_node` addresses an inner node inside a portal: `(portal_id, inner_node_id)`.
    pub from_portal: Option<(String, String)>,
    /// When `to_node` addresses an inner node inside a portal: `(portal_id, inner_node_id)`.
    pub to_portal: Option<(String, String)>,
    pub from_side: String,
    pub to_side: String,
    pub from_end: String,
    pub to_end: String,
    pub color: String,
    pub label: String,
}

/// Advanced Canvas portal metadata extracted from a [`Node`]'s preserved JSON members.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodePortal {
    pub is_portal: bool,
    /// Target `.canvas` path (`portalToFile` if set and non-empty, otherwise `node.file`).
    pub target_file: String,
    /// Explicit `portalId` if set and non-empty, otherwise `node.id`.
    pub portal_id: String,
    /// Whether the portal is collapsed/closed (`"closed": true`).
    pub closed: bool,
    /// Interdimensional edges stored on this portal node (`interdimensionalEdges`).
    pub interdimensional_edges: Vec<InterdimensionalEdge>,
}

/// Parse an Advanced Canvas portal node reference `"acportal||<portalId>||<innerNodeId>"`
/// into `(portal_id, inner_node_id)`.
pub fn parse_portal_node_ref(node_ref: &str) -> Option<(String, String)> {
    let rest = node_ref.strip_prefix(PORTAL_REF_PREFIX)?;
    let (portal_id, inner_node_id) = rest.split_once("||")?;
    let portal_id = portal_id.trim();
    let inner_node_id = inner_node_id.trim();
    if portal_id.is_empty() || inner_node_id.is_empty() {
        return None;
    }
    Some((portal_id.to_owned(), inner_node_id.to_owned()))
}

fn last_member<'a>(members: &'a [Member], key: &str) -> Option<&'a Member> {
    members.iter().rev().find(|m| m.key == key)
}

fn member_bool(members: &[Member], key: &str) -> Option<bool> {
    let raw = &last_member(members, key)?.value;
    let parsed = parse_json(raw).ok()?;
    (parsed.root.kind == JsonKind::Bool).then_some(parsed.root.boolean)
}

fn member_string(members: &[Member], key: &str) -> Option<String> {
    let raw = &last_member(members, key)?.value;
    let parsed = parse_json(raw).ok()?;
    if parsed.root.is_string() {
        Some(parsed.root.string)
    } else if parsed.root.is_number() {
        Some(raw[parsed.root.from..parsed.root.to].to_owned())
    } else {
        None
    }
}

fn json_string_or_number(v: &JsonValue, raw: &str) -> String {
    if v.is_string() {
        v.string.clone()
    } else if v.is_number() {
        raw[v.from..v.to].to_owned()
    } else {
        String::new()
    }
}

fn edge_str(obj: &JsonValue, raw: &str, key: &str) -> String {
    obj.member(key)
        .map(|m| json_string_or_number(&m.value, raw))
        .unwrap_or_default()
}

fn parse_interdimensional_edges(
    members: &[Member],
    portal_node_id: &str,
) -> Vec<InterdimensionalEdge> {
    let Some(member) = last_member(members, "interdimensionalEdges") else {
        return Vec::new();
    };
    let Ok(doc) = parse_json(&member.value) else {
        return Vec::new();
    };
    if !doc.root.is_array() {
        return Vec::new();
    }
    let raw = member.value.as_str();
    let mut out = Vec::new();
    for (idx, item) in doc.root.items.iter().enumerate() {
        if out.len() >= MAX_EDGES {
            break;
        }
        if !item.is_object() {
            continue;
        }
        let from_node = edge_str(item, raw, "fromNode");
        let to_node = edge_str(item, raw, "toNode");
        if from_node.trim().is_empty() || to_node.trim().is_empty() {
            continue;
        }
        let mut id = edge_str(item, raw, "id");
        if id.trim().is_empty() {
            let seed = format!("ac-iedge:{portal_node_id}:{idx}:{from_node}->{to_node}");
            id = brulion_text::fnv1a64_hex(seed.as_bytes());
        }
        let explicit_from_portal = edge_str(item, raw, "fromPortalId");
        let explicit_to_portal = edge_str(item, raw, "toPortalId");
        let from_portal = parse_portal_node_ref(&from_node).or_else(|| {
            (!explicit_from_portal.trim().is_empty())
                .then(|| (explicit_from_portal.trim().to_owned(), from_node.clone()))
        });
        let to_portal = parse_portal_node_ref(&to_node).or_else(|| {
            (!explicit_to_portal.trim().is_empty())
                .then(|| (explicit_to_portal.trim().to_owned(), to_node.clone()))
        });
        out.push(InterdimensionalEdge {
            id,
            portal_node_id: portal_node_id.to_owned(),
            from_node,
            to_node,
            from_portal,
            to_portal,
            from_side: edge_str(item, raw, "fromSide"),
            to_side: edge_str(item, raw, "toSide"),
            from_end: edge_str(item, raw, "fromEnd"),
            to_end: edge_str(item, raw, "toEnd"),
            color: edge_str(item, raw, "color"),
            label: edge_str(item, raw, "label"),
        });
    }
    out
}

/// Extract Advanced Canvas portal metadata from `node`, or `None` if `node` is not a portal.
///
/// Recognizes standard Advanced Canvas `"portal": true`, legacy/runtime `"isPortal": true`,
/// `"portalToFile": "…"`, and custom `"type": "portal"` nodes.
pub fn node_portal(node: &Node) -> Option<NodePortal> {
    let members = node.origin.as_deref().map(|o| o.members.as_slice());
    let flag_portal = members
        .and_then(|m| member_bool(m, "portal"))
        .unwrap_or(false);
    let flag_is_portal = members
        .and_then(|m| member_bool(m, "isPortal"))
        .unwrap_or(false);
    let portal_to_file = members
        .and_then(|m| member_string(m, "portalToFile"))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let is_portal_type = node.r#type.eq_ignore_ascii_case("portal");

    let is_portal = flag_portal || flag_is_portal || portal_to_file.is_some() || is_portal_type;
    if !is_portal {
        return None;
    }

    let target_file = portal_to_file.unwrap_or_else(|| node.file.trim().to_owned());
    let portal_id = members
        .and_then(|m| member_string(m, "portalId"))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| node.id.clone());
    let closed = members
        .and_then(|m| member_bool(m, "closed"))
        .unwrap_or(false);
    let interdimensional_edges = members
        .map(|m| parse_interdimensional_edges(m, &node.id))
        .unwrap_or_default();

    Some(NodePortal {
        is_portal: true,
        target_file,
        portal_id,
        closed,
        interdimensional_edges,
    })
}

/// Collect all interdimensional edges of `canvas`: edges stored in portal nodes'
/// `interdimensionalEdges` arrays as well as any top-level `canvas.edges` referencing an
/// `acportal||<portalId>||<innerNodeId>` endpoint.
pub fn canvas_interdimensional_edges(canvas: &Canvas) -> Vec<InterdimensionalEdge> {
    let host_ids: HashSet<&str> = canvas.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut out = Vec::new();

    for node in &canvas.nodes {
        let Some(portal) = node_portal(node) else {
            continue;
        };
        for mut edge in portal.interdimensional_edges {
            if out.len() >= MAX_EDGES {
                return out;
            }
            // If neither endpoint used the `acportal||` prefix, infer which side belongs to this
            // portal when one side is a host node and the other is not.
            if edge.from_portal.is_none() && edge.to_portal.is_none() {
                let from_in_host = host_ids.contains(edge.from_node.as_str());
                let to_in_host = host_ids.contains(edge.to_node.as_str());
                if !from_in_host && to_in_host {
                    edge.from_portal = Some((portal.portal_id.clone(), edge.from_node.clone()));
                } else if from_in_host && !to_in_host {
                    edge.to_portal = Some((portal.portal_id.clone(), edge.to_node.clone()));
                }
            }
            if seen_ids.insert(edge.id.clone()) {
                out.push(edge);
            }
        }
    }

    for e in &canvas.edges {
        if out.len() >= MAX_EDGES {
            break;
        }
        let from_portal = parse_portal_node_ref(&e.from_node);
        let to_portal = parse_portal_node_ref(&e.to_node);
        if from_portal.is_none() && to_portal.is_none() {
            continue;
        }
        let id = if e.id.is_empty() {
            let seed = format!("ac-top-iedge:{}->{}", e.from_node, e.to_node);
            brulion_text::fnv1a64_hex(seed.as_bytes())
        } else {
            e.id.clone()
        };
        if seen_ids.insert(id.clone()) {
            out.push(InterdimensionalEdge {
                id,
                portal_node_id: String::new(),
                from_node: e.from_node.clone(),
                to_node: e.to_node.clone(),
                from_portal,
                to_portal,
                from_side: e.from_side.clone(),
                to_side: e.to_side.clone(),
                from_end: e.from_end.clone(),
                to_end: e.to_end.clone(),
                color: e.color.clone(),
                label: e.label.clone(),
            });
        }
    }

    out
}
