//! The jj porcelain: majutsu's log buffer and diff buffer, and the commands on the change
//! at point (docs/design/decisions/vc.md, VC-0002 to VC-0004).
//!
//! jj is asked for what it knows through templates (`-T`) that print one record per
//! change, fields separated by the unit separator, strings written by jj's `json()` so that
//! no description or name can be mistaken for a separator. Diffs are read in git's format
//! (`jj diff --git`).

use std::path::Path;

use edom_protocol::{BufferId, Effect, WireError};

use crate::kind::{jj_info, JjInfo, JjMessage, JjView, Pending};
use edom_api::fs::FsErrorKind;
use edom_api::here;
use edom_api::Command;
use edom_api::Ed;
use edom_api::{AfterPrompt, Candidate, Prompt, BAD_INPUT};
use edom_vc::diff::{self, FileDiff};
use edom_vc::section::{face, Area, Line, Section, Thing};
use edom_vc::{vc_error, Info, Output, Step};
#[allow(unused_imports)]
use edom_vc::{Vc, VcHeads, VcProcessLog, VcStateAccess};

pub(crate) const WORKING_COPY_KEY: &str = "change:@";

/// Field separator in template output.
const US: char = '\x1f';

/// How many changes the log is read with when the log menu sets no limit (R14).
pub(crate) const LOG_LIMIT: usize = 1000;

/// The largest `.gitignore` `majutsu-ignore` reads (R20).
const GITIGNORE_LIMIT: u64 = 1 << 20;

/// `path` as a jj fileset naming that file and no other: a quoted string, `\` and `"`
/// escaped (R13).
/// The working copy's conflicted files, one a line: the path as JSON, the number of sides
/// and how many of them delete the file. A template, not `jj resolve --list`, whose padded
/// columns cannot say where a path with spaces in it ends.
const CONFLICTS_TEMPLATE: &str = r#"self.conflicted_files().map(|e| json(e.path()) ++ "\x1f" ++ e.conflict_side_count() ++ "\x1f" ++ e.added_values().filter(|v| !v).len() ++ "\n").join("")"#;

pub(crate) fn fileset(path: &str) -> String {
    let mut set = String::with_capacity(path.len() + 7);
    set.push_str("file:\"");
    for c in path.chars() {
        match c {
            '\\' => set.push_str("\\\\"),
            '"' => set.push_str("\\\""),
            c => set.push(c),
        }
    }
    set.push('"');
    set
}

/// `answer`, a name to pass to jj (a bookmark, a remote bookmark, an operation, a file),
/// unless jj could read it as an option (R16).
pub(crate) fn a_name(answer: &str) -> Result<&str, WireError> {
    if answer.starts_with('-') {
        Err(vc_error(format!("Not a name: {answer}")))
    } else {
        Ok(answer)
    }
}

/// Whether the log menu's arguments set a limit of their own.
fn sets_limit(args: &[String]) -> bool {
    args.iter().any(|a| {
        a == "-n"
            || a == "--limit"
            || a.starts_with("--limit=")
            || (a.starts_with("-n") && a.len() > 2)
    })
}

/// One line per change of the log, after jj's graph.
const LOG_TEMPLATE: &str = concat!(
    r#""\x1f" ++ change_id.short(8) ++ "\x1f" ++ change_id.shortest(8).prefix()"#,
    r#" ++ "\x1f" ++ change_id ++ "\x1f" ++ commit_id.short(8) ++ "\x1f" ++ commit_id"#,
    r#" ++ "\x1f" ++ json(local_bookmarks.map(|b| b.name()))"#,
    r#" ++ "\x1f" ++ json(remote_bookmarks.map(|b| b.name()))"#,
    r#" ++ "\x1f" ++ json(remote_bookmarks.map(|b| b.remote()))"#,
    r#" ++ "\x1f" ++ if(current_working_copy, "@") ++ if(empty, "e") ++ if(conflict, "c")"#,
    r#" ++ if(immutable, "i") ++ if(root, "r") ++ if(divergent, "d")"#,
    r#" ++ "\x1f" ++ json(author.email()) ++ "\x1f" ++ committer.timestamp().ago()"#,
    r#" ++ "\x1f" ++ json(description.first_line()) ++ "\n""#,
);

/// The head of a change's diff buffer.
const DETAIL_TEMPLATE: &str = concat!(
    r#"change_id ++ "\x1f" ++ commit_id ++ "\x1f" ++ json(local_bookmarks.map(|b| b.name()))"#,
    r#" ++ "\x1f" ++ json(author.name()) ++ "\x1f" ++ json(author.email())"#,
    r#" ++ "\x1f" ++ author.timestamp() ++ "\x1f" ++ if(immutable, "i") ++ if(empty, "e")"#,
    r#" ++ if(current_working_copy, "w")"#,
    r#" ++ "\x1f" ++ json(description) ++ "\n""#,
);

// ----- reading jj's output ----------------------------------------------------------------------

/// The JSON value `json()` printed at the start of `field` (VC-0003); anything after it is
/// left alone.
fn json_value(field: &str) -> Option<serde_json::Value> {
    serde_json::Deserializer::from_str(field)
        .into_iter::<serde_json::Value>()
        .next()?
        .ok()
}

/// A string `json()` printed; empty if the field holds something else.
pub(crate) fn json_str(field: &str) -> String {
    match json_value(field) {
        Some(serde_json::Value::String(s)) => s,
        _ => String::new(),
    }
}

