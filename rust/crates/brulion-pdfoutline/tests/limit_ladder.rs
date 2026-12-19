//! Limit-ladder parser tests for `brulion-pdfoutline`: deeply nested PDF arrays/dictionaries/
//! strings (`64..=2048`), deep `/Outlines` and `/Pages` trees, cyclic object references,
//! mid-byte / mid-UTF-8 truncations, and Polish UTF-8 / UTF-16BE titles (`ąćęłńóśźżĄĆĘŁŃÓŚŹŻ`)
//! executed on a bounded-stack worker thread.

mod common;

use brulion_pdfoutline::{
    Limits, NewAnnotation, PageText, add_annotations, add_text_layer, read_annotations,
    read_outline,
};
use common::{Xref, b, pdf_of, with_outline};

const LADDER_DEPTHS: &[usize] = &[64, 256, 512, 1024, 2048];
const POLISH_SAMPLE: &str = "Zażółć gęślą jaźń ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";

fn run_on_bounded_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .name("pdfoutline-limit-ladder".to_owned())
        .stack_size(1024 * 1024)
        .spawn(work)
        .expect("spawn bounded-stack worker")
        .join()
        .expect("worker panicked or overflowed stack")
}

fn tight_limits() -> Limits {
    Limits {
        max_items: 256,
        max_depth: 16,
        max_objects: 2048,
        max_stream_bytes: 1 << 16,
        max_pages: 512,
    }
}

fn utf16be_hex_title(text: &str) -> String {
    let mut hex = String::from("<FEFF");
    for unit in text.encode_utf16() {
        hex.push_str(&format!("{unit:04X}"));
    }
    hex.push('>');
    hex
}

#[test]
fn nested_pdf_objects_arrays_dicts_and_strings_ladder() {
    run_on_bounded_stack(|| {
        let limits = tight_limits();
        for &depth in LADDER_DEPTHS {
            let nested_arrays = format!(
                "%PDF-1.7\n1 0 obj\n{}0{}\nendobj\n2 0 obj\n<< /Type /Catalog /Pages 1 0 R >>\nendobj\ntrailer\n<< /Root 2 0 R >>\n%%EOF\n",
                "[".repeat(depth),
                "]".repeat(depth)
            );
            assert!(read_outline(nested_arrays.as_bytes(), &limits).is_empty());
            assert!(read_annotations(nested_arrays.as_bytes(), &limits).is_empty());

            let nested_dicts = format!(
                "%PDF-1.7\n1 0 obj\n{}null{}\nendobj\n2 0 obj\n<< /Type /Catalog /Outlines 1 0 R >>\nendobj\ntrailer\n<< /Root 2 0 R >>\n%%EOF\n",
                "<< /A ".repeat(depth),
                " >>".repeat(depth)
            );
            assert!(read_outline(nested_dicts.as_bytes(), &limits).is_empty());

            let nested_parens = format!(
                "%PDF-1.7\n1 0 obj\n<< /Title {}{POLISH_SAMPLE}{} >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n",
                "(".repeat(depth),
                ")".repeat(depth)
            );
            let _ = read_outline(nested_parens.as_bytes(), &limits);
        }
    });
}

#[test]
fn deep_outline_tree_and_cyclic_references_respect_limits() {
    run_on_bounded_stack(|| {
        let limits = tight_limits();
        let hex_title = utf16be_hex_title(POLISH_SAMPLE);

        // Build a 128-level deep `/Outlines` chain where every item has a `/First` child.
        let chain_len = 128usize;
        let mut entries = Vec::with_capacity(chain_len);
        for i in 0..chain_len {
            let obj_num = 7 + i;
            if i + 1 < chain_len {
                entries.push(format!(
                    "<< /Title {hex_title} /First {} 0 R /Dest [3 0 R /Fit] >>",
                    obj_num + 1
                ));
            } else {
                entries.push(format!("<< /Title {hex_title} /Dest [3 0 R /Fit] >>"));
            }
        }
        let refs: Vec<Vec<u8>> = entries.iter().map(|s| b(s)).collect();
        let mut objects = with_outline(&refs, "");
        objects[5] = b("<< /Type /Outlines /First 7 0 R >>");
        let pdf = pdf_of(&objects, Xref::Table);

        let outline = read_outline(&pdf, &limits);
        assert!(
            !outline.is_empty(),
            "valid Polish outline prefix should decode"
        );
        assert!(
            outline.len() <= limits.max_items,
            "outline items {} exceeded max_items {}",
            outline.len(),
            limits.max_items
        );
        assert!(
            outline.iter().all(|e| e.level < limits.max_depth),
            "outline depth exceeded max_depth {}",
            limits.max_depth
        );
        assert_eq!(outline[0].title, POLISH_SAMPLE);

        // Direct cycle in `/Outlines`: 7 -> 8 -> 7 must terminate cleanly.
        let mut cyclic_objects = with_outline(
            &[
                b("<< /Title (Pętla żółć 1) /First 8 0 R /Next 8 0 R >>"),
                b("<< /Title (Pętla żółć 2) /First 7 0 R /Next 7 0 R >>"),
            ],
            "",
        );
        cyclic_objects[5] = b("<< /Type /Outlines /First 7 0 R >>");
        let cyclic_pdf = pdf_of(&cyclic_objects, Xref::Stream);
        let cyclic_outline = read_outline(&cyclic_pdf, &limits);
        assert!(cyclic_outline.len() <= limits.max_items);
    });
}

#[test]
fn mid_byte_and_mid_utf8_truncation_ladder() {
    run_on_bounded_stack(|| {
        let limits = tight_limits();
        let hex_title = utf16be_hex_title(POLISH_SAMPLE);
        let utf8_title = format!("<< /Title ({POLISH_SAMPLE}) /Next 8 0 R /Dest [3 0 R /Fit] >>");
        let utf16_entry = format!("<< /Title {hex_title} /Dest [4 0 R /Fit] >>");

        let mut objects = with_outline(&[b(&utf8_title), b(&utf16_entry)], "");
        objects[5] = b("<< /Type /Outlines /First 7 0 R >>");

        for kind in [Xref::Table, Xref::Stream] {
            let pdf = pdf_of(&objects, kind);

            // Full PDF decodes both Polish outline entries cleanly.
            let full = read_outline(&pdf, &limits);
            assert_eq!(full.len(), 2);
            assert_eq!(full[1].title, POLISH_SAMPLE);

            // Every single byte truncation `0..=pdf.len()` must never panic or exceed limits.
            for cut in 0..=pdf.len() {
                let slice = &pdf[..cut];
                let outline = read_outline(slice, &limits);
                assert!(outline.len() <= limits.max_items);
                assert!(outline.iter().all(|e| e.level < limits.max_depth));
                let _ = read_annotations(slice, &limits);
                let _ = add_annotations(
                    slice,
                    &[NewAnnotation {
                        areas: vec![brulion_qt::geom::Rect::new(0.1, 0.1, 0.2, 0.2)],
                        ..NewAnnotation::default()
                    }],
                    &limits,
                );
                let _ = add_text_layer(
                    slice,
                    &[PageText {
                        page: 1,
                        words: Vec::new(),
                    }],
                    &limits,
                );
            }
        }
    });
}
