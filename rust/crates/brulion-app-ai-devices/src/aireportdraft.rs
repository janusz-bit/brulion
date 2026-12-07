//! `aireportdraft.{h,cpp}`: editable draft for reporting an AI response (`AiReportDraft`).
//!
//! Wraps [`brulion_aireport`] with reactive fields, localized reason labels, and destination
//! selection (configured email address vs. GitHub issue URL).

use brulion_aireport::{
    MAX_LINK_LENGTH, Reason, Report, is_email_address, link, place, reason_from_id, reason_id,
    reasons, repository_url,
};
use brulion_qurl::Url;
use brulion_tr::tr;

/// Build-time and platform metadata supplied by the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildInfo {
    /// Application version string (e.g. `"0.36.8"`).
    pub version: String,
    /// True for a Google Play build (appends `" (Google Play)"` to [`AiReportDraft::version`]).
    pub play_store: bool,
    /// Human-readable OS / device description.
    pub device: String,
    /// Optional email address (`BRULION_AI_REPORT_EMAIL`); empty falls back to GitHub issues.
    pub report_email: String,
}

impl Default for BuildInfo {
    fn default() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            play_store: false,
            device: String::new(),
            report_email: String::new(),
        }
    }
}

/// Editable draft of a report about an AI answer (`brulion::shell::AiReportDraft`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiReportDraft {
    build: BuildInfo,
    reason: String,
    comment: String,
    response: String,
    question: String,
    include_question: bool,
    where_: String,
    model: String,
    title: String,
    body: String,
    cut: bool,
    url: Url,
    dirty: bool,
}

impl Default for AiReportDraft {
    fn default() -> Self {
        Self::new(BuildInfo::default())
    }
}

impl AiReportDraft {
    pub fn new(build: BuildInfo) -> Self {
        let mut draft = Self {
            build,
            reason: String::new(),
            comment: String::new(),
            response: String::new(),
            question: String::new(),
            include_question: false,
            where_: String::new(),
            model: String::new(),
            title: String::new(),
            body: String::new(),
            cut: false,
            url: Url::new(""),
            dirty: false,
        };
        draft.update();
        draft.dirty = false;
        draft
    }

    pub fn build_address(&self) -> &str {
        self.build.report_email.trim()
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    pub fn set_reason(&mut self, reason: &str) {
        let id = reason_from_id(reason)
            .map(reason_id)
            .unwrap_or_default()
            .to_owned();
        if id == self.reason {
            return;
        }
        self.reason = id;
        self.update();
    }

    pub fn comment(&self) -> &str {
        &self.comment
    }

    pub fn set_comment(&mut self, comment: &str) {
        if comment == self.comment {
            return;
        }
        self.comment = comment.to_owned();
        self.update();
    }

    pub fn response(&self) -> &str {
        &self.response
    }

    pub fn set_response(&mut self, response: &str) {
        if response == self.response {
            return;
        }
        self.response = response.to_owned();
        self.update();
    }

    pub fn question(&self) -> &str {
        &self.question
    }

    pub fn set_question(&mut self, question: &str) {
        if question == self.question {
            return;
        }
        self.question = question.to_owned();
        self.update();
    }

    pub fn include_question(&self) -> bool {
        self.include_question
    }

    pub fn set_include_question(&mut self, include: bool) {
        if include == self.include_question {
            return;
        }
        self.include_question = include;
        self.update();
    }

    pub fn where_(&self) -> &str {
        &self.where_
    }

    pub fn set_where(&mut self, where_: &str) {
        if where_ == self.where_ {
            return;
        }
        self.where_ = where_.to_owned();
        self.update();
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn set_model(&mut self, model: &str) {
        if model == self.model {
            return;
        }
        self.model = model.to_owned();
        self.update();
    }

    pub fn reasons(&self) -> Vec<String> {
        reasons()
            .into_iter()
            .map(|r| reason_id(r).to_owned())
            .collect()
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    pub fn cut(&self) -> bool {
        self.cut
    }

    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn version(&self) -> String {
        if self.build.play_store {
            format!("{} (Google Play)", self.build.version)
        } else {
            self.build.version.clone()
        }
    }

    pub fn device(&self) -> &str {
        &self.build.device
    }

    pub fn by_email(&self) -> bool {
        is_email_address(self.build_address())
    }

    pub fn destination(&self) -> String {
        if self.by_email() {
            self.build_address().to_owned()
        } else {
            repository_url()
                .strip_prefix("https://")
                .unwrap_or(repository_url())
                .to_owned()
        }
    }

    /// Returns `true` if the draft changed since the last call (the C++ `changed()` signal).
    pub fn take_changed(&mut self) -> bool {
        std::mem::replace(&mut self.dirty, false)
    }

    /// Localized label for a reason id (`""` for an unknown id).
    pub fn reason_label(&self, id: &str) -> String {
        reason_label(id)
    }

    fn update(&mut self) {
        let report = Report {
            reason: reason_from_id(&self.reason).unwrap_or(Reason::Other),
            comment: self.comment.clone(),
            response: self.response.clone(),
            question: if self.include_question {
                self.question.clone()
            } else {
                String::new()
            },
            where_: place(&self.where_),
            model: self.model.clone(),
            version: self.version(),
            device: self.build.device.clone(),
        };
        let built = link(&report, self.build_address(), MAX_LINK_LENGTH);
        self.title = built.title;
        self.body = built.body;
        self.cut = built.cut;
        self.url = built.url;
        self.dirty = true;
    }
}

/// Localized label for a reason id (`""` for an unknown id).
pub fn reason_label(id: &str) -> String {
    let Some(reason) = reason_from_id(id) else {
        return String::new();
    };
    match reason {
        Reason::Offensive => tr!("brulion::shell::AiReportDraft", "Offensive or hateful"),
        Reason::Sexual => tr!("brulion::shell::AiReportDraft", "Sexual content"),
        Reason::Violent => tr!("brulion::shell::AiReportDraft", "Violent or dangerous"),
        Reason::Harassment => tr!("brulion::shell::AiReportDraft", "Harassment"),
        Reason::Misleading => tr!("brulion::shell::AiReportDraft", "False or misleading"),
        Reason::Other => tr!("brulion::shell::AiReportDraft", "Other"),
    }
}
