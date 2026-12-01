//! The rest of majutsu (VC-0012): absorb, duplicate, restore, squash into the parent, the
//! bookmarks' rename, forget, track and untrack, the operation log (restore or revert an
//! operation, show one), the evolution log of a change, the conflicts of the working copy
//! and their resolution with jj's `:ours` and `:theirs`, and the log's revset and limit.

use std::path::Path;

use edom_protocol::{BufferId, Effect, WireError};

use crate::jj::{self, a_name, fileset, json_str, rev_at_point, short};
use crate::kind::JjView;
use edom_api::here;
use edom_api::Command;
use edom_api::Ed;
use edom_api::{AfterPrompt, Candidate, Prompt, BAD_INPUT};
use edom_vc::section::{face, Area, Line, Section, Thing};
use edom_vc::{diff, vc_error, Output, Step};
#[allow(unused_imports)]
use edom_vc::{Vc, VcHeads, VcProcessLog, VcStateAccess};

const US: char = '\x1f';

const OP_TEMPLATE: &str = concat!(
    r#"id.short(12) ++ "\x1f" ++ id ++ "\x1f" ++ json(user) ++ "\x1f" ++ time.start().ago()"#,
    r#" ++ "\x1f" ++ json(description) ++ "\x1f" ++ if(current_operation, "@") ++ "\n""#,
);

const EVOLOG_TEMPLATE: &str = concat!(
    r#"commit.commit_id() ++ "\x1f" ++ commit.commit_id().short(8) ++ "\x1f""#,
    r#" ++ commit.change_id().short(8) ++ "\x1f" ++ commit.committer().timestamp().ago()"#,
    r#" ++ "\x1f" ++ json(commit.description().first_line())"#,
    r#" ++ "\x1f" ++ json(operation.description()) ++ "\n""#,
);

pub(crate) fn refresh_steps(ed: &Ed, kind: &JjView, repo: &Path) -> Vec<Step> {
    match kind {
        JjView::OpLog => vec![jj::step(
            ed,
            repo,
            ["op", "log", "--no-graph", "-n", "64", "-T", OP_TEMPLATE],
        )],
        JjView::OpShow { op } => vec![jj::step(
            ed,
            repo,
            ["op", "show", op.as_str(), "--no-graph", "--patch", "--git"],
        )],
        JjView::Evolog { rev } => vec![jj::step(
            ed,
            repo,
            [
                "evolog",
                "-r",
                rev.as_str(),
                "--no-graph",
                "-T",
                EVOLOG_TEMPLATE,
            ],
        )],
        _ => Vec::new(),
    }
}

pub(crate) fn build(kind: &JjView, outputs: &[Output]) -> Vec<Section> {
    let out = outputs.first().map_or("", |o| o.stdout.as_str());
    match kind {
        JjView::OpLog => op_sections(out),
        JjView::Evolog { rev } => evolog_sections(rev, out),
        JjView::OpShow { op } => {
            let mut head = Section::new(
                "op",
                Thing::Operation { id: op.clone() },
                Line::of(format!("Operation {op}"), Some(face::HEADING)),
            );
            head.body = out.lines().map(diff::hunk_line).collect();
            vec![head]
        }
        _ => Vec::new(),
    }
}

fn op_sections(text: &str) -> Vec<Section> {
    let mut log = Section::new(
        "ops",
        Thing::None,
        Line::of("Operations", Some(face::HEADING)),
    );
    for line in text.lines() {
        let f: Vec<&str> = line.split(US).collect();
        let field = |i: usize| f.get(i).copied().unwrap_or("");
        if field(1).is_empty() {
            continue;
        }
        let mut heading = Line::new();
        heading.push(if field(5) == "@" { "@ " } else { "  " }, None);
        heading.push(field(0), Some(face::HASH));
        heading.push(format!(" {}", json_str(field(4))), None);
        heading.push(
            format!("  {} {}", json_str(field(2)), field(3)),
            Some(face::DIM),
        );
        let mut section = Section::new(
            format!("op:{}", field(1)),
            Thing::Operation {
                id: field(1).to_owned(),
            },
            heading,
        );
        section.column = 2;
        log.children.push(section);
    }
    vec![log]
}