/// A list of strings `json()` printed; an item that is not a string reads as empty.
pub(crate) fn json_strs(field: &str) -> Vec<String> {
    match json_value(field) {
        Some(serde_json::Value::Array(items)) => items
            .into_iter()
            .map(|item| match item {
                serde_json::Value::String(s) => s,
                _ => String::new(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// One change of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change {
    pub short: String,
    /// The shortest unique prefix of the change id.
    pub prefix: String,
    pub change_id: String,
    pub commit_short: String,
    pub commit_id: String,
    pub bookmarks: Vec<String>,
    /// `name@remote`, those that are not the local bookmark of the same name here.
    pub remote_bookmarks: Vec<String>,
    pub working_copy: bool,
    pub empty: bool,
    pub conflict: bool,
    pub immutable: bool,
    pub root: bool,
    pub divergent: bool,
    pub author: String,
    pub age: String,
    pub description: String,
}

impl Change {
    /// What commands name the change by: its change id, or its commit id when the change
    /// id is divergent and so names several.
    pub fn target(&self) -> &str {
        if self.divergent {
            &self.commit_id
        } else {
            &self.change_id
        }
    }
}

/// A line of `jj log` with [`LOG_TEMPLATE`]: the graph and the change, or only graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LogLine {
    Change { graph: String, change: Box<Change> },
    Graph(String),
}

pub(crate) fn parse_log(text: &str) -> Vec<LogLine> {
    text.lines()
        .map(|line| {
            let Some((graph, record)) = line.split_once(US) else {
                return LogLine::Graph(line.trim_end().to_owned());
            };
            let f: Vec<&str> = record.split(US).collect();
            let field = |i: usize| f.get(i).copied().unwrap_or("");
            let flags = field(8);
            let bookmarks = json_strs(field(5));
            let remote_names = json_strs(field(6));
            let remotes = json_strs(field(7));
            let remote_bookmarks = remote_names
                .into_iter()
                .zip(remotes)
                .filter(|(name, remote)| remote != "git" && !bookmarks.contains(name))
                .map(|(name, remote)| format!("{name}@{remote}"))
                .collect();
            LogLine::Change {
                graph: graph.to_owned(),
                change: Box::new(Change {
                    short: field(0).to_owned(),
                    prefix: field(1).to_owned(),
                    change_id: field(2).to_owned(),
                    commit_short: field(3).to_owned(),
                    commit_id: field(4).to_owned(),
                    bookmarks,
                    remote_bookmarks,
                    working_copy: flags.contains('@'),
                    empty: flags.contains('e'),
                    conflict: flags.contains('c'),
                    immutable: flags.contains('i'),
                    root: flags.contains('r'),
                    divergent: flags.contains('d'),
                    author: json_str(field(9)),
                    age: field(10).to_owned(),
                    description: json_str(field(11)),
                }),
            }
        })
        .collect()
}

/// The heading of a change in the log: graph, id, bookmarks, description, then commit,
/// author and age dimmed.
fn change_line(graph: &str, c: &Change) -> (Line, usize) {
    let mut line = Line::new();
    line.push(graph, None);
    let column = graph.chars().count();
    // The shortest unique prefix stands out, as jj shows it.
    match c.short.strip_prefix(c.prefix.as_str()) {
        Some(rest) if !c.prefix.is_empty() => {
            line.push(c.prefix.clone(), Some(face::HASH));
            line.push(rest, Some(face::DIM));
        }
        _ => {
            line.push(c.short.clone(), Some(face::HASH));
        }
    }
    for bookmark in &c.bookmarks {
        line.push(" ", None);
        line.push(bookmark.clone(), Some(face::BOOKMARK));
    }
    for bookmark in &c.remote_bookmarks {
        line.push(" ", None);
        line.push(bookmark.clone(), Some(face::DIM));
    }
    if c.root {
        line.push(" root()", Some(face::DIM));
    }
    if c.divergent {
        line.push(" (divergent)", Some(face::REMOVED));
    }
    if c.conflict {
        line.push(" (conflict)", Some(face::REMOVED));
    }
    if c.empty && !c.root {
        line.push(" (empty)", Some(face::DIM));
    }
    if !c.root {
        line.push(" ", None);
        if c.description.is_empty() {
            line.push("(no description set)", Some(face::DIM));
        } else {
            line.push(c.description.clone(), None);
        }
    }
    line.push(format!("  {}", c.commit_short), Some(face::DIM));
    if !c.author.is_empty() {
        line.push(format!(" {}", c.author), Some(face::DIM));
    }
    if !c.root {
        line.push(format!(" {}", c.age), Some(face::DIM));
    }
    (line, column)
}

/// The sections of the log: the changes with their graph.
fn log_sections(lines: &[LogLine]) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        match line {
            LogLine::Change { graph, change } => {
                let (heading, column) = change_line(graph, change);
                let key = if change.working_copy {
                    WORKING_COPY_KEY.to_owned()
                } else {
                    format!("change:{}", change.commit_id)
                };
                let mut section = Section::new(
                    key,
                    Thing::Change {
                        change: change.target().to_owned(),
                        commit: change.commit_id.clone(),
                    },
                    heading,
                );
                section.column = column;
                sections.push(section);
            }
            LogLine::Graph(graph) => {
                // Lines of graph between changes: in the way of nothing.
                let mut section = Section::new(
                    format!("graph:{n}"),
                    Thing::None,
                    Line::of(graph.clone(), None),
                );
                section.skip = true;
                sections.push(section);
            }
        }
    }
    sections
}

/// The section of the working copy's changes, with a file section for each file.
fn working_copy_section(files: &[FileDiff]) -> Section {
    let (added, removed) = files.iter().fold((0, 0), |(a, r), f| {
        let (fa, fr) = diff::counts(f);
        (a + fa, r + fr)
    });
    let mut heading = Line::new();
    heading.push("Working copy changes", Some(face::HEADING));
    if files.is_empty() {
        heading.push(" (none)", Some(face::DIM));
    } else {
        let n = files.len();
        heading.push(
            format!(
                " ({n} file{}, +{added} -{removed})",
                if n == 1 { "" } else { "s" }
            ),
            Some(face::DIM),
        );
    }
    let mut section = Section::new("working-copy", Thing::Group(Area::WorkingCopy), heading);
    section.children = diff::file_sections(files, Area::WorkingCopy, "wc", true);
    section
}

/// The programs a view of `kind` is read with.
pub(crate) fn refresh_steps(ed: &Ed, kind: &JjView, repo: &Path, args: &[String]) -> Vec<Step> {
    match kind {
        JjView::OpLog | JjView::OpShow { .. } | JjView::Evolog { .. } => {
            crate::jj_more::refresh_steps(ed, kind, repo)
        }
        JjView::Diff { rev } => vec![
            step(
                ed,
                repo,
                [
                    "log",
                    "--no-graph",
                    "-r",
                    rev.as_str(),
                    "-T",
                    DETAIL_TEMPLATE,
                ],
            ),
            crate::diff::diff_step(
                ed,
                repo,
                &["diff".to_owned(), "-r".to_owned(), rev.clone()],
                args,
            ),
        ],
        JjView::Compare { from, to, inter } => {
            crate::diff::compare_steps(ed, repo, from, to, *inter, args)
        }
        _ => vec![
            step(ed, repo, {
                let mut log: Vec<String> = vec!["log".into(), "-T".into(), LOG_TEMPLATE.into()];
                log.extend(args.iter().cloned());
                if !sets_limit(args) {
                    log.push(format!("--limit={LOG_LIMIT}"));
                }
                log
            }),
            step(ed, repo, ["diff", "--git", "-r", "@"]),
            Step {
                may_fail: true,
                ..step(
                    ed,
                    repo,
                    [
                        "op",
                        "log",
                        "-n",
                        "1",
                        "--no-graph",
                        "-T",
                        "description.first_line()",
                    ],
                )
            },
            Step {
                may_fail: true,
                ..step(
                    ed,
                    repo,
                    [
                        "bookmark",
                        "list",
                        "--all-remotes",
                        "-T",
                        r#"json(name) ++ "\x1f" ++ if(remote, json(remote), "\"\"") ++ "\x1f" ++ if(remote, if(tracked, "t", "u")) ++ "\n""#,
                    ],
                )
            },
            Step {
                may_fail: true,
                ..step(
                    ed,
                    repo,
                    ["log", "-r", "@", "--no-graph", "-T", CONFLICTS_TEMPLATE],
                )
            },
        ],
    }
}

/// The sections and facts of a view of `kind` from what [`refresh_steps`] printed.
pub(crate) fn build(
    kind: &JjView,
    args: &[String],
    outputs: &[Output],
) -> Result<(Vec<Section>, Info), String> {
    let out = |i: usize| outputs.get(i).map_or("", |o| o.stdout.as_str());
    match kind {
        JjView::Diff { rev } => Ok(diff_sections(rev, out(0), out(1), args)),
        JjView::Compare { from, to, inter } => {
            Ok(crate::diff::compare_build(from, to, *inter, args, outputs))
        }
        JjView::OpLog | JjView::OpShow { .. } | JjView::Evolog { .. } => {
            Ok((crate::jj_more::build(kind, outputs), Info::default()))
        }
        _ => {
            // The working copy's hunks: its parent's side and the working tree's (vc R66).
            let mut info = JjInfo::default();
            if outputs.get(2).is_some_and(Output::ok) {
                info.last_op = out(2).trim().to_owned();
            }
            if outputs.get(3).is_some_and(Output::ok) {
                for line in out(3).lines() {
                    let f: Vec<&str> = line.split(US).collect();
                    let name = json_str(f.first().copied().unwrap_or(""));
                    let remote = json_str(f.get(1).copied().unwrap_or(""));
                    if name.is_empty() {
                        continue;
                    }
                    if remote.is_empty() {
                        info.bookmarks.push(name);
                    } else if remote != "git" {
                        // Remote bookmarks, for tracking; the remotes, for pushing.
                        info.branches.push(format!("{name}@{remote}"));
                        if !info.remotes.contains(&remote) {
                            info.remotes.push(remote);
                        }
                    }
                }
            }
            let mut sections = Vec::new();
            if !info.last_op.is_empty() {
                let mut line = Line::new();
                line.push("Last operation: ", Some(face::DIM));
                line.push(info.last_op.clone(), None);
                let mut head = Section::new("last-op", Thing::None, line);
                head.skip = true;
                sections.push(head);
            }
            let mut log = Section::new("log", Thing::None, Line::of("Log", Some(face::HEADING)));
            let lines = parse_log(out(0));
            let changes = lines
                .iter()
                .filter(|l| matches!(l, LogLine::Change { .. }))
                .count();
            log.children = log_sections(&lines);
            if changes == LOG_LIMIT {
                let mut end = Section::new(
                    "log-limit",
                    Thing::None,
                    Line::of(
                        format!("(limited to {LOG_LIMIT} changes; L sets the limit)"),
                        Some(face::DIM),
                    ),
                );
                end.skip = true;
                log.children.push(end);
            }
            sections.push(log);
            sections.push(working_copy_section(&diff::parse(out(1))));
            if outputs.get(4).is_some_and(Output::ok) {
                if let Some(section) = crate::jj_more::conflicts_section(out(4)) {
                    sections.push(section);
                }
            }
            let info = Info {
                diff_sides: Some((edom_vc::Side::Rev("@-".to_owned()), edom_vc::Side::WorkTree)),
                extra: edom_vc::Payload::new(info),
            };
            Ok((sections, info))
        }
    }
}

/// The head and the files of one change.
fn diff_sections(
    rev: &str,
    detail: &str,
    diff_text: &str,
    args: &[String],
) -> (Vec<Section>, Info) {
    let fields: Vec<&str> = detail.trim_end_matches('\n').split(US).collect();
    let field = |i: usize| fields.get(i).copied().unwrap_or("");
    let change_id = field(0).to_owned();
    let mut head = Section::new(
        "head",
        Thing::Change {
            change: if change_id.is_empty() {
                rev.to_owned()
            } else {
                change_id.clone()
            },
            commit: field(1).to_owned(),
        },
        {
            let mut line = Line::new();
            line.push("Change   ", Some(face::DIM));
            line.push(change_id.clone(), Some(face::HASH));
            line
        },
    );
    head.column = 9;
    let mut commit = Line::of("Commit   ", Some(face::DIM));
    commit.push(field(1), Some(face::HASH));
    head.body.push(commit);
    let bookmarks = json_strs(field(2));
    if !bookmarks.is_empty() {
        let mut line = Line::of("Bookmark ", Some(face::DIM));
        line.push(bookmarks.join(" "), Some(face::BOOKMARK));
        head.body.push(line);
    }
    let mut author = Line::of("Author   ", Some(face::DIM));
    author.push(
        format!("{} <{}>", json_str(field(3)), json_str(field(4))),
        None,
    );
    head.body.push(author);
    let mut date = Line::of("Date     ", Some(face::DIM));
    date.push(field(5), None);
    head.body.push(date);
    head.body.push(Line::new());
    let description = json_str(field(7));
    if description.trim().is_empty() {
        head.body
            .push(Line::of("    (no description set)", Some(face::DIM)));
    } else {
        for line in description.trim_end().lines() {
            head.body.push(Line::of(format!("    {line}"), None));
        }
    }
    head.body.push(Line::new());
    let files = diff::parse(diff_text);
    let mut sections = vec![head];
    sections.extend(crate::diff::files_sections(&files, args, "diff"));
    // The change's parent and itself; the working tree for the working copy (vc R66).
    let target = if change_id.is_empty() {
        rev
    } else {
        change_id.as_str()
    };
    let info = Info {
        diff_sides: Some(crate::diff::change_sides(target, field(6).contains('w'))),
        ..Info::default()
    };
    (sections, info)
}

// ----- running jj --------------------------------------------------------------------------------

/// `jj ARGS` in `repo`, with no pager and no colours.
pub(crate) fn step<S: Into<String>>(
    ed: &Ed,
    repo: &Path,
    args: impl IntoIterator<Item = S>,
) -> Step {
    edom_vc::jj_step(ed, repo, args)
}

/// The change commands act on: the change at point, the change a diff buffer shows, or
/// the working copy.
pub(crate) fn rev_at_point(ed: &Ed, buffer: BufferId) -> Result<String, WireError> {
    for thing in ed.vc_things_at_point(buffer)? {
        if let Thing::Change { change, .. } = thing {
            return Ok(change);
        }
    }
    match ed.vc_view(buffer)?.kind.get::<JjView>() {
        Some(JjView::Diff { rev }) => Ok(rev.clone()),
        _ => Ok("@".to_owned()),
    }
}

/// A short name of a change for questions and messages.
pub(crate) fn short(rev: &str) -> &str {
    if rev.len() > 12 && rev.chars().all(|c| c.is_ascii_alphanumeric()) {
        &rev[..8]
    } else {
        rev
    }
}

pub(crate) fn repo_of(ed: &Ed, buffer: BufferId) -> Result<std::path::PathBuf, WireError> {
    Ok(ed.vc_view(buffer)?.repo.clone())
}

/// Run `jj ARGS` on the repository of `buffer` and read its views again.
fn act<const N: usize>(
    ed: &mut Ed,
    buffer: BufferId,
    args: [&str; N],
    done: &str,
) -> Result<(), WireError> {
    let repo = repo_of(ed, buffer)?;
    let step = step(ed, &repo, args);
    ed.vc_act(&repo, vec![step], done);
    Ok(())
}

/// Where a picked operation puts what it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Destination {
    Onto,
    After,
    Before,
}

