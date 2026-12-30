//! Picture occlusion cards (`docs/SYNTAX.md` §15 "Picture occlusion cards"): a picture embedded
//! alone on its line in a deck note and, in its paragraph, one `%%occlusion …%%` line per mask —
//! `%%occlusion <group> <x> <y> <width> <height>[;;<label>[;;<hint>]]%%`, the four numbers per cent
//! of the picture's width and height. One card per group.
//!
//! The same reading and writing as `brulion-app-shell`'s `study.rs` (the app's Flashcards view),
//! so the plugin and the app make the same cards of a note and the same edits to it.

use std::collections::HashSet;

/// The highest group number (as numbered clozes).
pub const MAX_GROUP: u32 = 100;
/// The most masks one picture keeps.
pub const MAX_MASKS: usize = 200;
/// The most pictures `due` lists for the occlusion editor.
pub const MAX_OCCLUSION_IMAGES: usize = 1000;
/// 100 % in the units masks are kept in (hundredths of a per cent).
pub const FULL: u32 = 10_000;
const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif"];

/// One mask: its group, its rectangle in hundredths of a per cent of the picture, its label
/// (the answer) and hint.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mask {
    pub group: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub label: String,
    pub hint: String,
}

fn is_image_target(target: &str) -> bool {
    let t = target.trim();
    // A picture in the notebook only: no scheme (`https:`, `data:`, `javascript:`).
    if t.is_empty() || t.contains(':') {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or("");
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| IMAGE_EXTENSIONS.contains(&ext))
}

/// The picture a line embeds when the line is nothing but one embed of a picture in the
/// notebook — `![[Serce.png]]`, `![[Serce.png|300]]`, `![serce](Obrazy/Serce.png)` — as the
/// link is written (a wiki link's part before `|`); `None` otherwise (a web address too).
pub fn image_of_line(line: &str) -> Option<String> {
    let t = line.trim().trim_start_matches('\u{feff}').trim();
    if let Some(inner) = t.strip_prefix("![[").and_then(|r| r.strip_suffix("]]")) {
        if inner.contains("[[") || inner.contains("]]") {
            return None;
        }
        let target = inner.split('|').next().unwrap_or("").trim();
        return is_image_target(target).then(|| target.to_string());
    }
    let rest = t.strip_prefix("![")?;
    let close = rest.find("](")?;
    if rest[..close].contains(']') {
        return None;
    }
    let inner = rest[close + 2..].strip_suffix(')')?;
    let inner = inner.trim();
    let target = if let Some(angled) = inner.strip_prefix('<') {
        angled.split_once('>')?.0.trim()
    } else {
        inner.split_whitespace().next().unwrap_or("")
    };
    is_image_target(target).then(|| target.to_string())
}

/// A per cent with up to two decimals (`12`, `12.5`, `12.25`) in hundredths; `None` past 100.
fn percent(text: &str) -> Option<u32> {
    let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() && frac.is_empty()
        || whole.len() > 3
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
        || text.ends_with('.')
    {
        return None;
    }
    let w: u32 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let digits: Vec<u32> = frac.bytes().map(|b| u32::from(b - b'0')).collect();
    let mut hundredths =
        digits.first().copied().unwrap_or(0) * 10 + digits.get(1).copied().unwrap_or(0);
    if digits.get(2).copied().unwrap_or(0) >= 5 {
        hundredths += 1;
    }
    let v = w * 100 + hundredths;
    (v <= FULL).then_some(v)
}

/// The text of a mask line without a scheduling comment after it.
fn without_comment(line: &str) -> (&str, Option<&str>) {
    if let Some(at) = line.find("<!--SR:")
        && line[at..].contains("-->")
    {
        let end = at + line[at..].find("-->").unwrap_or(0) + 3;
        if line[end..].trim().is_empty() {
            return (line[..at].trim_end(), Some(&line[at..end]));
        }
    }
    (line, None)
}

