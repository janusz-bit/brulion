use std::collections::BTreeMap;

use brulion_app_ui::palette::{
    Rgb, Surface, ThemeColors, ThemeColorsEvent, accent, accent_bg_alpha, accent_names,
    accent_swatch, color_text, contrast, contrast_ratio, filter_font_families, modal_scrim,
    new_look_surface, new_look_tokens, normalize_color, over, palette_map, parse_color,
    pick_number, pick_text, relative_luminance, surface, surface_names, syntax_colors, text_colors,
    text_surfaces, to_hex, to_hex_argb,
};
use brulion_extensions::{Variant, VariantMap, vtext};

fn rgb(hex: &str) -> Rgb {
    parse_color(hex).unwrap_or_else(|| panic!("invalid hex color {hex:?}"))
}

fn describe(what: &str, fg: Rgb, bg: Rgb) -> String {
    format!(
        "{what}: {} on {} = {:.2}:1",
        to_hex(fg),
        to_hex(bg),
        contrast(fg, bg)
    )
}

fn token_over(m: &BTreeMap<String, String>, name: &str, bg: Rgb) -> Rgb {
    let v = m
        .get(name)
        .unwrap_or_else(|| panic!("missing token {name}"));
    if v.len() == 9 {
        let alpha = u8::from_str_radix(&v[1..3], 16).expect("hex alpha") as f64 / 255.0;
        let base = rgb(&format!("#{}", &v[3..]));
        over(base, alpha, bg)
    } else {
        rgb(v)
    }
}

#[test]
fn defaults_are_nocny() {
    let light_expected: &[(&str, &str)] = &[
        ("bg", "#fbf7ee"),
        ("bgElevated", "#fffdf7"),
        ("bgElevated2", "#fffefb"),
        ("bgSunken", "#f3eee2"),
        ("border", "#e4dccb"),
        ("borderSubtle", "#ece6d8"),
        ("borderStrong", "#cdc2ab"),
        ("borderControl", "#928775"),
        ("accent", "#c4422f"),
        ("accentSolid", "#c4422f"),
        ("accentOn", "#ffffff"),
        ("fg", "#1f2430"),
        ("fgMuted", "#535a6a"),
        ("fgFaint", "#5f6472"),
        ("link", "#2a62a6"),
        ("linkMissing", "#715798"),
        ("tagFg", "#7a4bb0"),
        ("dangerText", "#a8382d"),
        ("warningText", "#835500"),
        ("successText", "#2a6e44"),
        ("chipDueFg", "#2b5f8f"),
        ("chipScheduledFg", "#6a4f93"),
        ("chipReminderFg", "#8a5900"),
        ("chipRecurrenceFg", "#2a6e44"),
        ("scrimModal", "#8acbc9c4"),
    ];
    let dark_expected: &[(&str, &str)] = &[
        ("bg", "#000000"),
        ("bgElevated", "#0d0f13"),
        ("bgElevated2", "#1c2027"),
        ("bgSunken", "#08090b"),
        ("border", "#262a32"),
        ("borderSubtle", "#1a1d23"),
        ("borderStrong", "#3a404d"),
        ("borderControl", "#6c7793"),
        ("accent", "#ff7a66"),
        ("accentText", "#ff7a66"),
        ("accentSolid", "#ff7a66"),
        ("accentOn", "#2b0a05"),
        ("fg", "#d3d8e2"),
        ("fgMuted", "#a9b0bf"),
        ("fgFaint", "#979eae"),
        ("link", "#8fb8ea"),
        ("linkMissing", "#b9a3d8"),
        ("tagFg", "#c89bf0"),
        ("dangerText", "#f48b80"),
        ("warningText", "#f2b33d"),
        ("successText", "#7fd1a8"),
        ("chipDueFg", "#b9d4ee"),
        ("chipScheduledFg", "#c7b5e2"),
        ("chipReminderFg", "#f2b33d"),
        ("chipRecurrenceFg", "#8fd3a6"),
        ("scrimModal", "#99080a10"),
    ];
    for (dark, expected) in [(false, light_expected), (true, dark_expected)] {
        let m = palette_map(dark, "paper", "black", "coral", "", false);
        for &(k, v) in expected {
            assert_eq!(m.get(k).map(String::as_str), Some(v), "dark={dark} key={k}");
        }
        if !dark {
            assert_eq!(
                m,
                palette_map(
                    dark,
                    surface_names(false)[0],
                    surface_names(true)[0],
                    accent_names()[0],
                    "",
                    false,
                )
            );
            assert!(relative_luminance(rgb(&m["accentText"])) < relative_luminance(rgb("#c4422f")));
        }
        assert_eq!(accent_names()[0], "coral");
        assert!(surface_names(true).contains(&"black"));
        assert_eq!(accent_bg_alpha(dark), if dark { 0.18 } else { 0.12 });
    }
}