fn evolog_sections(rev: &str, text: &str) -> Vec<Section> {
    let mut log = Section::new(
        "evolog",
        Thing::None,
        Line::of(format!("Evolution of {}", short(rev)), Some(face::HEADING)),
    );
    for line in text.lines() {
        let f: Vec<&str> = line.split(US).collect();
        let field = |i: usize| f.get(i).copied().unwrap_or("");
        if field(0).is_empty() {
            continue;
        }
        let mut heading = Line::new();
        heading.push(field(1), Some(face::HASH));
        let description = json_str(field(4));
        if description.is_empty() {
            heading.push(" (no description set)", Some(face::DIM));
        } else {
            heading.push(format!(" {description}"), None);
        }
        heading.push(
            format!("  {} {}", field(3), json_str(field(5))),
            Some(face::DIM),
        );
        log.children.push(Section::new(
            format!("evo:{}", field(0)),
            // RET shows the commit as it was then.
            Thing::Change {
                change: field(0).to_owned(),
                commit: field(0).to_owned(),
            },
            heading,
        ));
    }
    vec![log]
}

/// The section of the working copy's conflicts, from the conflicts template's lines
/// (`crate::jj`'s `CONFLICTS_TEMPLATE`), each described as `jj resolve --list` does:
/// `2-sided conflict`, `... including 1 deletion`.
pub(crate) fn conflicts_section(text: &str) -> Option<Section> {
    let files: Vec<(String, String)> = text
        .lines()
        .filter_map(|l| {
            let mut fields = l.split('\x1f');
            let path = crate::jj::json_str(fields.next()?);
            let sides = fields.next().unwrap_or("2");
            let what = match fields.next().and_then(|d| d.parse::<usize>().ok()) {
                Some(0) | None => format!("{sides}-sided conflict"),
                Some(1) => format!("{sides}-sided conflict including 1 deletion"),
                Some(n) => format!("{sides}-sided conflict including {n} deletions"),
            };
            (!path.is_empty()).then_some((path, what))
        })
        .collect();
    if files.is_empty() {
        return None;
    }
    let mut heading = Line::of("Unresolved conflicts", Some(face::HEADING));
    heading.push(format!(" ({})", files.len()), Some(face::DIM));
    let mut section = Section::new("conflicts", Thing::Group(Area::Conflict), heading);
    for (path, what) in files {
        let mut line = Line::of(path.clone(), Some(face::REMOVED));
        if !what.is_empty() {
            line.push(format!("  {what}"), Some(face::DIM));
        }
        section.children.push(Section::new(
            format!("conflict:{path}"),
            Thing::File {
                path,
                area: Area::Conflict,
                from: None,
                header: String::new(),
            },
            line,
        ));
    }
    Some(section)
}

pub(crate) fn in_op_log(ed: &Ed, buffer: BufferId) -> bool {
    ed.vc_ref()
        .views
        .get(&buffer)
        .is_some_and(|v| v.kind == JjView::OpLog)
}

fn op_of_point(ed: &Ed, buffer: BufferId) -> Option<String> {
    ed.vc_things_at_point(buffer)
        .ok()?
        .into_iter()
        .find_map(|t| match t {
            Thing::Operation { id } => Some(id),
            _ => None,
        })
}

/// `jj op restore` or `jj op revert` of the operation at point, after a yes.
pub(crate) fn op_at_point(ed: &mut Ed, buffer: BufferId, verb: &str) -> Result<(), WireError> {
    let op = op_of_point(ed, buffer).ok_or_else(|| vc_error("Point is not on an operation"))?;
    run_op(ed, buffer, verb, &op)
}

fn run_op(ed: &mut Ed, buffer: BufferId, verb: &str, op: &str) -> Result<(), WireError> {
    let op = a_name(op)?;
    let repo = jj::repo_of(ed, buffer)?;
    let args = vec!["op".to_owned(), verb.to_owned(), op.to_owned()];
    let step = jj::step(ed, &repo, args);
    let question = if verb == "restore" {
        format!("Restore the repository to operation {}?", short(op))
    } else {
        format!("Revert operation {}?", short(op))
    };
    ed.vc_act_asking(&question, &repo, vec![step], "")
}

/// Read an operation id (the one at point first) and restore or revert it.
fn op_read(ed: &mut Ed, buffer: BufferId, verb: &'static str) -> Result<(), WireError> {
    if let Some(op) = op_of_point(ed, buffer) {
        return run_op(ed, buffer, verb, &op);
    }
    let repo = jj::repo_of(ed, buffer)?;
    let candidates: Vec<Candidate> = ed
        .vc_ref()
        .views
        .values()
        .filter(|v| v.repo == repo)
        .flat_map(|v| v.rendered.nodes.iter())
        .filter_map(|n| match &n.thing {
            Thing::Operation { id } => Some(Candidate::new(short(id).to_owned())),
            _ => None,
        })
        .collect();
    let prompt = Prompt::call(format!("{verb} operation: "), move |ed, op| {
        let op = op.trim();
        if op.is_empty() {
            return Err(WireError::new(BAD_INPUT, "No operation given"));
        }
        run_op(ed, buffer, verb, op)?;
        Ok(AfterPrompt::Done)
    })
    .candidates(candidates)
    .keep_order();
    ed.prompt(prompt)
}