/// A mask line's mask: the line holds `%%occlusion …%%` alone (a scheduling comment may
/// follow it).
pub fn mask_of_line(line: &str) -> Option<Mask> {
    let (text, _) = without_comment(line);
    let inner = text
        .trim()
        .strip_prefix("%%occlusion")?
        .strip_suffix("%%")?;
    if !inner.starts_with([' ', '\t']) || inner.contains("%%") {
        return None;
    }
    let mut parts = inner.splitn(3, ";;");
    let spec = parts.next().unwrap_or("");
    let label = parts.next().unwrap_or("").trim().to_string();
    let hint = parts.next().unwrap_or("").trim().to_string();
    let fields: Vec<&str> = spec.split_whitespace().collect();
    if fields.len() != 5 {
        return None;
    }
    let group: u32 = fields[0]
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| fields[0].parse().ok())??;
    if !(1..=MAX_GROUP).contains(&group) {
        return None;
    }
    let x = percent(fields[1])?;
    let y = percent(fields[2])?;
    let width = percent(fields[3])?;
    let height = percent(fields[4])?;
    if width == 0 || height == 0 || x >= FULL || y >= FULL {
        return None;
    }
    Some(Mask {
        group,
        x,
        y,
        width: width.min(FULL - x),
        height: height.min(FULL - y),
        label,
        hint,
    })
}

fn format_percent(v: u32) -> String {
    let whole = v / 100;
    let frac = v % 100;
    if frac == 0 {
        whole.to_string()
    } else if frac.is_multiple_of(10) {
        format!("{whole}.{}", frac / 10)
    } else {
        format!("{whole}.{frac:02}")
    }
}

/// A label or a hint as it can stand in a mask line: one line, no `;;` or `%%`.
pub fn clean_text(text: &str) -> String {
    let one_line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut s = one_line.trim().to_string();
    while s.contains(";;") {
        s = s.replace(";;", ";");
    }
    while s.contains("%%") {
        s = s.replace("%%", "%");
    }
    while s.contains("<!--") {
        s = s.replace("<!--", "<!-");
    }
    s.trim().to_string()
}

/// A mask as its line (numbers kept in range, the texts cleaned).
pub fn mask_line(m: &Mask) -> String {
    let m = normalized(m);
    let mut out = format!(
        "%%occlusion {} {} {} {} {}",
        m.group,
        format_percent(m.x),
        format_percent(m.y),
        format_percent(m.width),
        format_percent(m.height)
    );
    if !m.label.is_empty() || !m.hint.is_empty() {
        out.push_str(";;");
        out.push_str(&m.label);
    }
    if !m.hint.is_empty() {
        out.push_str(";;");
        out.push_str(&m.hint);
    }
    out.push_str("%%");
    out
}

/// `m` with its numbers in range and its texts cleaned.
pub fn normalized(m: &Mask) -> Mask {
    let x = m.x.min(FULL - 1);
    let y = m.y.min(FULL - 1);
    Mask {
        group: m.group.clamp(1, MAX_GROUP),
        x,
        y,
        width: m.width.clamp(1, FULL - x),
        height: m.height.clamp(1, FULL - y),
        label: clean_text(&m.label),
        hint: clean_text(&m.hint),
    }
}

/// The groups of `masks`, ascending (a card each, in this order).
pub fn groups(masks: &[Mask]) -> Vec<u32> {
    let mut g: Vec<u32> = masks.iter().map(|m| m.group).collect();
    g.sort_unstable();
    g.dedup();
    g
}

/// A note's lines with their line endings (`\n`, `\r\n`, none for a last line without one).
fn lines_with_endings(content: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = content;
    while !rest.is_empty() {
        match rest.find('\n') {
            Some(at) => {
                let (line, eol) = if at > 0 && rest.as_bytes()[at - 1] == b'\r' {
                    (&rest[..at - 1], &rest[at - 1..=at])
                } else {
                    (&rest[..at], &rest[at..=at])
                };
                out.push((line, eol));
                rest = &rest[at + 1..];
            }
            None => {
                out.push((rest, ""));
                rest = "";
            }
        }
    }
    out
}

