//! AI response report draft (`src/app/shell/aireportdraft.h/.cpp`): tracks the user's chosen
//! reason, comment, response, optional question, context and model, and computes the report's
//! title, Markdown body, truncation state, and target link (email or GitHub issue) via
//! [`brulion_aireport`].

use brulion_aireport::{
    MAX_LINK_LENGTH, Reason, Report, is_email_address, link, place, reason_from_id, reason_id,
    reasons, repository_url,
};
use brulion_qurl::Url;
use brulion_tr::tr;

/// Build- and platform-specific metadata supplied by the host (replaces CMake macros and
/// `platform::playStoreBuild()` / `platform::deviceDescription()`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AiReportBuildInfo {
    /// Application version, e.g. `"0.36.8"`.
    pub version: String,
    /// True for Google Play builds (appends `" (Google Play)"` to [`AiReportDraft::version`]).
    pub play_store_build: bool,
    /// Host device description, e.g. `"Android 15, arm64"` (no user or host names).
    pub device: String,
    /// Build-configured email address (`BRULION_AI_REPORT_EMAIL`; empty → GitHub issue).
    pub build_address: String,
}

/// Signals emitted by [`AiReportDraft`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiReportDraftEvent {
    Changed,
}

/// State of the "Report response" dialog (`brulion::shell::AiReportDraft`).
#[derive(Debug, Clone)]
pub struct AiReportDraft {
    build: AiReportBuildInfo,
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
    events: Vec<AiReportDraftEvent>,
}

impl Default for AiReportDraft {
    fn default() -> Self {
        Self::new(AiReportBuildInfo::default())
    }
}

impl AiReportDraft {
    /// Creates a new draft from build/platform metadata and computes its initial link.
    pub fn new(build: AiReportBuildInfo) -> Self {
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
            events: Vec::new(),
        };
        draft.update();
        draft.events.clear();
        draft
    }

    /// The trimmed build email address (`BRULION_AI_REPORT_EMAIL`; `""` when unset).
    pub fn build_address(&self) -> &str {
        self.build.build_address.trim()
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }

    pub fn set_reason(&mut self, reason: &str) {
        let id = reason_from_id(reason)
            .map(reason_id)
            .unwrap_or("")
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

    pub fn set_comment(&mut self, comment: impl Into<String>) {
        let comment = comment.into();
        if comment == self.comment {
            return;
        }
        self.comment = comment;
        self.update();
    }

    pub fn response(&self) -> &str {
        &self.response
    }

    pub fn set_response(&mut self, response: impl Into<String>) {
        let response = response.into();
        if response == self.response {
            return;
        }
        self.response = response;
        self.update();
    }

    pub fn question(&self) -> &str {
        &self.question
    }

    pub fn set_question(&mut self, question: impl Into<String>) {
        let question = question.into();
        if question == self.question {
            return;
        }
        self.question = question;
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

    pub fn set_where(&mut self, where_: impl Into<String>) {
        let where_ = where_.into();
        if where_ == self.where_ {
            return;
        }
        self.where_ = where_;
        self.update();
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn set_model(&mut self, model: impl Into<String>) {
        let model = model.into();
        if model == self.model {
            return;
        }
        self.model = model;
        self.update();
    }

    /// Reason ids in dialog order.
    pub fn reasons(&self) -> Vec<&'static str> {
        reasons().into_iter().map(reason_id).collect()
    }

    /// Application version string (`"0.36.8"` or `"0.36.8 (Google Play)"`).
    pub fn version(&self) -> String {
        if self.build.play_store_build {
            format!("{} (Google Play)", self.build.version)
        } else {
            self.build.version.clone()
        }
    }

    pub fn device(&self) -> &str {
        &self.build.device
    }

    /// Whether the report goes by email rather than a public GitHub issue.
    pub fn by_email(&self) -> bool {
        is_email_address(self.build_address())
    }

    /// The email address, or `"github.com/janusz-bit/brulion"`.
    pub fn destination(&self) -> String {
        if self.by_email() {
            self.build_address().to_owned()
        } else {
            let repo = repository_url();
            repo.strip_prefix("https://").unwrap_or(repo).to_owned()
        }
    }

    /// True once a valid reason has been chosen.
    pub fn ready(&self) -> bool {
        !self.reason.is_empty()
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

    /// Translated UI label for a reason id (`""` for an unknown id).
    pub fn reason_label(&self, id: &str) -> String {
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

    /// Drains pending events since the last call.
    pub fn take_events(&mut self) -> Vec<AiReportDraftEvent> {
        std::mem::take(&mut self.events)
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
            device: self.device().to_owned(),
        };
        let built = link(&report, self.build_address(), MAX_LINK_LENGTH);
        self.title = built.title;
        self.body = built.body;
        self.cut = built.cut;
        self.url = built.url;
        self.events.push(AiReportDraftEvent::Changed);
    }
}
