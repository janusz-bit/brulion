//! The publish module's words for people (`messages.h`, `messages.cpp`; the C++ class
//! `PublishMessages`, so the catalogs' translations carry over): failures by their code, why a file
//! was left out, what happens to a file, the kinds of targets.

use brulion_tr::tr;

use crate::plan::FileAction;
use crate::selection::LeftOutReason;
use crate::target::TargetKind;

fn with_detail(text: String, detail: &str) -> String {
    let d = detail.trim();
    if d.is_empty() {
        text
    } else {
        tr!("PublishMessages", "%1 (%2)", text, d)
    }
}

/// A failure's code (`PublishReport::error_code`, `FileFailure::code`, `check_target()`) in words;
/// `detail` (the server's own message) is added where it helps.
pub fn error_text(code: &str, detail: &str) -> String {
    match code {
        "auth" => tr!(
            "PublishMessages",
            "The server did not accept the sign-in: check the user name and the password or token."
        ),
        "forbidden" => with_detail(
            tr!(
                "PublishMessages",
                "The server refused it: this account may not write there."
            ),
            detail,
        ),
        "no-push" => tr!(
            "PublishMessages",
            "This GitHub token may not push to the repository: use a token with the “repo” scope or a \
             repository of your own."
        ),
        "archived" => tr!(
            "PublishMessages",
            "The repository is archived on GitHub: it takes no new commits."
        ),
        "not-found" => tr!(
            "PublishMessages",
            "Not found: check the address (a private repository needs a token that can see it)."
        ),
        "rate-limited" => tr!(
            "PublishMessages",
            "GitHub's request limit is used up for now: publish again in a while."
        ),
        "not-fast-forward" => tr!(
            "PublishMessages",
            "The branch kept changing on GitHub while publishing: publish again."
        ),
        "server" => with_detail(
            tr!(
                "PublishMessages",
                "The server had a problem: try again later."
            ),
            detail,
        ),
        "network" => tr!(
            "PublishMessages",
            "No connection to the server: check the internet connection."
        ),
        "timeout" => tr!(
            "PublishMessages",
            "The server did not answer in time: try again."
        ),
        "too-large" => with_detail(tr!("PublishMessages", "Too large for the server."), detail),
        "cancelled" => tr!("PublishMessages", "Stopped."),
        "parse" => tr!(
            "PublishMessages",
            "The server's answer was not understood: is it the right address?"
        ),
        "conflicts" => tr!(
            "PublishMessages",
            "Some files changed at the target since the last publish (or were there before): nothing was \
             replaced. Look at them, then choose “Replace them”."
        ),
        "no-token" => tr!(
            "PublishMessages",
            "Publishing to GitHub needs a token: add one in the GitHub tab of the sync center."
        ),
        "no-password" => tr!(
            "PublishMessages",
            "The password of this target is missing: edit the target and type it again."
        ),
        "no-page-password" => tr!(
            "PublishMessages",
            "The pages' password is not on this device: edit the target and type it (it is never kept in \
             the notebook)."
        ),
        "io" => with_detail(
            tr!("PublishMessages", "The folder could not be written."),
            detail,
        ),
        "files-failed" => tr!(
            "PublishMessages",
            "Some files could not be published: publish again to retry them."
        ),
        "share" => with_detail(
            tr!(
                "PublishMessages",
                "The files are on Nextcloud, but its public link could not be made or changed."
            ),
            detail,
        ),
        "no-space" => tr!("PublishMessages", "The server has no space left."),
        "refused" => with_detail(tr!("PublishMessages", "The server refused it."), detail),
        "nothing" => tr!(
            "PublishMessages",
            "Nothing to publish: add a page, a folder or a tag first."
        ),
        "no-name" => tr!("PublishMessages", "Give the target a name."),
        "bad-repository" => tr!(
            "PublishMessages",
            "The repository is written as owner/name, e.g. jan/notatki."
        ),
        "bad-branch" => tr!("PublishMessages", "That is no branch name Git accepts."),
        "bad-folder" => tr!(
            "PublishMessages",
            "That is no folder name the target accepts."
        ),
        "bad-url" => tr!(
            "PublishMessages",
            "Give a full address starting with https://."
        ),
        "bad-server" => tr!(
            "PublishMessages",
            "Give the Nextcloud server's address, e.g. cloud.example.com."
        ),
        "no-username" => tr!("PublishMessages", "Give the user name."),
        "no-folder" => tr!(
            "PublishMessages",
            "Choose a folder for the site: a public link to the whole account is never made."
        ),
        "no-path" => tr!("PublishMessages", "Choose a folder on this device."),
        _ => with_detail(
            tr!("PublishMessages", "Publishing did not work."),
            if detail.is_empty() { code } else { detail },
        ),
    }
}