/// The masks of the picture on line `image_line` (0-based): the mask lines of its paragraph after it.
pub fn masks_after(lines: &[&str], image_line: usize) -> Vec<Mask> {
    let mut out = Vec::new();
    for line in lines.iter().skip(image_line + 1) {
        if line.trim().is_empty() {
            break;
        }
        if let Some(m) = mask_of_line(line) {
            out.push(m);
        }
    }
    out
}

#[derive(Clone, Copy)]
struct FenceOpen {
    marker: char,
    length: usize,
}

/// Detects a Markdown fenced code block opener, skipping leading whitespace and blockquote/list prefixes
/// (matching `brulion-app-shell`'s `rich_blocks::fence_open`).
fn fence_open(line: &str) -> Option<FenceOpen> {
    let mut i = 0;
    let bytes = line.as_bytes();
    let skip_ws = |idx: &mut usize| {
        while *idx < bytes.len() && (bytes[*idx] == b' ' || bytes[*idx] == b'\t') {
            *idx += 1;
        }
    };
    skip_ws(&mut i);
    while i < bytes.len() && bytes[i] == b'>' {
        i += 1;
        skip_ws(&mut i);
    }
    if let Some(rest) = line.get(i..) {
        if rest.starts_with("- ") || rest.starts_with("* ") || rest.starts_with("+ ") {
            i += 2;
            skip_ws(&mut i);
        } else {
            let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits > 0
                && matches!(rest.as_bytes().get(digits), Some(b'.' | b')'))
                && rest.as_bytes().get(digits + 1) == Some(&b' ')
            {
                i += digits + 2;
                skip_ws(&mut i);
            }
        }
    }
    let tail = line.get(i..)?;
    let fence_char = tail.chars().next().filter(|&c| c == '`' || c == '~')?;
    let run = tail.bytes().take_while(|&b| b == fence_char as u8).count();
    if run < 3 {
        return None;
    }
    let info = tail[run..].trim();
    if fence_char == '`' && info.contains('`') {
        return None;
    }
    Some(FenceOpen {
        marker: fence_char,
        length: run,
    })
}

fn is_fence_close(line: &str, open: FenceOpen) -> bool {
    let t = line.trim();
    t.len() >= open.length && t.len() >= 3 && t.chars().all(|c| c == open.marker)
}

/// The pictures alone on their lines in a deck note (outside fenced code, HTML comments and
/// 0-based `skip` lines such as Logseq `#card` blocks), with the masks after each.
/// Matches `brulion-app-shell`'s `study::collect_note_images`.
pub fn collect_note_images(
    lines: &[&str],
    from: usize,
    skip: &HashSet<usize>,
    out: &mut Vec<(usize, String, Vec<Mask>)>,
) {
    let mut i = from;
    while i < lines.len() {
        let line = lines[i];
        if let Some(open) = fence_open(line) {
            i += 1;
            while i < lines.len() && !is_fence_close(lines[i], open) {
                i += 1;
            }
            i += 1;
            continue;
        }
        let trimmed = line.trim();
        if trimmed.starts_with("<!--") && !trimmed.starts_with("<!--SR:") {
            while i < lines.len() && !lines[i].contains("-->") {
                i += 1;
            }
            i += 1;
            continue;
        }
        if !skip.contains(&i)
            && let Some(image) = image_of_line(line)
        {
            out.push((i, image, masks_after(lines, i)));
        }
        i += 1;
    }
}

