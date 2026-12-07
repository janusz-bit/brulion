use std::collections::HashSet;
use std::rc::Rc;

use brulion_app_ui::palette::{ThemeColors, ThemeOverrides, palette_map};
use brulion_app_ui::themepages::testing::FakeThemePagesHost;
use brulion_app_ui::themepages::{ThemePages, ThemePagesEvent, issue_text};
use brulion_extensions::themepage::{ThemeIssue, ThemeIssueKind};

const K_THEME: &str = "Motywy/Sepia.md";
const K_THEME_PAGE: &str = concat!(
    "---\n",
    "tags: [motyw]\n",
    "opis: Papier i morska zieleń\n",
    "---\n",
    "Ciepły motyw.\n",
    "\n",
    "```theme\n",
    "accent: #1f8a80\n",
    "radius: 9\n",
    "bgg: #000000\n",
    "jasny:\n",
    "  bg: #f4ecd8\n",
    "ciemny:\n",
    "  bg: #14110c\n",
    "```\n",
);

#[test]
fn theme_pages_apply() {
    let host = Rc::new(FakeThemePagesHost::new());
    host.write_note("Dom.md", "# Dom\n- zadanie\n");
    host.write_note(K_THEME, K_THEME_PAGE);

    let mut themes = ThemePages::new(host.clone());
    let _ = themes.take_events();
    assert_eq!(themes.count(), 1);
    let rows = themes.pages();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.title, "Sepia");
    assert_eq!(row.description, "Papier i morska zieleń");
    assert_eq!(row.issues, 1);
    assert_eq!(row.tokens, 4);
    assert_eq!(row.light_bg, "#f4ecd8");
    assert_eq!(row.dark_accent, "#1f8a80");
    assert!(!row.current);

    assert!(themes.is_theme_page(K_THEME));
    assert!(!themes.page_applied(K_THEME));
    assert_eq!(themes.page_issue_line(K_THEME), Some(9));
    assert!(
        themes.page_issue_text(K_THEME).contains("bgg"),
        "{}",
        themes.page_issue_text(K_THEME)
    );
    let state = themes.page_state(K_THEME).expect("theme page state");
    assert_eq!(state.issues.len(), 1);
    assert!(themes.page_state("Dom.md").is_none());
    assert!(host.overridden(false, "accent").is_empty());

    // Picked: notebook's choice, in force in both modes.
    assert!(!themes.pick("Dom.md"));
    assert!(themes.pick(K_THEME));
    assert!(themes.take_events().contains(&ThemePagesEvent::Changed));
    assert_eq!(host.state.borrow().notebook_theme, K_THEME);
    assert_eq!(themes.current(), K_THEME);
    assert!(themes.page_applied(K_THEME));
    assert_eq!(host.overridden(false, "accent"), "#1f8a80");
    assert_eq!(host.overridden(true, "accent"), "#1f8a80");
    assert_eq!(host.overridden(false, "bg"), "#f4ecd8");
    assert_eq!(host.overridden(true, "bg"), "#14110c");
    assert_eq!(
        host.state.borrow().overrides.tokens(false)["radius"].to_qstring(),
        "9"
    );
    assert!(
        !host
            .state
            .borrow()
            .overrides
            .tokens(false)
            .contains_key("bgg")
    );

    // Edited while in force: applied again.
    let edited = K_THEME_PAGE.replace("accent: #1f8a80", "accent: #c4422f");
    host.write_note(K_THEME, &edited);
    themes.on_files_changed(&[K_THEME.to_string()]);
    assert_eq!(host.overridden(false, "accent"), "#c4422f");
    assert_eq!(host.overridden(true, "bg"), "#14110c");

    // Device-only choice: none here, notebook's stays.
    themes.set_device_only(true);
    assert!(themes.device_only());
    assert_eq!(themes.current(), K_THEME);
    assert!(themes.pick(""));
    assert!(host.overridden(false, "accent").is_empty());
    assert_eq!(themes.notebook_theme(), K_THEME);
    themes.set_device_only(false);
    assert_eq!(host.overridden(false, "accent"), "#c4422f");

    // Notebook's choice cleared via config change, then restored.
    host.state.borrow_mut().notebook_theme.clear();
    themes.on_config_changed();
    assert!(themes.current().is_empty());
    assert!(host.overridden(false, "accent").is_empty());
    host.state.borrow_mut().notebook_theme = K_THEME.to_string();
    themes.on_config_changed();
    assert_eq!(host.overridden(false, "accent"), "#c4422f");

    // Missing page: nothing applies, missing() is true.
    host.state.borrow_mut().notebook_theme = "Motywy/Nie ma.md".to_string();
    themes.on_config_changed();
    assert!(themes.missing());
    assert!(host.overridden(false, "accent").is_empty());
    host.state.borrow_mut().notebook_theme = K_THEME.to_string();
    themes.on_config_changed();
    assert!(!themes.missing());

    // Renamed: still the notebook's theme.
    let renamed = "Motywy/Sepia ciepła.md";
    host.rename_note(K_THEME, renamed);
    host.state.borrow_mut().notebook_theme = renamed.to_string();
    themes.on_path_renamed(K_THEME, renamed);
    assert_eq!(themes.current(), renamed);
    assert_eq!(host.overridden(false, "accent"), "#c4422f");
    assert!(!themes.missing());
}

