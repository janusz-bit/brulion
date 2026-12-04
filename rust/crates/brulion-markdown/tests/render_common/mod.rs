//! The render-parity check (`tests/core/markdown/renderparity.cpp`): every rendering a renderer
//! test makes goes through [`render`] / [`render_block`], which also render it with
//! `render_runs` / `render_block_runs` and check that `runs_to_html` gives exactly the same HTML
//! back (or the HTML is marked not valid and then not drawable), that the traced HTML is the HTML,
//! that the source map does not change the text and stays inside the text and the display, and
//! that the runs stay inside the display. A failure panics with the input.
#![allow(dead_code)]

use brulion_markdown::{
    BlockKind, InlineRenderer, RenderedText, rendered_text_from_html, runs_to_html,
};

/// The parity problems of one rendering ("" none).
pub fn parity_problems(
    renderer: &InlineRenderer<'_>,
    text: &str,
    kind: Option<BlockKind>,
    html: &str,
) -> Vec<String> {
    let traced = match kind {
        Some(kind) => renderer.render_block_traced(text, kind),
        None => renderer.render_traced(text),
    };
    let runs: RenderedText = match kind {
        Some(kind) => renderer.render_block_runs(text, kind),
        None => renderer.render_runs(text),
    };
    let mut problems = Vec::new();
    if traced.html != html {
        problems.push(format!("traced HTML differs: {}", traced.html));
    }
    let back = runs_to_html(&runs);
    if runs.valid && back != html {
        problems.push(format!("runs_to_html differs: {back}"));
    }
    if !runs.valid && runs.drawable {
        problems.push("not valid but drawable".into());
    }
    if rendered_text_from_html(html, &[]).text != runs.text {
        problems.push("the source map changes the text".into());
    }
    let mut last_display = 0;
    for s in &runs.source {
        if s.display_from < last_display
            || s.display_to > runs.text.len()
            || s.display_from >= s.display_to
            || s.source_to > text.len()
            || s.source_from > s.source_to
            || !runs.text.is_char_boundary(s.display_from)
            || !runs.text.is_char_boundary(s.display_to)
        {
            problems.push(format!(
                "bad source segment {}-{} -> {}-{}",
                s.display_from, s.display_to, s.source_from, s.source_to
            ));
            break;
        }
        last_display = s.display_to;
    }
    for r in &runs.runs {
        if r.to > runs.text.len() || r.from >= r.to {
            problems.push("bad run".into());
            break;
        }
    }
    problems
}

/// Panics when the rendering of `text` breaks parity.
pub fn check_parity(
    renderer: &InlineRenderer<'_>,
    text: &str,
    kind: Option<BlockKind>,
    html: &str,
) {
    let problems = parity_problems(renderer, text, kind, html);
    assert!(
        problems.is_empty(),
        "render parity: input (kind {kind:?}): {text:?}\n  html: {html}\n  {}",
        problems.join("\n  ")
    );
}

/// `renderer.render(text)`, parity checked.
pub fn render(renderer: &InlineRenderer<'_>, text: &str) -> String {
    let html = renderer.render(text);
    check_parity(renderer, text, None, &html);
    html
}

/// `renderer.render_block(body, kind)`, parity checked.
pub fn render_block(renderer: &InlineRenderer<'_>, body: &str, kind: BlockKind) -> String {
    let html = renderer.render_block(body, kind);
    check_parity(renderer, body, Some(kind), &html);
    html
}