/// `content` with the masks of the picture on line `image_line` (0-based) replaced by
/// `masks`: its paragraph's mask lines go, the new ones take the first one's place (or follow
/// the picture). A mask equal to the one already in its place keeps its line as written; a
/// scheduling comment of the mask lines moves to the last new one (and goes with the last
/// mask). Every other byte — other lines, the line endings (CRLF stays), a BOM, a missing last
/// line break — stays. `Err` when the line is no longer that picture.
pub fn with_masks(
    content: &str,
    image_line: usize,
    image: &str,
    masks: &[Mask],
) -> Result<String, String> {
    if masks.len() > MAX_MASKS {
        return Err(format!("At most {MAX_MASKS} masks a picture"));
    }
    let parts = lines_with_endings(content);
    let Some((line, _)) = parts.get(image_line) else {
        return Err("The picture is no longer in the note".to_string());
    };
    if image_of_line(line).as_deref() != Some(image.trim()) {
        return Err("The picture is no longer on that line of the note".to_string());
    }
    let eol = match parts[image_line].1 {
        "" => parts
            .iter()
            .map(|(_, e)| *e)
            .find(|e| !e.is_empty())
            .unwrap_or("\n"),
        e => e,
    };
    let mut old: Vec<usize> = Vec::new();
    let mut comment: Option<String> = None;
    for (idx, (text, _)) in parts.iter().enumerate().skip(image_line + 1) {
        if text.trim().is_empty() {
            break;
        }
        if mask_of_line(text).is_some() {
            old.push(idx);
            if comment.is_none() {
                comment = without_comment(text).1.map(str::to_string);
            }
        }
    }
    let final_eol = parts.last().map_or("", |(_, e)| *e);
    let mut new_lines: Vec<String> = masks
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let m = normalized(m);
            match old.get(i) {
                Some(&idx) if mask_of_line(parts[idx].0).as_ref() == Some(&m) => {
                    without_comment(parts[idx].0).0.to_string()
                }
                _ => mask_line(&m),
            }
        })
        .collect();
    if let (Some(c), Some(last)) = (comment, new_lines.last_mut()) {
        last.push(' ');
        last.push_str(&c);
    }
    let insert_at = old.first().copied().unwrap_or(image_line + 1);
    let mut out: Vec<(String, String)> = parts
        .iter()
        .map(|(t, e)| ((*t).to_string(), (*e).to_string()))
        .collect();
    for &idx in old.iter().rev() {
        out.remove(idx);
    }
    for (k, text) in new_lines.into_iter().enumerate() {
        out.insert(insert_at + k, (text, eol.to_string()));
    }
    let count = out.len();
    for (idx, (_, e)) in out.iter_mut().enumerate() {
        if idx + 1 == count {
            *e = final_eol.to_string();
        } else if e.is_empty() {
            *e = eol.to_string();
        }
    }
    let mut text = String::with_capacity(content.len() + 64);
    for (t, e) in out {
        text.push_str(&t);
        text.push_str(&e);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(group: u32, x: u32, y: u32, w: u32, h: u32, label: &str) -> Mask {
        Mask {
            group,
            x,
            y,
            width: w,
            height: h,
            label: label.to_string(),
            hint: String::new(),
        }
    }

    // ---- Picture occlusion --------------------------------------------------------------------

    #[test]
    fn a_picture_alone_on_its_line_is_an_image_of_the_notebook_only() {
        assert_eq!(
            image_of_line("![[Serce człowieka.png]]").as_deref(),
            Some("Serce człowieka.png")
        );
        assert_eq!(
            image_of_line("  ![[Obrazy/Płuca.JPG|300]]  ").as_deref(),
            Some("Obrazy/Płuca.JPG")
        );
        assert_eq!(
            image_of_line("![serce](Obrazy/Serce.webp)").as_deref(),
            Some("Obrazy/Serce.webp")
        );
        assert_eq!(
            image_of_line("![serce](<Obrazy/Żółw morski.png> \"tytuł\")").as_deref(),
            Some("Obrazy/Żółw morski.png")
        );
        for none in [
            "![[Notatka]]",
            "![[plik.pdf]]",
            "![x](https://example.com/a.png)",
            "![x](data:image/png;base64,AAAA)",
            "![x](javascript:alert(1).png)",
            "Tekst ![[a.png]]",
            "![[a.png]] tekst",
            "[[a.png]]",
            "",
        ] {
            assert_eq!(image_of_line(none), None, "{none}");
        }
    }

    #[test]
    fn a_mask_line_is_read_with_its_group_rectangle_label_and_hint() {
        let m = mask_of_line("%%occlusion 2 12.5 30 20 8.25;;Lewa komora;;pompuje%%").unwrap();
        assert_eq!(
            m,
            Mask {
                group: 2,
                x: 1250,
                y: 3000,
                width: 2000,
                height: 825,
                label: "Lewa komora".into(),
                hint: "pompuje".into(),
            }
        );
        // A scheduling comment after it; a rectangle past the edge is cut at it.
        let m = mask_of_line("  %%occlusion 1 90 0 30 5%% <!--SR:!2026-12-01,3,250-->").unwrap();
        assert_eq!((m.x, m.width, m.label.as_str()), (9000, 1000, ""));
        for none in [
            "%%occlusion 0 1 1 1 1%%",
            "%%occlusion 101 1 1 1 1%%",
            "%%occlusion 1 1 1 1%%",
            "%%occlusion 1 1 1 0 5%%",
            "%%occlusion 1 100 1 5 5%%",
            "%%occlusion 1 -1 1 5 5%%",
            "%%occlusion 1 1,5 1 5 5%%",
            "%%occlusion 1 101 1 5 5%%",
            "%%occlusionx 1 1 1 5 5%%",
            "%%occlusion 1 1 1 5 5",
            "- %%occlusion 1 1 1 5 5%%",
            "%%occlusion 1 1 1 5 5%% tekst",
        ] {
            assert_eq!(mask_of_line(none), None, "{none}");
        }
    }

    #[test]
    fn a_mask_is_written_back_as_it_is_read() {
        let m = Mask {
            group: 3,
            x: 1250,
            y: 5,
            width: 2001,
            height: 10_000,
            label: "Prawy;;przedsionek %%".into(),
            hint: "ząb\nkolano".into(),
        };
        let line = mask_line(&m);
        assert_eq!(
            line,
            "%%occlusion 3 12.5 0.05 20.01 99.95;;Prawy;przedsionek %;;ząb kolano%%"
        );
        let back = mask_of_line(&line).unwrap();
        assert_eq!(back.label, "Prawy;przedsionek %");
        assert_eq!(back.height, 9995);
        assert_eq!(
            mask_line(&mask(1, 0, 0, 100, 100, "")),
            "%%occlusion 1 0 0 1 1%%"
        );
    }

    #[test]
    fn masks_replace_only_their_lines_keeping_crlf_bom_and_other_bytes() {
        let note = "\u{feff}#fiszki\r\n\r\nSerce — budowa\r\n![[Serce.png]]\r\n%%occlusion 1 10.50 10 5 5;;Aorta%%\r\n%%occlusion 2 50 50 10 10;;Komora%% <!--SR:!fsrs,2026-12-20T08:00:00.000Z,3,3.17,5.28,2,4,0,0,2026-12-17T08:00:00.000Z-->\r\n\r\nżółw::turtle\r\n";
        // The first mask kept as written (`10.50`), the second moved, a third added.
        let out = with_masks(
            note,
            3,
            "Serce.png",
            &[
                mask(1, 1050, 1000, 500, 500, "Aorta"),
                mask(2, 5100, 5000, 1000, 1000, "Komora"),
                mask(3, 0, 0, 2000, 2000, "Przedsionek"),
            ],
        )
        .unwrap();
        assert_eq!(
            out,
            "\u{feff}#fiszki\r\n\r\nSerce — budowa\r\n![[Serce.png]]\r\n%%occlusion 1 10.50 10 5 5;;Aorta%%\r\n%%occlusion 2 51 50 10 10;;Komora%%\r\n%%occlusion 3 0 0 20 20;;Przedsionek%% <!--SR:!fsrs,2026-12-20T08:00:00.000Z,3,3.17,5.28,2,4,0,0,2026-12-17T08:00:00.000Z-->\r\n\r\nżółw::turtle\r\n"
        );
        // Every mask removed: the lines and the comment go, the rest stays.
        let none = with_masks(note, 3, "Serce.png", &[]).unwrap();
        assert_eq!(
            none,
            "\u{feff}#fiszki\r\n\r\nSerce — budowa\r\n![[Serce.png]]\r\n\r\nżółw::turtle\r\n"
        );
    }

    #[test]
    fn masks_after_a_last_picture_without_a_line_break_keep_it_missing() {
        let note = "#flashcards\n\n![[Mapa Polski.png]]";
        let out = with_masks(
            note,
            2,
            "Mapa Polski.png",
            &[mask(1, 4000, 2000, 1000, 800, "Łódź")],
        )
        .unwrap();
        assert_eq!(
            out,
            "#flashcards\n\n![[Mapa Polski.png]]\n%%occlusion 1 40 20 10 8;;Łódź%%"
        );
        // The same masks again: nothing changes.
        assert_eq!(
            with_masks(
                &out,
                2,
                "Mapa Polski.png",
                &[mask(1, 4000, 2000, 1000, 800, "Łódź")]
            )
            .unwrap(),
            out
        );
        // A line that is no longer the picture.
        assert!(with_masks(note, 0, "Mapa Polski.png", &[]).is_err());
        assert!(with_masks(note, 9, "Mapa Polski.png", &[]).is_err());
        assert!(with_masks(note, 2, "Inna.png", &[]).is_err());
    }

    #[test]
    fn collect_note_images_skips_fences_comments_and_skip_lines_and_keeps_polish_masks() {
        let lines = vec![
            "---",
            "tags: [fiszki]",
            "---",
            "![[Płuca — przekrój.png]]",
            "%%occlusion 1 10 20 30 40;;Płat górny;;oddech%%",
            "",
            "```markdown",
            "![[W_kodzie.png]]",
            "```",
            "  > - ~~~",
            "![[W_tyldach.png]]",
            "~~~",
            "<!--",
            "![[W_komentarzu.png]]",
            "-->",
            "<!--SR:!2026-12-20,3,250-->",
            "![[Po_komentarzu_sr.webp]]",
            "![[Pominięty.png]]",
            "![opis](<Obrazy/Żółw.jpg>)",
        ];
        let mut skip = HashSet::new();
        skip.insert(17);
        let mut out = Vec::new();
        collect_note_images(&lines, 3, &skip, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].0, 3);
        assert_eq!(out[0].1, "Płuca — przekrój.png");
        assert_eq!(out[0].2.len(), 1);
        assert_eq!(out[0].2[0].label, "Płat górny");
        assert_eq!(out[0].2[0].hint, "oddech");
        assert_eq!((out[1].0, out[1].1.as_str()), (16, "Po_komentarzu_sr.webp"));
        assert!(out[1].2.is_empty());
        assert_eq!((out[2].0, out[2].1.as_str()), (18, "Obrazy/Żółw.jpg"));
        assert!(out[2].2.is_empty());
    }

    #[test]
    fn collect_note_images_terminates_on_unclosed_fence_and_comment_and_ignores_inline_ticks() {
        let lines = vec![
            "```inline``` text",
            "![[Widoczny.png]]",
            "```",
            "![[Niewidoczny.png]]",
        ];
        let mut out = Vec::new();
        collect_note_images(&lines, 0, &HashSet::new(), &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].0, out[0].1.as_str()), (1, "Widoczny.png"));

        let unclosed_comment = vec!["<!-- start", "![[Ukryty.png]]"];
        let mut out2 = Vec::new();
        collect_note_images(&unclosed_comment, 0, &HashSet::new(), &mut out2);
        assert!(out2.is_empty());
    }
}
