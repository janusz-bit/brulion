//! Hostile extensions (`tst_extensions_hostile.cpp`, `selftest.h`): every one ends as the limits
//! say, in time, and the engine works afterwards — the checks the browser build runs too.

use brulion_extensions::hostile_self_test;

#[test]
fn every_one_ends_as_it_must() {
    // (A time limit of its own: the subject here. Generous enough for a loaded runner.)
    let report = hostile_self_test(300);
    let failures: Vec<String> = report
        .checks
        .iter()
        .filter(|c| !c.ok)
        .map(|c| format!("{}: {}", c.name, c.detail))
        .collect();
    assert!(report.ok, "{}{}", failures.join("\n"), report.error);
    assert!(report.checks.len() >= 20);
    assert_eq!(report.failed, 0);
    assert!(report.engine.starts_with("Luau"));
}

#[test]
fn memory_ends_by_the_memory_limit() {
    // The memory cases race no clock: with a time limit far too short for a growing table to reach
    // the 16 MB (5 ms here), they still end out of memory — and the loops by the time limit.
    let report = hostile_self_test(5);
    let mut memory_cases = 0;
    for c in &report.checks {
        if [
            "a string that doubles",
            "a table that grows",
            "memory in pcall",
        ]
        .contains(&c.name.as_str())
        {
            memory_cases += 1;
            assert_eq!(c.got, "out_of_memory", "{}", c.name);
        }
        if c.name == "a loop for ever" {
            assert_eq!(c.got, "timeout");
        }
    }
    assert_eq!(memory_cases, 3);
}