#[test]
fn device_only_pick_follows_rename() {
    let host = Rc::new(FakeThemePagesHost::new());
    host.write_note(K_THEME, K_THEME_PAGE);
    let mut themes = ThemePages::new(host.clone());
    themes.set_device_only(true);
    assert!(themes.pick(K_THEME));

    let renamed = "Motywy/Sepia 2.md";
    host.rename_note(K_THEME, renamed);
    themes.on_path_renamed(K_THEME, renamed);
    assert_eq!(themes.current(), renamed);
    assert!(!themes.missing());
}

#[test]
fn the_look_is_exported() {
    let host = Rc::new(FakeThemePagesHost::new());
    {
        let mut st = host.state.borrow_mut();
        st.appearance.accent_color = "teal".to_string();
        st.appearance.dark_surface = "black".to_string();
        st.appearance.light_surface = "paper".to_string();
    }
    let mut themes = ThemePages::new(host.clone());
    let path = themes.export_current();
    assert!(!path.is_empty());
    assert!(
        path.starts_with("Motywy/") || path.starts_with("Themes/"),
        "{path}"
    );
    themes.on_files_changed(std::slice::from_ref(&path));
    assert_eq!(themes.count(), 1);
    assert!(themes.is_theme_page(&path));
    assert_eq!(themes.page_issue_count(&path), 0);

    let content = host
        .state
        .borrow()
        .index
        .content(&path)
        .unwrap()
        .to_string();
    assert!(content.contains("```theme\n"));
    assert!(content.contains("tags: [motyw]") || content.contains("tags: [theme]"));
    assert!(themes.pick(&path));
    assert_eq!(host.overridden(true, "bg"), "#000000");
    assert!(!host.overridden(false, "accent").is_empty());

    let mut ov = ThemeOverrides::new();
    ov.set_tokens(
        host.state.borrow().overrides.tokens(false).clone(),
        host.state.borrow().overrides.tokens(true).clone(),
    );
    let mut light = ThemeColors::new();
    let mut dark = ThemeColors::new();
    dark.set_dark(true);
    for c in [&mut light, &mut dark] {
        c.set_theme_overrides(ov.clone());
        c.set_light_surface("paper");
        c.set_dark_surface("graphite");
        c.set_accent_name("coral");
    }
    assert_eq!(dark.bg(), "#000000");
    assert_eq!(
        dark.accent(),
        palette_map(true, "paper", "black", "teal", "", false)["accent"]
    );
    assert_eq!(
        light.accent_text(),
        palette_map(false, "paper", "black", "teal", "", false)["accentText"]
    );
}

#[test]
fn export_english_and_missing_font_issue() {
    let host = Rc::new(FakeThemePagesHost::new());
    {
        let mut st = host.state.borrow_mut();
        st.language = "en".to_string();
        st.installed_fonts = Some(HashSet::from(["Inter".to_string()]));
    }
    host.write_note(
        "Themes/BadFont.md",
        "---\ntags: [theme]\n---\n```theme\nfontUi: NoSuchFont\n```\n",
    );
    let mut themes = ThemePages::new(host.clone());
    assert_eq!(themes.page_issue_count("Themes/BadFont.md"), 1);
    assert_eq!(
        themes.page_issue_text("Themes/BadFont.md"),
        "the font “NoSuchFont” is not installed on this device"
    );

    let exported = themes.export_current();
    assert_eq!(exported, "Themes/My theme.md");
    let content = host
        .state
        .borrow()
        .index
        .content(&exported)
        .unwrap()
        .to_string();
    assert!(content.contains("tags: [theme]"));
    assert!(content.contains("2026-11-21"));
    // Exporting again fails because the page already exists.
    assert!(themes.export_current().is_empty());
    // Removing a theme page clears it from the controller.
    themes.on_path_removed("Themes/BadFont.md");
    assert!(!themes.is_theme_page("Themes/BadFont.md"));
}

#[test]
fn issue_texts_cover_all_kinds() {
    let mk = |kind, token: &str, value: &str, detail: &str| ThemeIssue {
        line: 0,
        kind,
        token: token.into(),
        value: value.into(),
        detail: detail.into(),
    };
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::Syntax, "", "oops", "")),
        "“oops” is not “token: value”"
    );
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::UnknownToken, "xyz", "", "")),
        "no token “xyz”"
    );
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::UnknownToken, "bgg", "", "bg")),
        "no token “bgg” (did you mean “bg”?)"
    );
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::BadColor, "bg", "red", "")),
        "“bg” is not a colour: “red” (#rrggbb)"
    );
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::BadNumber, "radius", "99", "0 … 32")),
        "“radius” is a number from 0 … 32: “99”"
    );
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::BadFont, "fontUi", "x", "")),
        "“fontUi” is not a font's name"
    );
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::MissingFont, "fontUi", "Foo", "")),
        "the font “Foo” is not installed on this device"
    );
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::ModeInMode, "dark", "", "light")),
        "“dark:” inside “light:”"
    );
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::ModeValue, "dark", "#000", "")),
        "“dark:” starts the mode's tokens on the lines below it"
    );
    assert_eq!(
        issue_text(&mk(ThemeIssueKind::TooMany, "bg", "", "200")),
        "more than 200 tokens"
    );
}
