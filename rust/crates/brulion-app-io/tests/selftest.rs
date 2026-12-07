//! Integration tests for [`IoSelfTest`] (UI-free port of steps 6, 6b, 7, 8, 8b, and 9 from
//! `src/app/io/ioselftest.cpp`).

use std::sync::Arc;

use brulion_app_io::testing::{
    FakeExportPlatform, FakeWebPictureHost, FakeWorkspace, FixedClock, ManualLoop, TempDir,
};
use brulion_app_io::{IoSelfTest, SelfTestStage};
use jiff::civil::DateTime;

fn fixed_clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        DateTime::constant(2026, 10, 14, 12, 0, 0, 0),
        1_791_979_200_000,
    ))
}

#[test]
fn io_selftest_step_by_step() {
    let tmp = TempDir::new("selftest-steps");
    let loop_handle = ManualLoop::new();
    let clock = fixed_clock();
    let mut ws = FakeWorkspace::new("Brulion Self-Test");
    let mut pics = FakeWebPictureHost::default();
    let mut platform = FakeExportPlatform::default();

    let mut runner = IoSelfTest::new(tmp.path_str(), loop_handle.post(), clock);
    assert_eq!(runner.stage(), SelfTestStage::ImportTypedPath);
    assert!(!runner.is_done());

    let expected_stages = [
        (SelfTestStage::CsvMapping, true),
        (SelfTestStage::ExportZip, true),
        (SelfTestStage::PageExport, true),
        (SelfTestStage::PublishDryRun, true),
        (SelfTestStage::Done, false),
    ];

    let mut pump = || {
        loop_handle.run_all();
    };
    for (next_stage, more) in expected_stages {
        let has_more = runner.step(&mut ws, &mut pics, &mut platform, &mut pump);
        assert_eq!(has_more, more);
        assert_eq!(runner.stage(), next_stage);
    }
    assert!(runner.is_done());
    assert!(!runner.step(&mut ws, &mut pics, &mut platform, &mut pump));

    let report = runner.report();
    assert_eq!(
        report.failures,
        0,
        "selftest failures:\n{}",
        report.format_lines().join("\n")
    );
    assert!(report.passed());
    let lines = report.format_lines();
    assert!(lines.len() >= 20);
    assert_eq!(
        lines.last().map(String::as_str),
        Some("selftest: 0 failure(s)")
    );
}

#[test]
fn io_selftest_run_all() {
    let tmp = TempDir::new("selftest-all");
    let loop_handle = ManualLoop::new();
    let clock = fixed_clock();
    let mut ws = FakeWorkspace::new("Brulion RunAll");
    let mut pics = FakeWebPictureHost::default();
    let mut platform = FakeExportPlatform::default();

    let mut runner = IoSelfTest::new(tmp.path_str(), loop_handle.post(), clock);
    let mut pump = || {
        loop_handle.run_all();
    };
    let report = runner.run_all(&mut ws, &mut pics, &mut platform, &mut pump);
    assert!(runner.is_done());
    assert!(
        report.passed(),
        "selftest failed:\n{}",
        report.format_lines().join("\n")
    );
    assert_eq!(report.failures, 0);
}