/// Finish the rebase or squash waiting in `buffer` with the change at point.
pub(crate) fn finish_pending(
    ed: &mut Ed,
    buffer: BufferId,
    destination: Destination,
) -> Result<(), WireError> {
    // The change on this line, never the working copy for a line that shows none (R21).
    // spec: packages/majutsu#R21
    let on_a_change = ed
        .vc_things_at_point(buffer)?
        .iter()
        .any(|thing| matches!(thing, Thing::Change { .. }))
        || matches!(ed.vc_view(buffer)?.kind.get(), Some(JjView::Diff { .. }));
    if !on_a_change {
        return Err(WireError::new(
            BAD_INPUT,
            "No change on this line: put point on the change to rebase or squash onto",
        ));
    }
    let target = rev_at_point(ed, buffer)?;
    let Some(pending) = crate::kind::take_pending(ed, buffer)? else {
        return Ok(());
    };
    let flag = match destination {
        Destination::Onto => "-o",
        Destination::After => "-A",
        Destination::Before => "-B",
    };
    let repo = repo_of(ed, buffer)?;
    let (all, done): (Vec<String>, &str) = match pending {
        Pending::Rebase { mode, source, args } => {
            let mut all: Vec<String> = ["rebase", mode, source.as_str(), flag, target.as_str()]
                .map(str::to_owned)
                .to_vec();
            all.extend(args);
            (all, "Rebased")
        }
        Pending::Squash { from, args } => {
            let flag = if destination == Destination::Onto {
                "--into"
            } else {
                flag
            };
            let mut all: Vec<String> = if from == target && destination == Destination::Onto {
                ["squash", "-r", from.as_str()].map(str::to_owned).to_vec()
            } else {
                ["squash", "--from", from.as_str(), flag, target.as_str()]
                    .map(str::to_owned)
                    .to_vec()
            };
            all.extend(args);
            (all, "Squashed")
        }
    };
    let step = step(ed, &repo, all);
    ed.vc_act(&repo, vec![step], done);
    Ok(())
}