/// A warning's code (`PublishReport::warning_codes`) in words.
pub fn warning_text(code: &str, detail: &str) -> String {
    match code {
        "moved" => tr!(
            "PublishMessages",
            "The target's place changed: what was published at the old place stays there."
        ),
        "pages-elsewhere" => with_detail(
            tr!(
                "PublishMessages",
                "GitHub Pages of this repository is served from another branch or folder: change it in \
                 the repository's settings to show this site."
            ),
            detail,
        ),
        "pages-unknown" => with_detail(
            tr!(
                "PublishMessages",
                "Whether GitHub Pages is on could not be checked."
            ),
            detail,
        ),
        "pages-folder" => tr!(
            "PublishMessages",
            "GitHub Pages serves only a branch's root or its docs folder: this folder is published, but Pages \
             was not turned on for it."
        ),
        "pages-not-enabled" => with_detail(
            tr!(
                "PublishMessages",
                "GitHub Pages could not be turned on: turn it on in the repository's settings (Pages)."
            ),
            detail,
        ),
        "no-share-password" => tr!(
            "PublishMessages",
            "The link's password is missing on this device: the link was left as it is."
        ),
        _ => {
            if detail.is_empty() {
                code.to_owned()
            } else {
                detail.to_owned()
            }
        }
    }
}

/// Why a file is left out ("Marked publish: false").
pub fn reason_text(reason: LeftOutReason) -> String {
    match reason {
        LeftOutReason::Hidden => tr!("PublishMessages", "In a hidden folder"),
        LeftOutReason::Private => tr!("PublishMessages", "Marked publish: false"),
        LeftOutReason::NotMarked => tr!("PublishMessages", "Not marked publish: true"),
        LeftOutReason::Extension => tr!("PublishMessages", "An extension's code"),
        LeftOutReason::Conversation => tr!("PublishMessages", "A conversation with AI"),
        LeftOutReason::Template => tr!("PublishMessages", "A template"),
        LeftOutReason::Encrypted => tr!("PublishMessages", "Encrypted"),
        LeftOutReason::ConflictCopy => tr!("PublishMessages", "A conflict copy"),
    }
}

/// What happens to a file ("New", "Changed", "Unchanged", "Removed", "Changed there since").
pub fn action_text(action: FileAction, deletion: bool) -> String {
    match action {
        FileAction::Upload => tr!("PublishMessages", "New"),
        FileAction::Update => tr!("PublishMessages", "Changed"),
        FileAction::Unchanged => tr!("PublishMessages", "Unchanged"),
        FileAction::Delete => tr!("PublishMessages", "Removed"),
        FileAction::Conflict => {
            if deletion {
                tr!("PublishMessages", "Changed there – kept")
            } else {
                tr!("PublishMessages", "Changed there – not replaced")
            }
        }
    }
}

/// "GitHub Pages", "WebDAV server", "Nextcloud", "Folder on this device".
pub fn kind_text(kind: TargetKind) -> String {
    match kind {
        TargetKind::GitHubPages => tr!("PublishMessages", "GitHub Pages"),
        TargetKind::WebDav => tr!("PublishMessages", "WebDAV server"),
        TargetKind::Nextcloud => tr!("PublishMessages", "Nextcloud"),
        TargetKind::Folder => tr!("PublishMessages", "Folder on this device"),
    }
}

/// The footer of published pages: "Published with Brulion".
pub fn published_footer() -> String {
    tr!("PublishMessages", "Published with Brulion")
}