#[test]
fn default_dark_is_layered() {
    assert_eq!(surface_names(true)[0], "graphite");
    let m = palette_map(true, "paper", "graphite", "coral", "", false);
    assert_eq!(
        m,
        palette_map(
            true,
            surface_names(false)[0],
            surface_names(true)[0],
            accent_names()[0],
            "",
            false,
        )
    );
    assert_eq!(m["bg"], "#1e1f24");
    assert_eq!(m["bgElevated"], "#27292f");
    assert_eq!(m["bgElevated2"], "#30323a");
    assert_eq!(m["bgSunken"], "#16171b");
    assert_eq!(m["accent"], "#ff7a66");
    let g = surface("graphite", true);
    let b = surface("black", true);
    let layers = [g.bg_sunken, g.bg, g.bg_elevated, g.bg_elevated2];
    for pair in layers.windows(2) {
        assert!(relative_luminance(pair[1]) > relative_luminance(pair[0]));
        assert!(
            contrast(pair[1], pair[0]) >= 1.08,
            "{}",
            describe("layer step", pair[1], pair[0])
        );
    }
    assert!(contrast(g.bg, g.bg_elevated) > contrast(b.bg, b.bg_elevated));
    assert!(relative_luminance(g.bg) > 0.01);
}

#[test]
fn ink_is_warm_and_layered() {
    assert!(surface_names(true).contains(&"ink"));
    assert!(!surface_names(false).contains(&"ink"));
    let m = palette_map(true, "paper", "ink", "coral", "", false);
    assert_eq!(m["bgSunken"], "#151412");
    assert_eq!(m["bg"], "#1e1d1a");
    assert_eq!(m["bgElevated"], "#282723");
    assert_eq!(m["bgElevated2"], "#312f2b");
    assert_eq!(m["fg"], "#ede8de");
    assert_eq!(m["link"], "#93bceb");
    assert_eq!(m["tagFg"], "#c9a2f0");
    assert_eq!(m["accent"], "#ff7a66");
    let ink = surface("ink", true);
    let layers = [ink.bg_sunken, ink.bg, ink.bg_elevated, ink.bg_elevated2];
    for pair in layers.windows(2) {
        assert!(relative_luminance(pair[1]) > relative_luminance(pair[0]));
        assert!(
            contrast(pair[1], pair[0]) >= 1.08,
            "{}",
            describe("layer step", pair[1], pair[0])
        );
    }
    for c in layers {
        assert!(c.r > c.b, "{}", to_hex(c));
    }
    let warm = text_colors(true, "ink");
    assert!(warm.fg.r > warm.fg.b && warm.fg_muted.r > warm.fg_muted.b);
    for &name in surface_names(true) {
        if name != "ink" {
            assert_eq!(to_hex(text_colors(true, name).fg), "#d3d8e2");
        }
    }
    assert_eq!(to_hex(text_colors(true, "atrament").fg), "#d3d8e2");
}

#[test]
fn red_keeps_its_shades() {
    for &s in surface_names(false) {
        let m = palette_map(false, s, s, "red", "", false);
        assert_eq!(
            [
                m["accent"].as_str(),
                m["accentHover"].as_str(),
                m["accentText"].as_str(),
                m["accentSolid"].as_str()
            ],
            ["#e2574c", "#d14b40", "#ad3e2c", "#c4463a"]
        );
        assert_eq!(m["accentOn"], "#ffffff");
    }
    for &s in surface_names(true) {
        let m = palette_map(true, s, s, "red", "", false);
        assert_eq!(
            [
                m["accent"].as_str(),
                m["accentHover"].as_str(),
                m["accentText"].as_str(),
                m["accentSolid"].as_str()
            ],
            ["#e2574c", "#ec6a5f", "#ef7a6f", "#c4463a"]
        );
        assert_eq!(m["accentOn"], "#ffffff");
    }
}

#[test]
fn unknown_names_give_defaults() {
    let rows = [
        ("", "", "", ""),
        ("papier", "czarne", "koralowy", ""),
        ("Paper", "BLACK", "Blue", ""),
        ("black", "white", "", ""),
        ("slate", "paper", "coral", ""),
        ("paper", "black", "custom", ""),
        ("paper", "black", "custom", "zielony"),
        ("paper", "black", "custom", "#ggg000"),
        ("paper", "black", "custom", "#1234567"),
        ("paper", "black", "custom", "#ąęółźż"),
        ("paper", "black", "#3b7dd8", ""),
    ];
    for (light_s, dark_s, acc, custom) in rows {
        let known_dark = if surface_names(true).contains(&dark_s) {
            dark_s
        } else {
            "graphite"
        };
        for dark in [false, true] {
            assert_eq!(
                palette_map(dark, light_s, dark_s, acc, custom, false),
                palette_map(dark, "paper", known_dark, "coral", "", false),
                "dark={dark} row=({light_s:?},{dark_s:?},{acc:?},{custom:?})"
            );
        }
    }
}

