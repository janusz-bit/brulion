//! Tests for Obsidian Bases `map` view: coordinate extraction from combined and separate
//! properties, finite range validation, marker configuration, Polish diacritics, and graceful
//! handling of malformed values.

mod common;

use brulion_dataview::English;
use brulion_index::{VaultConfig, VaultIndex};
use brulion_views::*;
use common::*;
use jiff::civil::datetime;

fn options(current: &str) -> ViewOptions {
    ViewOptions {
        today: TODAY,
        now: Some(datetime(2026, 10, 14, 10, 0, 0, 0)),
        current_path: current.to_owned(),
        ..ViewOptions::default()
    }
}

#[test]
fn parses_coordinates_from_multiple_string_and_boundary_formats() {
    assert_eq!(
        parse_coordinates_str("52.2297, 21.0122"),
        Some(Coordinates {
            lat: 52.2297,
            lon: 21.0122
        })
    );
    assert_eq!(
        parse_coordinates_str("[50.0647, 19.9450]"),
        Some(Coordinates {
            lat: 50.0647,
            lon: 19.945
        })
    );
    assert_eq!(
        parse_coordinates_str("52.2297° N, 21.0122° E"),
        Some(Coordinates {
            lat: 52.2297,
            lon: 21.0122
        })
    );
    assert_eq!(
        parse_coordinates_str("33.8688° S, 151.2093° E"),
        Some(Coordinates {
            lat: -33.8688,
            lon: 151.2093
        })
    );
    assert_eq!(
        parse_coordinates_str("40.7128 N, 74.0060 W"),
        Some(Coordinates {
            lat: 40.7128,
            lon: -74.006
        })
    );
    assert_eq!(
        parse_coordinates_str("geo:54.3520,18.6466?z=12"),
        Some(Coordinates {
            lat: 54.352,
            lon: 18.6466
        })
    );
    assert_eq!(
        parse_coordinates_str("51.7592; 19.4560"),
        Some(Coordinates {
            lat: 51.7592,
            lon: 19.456
        })
    );
    // Exact range boundaries
    assert_eq!(
        parse_coordinates_str("90, 180"),
        Some(Coordinates {
            lat: 90.0,
            lon: 180.0
        })
    );
    assert_eq!(
        parse_coordinates_str("-90, -180"),
        Some(Coordinates {
            lat: -90.0,
            lon: -180.0
        })
    );
    assert_eq!(
        parse_coordinates_str("0, 0"),
        Some(Coordinates { lat: 0.0, lon: 0.0 })
    );
}

#[test]
fn rejects_out_of_range_non_finite_and_malformed_coordinates() {
    for bad in [
        "",
        "   ",
        "Warszawa",
        "90.0001, 21.0",
        "-90.1, 21.0",
        "52.0, 180.0001",
        "52.0, -180.5",
        "NaN, 21.0",
        "52.0, Infinity",
        "-Infinity, 0",
        "52.23",
        "52.23, 21.01, 100",
        "52.23 E, 21.01 N",
        "-52.23 S, 21.01 E",
        "52.23 N S, 21.01 E",
        "52.23, abc",
    ] {
        assert_eq!(
            parse_coordinates_str(bad),
            None,
            "expected None for {bad:?}"
        );
    }
    assert_eq!(Coordinates::new(f64::NAN, 0.0), None);
    assert_eq!(Coordinates::new(0.0, f64::INFINITY), None);
    assert_eq!(Coordinates::new(91.0, 0.0), None);
    assert_eq!(Coordinates::new(0.0, -181.0), None);
}