/// The file at point, if there is one.
fn file_at_point(ed: &Ed, buffer: BufferId) -> Option<String> {
    ed.vc_things_at_point(buffer)
        .ok()?
        .into_iter()
        .find_map(|t| match t {
            Thing::File { path, .. } | Thing::Hunk { path, .. } => Some(path),
            _ => None,
        })
}

fn absorb(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let rev = rev_at_point(ed, buffer)?;
    let repo = jj::repo_of(ed, buffer)?;
    let mut args = vec!["absorb".to_owned(), "--from".to_owned(), rev];
    args.extend(ed.transient_args("majutsu-absorb"));
    if let Some(file) = file_at_point(ed, buffer) {
        args.push(fileset(&file));
    }
    let step = jj::step(ed, &repo, args);
    ed.vc_act(&repo, vec![step], "Absorbed");
    Ok(())
}

fn restore(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let rev = rev_at_point(ed, buffer)?;
    let repo = jj::repo_of(ed, buffer)?;
    let file = file_at_point(ed, buffer);
    let mut args = vec!["restore".to_owned(), "--changes-in".to_owned(), rev.clone()];
    let question = match &file {
        Some(file) => {
            args.push(fileset(file));
            format!("Undo the changes to {file} in {}?", short(&rev))
        }
        None => format!("Undo every change in {}?", short(&rev)),
    };
    let step = jj::step(ed, &repo, args);
    ed.vc_act_asking(&question, &repo, vec![step], "Restored")
}

fn resolve(ed: &mut Ed, buffer: BufferId, tool: &str) -> Result<(), WireError> {
    let repo = jj::repo_of(ed, buffer)?;
    let mut args = vec!["resolve".to_owned(), "--tool".to_owned(), tool.to_owned()];
    match ed
        .vc_things_at_point(buffer)?
        .into_iter()
        .find_map(|t| match t {
            Thing::File {
                path,
                area: Area::Conflict,
                ..
            } => Some(path),
            _ => None,
        }) {
        Some(path) => args.push(fileset(&path)),
        None => return Err(vc_error("No conflicted file at point")),
    }
    let step = jj::step(ed, &repo, args);
    ed.vc_act(&repo, vec![step], "Resolved");
    Ok(())
}

/// Read a remote bookmark (`name@remote`) and track or untrack it.
fn track(ed: &mut Ed, buffer: BufferId, verb: &'static str) -> Result<(), WireError> {
    let repo = jj::repo_of(ed, buffer)?;
    let remote: Vec<Candidate> = ed
        .vc_ref()
        .views
        .values()
        .find(|v| v.kind == JjView::Log && v.repo == repo)
        .map(|v| {
            crate::kind::jj_info(&v.info)
                .branches
                .iter()
                .cloned()
                .map(Candidate::new)
                .collect()
        })
        .unwrap_or_default();
    let prompt = Prompt::call(format!("{verb} remote bookmark: "), move |ed, name| {
        let name = name.trim();
        if name.is_empty() {
            return Err(WireError::new(BAD_INPUT, "No bookmark given"));
        }
        let name = a_name(name)?;
        let step = jj::step(ed, &repo, ["bookmark", verb, name]);
        ed.vc_act(&repo, vec![step], "");
        Ok(AfterPrompt::Done)
    })
    .candidates(remote);
    ed.prompt(prompt)
}

fn rename_bookmark(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let repo = jj::repo_of(ed, buffer)?;
    let candidates = jj::bookmark_candidates(ed, buffer);
    if candidates.is_empty() {
        return Err(vc_error("There are no bookmarks"));
    }
    let prompt = Prompt::call("Rename bookmark: ", move |ed, old| {
        let old = a_name(old.trim())?.to_owned();
        let repo = repo.clone();
        let next = Prompt::call(format!("Rename {old} to: "), move |ed, new| {
            let new = new.trim();
            if new.is_empty() {
                return Err(WireError::new(BAD_INPUT, "No name given"));
            }
            let new = a_name(new)?;
            let step = jj::step(ed, &repo, ["bookmark", "rename", old.as_str(), new]);
            ed.vc_act(&repo, vec![step], "");
            Ok(AfterPrompt::Done)
        });
        ed.prompt(next)?;
        Ok(AfterPrompt::Done)
    })
    .candidates(candidates)
    .require_match(true);
    ed.prompt(prompt)
}

