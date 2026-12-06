//! Task dependencies and clocks as the app's views use them (`tasktools.h`): the dependency
//! picker's candidates, a task's relations and the running clocks. (The C++ module has no test of
//! its own: the app's `tst_shell_*` rows cover it.)

use brulion_index::VaultIndex;
use brulion_markdown::value::Value;
use brulion_notebook::{
    dependency_candidates, first_task_with_id, running_clock_places, task_at, task_relations,
};

fn index() -> VaultIndex {
    let mut index = VaultIndex::default();
    index.update(
        "Zakupy.md",
        "- [ ] Kupić mleko 🆔 mleko\n- [ ] Zrobić zakupy ⛔ mleko\n  - [x] Lista\n- [x] Gotowe\n",
    );
    index.update("Inne.md", "- [ ] Kupić chleb\n- [ ] Mleko dla kota\n");
    index
}

fn text_of(v: &Value, key: &str) -> String {
    match v {
        Value::Map(m) => m.get(key).map(Value::to_qstring).unwrap_or_default(),
        _ => String::new(),
    }
}

#[test]
fn finds_places() {
    let index = index();
    let place = first_task_with_id(&index, "mleko").expect("a task with the id");
    assert_eq!(place.path, "Zakupy.md");
    assert_eq!(place.line, 0);
    assert!(first_task_with_id(&index, "brak").is_none());
    let second = task_at(&index, "Zakupy.md", 1).expect("a task");
    assert_eq!(second.task.text, "Zrobić zakupy");
    // A line of a child is the child's task.
    assert_eq!(
        task_at(&index, "Zakupy.md", 2).expect("a task").task.text,
        "Lista"
    );
    assert!(task_at(&index, "Brak.md", 0).is_none());
    assert!(running_clock_places(&index).is_empty());
}

#[test]
fn candidates_for_the_picker() {
    let index = index();
    // Words in any order, case- and diacritic-insensitive; those starting with the text first;
    // the task itself and the ones it waits for left out.
    let found = dependency_candidates(&index, "MLEKO", Some(("Zakupy.md", 1)), 30);
    let texts: Vec<String> = found.iter().map(|v| text_of(v, "text")).collect();
    assert_eq!(texts, vec!["Mleko dla kota".to_owned()]);
    let all = dependency_candidates(&index, "", None, 30);
    assert_eq!(all.len(), 4); // the done ones are left out
    let limited = dependency_candidates(&index, "", None, 2);
    assert_eq!(limited.len(), 2);
    let kupic = dependency_candidates(&index, "kupic", None, 30);
    assert_eq!(kupic.len(), 2);
}

#[test]
fn relations_of_a_task() {
    let index = index();
    let rel = task_relations(&index, "Zakupy.md", 1);
    assert_eq!(rel.get("isTask"), Some(&Value::Bool(true)));
    assert_eq!(rel.get("blocked"), Some(&Value::Bool(true)));
    let Some(Value::List(depends)) = rel.get("dependsOn") else {
        panic!("dependsOn");
    };
    assert_eq!(depends.len(), 1);
    assert_eq!(text_of(&depends[0], "id"), "mleko");
    assert_eq!(text_of(&depends[0], "path"), "Zakupy.md");
    assert_eq!(rel.get("progressTotal"), Some(&Value::Int(1)));
    let first = task_relations(&index, "Zakupy.md", 0);
    assert_eq!(first.get("blocking"), Some(&Value::Bool(true)));
    // A line that holds no task.
    let none = task_relations(&index, "Brak.md", 0);
    assert_eq!(none.get("isTask"), Some(&Value::Bool(false)));
    assert_eq!(none.len(), 1);
}