/// Ask for a description of `rev` in a buffer, starting with the one it has.
fn describe(ed: &mut Ed, buffer: BufferId, rev: String, commit: bool) -> Result<(), WireError> {
    let repo = repo_of(ed, buffer)?;
    let read = step(
        ed,
        &repo,
        [
            "log",
            "--no-graph",
            "-r",
            rev.as_str(),
            "-T",
            r#"change_id.short(12) ++ "\x1f" ++ json(description)"#,
        ],
    );
    let at = repo.clone();
    let asked_from = ed.current_buffer();
    ed.vc_job(&at, vec![read], None, move |ed, result| {
        let outcome = result.and_then(|outputs| {
            let out = outputs.first().map_or("", |o| o.stdout.as_str());
            let (id, description) = out.split_once(US).unwrap_or((out, "\"\""));
            let description = json_str(description);
            let mut text = description.trim_end().to_owned();
            text.push_str(&format!(
                "\n\nJJ: Change ID: {id}\nJJ: Lines starting with \"JJ:\" are removed.\n\
                 JJ: C-c C-c to finish, C-c C-k to leave it.\n"
            ));
            let (name, action) = if commit {
                (format!("majutsu-commit: {id}"), JjMessage::Commit)
            } else {
                (
                    format!("majutsu-describe: {id}"),
                    // The change the read found, by its id: not whatever `@` is when the
                    // message is finished (R22).
                    JjMessage::Describe {
                        rev: if rev.starts_with('@') {
                            id.to_owned()
                        } else {
                            rev.clone()
                        },
                    },
                )
            };
            // Shown only if the owner is still where it was asked from (vc R44).
            ed.vc_message_answered(&name, &repo, &text, action, asked_from)
                .map(|_| ())
                .map_err(|e| e.message)
        });
        if let Err(message) = outcome {
            ed.set_message(edom_vc::redact(&message));
        }
    });
    Ok(())
}

/// The bookmarks of the log, to complete names with.
pub(crate) fn bookmark_candidates(ed: &Ed, buffer: BufferId) -> Vec<Candidate> {
    let Some(repo) = ed.vc_ref().views.get(&buffer).map(|v| &v.repo) else {
        return Vec::new();
    };
    ed.vc_ref()
        .views
        .values()
        .find(|v| v.kind == JjView::Log && v.repo == *repo)
        .map(|v| {
            jj_info(&v.info)
                .bookmarks
                .iter()
                .cloned()
                .map(Candidate::new)
                .collect()
        })
        .unwrap_or_default()
}

