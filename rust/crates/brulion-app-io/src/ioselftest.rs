//! UI-free IO self-test state machine (`ioselftest.h`, `ioselftest.cpp`): exercises the real
//! import, CSV mapping, vault export, single-page PDF/password-protected HTML/print export, and
//! folder-target publish flows end to end without Qt or QML.
//!
//! The QML visual-tree steps (onboarding, drawer, menus, touch taps, keyboard insets) stay in the
//! UI layer; this module runs steps 6, 6b, 7, 8, 8b, and 9 from `src/app/io/ioselftest.cpp` over
//! [`ImportController`], [`ExportController`], and [`PublishController`].

use std::fs;
use std::path::Path;
use std::sync::Arc;

use brulion_host::Clock;
use brulion_sync::Post;

use crate::exportcontroller::{ExportController, ExportState};
use crate::host::{
    ExportPlatformHost, PlatformKind, WebPictureHost, WorkspaceHost, format_iso_date,
};
use crate::importcontroller::{ImportController, ImportEvent, ImportState};
use crate::importcsv::CsvOptionValue;
use crate::publishcontroller::{
    PublishController, PublishRoute, PublishState, PublishTargetFields,
};

/// Stages of [`IoSelfTest`], mirroring the IO scenarios of `src/app/io/ioselftest.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelfTestStage {
    /// Step 6: typed Obsidian vault path (Polish diacritics) -> preview -> import -> open folder.
    ImportTypedPath,
    /// Step 6b: Windows-1250 CSV -> mapping card -> column type change -> table/pages toggle -> import.
    CsvMapping,
    /// Step 7: whole-notebook ZIP export -> file produced -> discard.
    ExportZip,
    /// Steps 8 & 8b: single-page PDF export, password-protected HTML export, and print-to-PDF.
    PageExport,
    /// Step 9: folder publish target from route -> dry run (writes nothing) -> publish -> dismiss.
    PublishDryRun,
    /// All stages have run.
    Done,
}

/// One recorded assertion from [`IoSelfTest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfTestCheck {
    pub passed: bool,
    pub description: String,
}

/// Summary report of an [`IoSelfTest`] run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelfTestReport {
    pub checks: Vec<SelfTestCheck>,
    pub failures: usize,
}

impl SelfTestReport {
    pub fn passed(&self) -> bool {
        self.failures == 0 && !self.checks.is_empty()
    }

    /// Format lines as `selftest: PASS|FAIL <what>` matching `ioselftest.cpp`.
    pub fn format_lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .checks
            .iter()
            .map(|c| {
                format!(
                    "selftest: {} {}",
                    if c.passed { "PASS" } else { "FAIL" },
                    c.description
                )
            })
            .collect();
        out.push(format!("selftest: {} failure(s)", self.failures));
        out
    }
}

fn write_raw(path: &str, bytes: &[u8]) -> bool {
    let p = Path::new(path);
    if let Some(parent) = p.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    fs::write(p, bytes).is_ok()
}

/// Steppable UI-free IO self-test runner.
pub struct IoSelfTest {
    scratch_dir: String,
    post: Post,
    clock: Arc<dyn Clock>,
    stage: SelfTestStage,
    report: SelfTestReport,
}

impl std::fmt::Debug for IoSelfTest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IoSelfTest")
            .field("scratch_dir", &self.scratch_dir)
            .field("stage", &self.stage)
            .field("checks", &self.report.checks.len())
            .field("failures", &self.report.failures)
            .finish_non_exhaustive()
    }
}

impl IoSelfTest {
    pub fn new(scratch_dir: impl Into<String>, post: Post, clock: Arc<dyn Clock>) -> Self {
        IoSelfTest {
            scratch_dir: scratch_dir.into(),
            post,
            clock,
            stage: SelfTestStage::ImportTypedPath,
            report: SelfTestReport::default(),
        }
    }

    pub fn stage(&self) -> SelfTestStage {
        self.stage
    }

    pub fn is_done(&self) -> bool {
        self.stage == SelfTestStage::Done
    }

    pub fn report(&self) -> &SelfTestReport {
        &self.report
    }

    fn check(&mut self, ok: bool, description: &str) {
        self.report.checks.push(SelfTestCheck {
            passed: ok,
            description: description.to_owned(),
        });
        if !ok {
            self.report.failures += 1;
        }
    }

    fn scratch_path(&self, rel: &str) -> String {
        format!("{}/{rel}", self.scratch_dir.trim_end_matches('/'))
    }

