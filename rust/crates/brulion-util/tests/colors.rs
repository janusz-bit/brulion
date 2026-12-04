//! Ported from tests/core/util/tst_colors.cpp. The C++ compares with QColor at run time; here the
//! rows carry QColor's results, printed by Qt 6.12 (channels and QVariant's text).

use brulion_util::colors::*;

fn channels(c: &Rgba) -> String {
    let to8 = |v: f64| (v * 255.0).round() as i32;
    format!("{},{},{},{}", to8(c.r), to8(c.g), to8(c.b), to8(c.a))
}

#[test]
fn every_name_qcolor_knows() {
    assert!(COLOR_NAMES.len() >= 148);
    assert!(
        COLOR_NAMES.windows(2).all(|w| w[0].0 < w[1].0),
        "sorted for the binary search"
    );
    for (name, argb) in COLOR_NAMES {
        let c = parse_color(name).unwrap_or_else(|| panic!("{name}"));
        let expected = format!(
            "{},{},{},{}",
            (argb >> 16) & 0xff,
            (argb >> 8) & 0xff,
            argb & 0xff,
            argb >> 24
        );
        assert_eq!(channels(&c), expected, "{name}");
        let hex = if argb >> 24 == 0xff {
            format!("#{:06x}", argb & 0xffffff)
        } else {
            format!("#{argb:08x}")
        };
        assert_eq!(color_hex(&c), hex, "{name}");
    }
}

#[test]
fn as_qcolor_reads_it() {
    let rows: &[(&str, &str, &str)] = &[
        ("#fff", "255,255,255,255", "#ffffff"),
        ("#A1b", "170,17,187,255", "#aa11bb"),
        ("#3b82f6", "59,130,246,255", "#3b82f6"),
        ("#3B82F6", "59,130,246,255", "#3b82f6"),
        ("#803b82f6", "59,130,246,128", "#803b82f6"),
        ("#00ff0000", "255,0,0,0", "#00ff0000"),
        ("#123456789", "18,69,120,255", "#124578"),
        ("#fffeeedddccc", "255,238,220,255", "#ffeedc"),
        ("#0000ffff0000", "0,255,0,255", "#00ff00"),
        ("Light Blue", "173,216,230,255", "#add8e6"),
        ("DARKSLATEGRAY", "47,79,79,255", "#2f4f4f"),
        ("dark\tred", "139,0,0,255", "#8b0000"),
        ("Transparent", "0,0,0,0", "#00000000"),
        ("white", "255,255,255,255", "#ffffff"),
    ];
    for (text, ch, hex) in rows {
        let c = parse_color(text).unwrap_or_else(|| panic!("{text}"));
        assert_eq!(channels(&c), *ch, "{text}");
        assert_eq!(color_hex(&c), *hex, "{text}");
    }
}

#[test]
fn refused_as_qcolor_refuses_it() {
    for t in [
        "",
        "#",
        "#12",
        "#1234",
        "#12345",
        "#1234567",
        "#ggg",
        "#12345g",
        "nie kolor",
        "żółty",
        " #fff",
        "rgb(1, 2, 3)",
        "blue!",
        "#ąąą",
    ] {
        assert!(parse_color(t).is_none(), "{t}");
    }
}

#[test]
fn hex_as_qvariant_gives_it() {
    assert_eq!(
        color_hex(&Rgba {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0
        }),
        "#ff0000"
    );
    // QVariant(QColor::fromRgbF(0.2f, 0.4f, 0.6f, 0.5f)).toString(), printed by Qt 6.12.
    assert_eq!(
        color_hex(&Rgba {
            r: 0.2,
            g: 0.4,
            b: 0.6,
            a: 0.5
        }),
        "#80336699"
    );
    assert_eq!(
        color_hex(&Rgba {
            r: -1.0,
            g: 2.0,
            b: 0.5,
            a: 1.0
        }),
        "#00ff80"
    );
}