/// Read a bookmark name and run `jj bookmark VERB NAME ARGS`.
pub(crate) fn bookmark(
    ed: &mut Ed,
    buffer: BufferId,
    question: &str,
    existing: bool,
    build: impl Fn(&str, &str) -> Vec<String> + Send + Sync + 'static,
    asking: Option<&'static str>,
) -> Result<(), WireError> {
    let rev = rev_at_point(ed, buffer)?;
    let repo = repo_of(ed, buffer)?;
    let candidates = bookmark_candidates(ed, buffer);
    let _ = &candidates;
    if existing && candidates.is_empty() {
        return Err(vc_error("There are no bookmarks"));
    }
    let prompt = Prompt::call(question, move |ed, name| {
        let name = name.trim();
        if name.is_empty() {
            return Err(WireError::new(BAD_INPUT, "No bookmark name given"));
        }
        let name = a_name(name)?;
        let args = build(name, &rev);
        let step = step(ed, &repo, args);
        match asking {
            Some(question) => {
                let question = question.replace("{}", name);
                ed.vc_act_asking(&question, &repo, vec![step], "")?;
            }
            None => ed.vc_act(&repo, vec![step], ""),
        }
        Ok(AfterPrompt::Done)
    })
    .candidates(candidates)
    .require_match(existing);
    ed.prompt(prompt)
}

/// Split `rev`: the files named go into the first of the two changes.
fn split(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let extra = ed.transient_args("majutsu-split");
    let rev = rev_at_point(ed, buffer)?;
    let label = short(&rev).to_owned();
    let repo = repo_of(ed, buffer)?;
    let things = ed.vc_things_at_point(buffer)?;
    let file = things.iter().find_map(|t| match t {
        Thing::File { path, .. } | Thing::Hunk { path, .. } => Some(path.clone()),
        _ => None,
    });
    // The files, each a fileset naming it alone (R13).
    let run = move |ed: &mut Ed, files: Vec<String>| -> Result<AfterPrompt, WireError> {
        if files.is_empty() {
            return Err(WireError::new(BAD_INPUT, "No files given"));
        }
        let files = files
            .iter()
            .map(|f| a_name(f).map(fileset))
            .collect::<Result<Vec<String>, WireError>>()?;
        let mut args = vec!["split".to_owned(), "-r".to_owned(), rev.clone()];
        args.extend(extra.iter().cloned());
        args.extend(files);
        let step = step(ed, &repo, args);
        ed.vc_act(&repo, vec![step], "Split");
        Ok(AfterPrompt::Done)
    };
    if let Some(file) = file {
        // The file at point is one path, spaces and all.
        return run(ed, vec![file]).map(|_| ());
    }
    // The files of the change, if the buffer lists them.
    let view = ed.vc_view(buffer)?;
    let mut candidates: Vec<Candidate> = view
        .rendered
        .nodes
        .iter()
        .filter_map(|n| match &n.thing {
            Thing::File { path, .. } => Some(Candidate::new(path.clone())),
            _ => None,
        })
        .collect();
    // The log lists the working copy's files only.
    if !matches!(view.kind.get(), Some(JjView::Diff { .. })) && label != "@" {
        candidates.clear();
    }
    ed.prompt(
        Prompt::call(
            format!("Split {label}: files for the first change: "),
            move |ed, answer| {
                // Typed, files are separated by white space.
                run(ed, answer.split_whitespace().map(str::to_owned).collect())
            },
        )
        .candidates(candidates),
    )
}

/// Append a pattern to the `.gitignore` at the workspace's root, as the owner's
/// `my/majutsu-gitignore` does.
fn ignore(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let repo = repo_of(ed, buffer)?;
    let initial = ed
        .vc_things_at_point(buffer)?
        .into_iter()
        .find_map(|t| match t {
            Thing::File { path, .. } | Thing::Hunk { path, .. } => Some(path),
            _ => None,
        })
        .unwrap_or_default();
    let prompt = Prompt::call("Ignore pattern: ", move |ed, pattern| {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            return Err(WireError::new(BAD_INPUT, "Empty ignore pattern"));
        }
        if pattern.contains(['\n', '\r']) {
            return Err(vc_error("A pattern is one line"));
        }
        // A workspace on a host: its `.gitignore` is read and written there, through the
        // files service (remote-files R197).
        if let Some(root) = edom_vc::remote_name_of(ed, &repo)? {
            ignore_remote(
                ed,
                repo.clone(),
                root.join(".gitignore"),
                pattern.to_owned(),
            );
            return Ok(AfterPrompt::Done);
        }
        let target = repo.join(".gitignore");
        // Never through a link, which could point anywhere (R20).
        if ed.files().is_symlink(&target) {
            return Err(vc_error(format!(
                "Not written: {} is a link",
                ed.abbreviate_path(&target)
            )));
        }
        // An unreadable file is not taken for an empty one, which the write would replace.
        let bytes = match ed.files().read(&target, GITIGNORE_LIMIT) {
            Ok(bytes) => bytes,
            Err(e) if e.kind == FsErrorKind::NotFound => Vec::new(),
            // vc R34's message for a file over its limit.
            Err(e) if e.kind == FsErrorKind::TooLarge => {
                return Err(vc_error(".gitignore is larger than 1 MiB"))
            }
            Err(e) => {
                return Err(WireError::new(
                    edom_api::FILE_ERROR,
                    format!(
                        "Could not read {}: {}",
                        ed.abbreviate_path(&target),
                        e.message
                    ),
                ))
            }
        };
        let Some(text) = ignore_appended(&bytes, pattern) else {
            ed.set_message(format!("Already ignored: {pattern}"));
            return Ok(AfterPrompt::Done);
        };
        edom_vc::write_in_repo(ed, &target, &text)?;
        ed.set_message(format!(
            "Ignored {pattern} (in {})",
            ed.abbreviate_path(&target)
        ));
        ed.vc_refresh_repo(&repo);
        Ok(AfterPrompt::Done)
    })
    .initial_input(initial);
    ed.prompt(prompt)
}

/// `bytes` of a `.gitignore` with the line `pattern` appended, every byte read kept as it
/// was (spec/packages/vc.md#R81); `None` when a line is the pattern already.
fn ignore_appended(bytes: &[u8], pattern: &str) -> Option<Vec<u8>> {
    let has = bytes
        .split(|b| *b == b'\n')
        .any(|line| line.strip_suffix(b"\r").unwrap_or(line) == pattern.as_bytes());
    if has {
        return None;
    }
    let mut out = bytes.to_vec();
    if !out.is_empty() && !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.extend_from_slice(pattern.as_bytes());
    out.push(b'\n');
    Some(out)
}