    /// Execute the current stage and advance [`Self::stage`]. Returns `true` while more stages
    /// remain.
    pub fn step(
        &mut self,
        workspace: &mut dyn WorkspaceHost,
        web_pictures: &mut dyn WebPictureHost,
        platform: &mut dyn ExportPlatformHost,
        pump_loop: &mut dyn FnMut(),
    ) -> bool {
        match self.stage {
            SelfTestStage::ImportTypedPath => {
                self.run_import_typed_path(workspace);
                self.stage = SelfTestStage::CsvMapping;
                true
            }
            SelfTestStage::CsvMapping => {
                self.run_csv_mapping(workspace);
                self.stage = SelfTestStage::ExportZip;
                true
            }
            SelfTestStage::ExportZip => {
                self.run_export_zip(workspace, web_pictures, platform);
                self.stage = SelfTestStage::PageExport;
                true
            }
            SelfTestStage::PageExport => {
                self.run_page_export(workspace, web_pictures, platform);
                self.stage = SelfTestStage::PublishDryRun;
                true
            }
            SelfTestStage::PublishDryRun => {
                self.run_publish_dry_run(workspace, pump_loop);
                self.stage = SelfTestStage::Done;
                false
            }
            SelfTestStage::Done => false,
        }
    }

    /// Run all remaining stages and return a clone of the final [`SelfTestReport`].
    pub fn run_all(
        &mut self,
        workspace: &mut dyn WorkspaceHost,
        web_pictures: &mut dyn WebPictureHost,
        platform: &mut dyn ExportPlatformHost,
        pump_loop: &mut dyn FnMut(),
    ) -> SelfTestReport {
        while self.step(workspace, web_pictures, platform, pump_loop) {}
        self.report.clone()
    }

    // Step 6: an Obsidian vault (Polish names) typed as a path -> preview -> import -> open folder.
    fn run_import_typed_path(&mut self, workspace: &mut dyn WorkspaceHost) {
        let source = self.scratch_path("Sejf Łucji");
        let written = write_raw(&format!("{source}/.obsidian/app.json"), b"{}")
            && write_raw(
                &format!("{source}/Zażółć gęślą jaźń.md"),
                "# Zażółć\n\nLink do [[Łódź]].\n".as_bytes(),
            )
            && write_raw(
                &format!("{source}/Miasta/Łódź.md"),
                "- Piotrkowska\n".as_bytes(),
            )
            && write_raw(
                &format!("{source}/załączniki/zdjęcie.png"),
                b"\x89PNG\r\n\x1a\n",
            );
        self.check(written, "the Obsidian fixture vault is written");
        if !written {
            return;
        }

        let mut controller = ImportController::new();
        controller.add_paths(&[source], Some(&*workspace));
        controller.gather_to_completion(Some(&*workspace));

        self.check(
            controller.state() == ImportState::Ready,
            "the typed path is read and checked",
        );
        let preview_ok = controller.effective_id() == "obsidian"
            && controller
                .preview()
                .is_some_and(|p| p.pages == 2 && p.attachments == 1);
        self.check(
            preview_ok,
            "the preview counts the vault: Obsidian, 2 pages, 1 attachment",
        );
        self.check(
            !workspace.exists("Import/Obsidian/Zażółć gęślą jaźń.md"),
            "nothing is written before Import",
        );

        controller.start_import(Some(&mut *workspace));
        controller.write_to_completion(workspace);
        self.check(
            controller.state() == ImportState::Done,
            "the import finishes",
        );
        let report_ok = controller
            .report()
            .is_some_and(|r| r.pages == 2 && r.failed.is_empty());
        self.check(report_ok, "the report: 2 pages, nothing failed");
        self.check(
            workspace.exists("Import/Obsidian/Zażółć gęślą jaźń.md")
                && workspace.exists("Import/Obsidian/Miasta/Łódź.md"),
            "the pages are in the notebook",
        );

        let _ = controller.take_events();
        controller.open_target(Some(&*workspace));
        let opened_folder = controller.take_events().into_iter().any(|ev| {
            matches!(
                ev,
                ImportEvent::Navigate { view, path }
                    if view == "allPages" && path == "Import/Obsidian"
            )
        });
        self.check(
            opened_folder,
            "“Open the imported folder” shows Import/Obsidian in All pages",
        );
    }