#[test]
fn map_view_extracts_coordinates_markers_config_and_polish_diacritics() {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Miejsca/Warszawa.md",
        &lines(&[
            "---",
            "tags: [podróż]",
            "coordinates: [52.2297, 21.0122]",
            "ikona: zamek",
            "kolor: \"#ff7a66\"",
            "opis: Stolica nad Wisłą",
            "---",
            "Notatka.",
        ]),
    );
    index.update(
        "Miejsca/Kraków.md",
        &lines(&[
            "---",
            "tags: [podróż]",
            "coordinates: \"50.0647, 19.9450\"",
            "ikona: smok",
            "kolor: green",
            "opis: Wawel i Rynek Główny",
            "---",
            "Notatka.",
        ]),
    );
    index.update(
        "Miejsca/Gdańsk.md",
        &lines(&[
            "---",
            "tags: [podróż]",
            "latitude: 54.3520",
            "longitude: 18.6466",
            "kolor: \"url(javascript:alert(1))\"",
            "opis: Żuraw nad Motławą",
            "---",
            "Notatka.",
        ]),
    );
    index.update(
        "Miejsca/Łódź.md",
        &lines(&[
            "---",
            "tags: [podróż]",
            "szerokość: 51.7592",
            "długość: 19.4560",
            "opis: Zażółć gęślą jaźń",
            "---",
            "Notatka.",
        ]),
    );
    index.update(
        "Miejsca/Błędne.md",
        &lines(&[
            "---",
            "tags: [podróż]",
            "coordinates: [999, 200]",
            "opis: Poza zakresem",
            "---",
            "Notatka.",
        ]),
    );

    let yaml = lines(&[
        "filters:",
        "  and:",
        "    - file.hasTag(\"podróż\")",
        "views:",
        "  - type: map",
        "    name: Mapa podróży",
        "    markerIcon: note.ikona",
        "    markerColor: note.kolor",
        "    defaultZoom: 6",
        "    defaultCenter: [52.0, 19.5]",
        "    order:",
        "      - file.name",
        "      - opis",
    ]);

    let base = parse_base(&yaml, &English).expect("base");
    assert_eq!(base.views.len(), 1);
    assert_eq!(base.views[0].kind, ViewKind::Map);
    assert!(base.views[0].notice.is_empty());
    assert_eq!(base.views[0].map.default_zoom, Some(6.0));
    assert_eq!(
        base.views[0].map.default_center,
        Some(Coordinates {
            lat: 52.0,
            lon: 19.5
        })
    );

    let res = run_base(&base, 0, &index, &options("Podróże.base")).expect("run");
    assert_eq!(res.kind, ViewKind::Map);
    assert!(res.notice.is_empty());
    assert_eq!(res.map_default_zoom, Some(6.0));
    assert_eq!(
        res.map_default_center,
        Some(Coordinates {
            lat: 52.0,
            lon: 19.5
        })
    );
    assert_eq!(res.rows.len(), 5);

    let by_path = |p: &str| res.rows.iter().find(|r| r.path == p).expect(p);

    let warszawa = by_path("Miejsca/Warszawa.md");
    assert_eq!(
        warszawa.coordinates,
        Some(Coordinates {
            lat: 52.2297,
            lon: 21.0122
        })
    );
    assert_eq!(warszawa.marker_icon, "zamek");
    assert_eq!(warszawa.marker_color, "#ff7a66");

    let krakow = by_path("Miejsca/Kraków.md");
    assert_eq!(
        krakow.coordinates,
        Some(Coordinates {
            lat: 50.0647,
            lon: 19.945
        })
    );
    assert_eq!(krakow.marker_icon, "smok");
    assert_eq!(krakow.marker_color, "green");

    let gdansk = by_path("Miejsca/Gdańsk.md");
    assert_eq!(
        gdansk.coordinates,
        Some(Coordinates {
            lat: 54.352,
            lon: 18.6466
        })
    );
    // Unsafe CSS injection in markerColor is stripped to empty string
    assert_eq!(gdansk.marker_color, "");

    let lodz = by_path("Miejsca/Łódź.md");
    assert_eq!(
        lodz.coordinates,
        Some(Coordinates {
            lat: 51.7592,
            lon: 19.456
        })
    );
    assert_eq!(lodz.title, "Łódź");
    assert_eq!(lodz.cells[1].text, "Zażółć gęślą jaźń");

    let bledne = by_path("Miejsca/Błędne.md");
    assert_eq!(bledne.coordinates, None);
}

