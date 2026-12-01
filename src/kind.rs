//! What majutsu gives the `vc` package: the kinds of its views, what a read of the log
//! found besides its sections, the operations that wait for a destination, the messages
//! its buffers are written for, and its modes (VC-0013).

use std::path::Path;

use edom_api::{BufferId, Ed, WireError};
use edom_vc::{Info, Kind, Message, ModeSpec, Payload, Step, Vc, SECTION_MODE};

/// What a jj view shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JjView {
    /// `jj log` with the working copy's changes: majutsu's log buffer.
    Log,
    /// One change: its description and diff.
    Diff { rev: String },
    /// `jj op log`: the operations, newest first.
    OpLog,
    /// One operation: `jj op show --patch`.
    OpShow { op: String },
    /// `jj evolog` of a change: the commits it has been.
    Evolog { rev: String },
    /// Two revisions compared: `jj diff --from FROM --to TO`, or with `inter`
    /// `jj interdiff --from FROM --to TO` (the changes' own diffs compared).
    Compare {
        from: String,
        to: String,
        inter: bool,
    },
}

impl Kind for JjView {
    fn package(&self) -> &'static str {
        crate::PACKAGE
    }

    /// majutsu's names (decision 0097).
    fn mode(&self) -> &'static str {
        match self {
            JjView::Log => "majutsu-log-mode",
            JjView::Diff { .. } | JjView::Compare { .. } => "majutsu-diff-mode",
            JjView::OpLog => "majutsu-op-log-mode",
            JjView::OpShow { .. } => "majutsu-op-diff-mode",
            JjView::Evolog { .. } => "majutsu-evolog-mode",
        }
    }

    fn slot(&self) -> &'static str {
        match self {
            JjView::Log => "jj",
            JjView::Diff { .. } | JjView::Compare { .. } => "majutsu-diff",
            JjView::OpLog => "majutsu-op-log",
            JjView::OpShow { .. } => "jj-op",
            JjView::Evolog { .. } => "majutsu-evolog",
        }
    }

    fn reads_diffs(&self) -> bool {
        matches!(self, JjView::Diff { .. } | JjView::Compare { .. })
    }
}

/// What a read of the log found besides its sections.
#[derive(Debug, Clone, Default)]
pub struct JjInfo {
    /// The local bookmarks.
    pub bookmarks: Vec<String>,
    /// What the last operation did.
    pub last_op: String,
    /// The remote bookmarks (`name@remote`).
    pub branches: Vec<String>,
    /// The remotes.
    pub remotes: Vec<String>,
}

static NO_INFO: JjInfo = JjInfo {
    bookmarks: Vec::new(),
    last_op: String::new(),
    branches: Vec::new(),
    remotes: Vec::new(),
};

/// What a view's read found of jj's, nothing for a view that is not the log.
pub fn jj_info(info: &Info) -> &JjInfo {
    info.extra.get::<JjInfo>().unwrap_or(&NO_INFO)
}

/// An operation that waits for a destination picked in the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    /// `jj rebase MODE CHANGE` (`-s`, `-r` or `-b`), with the menu's arguments.
    Rebase {
        mode: &'static str,
        source: String,
        args: Vec<String>,
    },
    /// `jj squash --from CHANGE --into` the destination, with the menu's arguments.
    Squash { from: String, args: Vec<String> },
}

impl Pending {
    pub fn payload(self) -> Payload {
        Payload::new(self)
    }
}

/// The operation waiting in `buffer`, taken out of it.
pub(crate) fn take_pending(ed: &mut Ed, buffer: BufferId) -> Result<Option<Pending>, WireError> {
    let pending = ed.vc_view_mut(buffer)?.pending.take();
    Ok(pending.and_then(|p| p.get::<Pending>().cloned()))
}

/// What a jj message buffer is written for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JjMessage {
    /// `jj describe REV -m`.
    Describe { rev: String },
    /// `jj commit -m`.
    Commit,
}

impl Message for JjMessage {
    fn comment(&self) -> &'static str {
        "JJ:"
    }

    fn draft(&self) -> String {
        match self {
            JjMessage::Describe { rev } => format!("describe {rev}"),
            JjMessage::Commit => "commit".to_owned(),
        }
    }

    fn finish(
        &self,
        ed: &Ed,
        repo: &Path,
        message: &str,
    ) -> Result<(Vec<Step>, &'static str), WireError> {
        Ok(match self {
            JjMessage::Describe { rev } => (
                vec![edom_vc::jj_step(
                    ed,
                    repo,
                    ["describe", rev.as_str(), "-m", message],
                )],
                "Described",
            ),
            JjMessage::Commit => (
                vec![edom_vc::jj_step(ed, repo, ["commit", "-m", message])],
                "Committed",
            ),
        })
    }
}

/// The parent of majutsu's modes.
pub const MAJUTSU_MODE: &str = "majutsu-mode";

/// The major modes of the jj views (decision 0097), under majutsu's names: each derives from
/// `majutsu-mode`, which derives from vc's `magit-section-mode`.
pub const MODES: [ModeSpec; 6] = [
    (
        MAJUTSU_MODE,
        SECTION_MODE,
        "Majutsu",
        "The parent of the modes of jj's views (majutsu's).",
    ),
    (
        "majutsu-log-mode",
        MAJUTSU_MODE,
        "Majutsu Log",
        "The mode of jj's log with the working copy's changes.",
    ),
    (
        "majutsu-diff-mode",
        MAJUTSU_MODE,
        "Majutsu Diff",
        "The mode of one change: its description and its diff.",
    ),
    (
        "majutsu-op-log-mode",
        MAJUTSU_MODE,
        "Majutsu Op Log",
        "The mode of jj's operations, newest first.",
    ),
    (
        "majutsu-op-diff-mode",
        MAJUTSU_MODE,
        "Majutsu Op Diff",
        "The mode of one operation and what it changed.",
    ),
    (
        "majutsu-evolog-mode",
        MAJUTSU_MODE,
        "Majutsu Evolog",
        "The mode of the commits a change has been.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use edom_vc::ViewKind;

    #[test]
    fn only_views_of_diffs_take_diff_arguments() {
        assert!(ViewKind::new(JjView::Diff { rev: "@".into() }).reads_diffs());
        assert!(!ViewKind::new(JjView::Log).reads_diffs());
    }
}