    // Step 6b: Windows-1250 CSV -> mapping -> column type change -> table/pages toggle -> import.
    fn run_csv_mapping(&mut self, workspace: &mut dyn WorkspaceHost) {
        let csv = self.scratch_path("Książki.csv");
        let bytes: &[u8] =
            b"Tytu\xb3;Autor;Rok\r\nPan Tadeusz;Adam Mickiewicz;1834\r\nLalka;Boles\xb3aw Prus;1890\r\n";
        let written = write_raw(&csv, bytes);
        self.check(written, "the CSV file is written");
        if !written {
            return;
        }

        let mut controller = ImportController::new();
        controller.add_paths(&[csv], Some(&*workspace));
        controller.gather_to_completion(Some(&*workspace));
        self.check(
            controller.state() == ImportState::Ready,
            "the CSV file is read and checked",
        );
        self.check(
            controller.effective_id() == "csv" && controller.csv_mapping().file.is_some(),
            "CSV is recognised and the mapping card shows",
        );

        let sample_page = |c: &ImportController| -> String {
            c.csv_mapping()
                .file
                .as_ref()
                .map(|f| f.sample_page.clone())
                .unwrap_or_default()
        };
        let initial_sample = sample_page(&controller);
        self.check(
            initial_sample.contains("Rok: 1834")
                && initial_sample.contains("Autor: Adam Mickiewicz"),
            "the sample page: Windows-1250 read, the year a number",
        );

        controller.set_csv_column("Rok", "", "text", Some(&*workspace));
        self.check(
            sample_page(&controller).contains("Rok: \"1834\""),
            "the year chosen as text: the sample page follows",
        );

        controller.set_csv_option(
            "mode",
            CsvOptionValue::Text("table".to_owned()),
            Some(&*workspace),
        );
        self.check(
            controller.state() == ImportState::Ready
                && controller.preview().is_some_and(|p| p.pages == 1),
            "one page with the table: the preview counts one page",
        );

        controller.set_csv_option(
            "mode",
            CsvOptionValue::Text("pages".to_owned()),
            Some(&*workspace),
        );
        self.check(
            controller.state() == ImportState::Ready
                && controller.preview().is_some_and(|p| p.pages == 2),
            "a page per row again: two pages",
        );

        controller.start_import(Some(&mut *workspace));
        controller.write_to_completion(workspace);
        self.check(
            controller.state() == ImportState::Done,
            "the CSV import finishes",
        );
        self.check(
            workspace.exists("Import/CSV/Pan Tadeusz.md")
                && workspace.exists("Import/CSV/Lalka.md")
                && workspace.exists("Import/CSV/Książki.base"),
            "the rows are pages, with a base",
        );
    }

    // Step 7: whole-notebook ZIP export -> file produced -> discard.
    fn run_export_zip(
        &mut self,
        workspace: &dyn WorkspaceHost,
        web_pictures: &mut dyn WebPictureHost,
        platform: &mut dyn ExportPlatformHost,
    ) {
        let mut controller = ExportController::new();
        controller.update_summary(Some(workspace));
        self.check(
            controller.summary().valid,
            "the export tab offers “Export…”",
        );
        if !controller.summary().valid {
            return;
        }
        controller.prepare(Some(workspace));
        controller.run_to_completion(Some(workspace), web_pictures, platform);
        self.check(
            controller.state() == ExportState::Ready,
            "“Export…” produces the file",
        );
        let name = controller.file_name().to_owned();
        self.check(
            !name.is_empty() && name.ends_with(".zip"),
            "the export has a .zip file name",
        );
        controller.discard();
        self.check(
            controller.state() == ExportState::Idle,
            "discard resets the export controller",
        );
    }