#[test]
fn map_view_supports_explicit_custom_coordinate_and_lat_lon_properties() {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Szczyty/Rysy.md",
        &lines(&["---", "pozycja: \"49.1795, 20.0881\"", "---", "Tatry."]),
    );
    index.update(
        "Szczyty/Śnieżka.md",
        &lines(&[
            "---",
            "y_geo: 50.7360",
            "x_geo: 15.7397",
            "---",
            "Karkonosze.",
        ]),
    );

    let yaml_combined = lines(&[
        "views:",
        "  - type: map",
        "    name: Pozycja",
        "    coordinates: note.pozycja",
        "    markerColor: \"#7fd1a8\"",
    ]);
    let base1 = parse_base(&yaml_combined, &English).expect("base1");
    let res1 = run_base(&base1, 0, &index, &options("Szczyty.base")).expect("run1");
    let rysy = res1
        .rows
        .iter()
        .find(|r| r.path == "Szczyty/Rysy.md")
        .expect("rysy");
    let sniezka = res1
        .rows
        .iter()
        .find(|r| r.path == "Szczyty/Śnieżka.md")
        .expect("sniezka");
    assert_eq!(
        rysy.coordinates,
        Some(Coordinates {
            lat: 49.1795,
            lon: 20.0881
        })
    );
    assert_eq!(rysy.marker_color, "#7fd1a8");
    // Explicit `coordinates: note.pozycja` should not pull unrelated notes without `pozycja`
    assert_eq!(sniezka.coordinates, None);

    let yaml_separate = lines(&[
        "views:",
        "  - type: map",
        "    name: Osobne",
        "    latitude: note.y_geo",
        "    longitude: note.x_geo",
    ]);
    let base2 = parse_base(&yaml_separate, &English).expect("base2");
    let res2 = run_base(&base2, 0, &index, &options("Szczyty.base")).expect("run2");
    let sniezka2 = res2
        .rows
        .iter()
        .find(|r| r.path == "Szczyty/Śnieżka.md")
        .expect("sniezka2");
    assert_eq!(
        sniezka2.coordinates,
        Some(Coordinates {
            lat: 50.736,
            lon: 15.7397
        })
    );
}

#[test]
fn non_ascii_strings_never_panic_and_are_not_coordinates() {
    for raw in [
        "Gdańsk",
        "aąą",
        "a😀",
        "ąćęłńóśźż",
        "ĄĆĘŁŃÓŚŹŻ",
        "geo:",
        "geo",
        "[",
        "]",
        "(",
        "[]",
        "ń52.1, 21",
        "52,1 N 21,0 E",
        "geo:ąę",
        "gęo:52,21",
        "😀😀😀😀",
        "Kraków, Łódź",
        "ż",
    ] {
        assert_eq!(parse_coordinates_str(raw), None, "{raw:?}");
    }
    // A geo: URI still parses, in any case.
    assert_eq!(
        parse_coordinates_str("geo:52.1,21.0"),
        Coordinates::new(52.1, 21.0)
    );
    assert_eq!(
        parse_coordinates_str("GEO:52.1,21.0"),
        Coordinates::new(52.1, 21.0)
    );
}

#[test]
fn base_over_a_note_with_a_polish_place_name_runs() {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Miejsca/Gdańsk.md",
        &lines(&[
            "---",
            "lokalizacja: Gdańsk",
            "location: Gdańsk",
            "---",
            "Port.",
        ]),
    );
    index.update(
        "Miejsca/Warszawa.md",
        &lines(&["---", "location: \"52.2297, 21.0122\"", "---", "Stolica."]),
    );
    for kind in ["table", "map"] {
        let base = parse_base(&format!("views:\n  - type: {kind}\n"), &English).expect("base");
        let v = run_base(&base, 0, &index, &options("Miejsca/Miejsca.base")).expect("view");
        assert_eq!(v.rows.len(), 2, "{kind}");
    }
}
