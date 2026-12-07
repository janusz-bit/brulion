//! Hostile files: garbage, valid files with bytes changed or cut, tables and streams that claim
//! more than they hold — never a panic, never more than the limits allow, and the stack of the
//! test thread is all there is.

mod common;

use brulion_pdfoutline::{
    Limits, NewAnnotation, PageText, add_annotations, add_text_layer, read_annotations,
    read_outline,
};
use common::{Xref, b, bytes, pdf_of, with_outline};
use proptest::prelude::*;

fn sample(kind: Xref) -> Vec<u8> {
    let mut objects = with_outline(
        &[
            b("<< /Title (Raz) /Next 8 0 R /Dest [3 0 R /XYZ 0 421 0] >>"),
            b("<< /Title (Dwa \\\r3) /First 9 0 R /Dest (nazwa) >>"),
            b("<< /Title <FEFF0141> /A << /S /GoTo /D [4 0 R /FitH 1] >> >>"),
        ],
        "/Names << /Dests << /Names [(nazwa) [5 0 R /Fit]] >> >>",
    );
    objects[5] = b("<< /Type /Outlines /First 7 0 R >>");
    pdf_of(&objects, kind)
}

fn small() -> Limits {
    Limits {
        max_items: 20,
        max_depth: 4,
        max_objects: 500,
        max_stream_bytes: 1 << 16,
        max_pages: 50,
    }
}

fn check(pdf: &[u8]) {
    let limits = small();
    let outline = read_outline(pdf, &limits);
    assert!(outline.len() <= limits.max_items);
    assert!(outline.iter().all(|e| e.level < limits.max_depth));
    for e in &outline {
        assert!(e.top == -1.0 || (0.0..=1.0).contains(&e.top) || e.top.is_nan());
    }
    let _ = read_annotations(pdf, &limits);
    let words = PageText {
        page: 1,
        words: Vec::new(),
    };
    let _ = add_text_layer(pdf, &[words], &limits);
    let _ = add_annotations(
        pdf,
        &[NewAnnotation {
            areas: vec![brulion_qt::geom::Rect::new(0.1, 0.1, 0.1, 0.1)],
            ..NewAnnotation::default()
        }],
        &limits,
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn garbage_is_no_pdf(data in prop::collection::vec(any::<u8>(), 0..600)) {
        check(&data);
    }

    #[test]
    fn garbage_after_a_header(data in prop::collection::vec(any::<u8>(), 0..600)) {
        check(&bytes(&[b"%PDF-1.7\n", &data]));
    }

    #[test]
    fn valid_files_with_changed_bytes(
        stream in any::<bool>(),
        changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..12),
        cut in prop::option::of(any::<prop::sample::Index>()),
    ) {
        let mut pdf = sample(if stream { Xref::Stream } else { Xref::Table });
        for (at, byte) in changes {
            let i = at.index(pdf.len());
            pdf[i] = byte;
        }
        if let Some(n) = cut {
            pdf.truncate(n.index(pdf.len() + 1));
        }
        check(&pdf);
    }

    /// Words made of the PDF's own syntax in a table's rows and a stream's header.
    #[test]
    fn tables_that_claim_too_much(
        count in 0u64..5_000_000_000,
        start in any::<i32>(),
        width in 0u32..12,
        index in prop::collection::vec(any::<i32>(), 0..6),
    ) {
        let table = format!(
            "%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\nxref\n{start} {count}\n0000000000 65535 f \ntrailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n9\n%%EOF\n"
        );
        check(table.as_bytes());
        let indexes: Vec<String> = index.iter().map(i32::to_string).collect();
        let stream = format!(
            "%PDF-1.5\n5 0 obj\n<< /Type /XRef /Size {count} /W [{width} {width} {width}] /Index [{}] /Root 1 0 R /Length 12 >>\nstream\n0123456789ab\nendstream\nendobj\nstartxref\n9\n%%EOF\n",
            indexes.join(" ")
        );
        check(stream.as_bytes());
    }
}

#[test]
fn a_flate_stream_that_unpacks_to_gigabytes_is_stopped() {
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;
    // 40 MB of zeros in a few kilobytes, as the cross-reference stream of a file whose limit is
    // 1 MiB: the stream is not read, the file is scanned instead.
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    let zeros = vec![0u8; 1 << 20];
    for _ in 0..40 {
        encoder.write_all(&zeros).expect("compress");
    }
    let packed = encoder.finish().expect("compress");
    let prefix = b"%PDF-1.5\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
    let pdf = bytes(&[
        prefix,
        b"5 0 obj\n<< /Type /XRef /Size 6 /W [1 2 1] /Root 1 0 R /Filter /FlateDecode /Length ",
        packed.len().to_string().as_bytes(),
        b" >>\nstream\n",
        &packed,
        b"\nendstream\nendobj\nstartxref\n",
        prefix.len().to_string().as_bytes(),
        b"\n%%EOF\n",
    ]);
    let limits = Limits {
        max_stream_bytes: 1 << 20,
        ..Limits::default()
    };
    assert!(read_outline(&pdf, &limits).is_empty());
    assert!(read_annotations(&pdf, &limits).is_empty());
}

#[test]
fn a_predictor_with_columns_of_a_million_is_clamped() {
    let pdf = b(
        "%PDF-1.5\n5 0 obj\n<< /Type /XRef /Size 6 /W [1 2 1] /Root 1 0 R /DecodeParms << /Predictor 15 /Columns 2000000000 >> /Length 8 >>\nstream\n01234567\nendstream\nendobj\nstartxref\n9\n%%EOF\n",
    );
    assert!(read_outline(&pdf, &Limits::default()).is_empty());
}
