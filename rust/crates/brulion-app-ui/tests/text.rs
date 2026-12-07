use brulion_app_ui::text::{
    escape_html, find_highlighted_html, fold, fuzzy_match, fuzzy_rank_list, fuzzy_rank_texts,
    fuzzy_score, highlight_colors, hovered_link_html, mark_matches_html, page_icon, set_highlight,
    shortcut_keys, shortcut_keys_of,
};

#[test]
fn fold_diacritics() {
    assert_eq!(fold("Zażółć GĘŚLĄ Jaźń"), "zazolc gesla jazn");
    assert_eq!(fold(""), "");
}

#[test]
fn fuzzy_matches() {
    let rows = [
        ("syn", "Synchronizacja", true),
        ("zolw", "Żółw Fryderyk", true),
        ("ŻÓŁW", "zolw", true),
        ("plpd", "Plan podróży", true),
        ("plan pod", "Plan podróży", true),
        ("dp", "pd", false),
        ("synx", "Synchronizacja", false),
        ("abcdef", "abc", false),
        ("a", "", false),
    ];
    for (query, text, matches) in rows {
        assert_eq!(
            fuzzy_match(query, text).score > 0,
            matches,
            "{query:?} in {text:?}"
        );
    }
}

#[test]
fn fuzzy_empty_query() {
    let m = fuzzy_match("  ", "Cokolwiek");
    assert_eq!(m.score, 1);
    assert!(m.positions.is_empty());
}

#[test]
fn fuzzy_positions_map_to_original_utf8() {
    // "Mój żółw": M(0) ó(1..3) j(3) ' '(4) ż(5..7) ó(7..9) ł(9..11) w(11)
    let m = fuzzy_match("zolw", "Mój żółw");
    assert_eq!(m.positions, vec![5, 7, 9, 11]);

    // Decomposed: "z"(0) "o"(1) "\u{0301}"(2..4) "l"(4) "w"(5)
    let decomposed = "zo\u{0301}lw";
    let d = fuzzy_match("zolw", decomposed);
    assert!(d.score > 0);
    assert_eq!(d.positions.first(), Some(&0));
    assert_eq!(d.positions.last(), Some(&5));
}

#[test]
fn fuzzy_ranking() {
    let texts: Vec<String> = [
        "Ustawienia synchronizacji",
        "Synchronizacja",
        "Spis treści",
        "Synchronizuj teraz",
        "Kosz",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let ranked = fuzzy_rank_list("syn", &texts, 0, &[]);
    assert_eq!(ranked.len(), 3);
    assert_eq!(ranked[0].index, 1);
    assert_eq!(ranked[1].index, 3);
    assert_eq!(ranked[2].index, 0);

    assert!(fuzzy_score("pp", "Plan podróży") > fuzzy_score("pp", "Apple pie"));
    assert!(fuzzy_score("kosz", "Kosz") > fuzzy_score("kosz", "Koszyk zakupów"));
    assert!(fuzzy_score("graf", "Graf powiązań") > fuzzy_score("graf", "Go read a file"));
}

#[test]
fn fuzzy_rank_empty_query_and_limit() {
    let texts: Vec<String> = ["a", "b", "c"].into_iter().map(String::from).collect();
    let all = fuzzy_rank_list("", &texts, 0, &[]);
    assert_eq!(all.len(), 3);
    assert_eq!(all[2].index, 2);
    assert_eq!(fuzzy_rank_list("", &texts, 2, &[]).len(), 2);
}

#[test]
fn fuzzy_rank_secondary() {
    let texts = ["Gdańsk".to_string(), "Podróże".to_string()];
    let secondary = ["Projekty/Podróże".to_string(), String::new()];
    let ranked = fuzzy_rank_list("podroze", &texts, 0, &secondary);
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].index, 1);
    assert!(ranked[1].positions.is_empty());
}

#[test]
fn mark_matches_escapes() {
    // "<b>&ż": <(0) b(1) >(2) &(3) ż(4..6)
    assert_eq!(
        mark_matches_html("<b>&ż", &[0, 4], ""),
        "<b>&lt;</b>b&gt;&amp;<b>ż</b>"
    );
    assert_eq!(
        mark_matches_html("abc", &[1], "#ff0000"),
        "a<b><font color=\"#ff0000\">b</font></b>c"
    );
    assert_eq!(mark_matches_html("abc", &[7, 99], ""), "abc");
    // Multi-byte emoji is never split (even if byte inside it is passed).
    let emoji = "a\u{1F600}b";
    assert_eq!(mark_matches_html(emoji, &[1], ""), "a<b>\u{1F600}</b>b");
    assert_eq!(mark_matches_html(emoji, &[2], ""), "a<b>\u{1F600}</b>b");
    assert_eq!(
        escape_html("<script>\"x\"</script>"),
        "&lt;script&gt;&quot;x&quot;&lt;/script&gt;"
    );
}