    // Steps 8 & 8b: single-page PDF export, password-protected HTML export, and print.
    fn run_page_export(
        &mut self,
        workspace: &dyn WorkspaceHost,
        web_pictures: &mut dyn WebPictureHost,
        platform: &mut dyn ExportPlatformHost,
    ) {
        let page_path = "Import/Obsidian/Zażółć gęślą jaźń.md";
        if !workspace.exists(page_path) {
            self.check(false, "the imported page is there to export");
            return;
        }

        let mut controller = ExportController::new();
        controller.set_scope("page");
        controller.set_page(page_path);
        controller.set_format("pdf", platform.paper_renderer());
        self.check(controller.format() == "pdf", "the PDF tile chooses PDF");

        controller.prepare(Some(workspace));
        controller.run_to_completion(Some(workspace), web_pictures, platform);
        self.check(
            controller.state() == ExportState::Ready,
            "“Save as file…” makes the PDF",
        );
        let expected_pdf = format!(
            "Zażółć gęślą jaźń-{}.pdf",
            format_iso_date(workspace.now_local().date())
        );
        self.check(
            controller.file_name() == expected_pdf,
            "the PDF export gets the expected file name",
        );

        // Step 8b: HTML with password protection.
        controller.set_protect_iterations(1000);
        controller.set_format("html-single", platform.paper_renderer());
        self.check(
            controller.format() == "html-single" && controller.protect_apply(),
            "HTML offers “Protect with a password”",
        );
        controller.set_protect(true);
        self.check(
            controller.protect() && !controller.has_password(),
            "protection waits for a password",
        );
        controller.prepare(Some(workspace));
        self.check(
            controller.state() == ExportState::Error,
            "protected export refuses an empty password",
        );
        controller.set_password("Źdźbło trawy na łące");
        self.check(controller.has_password(), "the password is accepted");
        controller.prepare(Some(workspace));
        controller.run_to_completion(Some(workspace), web_pictures, platform);
        let sealed_page = controller
            .files()
            .first()
            .map(|f| String::from_utf8_lossy(&f.data).into_owned())
            .unwrap_or_default();
        self.check(
            controller.state() == ExportState::Ready
                && sealed_page.contains("id=\"brulion-sealed\"")
                && !sealed_page.contains("Zażółć"),
            "the file is the lock page, nothing of the page readable",
        );
        controller.set_protect(false);
        self.check(!controller.protect(), "the switch turns protection off");

        // Print into a PDF file.
        let printed = self.scratch_path("wydruk.pdf");
        controller.set_format("pdf", platform.paper_renderer());
        controller.set_print_to_file(&printed);
        controller.print(Some(workspace), platform);
        controller.run_to_completion(Some(workspace), web_pictures, platform);
        self.check(
            controller.state() == ExportState::Printed,
            "“Print…” prints the page",
        );
        let pdf_bytes = fs::read(&printed).unwrap_or_default();
        self.check(
            pdf_bytes.starts_with(b"%PDF-"),
            "the printed pages are there",
        );
    }

    // Step 9: folder publish target -> dry run writes nothing -> publish puts site in folder.
    fn run_publish_dry_run(&mut self, workspace: &dyn WorkspaceHost, pump_loop: &mut dyn FnMut()) {
        let page_path = "Import/Obsidian/Zażółć gęślą jaźń.md";
        let folder = self.scratch_path("strona łąka");
        let app_data = self.scratch_path("appdata-selftest");

        let mut controller = PublishController::new(
            PlatformKind::Desktop,
            self.post.clone(),
            Arc::clone(&self.clock),
        );
        controller.set_app_data_dir(&app_data);
        controller.reload(workspace);

        let needs_target = controller.add_from_route(
            &PublishRoute {
                add: "page".to_owned(),
                path: page_path.to_owned(),
                folder: String::new(),
                tag: String::new(),
            },
            workspace,
        );
        self.check(
            needs_target,
            "“Publish…” of a page without a target asks for a new target",
        );

        let fields = PublishTargetFields {
            name: "Strona łąkowa".to_owned(),
            kind: "folder".to_owned(),
            path: folder.clone(),
            ..PublishTargetFields::default()
        };
        let id = controller.save_target(&fields, "", "", "", workspace);
        self.check(!id.is_empty(), "the folder target can be saved");
        if id.is_empty() {
            return;
        }

        controller.add_pending(workspace);
        while controller.step(workspace) {}
        pump_loop();
        controller.poll(workspace);

        self.check(
            controller.state() == PublishState::Previewed,
            "the page is added to the target and previewed",
        );
        let lists_page = controller.plan().is_some_and(|p| {
            p.remote_checked
                && p.files.iter().any(|f| {
                    f.path == "Import/Obsidian/Zażółć gęślą jaźń.html" && f.action == "upload"
                })
        });
        self.check(lists_page, "the dry run lists the page's web page as new");
        self.check(!Path::new(&folder).exists(), "the dry run writes nothing");

        controller.publish(false, workspace);
        while controller.step(workspace) {}
        pump_loop();
        controller.poll(workspace);

        self.check(
            controller.state() == PublishState::Published,
            "“Publish” publishes the page",
        );
        self.check(
            Path::new(&format!("{folder}/Import/Obsidian/Zażółć gęślą jaźń.html")).exists()
                && Path::new(&format!("{folder}/index.html")).exists()
                && Path::new(&format!("{folder}/search.js")).exists(),
            "the site is in the folder",
        );
        self.check(
            !controller.url().is_empty(),
            "the published site's address is shown",
        );
        controller.dismiss();
    }
}
