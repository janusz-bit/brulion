//! Property tests for `brulion-app-diag`.

use std::rc::Rc;
use std::sync::LazyLock;

use brulion_app_diag::selftest::{sample_link_boxes, stroke_facts};
use brulion_app_diag::testing::MemoryLogFiles;
use brulion_app_diag::{
    ExportInfo, LocalTime, LogModel, LogModelEvent, LogRole, LoggerSource, cap_for_clipboard,
    export_header, format_utc_offset,
};
use brulion_drawing::{Element, StrokePoint, Tool};
use brulion_log::{Level, Logger, LoggerOptions, SecretRegistry, parse_time};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;
use proptest::prelude::*;

proptest! {
    #[test]
    fn cap_for_clipboard_invariants(
        head_lines in prop::collection::vec("[a-zA-Z0-9 ąćęłńóśźż\\-]{0,30}", 0..4),
        body_lines in prop::collection::vec(
            (prop::bool::ANY, "[a-zA-Z0-9 ąćęłńóśźż😀]{0,40}"),
            0..40,
        ),
        max_bytes in 0usize..2048,
    ) {
        let mut text = String::new();
        if !head_lines.is_empty() {
            text.push_str(&head_lines.join("\n"));
            text.push_str("\n----\n");
        }
        for (cont, line) in &body_lines {
            if *cont {
                text.push('\t');
            }
            text.push_str(line);
            text.push('\n');
        }
        let capped = cap_for_clipboard(&text, max_bytes);
        if text.len() <= max_bytes {
            prop_assert_eq!(capped, text);
        } else {
            let head = match text.find("\n----\n") {
                Some(sep) => &text[..sep + "\n----\n".len()],
                None => "",
            };
            prop_assert!(capped.starts_with(head));
            let after_head = &capped[head.len()..];
            let (note_line, tail) = after_head.split_once('\n').expect("note ends with newline");
            prop_assert!(note_line.starts_with("(older entries left out"));
            // Tail must never start on a continuation line ("\t...").
            prop_assert!(!tail.starts_with('\t'));
            // If max_bytes had room for head + note, result fits within max_bytes.
            let min_overhead = head.len() + note_line.len() + 1;
            if max_bytes >= min_overhead {
                prop_assert!(capped.len() <= max_bytes);
            }
        }
    }

    #[test]
    fn utc_offset_always_well_formed(seconds in -86_400i32..=86_400i32) {
        let s = format_utc_offset(seconds);
        prop_assert!(s.starts_with("UTC+") || s.starts_with("UTC-"));
        prop_assert_eq!(s.len(), 9);
        prop_assert_eq!(s.as_bytes()[6], b':');
    }

    #[test]
    fn export_header_always_contains_privacy_guarantees(
        version in "[0-9.]{1,10}",
        device in "[a-zA-Z0-9 ,ąćęłńóśźż]{0,20}",
        detailed in prop::bool::ANY,
        syncs in prop::collection::vec("[a-zA-Z0-9 #·ąćęłńóśźż]{1,20}", 0..4),
    ) {
        let info = ExportInfo {
            version,
            device,
            qt_version: "6.12.0".to_owned(),
            created: LocalTime::new(
                DateTime::from_parts(Date::constant(2026, 10, 18), Time::constant(12, 0, 0, 0)),
                0,
            ),
            detailed,
            recent_syncs: syncs.clone(),
        };
        let lines = export_header(&info);
        let expected_len = if syncs.is_empty() { 6 } else { 7 + syncs.len() };
        prop_assert_eq!(lines.len(), expected_len);
        let joined = lines.join("\n");
        prop_assert!(joined.contains("Does not contain:"));
        let expected = if detailed { "detail: detailed" } else { "detail: normal" };
        prop_assert!(joined.contains(expected));
    }

    #[test]
    fn stroke_facts_pressure_bounds(
        pressures in prop::collection::vec(-10.0f64..10.0f64, 1..30),
        highlighter in prop::bool::ANY,
    ) {
        let mut el = Element {
            tool: if highlighter { Tool::Highlighter } else { Tool::Pen },
            width: 2.0,
            ..Element::default()
        };
        for (i, &p) in pressures.iter().enumerate() {
            el.points.push(StrokePoint { x: i as f64, y: 0.0, pressure: p });
        }
        let facts = stroke_facts(&el);
        let min = facts.value("pressureMin").to_double();
        let max = facts.value("pressureMax").to_double();
        prop_assert!(min <= max);
        prop_assert_eq!(facts.value("pressureFirst").to_double(), pressures[0]);
        prop_assert_eq!(facts.value("pressureLast").to_double(), *pressures.last().unwrap());
        prop_assert_eq!(facts.value("points").to_int(), pressures.len() as i32);
    }

    #[test]
    fn log_model_random_ops_keep_mirror_in_sync(
        ops in prop::collection::vec(0u8..8, 1..40),
    ) {
        let zone = TimeZone::UTC;
        let base = parse_time("2026-10-18 14:00:00.000", &zone).expect("stamp");
        static PROP_REG: LazyLock<SecretRegistry> = LazyLock::new(SecretRegistry::new);
        let logger = Logger::with_registry(
            LoggerOptions {
                capacity: 32,
                session_info: "prop".to_owned(),
                zone: zone.clone(),
                ..LoggerOptions::default()
            },
            None::<MemoryLogFiles>,
            base,
            &PROP_REG,
        );
        let source = Rc::new(LoggerSource::new(logger, String::new(), zone, base));
        let mut model = LogModel::with_logger(source.clone());
        let _ = model.take_events();
        let mut mirror = model.rows();

        for (step, op) in ops.into_iter().enumerate() {
            source.set_now_ms(base + (step as i64) * 500);
            match op {
                0 => {
                    source.append(Level::Info, "brulion.sync", &format!("zażółć {step}"));
                    model.on_appended();
                }
                1 => {
                    source.append(Level::Warning, "brulion.net", "powtarzany");
                    model.on_appended();
                }
                2 => {
                    source.append(Level::Error, "brulion.vault", &format!("błąd {step}"));
                    model.on_appended();
                }
                3 => model.set_group("sync"),
                4 => model.set_group(""),
                5 => model.set_min_level("warning"),
                6 => model.set_min_level("debug"),
                _ => model.set_search(if step % 2 == 0 { "zazolc" } else { "" }),
            }
            for ev in model.take_events() {
                match ev {
                    LogModelEvent::Reset => mirror = model.rows(),
                    LogModelEvent::RowsInserted { first, last } => {
                        prop_assert_eq!(first, mirror.len());
                        for r in first..=last {
                            mirror.push(model.row(r).expect("row"));
                        }
                    }
                    LogModelEvent::DataChanged { first, last, roles } => {
                        for (offset, stored) in mirror[first..=last].iter_mut().enumerate() {
                            let cur = model.row(first + offset).expect("row");
                            for role in &roles {
                                if *role == LogRole::Repeat {
                                    stored.repeat = cur.repeat;
                                } else {
                                    *stored = cur.clone();
                                }
                            }
                        }
                    }
                    LogModelEvent::CountChanged | LogModelEvent::FilterChanged => {}
                }
            }
            prop_assert_eq!(&mirror, &model.rows());
            prop_assert!(model.count() <= model.total_count());
        }
    }

    #[test]
    fn link_boxes_never_negative_and_unique_hrefs(
        w in 0u16..60,
        h in 0u16..30,
        split in 1u16..59,
    ) {
        let boxes = sample_link_boxes(f64::from(w), f64::from(h), 10.0, 20.0, |x, _| {
            if x < f64::from(split) {
                "part:a".to_owned()
            } else {
                "page:b".to_owned()
            }
        });
        let mut seen = std::collections::HashSet::new();
        for b in &boxes {
            prop_assert!(b.rect.w >= 0.0);
            prop_assert!(b.rect.h >= 0.0);
            prop_assert!(seen.insert(b.href.clone()));
        }
    }
}