#[test]
fn hovered_link_html_underlines_only_target() {
    let part =
        "<a href=\"part:1:Firma%2FAdam\" style=\"color:#2c6aa3;text-decoration:none\">Firma</a>";
    let page =
        "<a href=\"page:Firma%2FAdam\" style=\"color:#2c6aa3;text-decoration:none\">Adam</a>";
    let html = format!("{part}<span style=\"color:#535a6a\">/</span>{page}");
    assert_eq!(
        hovered_link_html(&html, "part:1:Firma%2FAdam"),
        format!(
            "{}<span style=\"color:#535a6a\">/</span>{page}",
            part.replace("none", "underline")
        )
    );
    assert_eq!(hovered_link_html(&html, ""), html);
    assert_eq!(hovered_link_html(&html, "page:Inna"), html);
}

#[test]
fn shortcut_keys_rows() {
    let rows: &[(&str, &[&str])] = &[
        ("Ctrl+Shift+F", &["Ctrl", "Shift", "F"]),
        ("Ctrl++", &["Ctrl", "+"]),
        ("++Ctrl", &["+", "Ctrl"]),
        ("Enter", &["Enter"]),
        ("↑+↓", &["↑", "↓"]),
        ("Alt+Up", &["Alt", "↑"]),
        ("Shift+Down", &["Shift", "↓"]),
        ("Alt+Left", &["Alt", "←"]),
        ("Ctrl+Shift+Right", &["Ctrl", "Shift", "→"]),
        ("PgUp", &["PgUp"]),
        ("Ctrl+U", &["Ctrl", "U"]),
        ("Alt+ł", &["Alt", "ł"]),
        ("", &[]),
        ("+", &["+"]),
    ];
    for &(seq, expected) in rows {
        let want: Vec<String> = expected.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(shortcut_keys(seq), want, "seq={seq:?}");
    }
}

#[test]
fn shortcut_keys_of_batch() {
    let keys = shortcut_keys_of(["Ctrl+K", "", "", "Alt+Up"]);
    assert_eq!(keys.len(), 4);
    assert_eq!(keys[0], vec!["Ctrl", "K"]);
    assert!(keys[1].is_empty());
    assert!(keys[2].is_empty());
    assert_eq!(keys[3], vec!["Alt", "↑"]);
}

#[test]
fn fuzzy_rank_texts_matches_order() {
    let texts: Vec<String> = ["Źródło Serif", "DejaVu Sans", "Zrodlo Mono", "Noto"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(fuzzy_rank_texts("", &texts, 0), texts);
    let ranked = fuzzy_rank_texts("zrodlo", &texts, 0);
    assert_eq!(ranked.len(), 2);
    assert!(ranked.contains(&"Źródło Serif".to_string()));
    assert!(ranked.contains(&"Zrodlo Mono".to_string()));
    assert_eq!(
        fuzzy_rank_texts("", &texts, 2),
        vec!["Źródło Serif".to_string(), "DejaVu Sans".to_string()]
    );
    let full = fuzzy_rank_list("o", &texts, 0, &[]);
    let expected: Vec<String> = full.iter().map(|r| texts[r.index].clone()).collect();
    assert_eq!(fuzzy_rank_texts("o", &texts, 0), expected);
}

#[test]
fn highlight_and_page_icon_and_find_highlight() {
    let colors = highlight_colors();
    assert_eq!(colors.len(), 10);
    assert_eq!(colors[0].name, "default");

    let edit = set_highlight("Ala ma kota", 4, 6, "default");
    assert!(edit.changed);
    assert_eq!(edit.text, "Ala ==ma== kota");
    assert_eq!((edit.from, edit.to), (6, 8));

    let bad = set_highlight("Ala", 0, 3, "nieznany");
    assert!(!bad.changed);
    assert_eq!(bad.text, "Ala");

    let emoji_icon = page_icon("🚀");
    assert_eq!(emoji_icon.kind, "emoji");
    assert_eq!(emoji_icon.name, "🚀");
    let app_icon = page_icon("LiBookOpen");
    assert_eq!(app_icon.kind, "app");
    assert_eq!(app_icon.name, "book-open");

    let html = "<span>Zażółć gęślą</span>";
    assert_eq!(
        find_highlighted_html(html, "", false, false, false, "#f2b33d"),
        html
    );
    let highlighted = find_highlighted_html(html, "zazolc", false, false, false, "#f2b33d");
    assert!(highlighted.contains("background-color:#f2b33d"));
}
