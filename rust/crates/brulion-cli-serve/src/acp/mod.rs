//! ACP server, stdio agent, trust, device relay, PTY terminals, and usage subsystems
//! (`src/cli/acp*.{h,cpp}`).

use brulion_qtjson::Object;

use crate::http::Response;

pub mod agent;
pub mod devices;
pub mod host;
pub mod terminals;
pub mod trust;
pub mod usage;
pub mod worktree_asks;

/// Builds a JSON error response matching `brulion::cli::apiError`:
/// `{"error": {"code": <code>, "message": <message>}}`.
pub fn api_error(status: u16, code: &str, message: &str) -> Response {
    let mut inner = Object::new();
    inner.insert("code", code);
    inner.insert("message", message);
    let mut body = Object::new();
    body.insert("error", inner);
    Response::json(status, &body)
}
