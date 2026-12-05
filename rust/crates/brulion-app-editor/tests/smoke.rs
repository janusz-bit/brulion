//! A first look at the controller over the fake host: the sample page loads and round-trips,
//! typing is one undo step.

use std::rc::Rc;

use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;

fn page(content: &str) -> (Rc<FakeEditorHost>, PageController) {
    let host = Rc::new(FakeEditorHost::new());
    host.set_file("Notatki/Strona.md", content);
    let mut page = PageController::new();
    page.set_now("2026-10-15 10:00");
    page.set_save_delay(0);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path("Notatki/Strona.md");
    (host, page)
}

#[test]
fn sample_round_trips() {
    let (_host, page) = page(brulion_app_editor::fake_host::SAMPLE_NOTE);
    assert_eq!(page.text(), brulion_app_editor::fake_host::SAMPLE_NOTE);
    assert!(page.blocks().count() > 10);
    for r in 0..page.blocks().count() {
        let row = page.blocks().row(r).unwrap();
        assert!(!row.raw.is_empty() || row.body.is_empty());
    }
}

#[test]
fn typing_is_one_step() {
    let (host, mut page) = page("- Zażółć\n- gęślą\n");
    page.start_editing(0, 0);
    page.set_edit_text(0, "Zażółć j", 10);
    page.set_edit_text(0, "Zażółć ja", 11);
    page.set_edit_text(0, "Zażółć jaź", 13);
    assert_eq!(page.text(), "- Zażółć jaź\n- gęślą\n");
    assert_eq!(host.file("Notatki/Strona.md"), "- Zażółć jaź\n- gęślą\n");
    page.undo();
    assert_eq!(page.text(), "- Zażółć\n- gęślą\n");
    assert!(!page.can_undo());
    page.redo();
    assert_eq!(page.text(), "- Zażółć jaź\n- gęślą\n");
    let r = page.split(0, 11);
    assert_eq!((r.row, r.cursor), (1, 0));
    assert_eq!(page.text(), "- Zażółć \n- jaź\n- gęślą\n");
    assert!(page.indent(1));
    assert_eq!(page.text(), "- Zażółć \n\t- jaź\n- gęślą\n");
}
