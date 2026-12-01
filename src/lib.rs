//! A porcelain for jj in the manner of majutsu (docs/design/decisions/vc.md), the `jj` package
//! (VC-0013). It was `core/src/vc/jj.rs`, `jj_more.rs` and majutsu's half of `menus.rs`.
//!
//! The views (the log, a change's diff, the operation log, an operation, a change's
//! evolution), their commands and menus are this package's; the views themselves, the
//! jobs that run `jj`, the message buffers and the section commands are the `vc`
//! package's, which reads a jj view through this package's [`Porcelain`].

mod diff;
mod functions;
mod jj;
mod jj_more;
pub mod kind;
mod menus;

use std::path::Path;

use edom_api::package::{service, Manifest, NativePackage, SettingKind, SettingSpec};
use edom_api::{BufferId, Ed, Value, WireError, NODE_PRECEDENCE};
use edom_vc::section::Section;
use edom_vc::section::Thing;
use edom_vc::{DiffPorcelain, Info, Output, Porcelain, Vc, VcPorcelains, VcStateAccess, ViewKind};

pub use kind::{JjInfo, JjMessage, JjView, Pending};

/// The layers of the jj views (the log and a change's diff).
pub const JJ_LAYER: &str = "jj";
pub const JJ_NORMAL_LAYER: &str = "jj/normal";
pub const JJ_EMACS_LAYER: &str = "jj/emacs";
/// The jj views' keys in evil's visual state: `d` diffs the changes the region covers.
pub const JJ_VISUAL_LAYER: &str = "jj/visual";
/// The layers of the jj operation log, over the jj layers.
pub const JJ_OP_LOG_LAYER: &str = "majutsu-op-log";
pub const JJ_OP_LOG_NORMAL_LAYER: &str = "majutsu-op-log/normal";
pub const JJ_OP_LOG_EMACS_LAYER: &str = "majutsu-op-log/emacs";

/// The package's name: majutsu's, whose commands (`majutsu-log`, `majutsu-dispatch`) and
/// modes it has (decision 0138).
pub const PACKAGE: &str = "edom-majutsu";

/// The `majutsu` package.
pub fn package() -> NativePackage {
    NativePackage {
        manifest: || {
            let mut m = Manifest::new(
                PACKAGE,
                env!("CARGO_PKG_VERSION"),
                "A porcelain for jj in the manner of majutsu: the log, diffs, the operation log",
            );
            // The repositories it shows.
            m = m.power(edom_api::package::Power::file(
                "/",
                edom_api::package::Access::Read,
            ));
            m = m.power(edom_api::package::Power::service("focus-layer"));
            // Named edom-majutsu since decision 0182; the old name works for one version.
            m.formerly = Some("majutsu");
            m.provides = vec![edom_api::package::Feature::new("majutsu")];
            m.depends = vec![edom_vc::PACKAGE];
            m.settings = vec![SettingSpec::new(
                "diff-refine-hunk",
                SettingKind::Or(REFINE_KINDS),
                Value::Bool(true),
                "How much of a diff shows the words that changed within its lines, as magit's \
                 magit-diff-refine-hunk: t the hunk at point, all every hunk, false none. D t \
                 toggles it in a buffer.",
            )];
            m
        },
        enable,
        disable: Some(|ed| ed.vc_remove_porcelain(PACKAGE)),
        on_set: None,
    }
}

/// How the `vc` package reads jj's views.
const PORCELAIN: Porcelain = Porcelain {
    package: PACKAGE,
    refresh_steps,
    build,
    first_shown,
    after_read: None,
    finish_pending: Some(|ed, buffer| jj::finish_pending(ed, buffer, jj::Destination::Onto)),
    default_args: diff::default_args,
    diff: Some(DiffPorcelain {
        refine_setting: diff::REFINE_SETTING,
        context_flag: diff::CONTEXT_FLAG,
        blob_step: diff::blob_step,
    }),
    visit: Some(visit),
    process_mode: None,
};