#[test]
fn contrast_on_every_surface() {
    let white = Rgb::new(255, 255, 255);
    let black = Rgb::new(0, 0, 0);
    let custom_colors = [
        "#ffffff", "#000000", "#ffff00", "#e2574c", "#00ff00", "#0000ff", "#808080", "#ff00ff",
        "#123",
    ];
    for dark in [false, true] {
        let mut all_surfaces: Vec<&str> = surface_names(dark).to_vec();
        all_surfaces.push(new_look_surface(dark));
        for surface_name in all_surfaces {
            let mut all_accents: Vec<&str> = accent_names().to_vec();
            all_accents.push("custom");
            for accent_name in all_accents {
                let customs: &[&str] = if accent_name == "custom" {
                    &custom_colors
                } else {
                    &[""]
                };
                for &custom in customs {
                    let s = surface(surface_name, dark);
                    let new_look = surface_name == new_look_surface(dark);
                    let a = accent(accent_name, custom, dark, &s, new_look);
                    let t = text_colors(dark, surface_name);
                    let surfaces = text_surfaces(&s);
                    assert!(
                        contrast(a.on_accent, a.accent_solid) >= 4.5,
                        "{}",
                        describe("onAccent on accentSolid", a.on_accent, a.accent_solid)
                    );
                    assert_eq!(a.on_accent == white, !(dark && accent_name == "coral"));
                    let syn = syntax_colors(dark);
                    for &bg in &surfaces {
                        assert!(
                            contrast(a.accent, bg) >= 3.0,
                            "{}",
                            describe("accent", a.accent, bg)
                        );
                        assert!(
                            contrast(a.accent_text, bg) >= 4.5,
                            "{}",
                            describe("accentText", a.accent_text, bg)
                        );
                        let tint = over(a.accent, accent_bg_alpha(dark), bg);
                        let min_tint = if accent_name == "red" { 4.3 } else { 4.5 };
                        assert!(
                            contrast(a.accent_text, tint) >= min_tint,
                            "{}",
                            describe("accentText on accentBg", a.accent_text, tint)
                        );
                        assert!(
                            contrast(s.border_control, bg) >= 3.0,
                            "{}",
                            describe("borderControl", s.border_control, bg)
                        );
                        let texts = [
                            ("fg", t.fg),
                            ("fgMuted", t.fg_muted),
                            ("fgFaint", t.fg_faint),
                            ("link", t.link),
                            ("linkMissing", t.link_missing),
                            ("tagFg", t.tag_fg),
                            ("dangerText", t.danger_text),
                            ("warningText", t.warning_text),
                            ("successText", t.success_text),
                            ("chipDueFg", t.chip_due_fg),
                            ("chipScheduledFg", t.chip_scheduled_fg),
                            ("chipReminderFg", t.chip_reminder_fg),
                            ("chipRecurrenceFg", t.chip_recurrence_fg),
                            ("syntaxKeyword", syn.keyword),
                            ("syntaxType", syn.r#type),
                            ("syntaxFunction", syn.function),
                            ("syntaxString", syn.string),
                            ("syntaxNumber", syn.number),
                            ("syntaxMeta", syn.meta),
                        ];
                        for (name, fg) in texts {
                            assert!(
                                contrast(fg, bg) >= 4.5,
                                "dark={dark} {surface_name} {accent_name} {custom}: {}",
                                describe(name, fg, bg)
                            );
                        }
                    }
                    let l = relative_luminance(a.accent);
                    let lh = relative_luminance(a.accent_hover);
                    if a.accent != black && a.accent != white {
                        assert!(
                            if dark { lh >= l } else { lh <= l },
                            "{} -> {}",
                            to_hex(a.accent),
                            to_hex(a.accent_hover)
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn modal_scrim_makes_the_page_recede() {
    for dark in [false, true] {
        let mut all_surfaces: Vec<&str> = surface_names(dark).to_vec();
        all_surfaces.push(new_look_surface(dark));
        for surface_name in all_surfaces {
            let s = surface(surface_name, dark);
            let t = text_colors(dark, surface_name);
            let scrim = modal_scrim(dark, &s, &t);
            let under = |c: Rgb| over(scrim.color, scrim.alpha, c);
            let page = under(s.bg);
            for (name, fg) in [("fg", t.fg), ("fgMuted", t.fg_muted)] {
                assert!(
                    contrast(under(fg), page) <= 3.6,
                    "{}",
                    describe(name, under(fg), page)
                );
                if name == "fg" {
                    assert!(
                        contrast(under(fg), page) >= 2.4,
                        "{}",
                        describe(name, under(fg), page)
                    );
                }
                assert!(
                    contrast(under(fg), page) >= 1.4,
                    "{}",
                    describe(name, under(fg), page)
                );
            }
            if !dark {
                assert!(
                    contrast(s.bg_elevated, page) >= 1.25,
                    "{}",
                    describe("bgElevated", s.bg_elevated, page)
                );
            } else {
                assert!(
                    contrast(s.border_strong, page) >= 1.5,
                    "{}",
                    describe("borderStrong", s.border_strong, page)
                );
            }
            let expected = to_hex_argb(scrim.color, scrim.alpha);
            assert_eq!(
                palette_map(dark, surface_name, surface_name, "red", "", false)["scrimModal"],
                expected
            );
            assert_eq!(expected.len(), 9);
        }
    }
}

#[test]
fn custom_accent_is_derived() {
    let rows = [
        ("#3b7dd8", false, true),
        ("#ffff00", false, false),
        ("#1a237e", true, false),
        ("#ffff00", true, true),
    ];
    for (custom, dark, keeps_base) in rows {
        let s = surface(if dark { "slate" } else { "paper" }, dark);
        let a = accent("custom", custom, dark, &s, false);
        assert_eq!(a.accent == rgb(custom), keeps_base, "{custom}");
        if !keeps_base {
            let base = relative_luminance(rgb(custom));
            assert!(if dark {
                relative_luminance(a.accent) > base
            } else {
                relative_luminance(a.accent) < base
            });
        }
        assert_eq!(
            to_hex(accent("custom", &custom.to_uppercase(), dark, &s, false).accent_text),
            to_hex(a.accent_text)
        );
    }
}

#[test]
fn parse_color_rows() {
    let rows = [
        ("#a1b2c3", "#a1b2c3"),
        ("#A1B2C3", "#a1b2c3"),
        ("#abc", "#aabbcc"),
        ("  #00ff7f ", "#00ff7f"),
        ("", ""),
        ("#", ""),
        ("#12", ""),
        ("#12345", ""),
        ("#1234567", ""),
        ("#80a1b2c3", ""),
        ("a1b2c3", ""),
        ("rgb(1,2,3)", ""),
        ("czerwony", ""),
        ("ąę", ""),
        ("#a1b2cę", ""),
        ("#a1 b2c", ""),
    ];
    for (text, hex) in rows {
        let got = parse_color(text).map_or_else(String::new, to_hex);
        assert_eq!(got, hex, "input={text:?}");
    }
}

#[test]
fn luminance_and_contrast() {
    let black = Rgb::new(0, 0, 0);
    let white = Rgb::new(255, 255, 255);
    assert_eq!(relative_luminance(black), 0.0);
    assert_eq!(relative_luminance(white), 1.0);
    assert_eq!(contrast(black, white), 21.0);
    assert_eq!(contrast(white, black), 21.0);
    assert_eq!(contrast(rgb("#777777"), rgb("#777777")), 1.0);
    assert!(contrast(white, rgb("#e2574c")) < 4.5);
    assert!(contrast(white, rgb("#c4463a")) >= 4.5);
    assert_eq!(over(white, 0.5, black), Rgb::new(128, 128, 128));
    assert_eq!(over(rgb("#e2574c"), 0.0, rgb("#fbf7ee")), rgb("#fbf7ee"));
    assert_eq!(over(rgb("#e2574c"), 1.0, rgb("#fbf7ee")), rgb("#e2574c"));
}

#[test]
fn font_families() {
    let to_vec = |xs: &[&str]| -> Vec<String> { xs.iter().map(|s| (*s).to_string()).collect() };
    let rows: &[(&[&str], &[&str])] = &[
        (&[], &[]),
        (
            &[
                ".SF NS",
                "Noto Color Emoji",
                "Symbol",
                "Noto Sans Math",
                "Noto Sans Symbols 2",
                "OpenSymbol",
                "Wingdings 3",
                "BrulionEmoji",
                "BrulionMath",
                "   ",
                "DejaVu Sans",
            ],
            &["DejaVu Sans"],
        ),
        (
            &["Mathilde", "Symbolic Serif", "Emojione Text"],
            &["Emojione Text", "Mathilde", "Symbolic Serif"],
        ),
        (
            &[
                "Łato",
                "Mono",
                "Lato",
                "Źródło Serif",
                "Zabytek",
                "żółw Sans",
                "ąbc",
                "Abc",
            ],
            &[
                "Abc",
                "ąbc",
                "Lato",
                "Łato",
                "Mono",
                "Zabytek",
                "Źródło Serif",
                "żółw Sans",
            ],
        ),
        (
            &["Noto Serif", "noto serif", " Noto Serif ", "B"],
            &["B", "Noto Serif"],
        ),
        (&["Font 10", "Font 2"], &["Font 2", "Font 10"]),
    ];
    for &(input, expected) in rows {
        assert_eq!(filter_font_families(&to_vec(input)), to_vec(expected));
    }
}

#[test]
fn palette_facade() {
    let m = palette_map(false, "paper", "slate", "red", "", false);
    assert_eq!(m["bg"], "#fbf7ee");
    assert_eq!(m["accent"], "#e2574c");
    assert_eq!(
        palette_map(true, "white", "black", "green", "", false)["bg"],
        "#000000"
    );
    assert_eq!(
        palette_map(false, "white", "black", "green", "", false)["bg"],
        "#ffffff"
    );
    assert_eq!(accent_names()[0], "coral");
    assert_eq!(accent_swatch("red", "", false, "paper", false), "#e2574c");
    assert_eq!(accent_swatch("coral", "", false, "paper", false), "#c4422f");
    assert_eq!(accent_swatch("coral", "", true, "black", false), "#ff7a66");
    assert_eq!(
        accent_swatch("custom", "#3b7dd8", false, "paper", false),
        "#3b7dd8"
    );
    assert_eq!(normalize_color(" #ABC "), "#aabbcc");
    assert_eq!(normalize_color("żółty"), "");
    assert_eq!(contrast_ratio("#000000", "#ffffff"), 21.0);
    assert_eq!(contrast_ratio("#000000", "biały"), 0.0);
}

#[test]
fn color_text_rows() {
    let rows = [
        (1.0, 1.0, 1.0, 1.0, "#ffffff"),
        (
            226.0 / 255.0,
            87.0 / 255.0,
            76.0 / 255.0,
            23593.0 / 65535.0,
            "#5ce2574c",
        ),
        (226.0 / 255.0, 87.0 / 255.0, 76.0 / 255.0, 0.28, "#47e2574c"),
        (
            111.0 / 255.0,
            191.0 / 255.0,
            138.0 / 255.0,
            0.32,
            "#526fbf8a",
        ),
        (63.0 / 255.0, 143.0 / 255.0, 90.0 / 255.0, 0.30, "#4d3f8f5a"),
        (0.0, 0.0, 0.0, 0.0, "#00000000"),
        (2.0, -1.0, 0.5, 1.5, "#ff0080"),
    ];
    for (r, g, b, a, expected) in rows {
        assert_eq!(color_text(r, g, b, a), expected);
    }
}

#[test]
fn theme_colors_follow_inputs() {
    let mut c = ThemeColors::new();
    assert_eq!(c.map(), &palette_map(false, "", "", "", "", false));
    assert_eq!(c.bg(), "#fbf7ee");
    assert_eq!(c.accent(), "#c4422f");
    assert_eq!(c.accent_on(), "#ffffff");
    let _ = c.take_events();

    c.set_dark(true);
    assert_eq!(c.bg(), "#1e1f24");
    c.set_dark_surface("black");
    assert_eq!(c.bg(), "#000000");
    assert_eq!(c.accent_on(), "#2b0a05");
    c.set_dark_surface("slate");
    assert_eq!(c.bg(), "#1c2130");
    assert_eq!(c.map(), &palette_map(true, "", "slate", "", "", false));
    c.set_accent_name("custom");
    c.set_custom_accent("#3b7dd8");
    assert_eq!(
        c.map(),
        &palette_map(true, "", "slate", "custom", "#3b7dd8", false)
    );
    let changes_before = c
        .take_events()
        .into_iter()
        .filter(|&e| e == ThemeColorsEvent::ColorsChanged)
        .count();
    assert!(changes_before >= 3);

    c.set_light_surface("white"); // not shown in dark mode: colours stay
    let changes_after = c
        .take_events()
        .into_iter()
        .filter(|&e| e == ThemeColorsEvent::ColorsChanged)
        .count();
    assert_eq!(changes_after, 0);
}

#[test]
fn theme_colors_take_overrides() {
    let mut c = ThemeColors::new();
    assert!(c.overrides().is_empty());
    assert_eq!(c.map(), &palette_map(false, "", "", "", "", false));
    let _ = c.take_events();

    let mut light = VariantMap::new();
    light.insert("accent".into(), vtext("#1f8a80"));
    light.insert("bg".into(), vtext("#f4ecd8"));
    light.insert("danger".into(), vtext("#9b1c1c"));
    light.insert("radius".into(), Variant::Double(12.0));
    light.insert("fontUi".into(), vtext("Literata"));

    let mut dark = VariantMap::new();
    dark.insert("bg".into(), vtext("#0b0d10"));
    dark.insert("fgOnAccent".into(), vtext("#000000"));

    c.set_override_tokens(light, dark);
    assert_eq!(c.take_events(), vec![ThemeColorsEvent::ColorsChanged]);
    assert_eq!(c.bg(), "#f4ecd8");
    assert_eq!(c.accent(), "#1f8a80");

    let custom = palette_map(false, "", "", "custom", "#1f8a80", false);
    assert_eq!(c.accent_text(), custom["accentText"]);
    assert_eq!(c.accent_solid(), custom["accentSolid"]);
    assert_eq!(c.accent_on(), custom["accentOn"]);
    assert_eq!(c.fg(), palette_map(false, "", "", "", "", false)["fg"]);

    assert_eq!(c.overrides()["danger"].to_qstring(), "#9b1c1c");
    assert_eq!(pick_number(c.overrides(), "radius", 7), 12);
    assert_eq!(pick_number(c.overrides(), "radiusLg", 10), 10);
    assert_eq!(pick_text(c.overrides(), "fontUi", "Inter"), "Literata");
    assert_eq!(
        pick_text(c.overrides(), "fontMono", "JetBrains Mono"),
        "JetBrains Mono"
    );

    c.set_dark(true);
    assert_eq!(c.bg(), "#0b0d10");
    assert_eq!(c.accent_on(), "#000000");
    assert_eq!(c.accent(), "#ff7a66");
    assert!(!c.overrides().contains_key("danger"));

    c.set_override_tokens(VariantMap::new(), VariantMap::new());
    assert_eq!(c.map(), &palette_map(true, "", "", "", "", false));
    assert!(c.overrides().is_empty());
    assert_eq!(pick_number(c.overrides(), "radius", 7), 7);
}

#[test]
fn new_look_is_nocny2() {
    let papier2: &[(&str, &str)] = &[
        ("bg", "#fbfcfd"),
        ("bgRail", "#e9ecf0"),
        ("bgPane", "#f0f2f5"),
        ("bgSunken", "#f0f2f5"),
        ("bgElevated", "#ffffff"),
        ("accent", "#b8461c"),
        ("accentText", "#a63f19"),
        ("accentSolid", "#b8461c"),
        ("accentOn", "#ffffff"),
        ("fg", "#1f2430"),
        ("fgMuted", "#4c5361"),
        ("fgFaint", "#5b616e"),
        ("link", "#2a5fc0"),
        ("tagFg", "#6a4bd6"),
        ("dangerText", "#c01f43"),
        ("warningText", "#8a5900"),
        ("successText", "#1b7046"),
        ("chipDueFg", "#4c5361"),
        ("chipReminderFg", "#8a5900"),
        ("marginTickReminder", "#8a5900"),
        ("marginTickOverdue", "#c01f43"),
        ("marginTickAgent", "#6a4bd6"),
        ("marginTickConflict", "#2a5fc0"),
        ("marginTickEdit", "#b8461c"),
        ("agent", "#6a4bd6"),
    ];
    let nocny2: &[(&str, &str)] = &[
        ("bg", "#000000"),
        ("bgRail", "#08080a"),
        ("bgPane", "#0e0e11"),
        ("bgSunken", "#141417"),
        ("bgElevated", "#1c1c20"),
        ("bgElevated2", "#26262b"),
        ("accent", "#ff7a66"),
        ("accentText", "#ff8a78"),
        ("accentSolid", "#ff7a66"),
        ("accentOn", "#1a0703"),
        ("fg", "#ededf0"),
        ("fgMuted", "#a9a9b1"),
        ("fgFaint", "#94949c"),
        ("link", "#86b7ff"),
        ("tagFg", "#b9a2ff"),
        ("dangerText", "#ff6e88"),
        ("warningText", "#f2b33d"),
        ("successText", "#7fd1a8"),
        ("chipDueFg", "#a9a9b1"),
        ("chipReminderFg", "#f2b33d"),
        ("marginTickReminder", "#f2b33d"),
        ("marginTickOverdue", "#ff5d7a"),
        ("marginTickAgent", "#b9a2ff"),
        ("marginTickConflict", "#86b7ff"),
        ("marginTickEdit", "#ff7a66"),
        ("agent", "#b9a2ff"),
        ("agentBg", "#21b9a2ff"),
    ];
    for (dark, expected) in [(false, papier2), (true, nocny2)] {
        for (light, dark_name) in [("paper", "graphite"), ("white", "black")] {
            let m = palette_map(dark, light, dark_name, "coral", "", true);
            for &(k, v) in expected {
                assert_eq!(m[k], v, "dark={dark} key={k}");
            }
        }
        assert!(!surface_names(dark).contains(&new_look_surface(dark)));
        assert_eq!(
            new_look_surface(dark),
            if dark { "nocny2" } else { "papier2" }
        );
        let m = palette_map(dark, "", "", "", "", true);
        assert_ne!(m["dangerText"], m["accentText"]);
        let blue = palette_map(dark, "", "", "blue", "", true);
        assert_eq!(blue["marginTickEdit"], blue["accent"]);
        assert_ne!(blue["accent"], m["accent"]);
        assert_eq!(blue["marginTickReminder"], m["marginTickReminder"]);
    }
}

#[test]
fn new_look_tokens_readable() {
    for dark in [false, true] {
        let m = palette_map(dark, "", "", "coral", "", true);
        let t = new_look_tokens(dark);
        let s = surface(new_look_surface(dark), dark);
        let fg = rgb(&m["fg"]);
        let danger = rgb(&t["danger"]);
        assert!(
            contrast(rgb(&t["dangerFg"]), danger) >= 4.5,
            "{}",
            describe("dangerFg on danger", rgb(&t["dangerFg"]), danger)
        );
        assert!(contrast(rgb(&t["dangerFg"]), rgb(&t["dangerHover"])) >= 4.5);
        for bg in [s.bg, s.bg_elevated, s.bg_sunken] {
            let chips = [
                ("chipDueBg", "chipDueFg", rgb(&m["chipDueFg"])),
                (
                    "chipScheduledBg",
                    "chipScheduledFg",
                    rgb(&m["chipScheduledFg"]),
                ),
                (
                    "chipRecurrenceBg",
                    "chipRecurrenceFg",
                    rgb(&m["chipRecurrenceFg"]),
                ),
                ("chipDoneBg", "chipDoneFg", rgb(&t["chipDoneFg"])),
                ("chipNeutralBg", "fgMuted", rgb(&m["fgMuted"])),
                ("chipOverdueBg", "dangerText", rgb(&m["dangerText"])),
                ("dangerBg", "dangerText", rgb(&m["dangerText"])),
                ("tagBg", "tagFg", rgb(&m["tagFg"])),
                ("successBg", "successText", rgb(&m["successText"])),
                ("infoBg", "infoText", rgb(&t["infoText"])),
            ];
            for (bg_name, fg_name, text) in chips {
                let tint = token_over(&t, bg_name, bg);
                assert!(
                    contrast(text, tint) >= 4.5,
                    "{}",
                    describe(&format!("{fg_name} on {bg_name}"), text, tint)
                );
            }
            if t.contains_key("chipReminderBg") {
                let tint = token_over(&t, "chipReminderBg", bg);
                let text = rgb(&m["chipReminderFg"]);
                assert!(contrast(text, tint) >= 4.5);
            }
            let selected = token_over(&t, "selection", bg);
            assert!(contrast(fg, selected) >= 4.5);
            let found = over(rgb("#f2b33d"), if dark { 0.30 } else { 0.38 }, bg);
            assert!(contrast(fg, found) >= 4.5);
            let found_sel = over(
                rgb("#f2b33d"),
                if dark { 0.30 } else { 0.38 },
                token_over(&t, "bgSelected", bg),
            );
            assert!(contrast(fg, found_sel) >= 4.5);
            let current = over(rgb("#f2b33d"), if dark { 0.44 } else { 0.90 }, bg);
            assert!(contrast(fg, current) >= 4.5);
            assert!(contrast(current, found) >= 1.3);
            let agent_c = rgb(&m["agent"]);
            let agent_tint = token_over(&m, "agentBg", bg);
            assert!(contrast(agent_c, agent_tint) >= 4.5);
            let hover = token_over(&t, "bgHover", bg);
            let pressed = token_over(&t, "bgPressed", bg);
            assert!(contrast(hover, bg) >= 1.05);
            assert!(contrast(pressed, bg) > contrast(hover, bg));
            assert!(contrast(fg, pressed) >= 4.5);
        }
        let focus = t
            .get("focusRing")
            .map_or_else(|| rgb("#9fc3e6"), |v| rgb(v));
        for bg in text_surfaces(&s) {
            assert!(contrast(focus, bg) >= 3.0);
            for tick in [
                "marginTickReminder",
                "marginTickOverdue",
                "marginTickAgent",
                "marginTickConflict",
                "marginTickEdit",
            ] {
                assert!(contrast(rgb(&m[tick]), bg) >= 3.0);
            }
        }
        for (k, v) in &t {
            assert!(
                (v.len() == 7 || v.len() == 9) && v.starts_with('#'),
                "{k} {v}"
            );
        }
    }
}

#[test]
fn secondary_text_on_every_layer() {
    for dark in [false, true] {
        let mut all_surfaces: Vec<&str> = surface_names(dark).to_vec();
        all_surfaces.push(new_look_surface(dark));
        for surface_name in all_surfaces {
            let new_look = surface_name == new_look_surface(dark);
            let m = if new_look {
                palette_map(dark, "", "", "coral", "", true)
            } else {
                palette_map(dark, surface_name, surface_name, "coral", "", false)
            };
            let own = if new_look {
                new_look_tokens(dark)
            } else {
                BTreeMap::new()
            };
            let s: Surface = surface(surface_name, dark);
            let shade_ink = if dark { rgb("#d3d8e2") } else { rgb("#1f2430") };
            let shade = |name: &str, alpha_dark: f64, alpha_light: f64, bg: Rgb| -> Rgb {
                if own.contains_key(name) {
                    token_over(&own, name, bg)
                } else {
                    over(shade_ink, if dark { alpha_dark } else { alpha_light }, bg)
                }
            };
            let mut layers_list = Vec::new();
            for (name, bg) in [
                ("bg", s.bg),
                ("bgElevated", s.bg_elevated),
                ("bgElevated2", s.bg_elevated2),
                ("bgSunken", s.bg_sunken),
                ("bgRail", s.bg_rail),
                ("bgPane", s.bg_pane),
            ] {
                layers_list.push((name.to_string(), bg));
                layers_list.push((format!("{name} hover"), shade("bgHover", 0.06, 0.055, bg)));
            }
            let text_names = [
                "fgMuted",
                "fgFaint",
                "link",
                "linkMissing",
                "tagFg",
                "dangerText",
                "warningText",
                "successText",
                "chipDueFg",
                "chipScheduledFg",
                "chipReminderFg",
                "chipRecurrenceFg",
                "accentText",
                "agent",
            ];
            let mut colors: Vec<(&str, Rgb)> =
                text_names.iter().map(|&n| (n, rgb(&m[n]))).collect();
            for name in ["infoText", "chipDoneFg", "linkHover"] {
                if let Some(v) = own.get(name) {
                    colors.push((name, rgb(v)));
                }
            }
            let mut failures = Vec::new();
            for (layer, bg) in &layers_list {
                for &(name, fg) in &colors {
                    if (name == "fgFaint" || name == "chipDoneFg") && layer == "bgElevated2 hover" {
                        continue;
                    }
                    if contrast(fg, *bg) < 4.5 {
                        failures.push(describe(&format!("{name} on {layer}"), fg, *bg));
                    }
                }
            }
            assert!(
                failures.is_empty(),
                "dark={dark} {surface_name}:\n{}",
                failures.join("\n")
            );
        }
    }
}

#[test]
fn roles_in_every_look() {
    for dark in [false, true] {
        for &name in surface_names(dark) {
            let m = palette_map(dark, name, name, "coral", "", false);
            assert_eq!(m["bgRail"], m["bgSunken"]);
            assert_eq!(m["bgPane"], m["bgSunken"]);
            assert_eq!(m["marginTickOverdue"], m["dangerText"]);
            assert_eq!(m["marginTickReminder"], m["warningText"]);
            assert_eq!(m["agent"], m["tagFg"]);
            assert_eq!(m["marginTickEdit"], m["accent"]);
            assert_eq!(m["syntaxKeyword"], to_hex(syntax_colors(dark).keyword));
            assert_eq!(m["syntaxMeta"], to_hex(syntax_colors(dark).meta));
        }
    }
}

#[test]
fn theme_colors_take_new_look() {
    let mut c = ThemeColors::new();
    c.set_dark(true);
    c.set_dark_surface("graphite");
    let before = c.map().clone();
    c.set_new_look(true);
    assert_eq!(c.bg(), "#000000");
    assert_eq!(c.bg_pane(), "#0e0e11");
    assert_eq!(c.map(), &palette_map(true, "", "graphite", "", "", true));
    let expected_nl: VariantMap = new_look_tokens(true)
        .into_iter()
        .map(|(k, v)| (k, Variant::String(v)))
        .collect();
    assert_eq!(c.overrides(), &expected_nl);
    assert_eq!(c.overrides()["danger"].to_qstring(), "#ff5d7a");

    let mut dark_ov = VariantMap::new();
    dark_ov.insert("danger".into(), vtext("#9b1c1c"));
    dark_ov.insert("bg".into(), vtext("#0b0d10"));
    c.set_override_tokens(VariantMap::new(), dark_ov);
    assert_eq!(c.overrides()["danger"].to_qstring(), "#9b1c1c");
    assert_eq!(
        c.overrides()["focusRing"].to_qstring(),
        new_look_tokens(true)["focusRing"]
    );
    assert_eq!(c.bg(), "#0b0d10");

    c.set_override_tokens(VariantMap::new(), VariantMap::new());
    c.set_dark(false);
    assert_eq!(c.bg(), "#fbfcfd");
    assert_eq!(c.overrides()["focusRing"].to_qstring(), "#2f6fd0");

    c.set_new_look(false);
    c.set_dark(true);
    assert_eq!(c.map(), &before);
    assert!(c.overrides().is_empty());
}

#[test]
fn css_variables_export() {
    let mut c = ThemeColors::new();
    c.set_dark(true);
    c.set_new_look(true);
    let mut dark_ov = VariantMap::new();
    dark_ov.insert("radius".into(), Variant::Double(10.0));
    dark_ov.insert("fontUi".into(), vtext("Inter"));
    c.set_override_tokens(VariantMap::new(), dark_ov);
    let vars = c.css_variables();
    assert_eq!(vars["--brulion-bg"], "#000000");
    assert_eq!(vars["--brulion-bg-elevated2"], "#26262b");
    assert_eq!(vars["--brulion-agent-bg"], "#b9a2ff21");
    assert_eq!(vars["--brulion-danger"], "#ff5d7a");
    assert_eq!(vars["--brulion-radius"], "10px");
    assert_eq!(vars["--brulion-font-ui"], "Inter");
}