/// `L`: the log menu, starting with the log's own revset and limit.
fn log_options(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let view = ed.vc_view(buffer)?;
    if view.kind != JjView::Log {
        return Err(vc_error("Not a jj log"));
    }
    let values = view.args.clone();
    ed.transient_open("majutsu-log-options", buffer, Some(values))
}

/// `g` in the log menu: read the log again with the menu's revset and limit.
fn log_apply(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let args = ed.transient_args("majutsu-log-options");
    let view = ed.vc_view_mut(buffer)?;
    if view.kind != JjView::Log {
        return Err(vc_error("Not a jj log"));
    }
    view.args = args;
    ed.vc_refresh(buffer)
}

/// `SPC g J`: majutsu-dispatch from anywhere: over the jj log of the repository the buffer
/// is in (opening it first) when the buffer is not a jj view.
fn dispatch(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let target = if ed.vc_kind_of::<JjView>(buffer).is_some() {
        buffer
    } else {
        let root = ed.vc_root(buffer, ".jj").ok_or_else(|| {
            vc_error(format!(
                "Not inside a jj repository: {}",
                ed.shown_file_name(&ed.default_directory(buffer))
            ))
        })?;
        ed.vc_open(JjView::Log, &root)?
    };
    ed.transient_open("majutsu-dispatch", target, None)
}