fn refresh_steps(ed: &Ed, kind: &ViewKind, repo: &Path, args: &[String]) -> Vec<edom_vc::Step> {
    match kind.get::<JjView>() {
        Some(kind) => jj::refresh_steps(ed, kind, repo, args),
        None => Vec::new(),
    }
}

/// `RET` on a change shows its diff, on an operation what it did.
fn visit(ed: &mut Ed, buffer: BufferId, thing: &Thing) -> Option<Result<(), WireError>> {
    let kind = match thing {
        Thing::Change { change, .. } => JjView::Diff {
            rev: change.clone(),
        },
        Thing::Operation { id } => JjView::OpShow { op: id.clone() },
        _ => return None,
    };
    let repo = match ed.vc_view(buffer) {
        Ok(view) => view.repo.clone(),
        Err(error) => return Some(Err(error)),
    };
    Some(ed.vc_open(kind, &repo).map(|_| ()))
}

/// What `majutsu-diff-refine-hunk` takes: t or false, or `all`.
const REFINE_KINDS: &[SettingKind] = &[SettingKind::Bool, SettingKind::Choice(&["all"])];

fn build(
    _ed: &Ed,
    kind: &ViewKind,
    _repo: &Path,
    args: &[String],
    outputs: &[Output],
) -> Result<(Vec<Section>, Info), String> {
    let kind = kind
        .get::<JjView>()
        .ok_or_else(|| "Not a jj view".to_owned())?;
    jj::build(kind, args, outputs)
}

/// Where point goes when a view is first shown: the working copy in the log.
fn first_shown(ed: &mut Ed, buffer: BufferId, _goto: Option<usize>) {
    let Some(view) = ed.vc_ref().views.get(&buffer) else {
        return;
    };
    let target = match view.kind.get::<JjView>() {
        Some(JjView::Log) => view
            .rendered
            .nodes
            .iter()
            .find(|n| n.key == jj::WORKING_COPY_KEY)
            .or_else(|| view.rendered.nodes.first()),
        _ => None,
    };
    if let Some(node) = target {
        let (line, column) = (node.line, node.column);
        ed.vc_goto_line(buffer, line, column);
    }
}

fn enable(ed: &mut Ed) -> Result<(), WireError> {
    edom_vc::define_modes(ed, &kind::MODES)?;
    // A click on the mode line's change of a jj repository shows its log.
    ed.provide::<edom_vc::VcStatusCommand>(|_, head| head.jj.then_some("majutsu-log"))?;
    for layer in [
        JJ_LAYER,
        JJ_NORMAL_LAYER,
        JJ_EMACS_LAYER,
        JJ_VISUAL_LAYER,
        // After the jj layers, so that their keys win in the operation log.
        JJ_OP_LOG_LAYER,
        JJ_OP_LOG_NORMAL_LAYER,
        JJ_OP_LOG_EMACS_LAYER,
    ] {
        ed.define_layer(layer, NODE_PRECEDENCE);
    }
    // majutsu's names of the keymaps (decision 0125).
    ed.alias_layer("majutsu-mode-map", JJ_LAYER);
    ed.alias_layer("majutsu-op-log-mode-map", JJ_OP_LOG_LAYER);
    // Folding is on z in majutsu's buffers only: the vc package's
    // section commands, on z keys in jj's layer.
    ed.keys(
        JJ_NORMAL_LAYER,
        &[
            ("z a", "section-toggle"),
            ("z o", "section-show"),
            ("z c", "section-hide"),
            ("z R", "section-show-children"),
            ("z M", "section-hide-children"),
        ],
    )?;
    ed.set_package_state(diff::MajutsuState::default());
    jj::install(ed);
    jj_more::install(ed);
    diff::install(ed);
    menus::install(ed);
    ed.vc_add_porcelain(PORCELAIN);
    ed.provide::<service::FocusLayer>(|ed, base, buffer| match base {
        JJ_LAYER => Some(ed.vc_kind_of::<JjView>(buffer).is_some()),
        JJ_OP_LOG_LAYER => Some(ed.vc_kind_of::<JjView>(buffer) == Some(&JjView::OpLog)),
        _ => None,
    })?;
    functions::define(ed)
}