/// `pattern` appended to `target`, the `.gitignore` of a workspace on a host: read there,
/// written back atomically, a link refused (R20), an unreadable file never taken for an
/// empty one.
fn ignore_remote(
    ed: &mut Ed,
    repo: std::path::PathBuf,
    target: edom_api::RemoteName,
    pattern: String,
) {
    let shown = ed.shown_file_name(&edom_api::FileName::Remote(target.clone()));
    ed.remote_read_small(&target.clone(), GITIGNORE_LIMIT, true, move |ed, read| {
        let bytes = match read {
            Ok(Some(bytes)) => bytes,
            Ok(None) => Vec::new(),
            Err(e) if e.kind == FsErrorKind::TooLarge => {
                ed.set_message(".gitignore is larger than 1 MiB");
                return;
            }
            Err(e) => {
                ed.set_message(format!("Could not read {shown}: {}", e.message));
                return;
            }
        };
        let Some(text) = ignore_appended(&bytes, &pattern) else {
            ed.set_message(format!("Already ignored: {pattern}"));
            return;
        };
        ed.remote_write_file(&target, text, move |ed, written| match written {
            Ok(()) => {
                ed.set_message(format!("Ignored {pattern} (in {shown})"));
                ed.vc_refresh_repo(&repo);
            }
            Err(e) => ed.set_message(format!("Not written: {}", e.message)),
        });
    });
}

/// Open the jj log of the repository of `buffer`.
fn open_log(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let shown = ed.shown_file_name(&ed.default_directory(buffer));
    // A repository on a host is found by its agent, and jj runs there (remote-files R94).
    ed.vc_root_then(buffer, ".jj", move |ed, root| {
        let Some(root) = root else {
            return Err(vc_error(format!("Not inside a jj repository: {shown}")));
        };
        ed.vc_open(JjView::Log, &root)?;
        Ok(())
    })
}