pub(crate) fn install(ed: &mut Ed) {
    use crate::{JJ_EMACS_LAYER as E, JJ_NORMAL_LAYER as N};
    use Effect::{External, Local};
    macro_rules! cmd {
        ($name:expr, $effect:expr, $doc:expr, $keys:expr, $run:expr) => {
            ed.define_command(
                Command::new($name, $effect, $doc, here!())
                    .keys($keys)
                    .run($run),
            )
        };
    }
    cmd!(
        "majutsu-absorb-execute",
        External,
        "Move each change of the change at point (only the file at point, when on one) into \
         the nearest mutable ancestor that last touched those lines (jj absorb --from).",
        &[],
        |ed, inv| absorb(ed, inv.buffer)
    );
    cmd!(
        "majutsu-squash-into-parent",
        External,
        "Squash the change at point into its parent (jj squash -r) with the squash menu's \
         arguments.",
        &[],
        |ed, inv| {
            let rev = rev_at_point(ed, inv.buffer)?;
            let repo = jj::repo_of(ed, inv.buffer)?;
            let mut args = vec!["squash".to_owned(), "-r".to_owned(), rev];
            args.extend(ed.transient_args("majutsu-squash"));
            let step = jj::step(ed, &repo, args);
            ed.vc_act(&repo, vec![step], "Squashed");
            Ok(())
        }
    );
    cmd!(
        "majutsu-duplicate",
        External,
        "Make a copy of the change at point on the same parents (jj duplicate).",
        &[],
        |ed, inv| {
            let rev = rev_at_point(ed, inv.buffer)?;
            let repo = jj::repo_of(ed, inv.buffer)?;
            let step = jj::step(ed, &repo, ["duplicate", rev.as_str()]);
            ed.vc_act(&repo, vec![step], "");
            Ok(())
        }
    );
    cmd!(
        "majutsu-restore",
        External,
        "Undo the changes of the change at point to the file at point, or all of them, after \
         a yes (jj restore --changes-in).",
        &[(N, "R"), (E, "R")],
        |ed, inv| restore(ed, inv.buffer)
    );
    cmd!(
        "majutsu-op-log",
        External,
        "Show the operation log: RET shows an operation, u restores the repository to the \
         one at point, r reverts it (both ask first).",
        &[],
        |ed, inv| {
            let repo = jj::repo_of(ed, inv.buffer)?;
            ed.vc_open(JjView::OpLog, &repo).map(|_| ())
        }
    );
    cmd!(
        "majutsu-op-restore",
        External,
        "Restore the repository to the operation at point, or to one read, after a yes (jj op \
         restore).",
        &[],
        |ed, inv| op_read(ed, inv.buffer, "restore")
    );
    cmd!(
        "majutsu-op-revert",
        External,
        "Revert the operation at point, or one read, after a yes (jj op revert).",
        &[],
        |ed, inv| op_read(ed, inv.buffer, "revert")
    );
    {
        use crate::{JJ_OP_LOG_EMACS_LAYER as OE, JJ_OP_LOG_NORMAL_LAYER as ON};
        cmd!(
            "majutsu-op-log-restore-at-point",
            External,
            "Restore the repository to the operation at point after a yes (jj op restore).",
            &[(ON, "u"), (OE, "u")],
            |ed, inv| op_at_point(ed, inv.buffer, "restore")
        );
        cmd!(
            "majutsu-op-log-revert-at-point",
            External,
            "Revert the operation at point after a yes (jj op revert).",
            &[(ON, "r"), (OE, "r")],
            |ed, inv| op_at_point(ed, inv.buffer, "revert")
        );
    }
    cmd!(
        "majutsu-evolog",
        External,
        "Show how the change at point has evolved: the commits it has been, newest first, \
         and the operation that made each; RET shows one.",
        &[],
        |ed, inv| {
            let rev = rev_at_point(ed, inv.buffer)?;
            let repo = jj::repo_of(ed, inv.buffer)?;
            ed.vc_open(JjView::Evolog { rev }, &repo).map(|_| ())
        }
    );
    cmd!(
        "majutsu-resolve-ours",
        External,
        "Resolve the conflicted file at point by taking side 1 (jj resolve --tool :ours).",
        &[],
        |ed, inv| resolve(ed, inv.buffer, ":ours")
    );
    cmd!(
        "majutsu-resolve-theirs",
        External,
        "Resolve the conflicted file at point by taking side 2 (jj resolve --tool :theirs).",
        &[],
        |ed, inv| resolve(ed, inv.buffer, ":theirs")
    );
    cmd!(
        "majutsu-bookmark-rename",
        External,
        "Rename a bookmark (jj bookmark rename).",
        &[],
        |ed, inv| rename_bookmark(ed, inv.buffer)
    );
    cmd!(
        "majutsu-bookmark-forget",
        External,
        "Forget a bookmark here without deleting it on the remote, after a yes (jj bookmark \
         forget).",
        &[],
        |ed, inv| {
            jj::bookmark(
                ed,
                inv.buffer,
                "Forget bookmark: ",
                true,
                |name, _| ["bookmark", "forget", name].map(str::to_owned).to_vec(),
                Some("Forget bookmark {}?"),
            )
        }
    );
    cmd!(
        "majutsu-bookmark-track",
        External,
        "Track a remote bookmark (name@remote): fetches update the local one (jj bookmark \
         track).",
        &[],
        |ed, inv| track(ed, inv.buffer, "track")
    );
    cmd!(
        "majutsu-bookmark-untrack",
        External,
        "Stop tracking a remote bookmark (jj bookmark untrack).",
        &[],
        |ed, inv| track(ed, inv.buffer, "untrack")
    );
    cmd!(
        "majutsu-log-options",
        Local,
        "The log menu: set the revset (-r) and the limit (-n) the log is read with, then g \
         reads it again with them.",
        &[(N, "L"), (E, "L")],
        |ed, inv| log_options(ed, inv.buffer)
    );
    cmd!(
        "majutsu-log-apply-options",
        External,
        "Read the log again with the revset and limit set in the log menu.",
        &[],
        |ed, inv| log_apply(ed, inv.buffer)
    );
    cmd!(
        "majutsu-dispatch-global",
        Local,
        "majutsu-dispatch from any buffer: the jj menu over the log of the repository the \
         buffer is in.",
        &[],
        |ed, inv| dispatch(ed, inv.buffer)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: packages/majutsu#R4
    #[test]
    fn conflicts_are_listed_by_file() {
        let section =
            conflicts_section("\"a.txt\"\x1f2\x1f0\n\"sub dir/b.rs\"\x1f2\x1f1\n").unwrap();
        assert_eq!(section.children.len(), 2);
        assert_eq!(
            section.children[1].thing,
            Thing::File {
                path: "sub dir/b.rs".into(),
                area: Area::Conflict,
                from: None,
                header: String::new()
            }
        );
        assert!(conflicts_section("").is_none());
    }

    // spec: packages/majutsu#R3
    #[test]
    fn operations_and_evolution_are_read() {
        let ops = op_sections("15fa2df2d079\u{1f}15fa2df2d079aaaa\u{1f}\"me@h\"\u{1f}now\u{1f}\"snapshot working copy\"\u{1f}@\n");
        let rendered = edom_api::section::render(&ops, &Default::default());
        assert_eq!(
            rendered.text,
            "Operations\n@ 15fa2df2d079 snapshot working copy  me@h now"
        );
        let evo = evolog_sections(
            "ywxxkzkvabcdefgh",
            "37cef3af2e\u{1f}37cef3af\u{1f}ywxxkzkv\u{1f}now\u{1f}\"one\"\u{1f}\"describe commit 85\"\n",
        );
        let rendered = edom_api::section::render(&evo, &Default::default());
        assert_eq!(
            rendered.text,
            "Evolution of ywxxkzkv\n37cef3af one  now describe commit 85"
        );
    }
}