pub(crate) fn install(ed: &mut Ed) {
    use crate::{JJ_EMACS_LAYER as E, JJ_NORMAL_LAYER as N};
    use Effect::{External, Local};

    ed.define_command(
        Command::new(
            "majutsu-log",
            External,
            "Show the jj log of the repository the buffer is in, as majutsu does: the graph of \
             changes with their ids, bookmarks and descriptions, and the working copy's changes \
             by file, with their diffs folded. Runs jj.",
            here!(),
        )
        .run(|ed, inv| open_log(ed, inv.buffer)),
    );
    ed.define_command(
        Command::new(
            "majutsu-goto-working-copy",
            Local,
            "Move to the working-copy change (@) in the log.",
            here!(),
        )
        .keys(&[(N, ".")])
        .run(|ed, inv| {
            let view = ed.vc_view(inv.buffer)?;
            if let Some(node) = view
                .rendered
                .nodes
                .iter()
                .find(|n| n.key == WORKING_COPY_KEY)
            {
                let (line, column) = (node.line, node.column);
                ed.vc_goto_line(inv.buffer, line, column);
            }
            Ok(())
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-describe",
            External,
            "Edit the description of the change at point in a buffer; C-c C-c describes the \
             change with it (jj describe), C-c C-k leaves it.",
            here!(),
        )
        .keys(&[(N, "c"), (E, "c")])
        .run(|ed, inv| {
            let rev = rev_at_point(ed, inv.buffer)?;
            describe(ed, inv.buffer, rev, false)
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-commit",
            External,
            "Edit the working copy's description in a buffer; C-c C-c finishes the change with \
             it and starts a new one on top (jj commit).",
            here!(),
        )
        .keys(&[(N, "C"), (E, "C")])
        .run(|ed, inv| describe(ed, inv.buffer, "@".to_owned(), true)),
    );
    ed.define_command(
        Command::new(
            "majutsu-new",
            External,
            "Start a new change on top of the change at point and make it the working copy \
             (jj new).",
            here!(),
        )
        .keys(&[(N, "o"), (N, "O"), (E, "o")])
        .run(|ed, inv| {
            let rev = rev_at_point(ed, inv.buffer)?;
            act(ed, inv.buffer, ["new", rev.as_str()], "")
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-new-after",
            External,
            "Start a new change after the change at point, before its children (jj new -A). \
             While a rebase or squash waits for a destination, put it after the change at point.",
            here!(),
        )
        .keys(&[(N, "A"), (E, "A")])
        .run(|ed, inv| {
            if ed.vc_view(inv.buffer)?.pending.is_some() {
                return finish_pending(ed, inv.buffer, Destination::After);
            }
            let rev = rev_at_point(ed, inv.buffer)?;
            act(ed, inv.buffer, ["new", "-A", rev.as_str()], "")
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-new-before",
            External,
            "Start a new change before the change at point (jj new -B). While a rebase or squash \
             waits for a destination, put it before the change at point.",
            here!(),
        )
        .keys(&[(N, "I"), (E, "B")])
        .run(|ed, inv| {
            if ed.vc_view(inv.buffer)?.pending.is_some() {
                return finish_pending(ed, inv.buffer, Destination::Before);
            }
            let rev = rev_at_point(ed, inv.buffer)?;
            act(ed, inv.buffer, ["new", "-B", rev.as_str()], "")
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-edit",
            External,
            "Make the change at point the working copy (jj edit). Buffers of files that change \
             are reverted.",
            here!(),
        )
        .keys(&[(N, "e"), (E, "e")])
        .run(|ed, inv| {
            let rev = rev_at_point(ed, inv.buffer)?;
            act(ed, inv.buffer, ["edit", rev.as_str()], "")
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-squash-into",
            External,
            "Squash the change at point into another: then RET on that change squashes it into \
             it (A and I put the result after or before it), q leaves it. jj squash, which keeps \
             both descriptions.",
            here!(),
        )
        .run(|ed, inv| {
            let rev = rev_at_point(ed, inv.buffer)?;
            let args = ed.transient_args("majutsu-squash");
            let view = ed.vc_view_mut(inv.buffer)?;
            view.pending = Some(
                Pending::Squash {
                    from: rev.clone(),
                    args,
                }
                .payload(),
            );
            ed.set_message(format!(
                "Squash {} into: RET on the change (q leaves)",
                short(&rev)
            ));
            Ok(())
        }),
    );
    for (_key, mode, name, what) in [
        (
            "r s",
            "-s",
            "majutsu-rebase-source",
            "the change at point and its descendants",
        ),
        (
            "r r",
            "-r",
            "majutsu-rebase-revision",
            "only the change at point",
        ),
        (
            "r b",
            "-b",
            "majutsu-rebase-branch",
            "the branch of the change at point",
        ),
    ] {
        ed.define_command(
            Command::new(
                name,
                External,
                format!(
                "Rebase {what} (jj rebase {mode}): then RET on a change puts it onto that one, A \
                 after it, I (B with evil off) before it; q leaves it."
            ),
                here!(),
            )
            .run(move |ed, inv| {
                let rev = rev_at_point(ed, inv.buffer)?;
                let args = ed.transient_args("majutsu-rebase");
                ed.vc_view_mut(inv.buffer)?.pending = Some(
                    Pending::Rebase {
                        mode,
                        source: rev.clone(),
                        args,
                    }
                    .payload(),
                );
                // The "before" key is I in normal state and B with evil off (I inserts).
                let before = if ed.evil_enabled() { "I" } else { "B" };
                ed.set_message(format!(
                    "Rebase {mode} {}: RET on the destination (A after, {before} before; q leaves)",
                    short(&rev)
                ));
                Ok(())
            }),
        );
    }
    ed.define_command(
        Command::new(
            "majutsu-split-files",
            External,
            "Split the change at point in two: the file at point, or the files read in the \
             minibuffer (separated by spaces), go into the first (jj split with those files and \
             the split menu's arguments).",
            here!(),
        )
        .run(|ed, inv| split(ed, inv.buffer)),
    );
    ed.define_command(
        Command::new(
            "majutsu-abandon",
            External,
            "Abandon the change at point after a yes: it leaves the log and its descendants move \
             onto its parent (jj abandon). majutsu-undo brings it back.",
            here!(),
        )
        .keys(&[(N, "x"), (E, "k")])
        .run(|ed, inv| {
            if crate::jj_more::in_op_log(ed, inv.buffer) {
                return Err(vc_error("Not a change"));
            }
            let rev = rev_at_point(ed, inv.buffer)?;
            let repo = repo_of(ed, inv.buffer)?;
            let step = step(ed, &repo, ["abandon", rev.as_str()]);
            let question = format!("Abandon change {}?", short(&rev));
            ed.vc_act_asking(&question, &repo, vec![step], "")
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-undo",
            External,
            "Undo the last jj operation after a yes (jj undo); the question says what it was.",
            here!(),
        )
        .keys(&[(N, "u"), (E, "C-/")])
        .run(|ed, inv| {
            if crate::jj_more::in_op_log(ed, inv.buffer) {
                return crate::jj_more::op_at_point(ed, inv.buffer, "restore");
            }
            let repo = repo_of(ed, inv.buffer)?;
            let last = ed
                .vc_ref()
                .views
                .values()
                .find(|v| v.repo == repo && !jj_info(&v.info).last_op.is_empty())
                .map(|v| jj_info(&v.info).last_op.clone());
            // The operation the last read found is the one undone only if nothing has run
            // since, nor is waiting to: a job, or the read after one (R15).
            let question = match last {
                Some(op) if !ed.vc_busy() => format!("Undo the last operation ({op})?"),
                _ => "Undo the last operation?".to_owned(),
            };
            let step = step(ed, &repo, ["undo"]);
            ed.vc_act_asking(&question, &repo, vec![step], "")
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-redo",
            External,
            "Redo the operation the last majutsu-undo undid (jj redo).",
            here!(),
        )
        .keys(&[(N, "C-r"), (E, "C-?")])
        .run(|ed, inv| act(ed, inv.buffer, ["redo"], "")),
    );
    ed.define_command(
        Command::new(
            "majutsu-bookmark-set",
            External,
            "Read a bookmark name (a new one, or one there is) and put it on the change at point \
             (jj bookmark set).",
            here!(),
        )
        .run(|ed, inv| {
            bookmark(
                ed,
                inv.buffer,
                "Set bookmark: ",
                false,
                |name, rev| {
                    ["bookmark", "set", name, "-r", rev]
                        .map(str::to_owned)
                        .to_vec()
                },
                None,
            )
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-bookmark-create",
            External,
            "Read the name of a new bookmark and create it on the change at point (jj bookmark \
             create).",
            here!(),
        )
        .run(|ed, inv| {
            bookmark(
                ed,
                inv.buffer,
                "Create bookmark: ",
                false,
                |name, rev| {
                    ["bookmark", "create", name, "-r", rev]
                        .map(str::to_owned)
                        .to_vec()
                },
                None,
            )
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-bookmark-move",
            External,
            "Read the name of a bookmark there is and move it to the change at point (jj \
             bookmark move); not backwards, which is majutsu-bookmark-move-allow-backwards.",
            here!(),
        )
        .run(|ed, inv| {
            bookmark(
                ed,
                inv.buffer,
                "Move bookmark: ",
                true,
                |name, rev| {
                    ["bookmark", "move", name, "--to", rev]
                        .map(str::to_owned)
                        .to_vec()
                },
                None,
            )
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-bookmark-move-allow-backwards",
            External,
            "Read the name of a bookmark there is and move it to the change at point, backwards \
             or sideways too (jj bookmark move --allow-backwards).",
            here!(),
        )
        .run(|ed, inv| {
            bookmark(
                ed,
                inv.buffer,
                "Move bookmark: ",
                true,
                |name, rev| {
                    ["bookmark", "move", name, "--to", rev, "--allow-backwards"]
                        .map(str::to_owned)
                        .to_vec()
                },
                None,
            )
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-bookmark-delete",
            External,
            "Read the name of a bookmark and delete it after a yes; the next push deletes it on \
             the remote (jj bookmark delete).",
            here!(),
        )
        .run(|ed, inv| {
            bookmark(
                ed,
                inv.buffer,
                "Delete bookmark: ",
                true,
                |name, _| ["bookmark", "delete", name].map(str::to_owned).to_vec(),
                Some("Delete bookmark {}?"),
            )
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-git-push",
            External,
            "Push to the git remote with the push menu's arguments (jj git push: --all, \
             --tracked, --remote, --bookmark, ...). Not asked first, as magit's P p is not.",
            here!(),
        )
        .run(|ed, inv| {
            let mut args = vec!["git".to_owned(), "push".to_owned()];
            args.extend(ed.transient_args("majutsu-git-push-transient"));
            let repo = repo_of(ed, inv.buffer)?;
            let step = step(ed, &repo, args);
            ed.vc_act(&repo, vec![step], "Pushed");
            Ok(())
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-git-fetch",
            External,
            "Fetch from the git remote with the fetch menu's arguments (jj git fetch: --remote, \
             --all-remotes, --tracked, ...).",
            here!(),
        )
        .run(|ed, inv| {
            let mut args = vec!["git".to_owned(), "fetch".to_owned()];
            args.extend(ed.transient_args("majutsu-git-fetch-transient"));
            let repo = repo_of(ed, inv.buffer)?;
            let step = step(ed, &repo, args);
            ed.vc_act(&repo, vec![step], "Fetched");
            Ok(())
        }),
    );
    ed.define_command(
        Command::new(
            "majutsu-ignore",
            External,
            "Read a pattern, starting with the file at point, and add it to the .gitignore at \
             the root of the workspace, as the owner's my/majutsu-gitignore does.",
            here!(),
        )
        .keys(&[(N, "i")])
        .run(|ed, inv| ignore(ed, inv.buffer)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: packages/majutsu#R13
    #[test]
    fn a_path_is_a_quoted_fileset_naming_it_alone() {
        assert_eq!(fileset("a.txt"), r#"file:"a.txt""#);
        assert_eq!(fileset("a|b"), r#"file:"a|b""#);
        assert_eq!(fileset("my file (1).txt"), r#"file:"my file (1).txt""#);
        assert_eq!(fileset(r#"q"u\o"#), r#"file:"q\"u\\o""#);
        assert_eq!(fileset("~x&y:z"), r#"file:"~x&y:z""#);
    }

    // spec: packages/majutsu#R16
    #[test]
    fn an_answer_that_looks_like_an_option_is_not_a_name() {
        assert_eq!(a_name("main").unwrap(), "main");
        assert_eq!(a_name("a-b").unwrap(), "a-b");
        let error = a_name("--all").unwrap_err();
        assert_eq!(error.message, "Not a name: --all");
        assert!(a_name("-r").is_err());
    }

    // spec: packages/majutsu#R14
    #[test]
    fn the_log_is_limited_unless_the_menu_sets_a_limit() {
        assert!(!sets_limit(&[]));
        assert!(!sets_limit(&["-r".to_owned(), "all()".to_owned()]));
        assert!(sets_limit(&["--limit=32".to_owned()]));
        assert!(sets_limit(&["-n".to_owned(), "5".to_owned()]));
        let line = "○  \u{1f}lzwxmpyt\u{1f}l\u{1f}lzwxmpytqq\u{1f}17b18853\u{1f}17b18853ab\u{1f}[]\u{1f}[]\u{1f}[]\u{1f}\u{1f}\"t@e\"\u{1f}2 minutes ago\u{1f}\"x\"\n";
        let full = line.repeat(LOG_LIMIT);
        let outputs = |log: &str| {
            vec![
                Output {
                    stdout: log.to_owned(),
                    stderr: String::new(),
                    code: Some(0),
                },
                Output {
                    code: Some(0),
                    ..Output::default()
                },
            ]
        };
        let ends = |log: &str| {
            let (sections, _) = build(&JjView::Log, &[], &outputs(log)).unwrap();
            let log = sections.iter().find(|s| s.key == "log").unwrap();
            log.children.last().map(|s| s.heading.text.clone())
        };
        assert_eq!(
            ends(&full).as_deref(),
            Some("(limited to 1000 changes; L sets the limit)")
        );
        assert_ne!(
            ends(line).as_deref(),
            Some("(limited to 1000 changes; L sets the limit)")
        );
    }

    // spec: packages/majutsu#R4
    #[test]
    fn json_strings_and_lists_are_read() {
        assert_eq!(json_str(r#""a\"b\\c\nd""#), "a\"b\\c\nd");
        assert_eq!(json_str(r#""café 😀""#), "café 😀");
        assert_eq!(json_strs(r#"["main", "x\u001fy"]"#), ["main", "x\u{1f}y"]);
        assert_eq!(json_strs("[]"), Vec::<String>::new());
        assert_eq!(json_str("nope"), "");
        assert_eq!(json_str(r#""🦀" and more"#), "🦀", "the value at the start");
        assert_eq!(json_strs(r#"["a", null, 3]"#), ["a", "", ""]);
        assert_eq!(json_strs(r#""not a list""#), Vec::<String>::new());
    }

    // spec: packages/majutsu#R4, packages/majutsu#R17
    #[test]
    fn log_lines_are_read_with_their_graph() {
        let text = "@  \u{1f}vnymkllu\u{1f}v\u{1f}vnymklluxuwt\u{1f}7dfb920f\u{1f}7dfb920fed\u{1f}[]\u{1f}[]\u{1f}[]\u{1f}@e\u{1f}\"t@e\"\u{1f}1 minute ago\u{1f}\"second\"\n\
                    │\n\
                    ○  \u{1f}lzwxmpyt\u{1f}lz\u{1f}lzwxmpytqq\u{1f}17b18853\u{1f}17b18853ab\u{1f}[\"feat\"]\u{1f}[\"feat\",\"feat\"]\u{1f}[\"git\",\"origin\"]\u{1f}d\u{1f}\"t@e\"\u{1f}2 minutes ago\u{1f}\"first\"\n";
        let lines = parse_log(text);
        assert_eq!(lines.len(), 3);
        let LogLine::Change { graph, change } = &lines[0] else {
            panic!("{lines:?}");
        };
        assert_eq!(graph, "@  ");
        assert!(change.working_copy && change.empty && !change.divergent);
        assert_eq!(change.description, "second");
        assert_eq!(change.target(), "vnymklluxuwt");
        assert_eq!(lines[1], LogLine::Graph("│".to_owned()));
        let LogLine::Change { change, .. } = &lines[2] else {
            panic!();
        };
        assert_eq!(change.bookmarks, ["feat"]);
        // The git remote is jj's own; origin's is the local one, so neither is shown.
        assert!(change.remote_bookmarks.is_empty());
        assert_eq!(change.target(), "17b18853ab", "divergent: by commit");
        let (line, column) = change_line("○  ", change);
        assert_eq!(
            line.text,
            "○  lzwxmpyt feat (divergent) first  17b18853 t@e 2 minutes ago"
        );
        assert_eq!(column, 3);
    }
}
