//! majutsu's diffs (decision 0171, VC-0023): the diff menu (`majutsu-diff-transient`) and
//! its arguments, remembered per repository for the session; a change's diff, two
//! revisions compared (`jj diff --from --to`), the working copy against a revision, an
//! interdiff (`jj interdiff`), from the log's region too; and the commands of a diff
//! buffer that are majutsu's names for the `vc` package's shared diff view.
//!
//! Revisions are read in jj's revset language and given as `--from=REVSET`, so none is
//! an option; one starting with `-` is refused all the same (R16). Paths become quoted
//! filesets after `--` (R13).

use std::path::Path;

use edom_protocol::{BufferId, Effect, WireError};

use crate::kind::JjView;
use edom_api::here;
use edom_api::transient::{Arg, Group, Menu};
use edom_api::Command;
use edom_api::Ed;
use edom_api::{AfterPrompt, Candidate, Prompt, BAD_INPUT};
use edom_vc::diff as vcdiff;
use edom_vc::diffview::{self, count, leave_visual, VisitHow};
use edom_vc::section::{face, Area, Line, Section, Thing};
use edom_vc::{vc_error, Info, Output, Side, Step, ViewKind, STAT_ARG};
use edom_vc::{ContextChange, Vc, VcDiff};

use crate::jj;

/// The diff menu, and the command that opens it.
pub(crate) const DIFF_MENU: &str = "majutsu-diff-transient";
/// The setting that says how much of a diff is refined.
pub(crate) const REFINE_SETTING: &str = "edom-majutsu-diff-refine-hunk";
/// The argument that sets the lines of context.
pub(crate) const CONTEXT_FLAG: &str = "--context=";
/// The flag of the files a diff is limited to, as the menu keeps it.
const PATHS_FLAG: &str = "-- ";
/// The arguments a repository's diffs start with until the owner uses others.
const DEFAULT_ARGS: &[&str] = &[STAT_ARG];
/// The longest revset read (characters).
pub(crate) const REVSET_LIMIT: usize = 1024;

/// The package's state: the diff arguments last used in each repository, and the changes
/// the region covered when the diff menu opened.
#[derive(Default)]
pub(crate) struct MajutsuState {
    pub(crate) diff: edom_vc::diffview::DiffMemory,
}

/// The options jj is given for the menu's arguments `args`, and the filesets the diff is
/// limited to (majutsu R27): an argument not listed, or a context past 10,000 lines, is
/// left out; `--stat` is `vc`'s.
pub(crate) fn jj_options(args: &[String]) -> (Vec<String>, Vec<String>) {
    let mut options = Vec::new();
    let mut filesets = Vec::new();
    for arg in args {
        if let Some(list) = arg.strip_prefix(PATHS_FLAG) {
            filesets.extend(
                list.split(',')
                    .map(str::trim)
                    .filter(|p| !p.is_empty() && !p.contains('\0'))
                    .map(jj::fileset),
            );
        } else if let Some(n) = arg.strip_prefix(CONTEXT_FLAG) {
            if n.parse::<u32>().is_ok_and(|n| n <= diffview::CONTEXT_MAX) {
                options.push(arg.clone());
            }
        } else if arg == "--ignore-all-space" || arg == "--ignore-space-change" {
            options.push(arg.clone());
        }
    }
    (options, filesets)
}

/// A revset the owner typed, to give jj as `--from=`/`--to=`: one line, at most
/// [`REVSET_LIMIT`] characters, not starting with `-` (R28).
pub(crate) fn revset(answer: &str) -> Result<String, WireError> {
    let answer = answer.trim();
    if answer.is_empty() {
        return Err(WireError::new(BAD_INPUT, "Nothing given"));
    }
    if answer.chars().count() > REVSET_LIMIT {
        return Err(vc_error(format!(
            "A revision is at most {REVSET_LIMIT} characters"
        )));
    }
    if answer.chars().any(char::is_control) {
        return Err(vc_error(format!(
            "Not a revision: {}",
            answer.escape_debug()
        )));
    }
    jj::a_name(answer).map(str::to_owned)
}

/// The steps a change's diff (`rev`) or a comparison is read with: the diff alone, the
/// change's head being read by `jj.rs`.
pub(crate) fn diff_step(ed: &Ed, repo: &Path, what: &[String], args: &[String]) -> Step {
    let (options, filesets) = jj_options(args);
    let mut all: Vec<String> = what.to_vec();
    all.push("--git".to_owned());
    all.extend(options);
    if !filesets.is_empty() {
        all.push("--".to_owned());
        all.extend(filesets);
    }
    jj::step(ed, repo, all)
}

/// The steps of a comparison view.
pub(crate) fn compare_steps(
    ed: &Ed,
    repo: &Path,
    from: &str,
    to: &str,
    inter: bool,
    args: &[String],
) -> Vec<Step> {
    let what = vec![
        if inter { "interdiff" } else { "diff" }.to_owned(),
        format!("--from={from}"),
        format!("--to={to}"),
    ];
    vec![diff_step(ed, repo, &what, args)]
}

/// The sides of what `from` and `to` compare: the working copy (`@`) is the working
/// tree's files.
fn side_of(rev: &str) -> Side {
    if rev == "@" {
        Side::WorkTree
    } else {
        Side::Rev(rev.to_owned())
    }
}

/// The sections of a comparison view.
pub(crate) fn compare_build(
    from: &str,
    to: &str,
    inter: bool,
    args: &[String],
    outputs: &[Output],
) -> (Vec<Section>, Info) {
    let text = outputs.first().map_or("", |o| o.stdout.as_str());
    let files = vcdiff::parse(text);
    let (_, filesets) = jj_options(args);
    let mut title = if inter {
        format!("Interdiff from {from} to {to}")
    } else {
        format!("Changes from {from} to {to}")
    };
    if !filesets.is_empty() {
        title.push_str(" in ");
        title.push_str(&filesets.join(", "));
    }
    let title = edom_api::unicode::shown_name(&title, 400);
    let mut sections = vec![vcdiff::title_section(&title)];
    sections.extend(files_sections(&files, args, "diff"));
    let info = Info {
        // An interdiff compares two changes' diffs: its lines are in neither tree whole.
        diff_sides: (!inter).then(|| (side_of(from), side_of(to))),
        ..Info::default()
    };
    (sections, info)
}

/// A diff's files: the diffstat first with `--stat`, the files folded when there are many
/// lines, or `(no changes)`.
pub(crate) fn files_sections(
    files: &[vcdiff::FileDiff],
    args: &[String],
    key: &str,
) -> Vec<Section> {
    if files.is_empty() {
        return vec![Section::new(
            "no-changes",
            Thing::None,
            Line::of("(no changes)", Some(face::DIM)),
        )];
    }
    let mut sections = Vec::new();
    if args.iter().any(|a| a == STAT_ARG) {
        sections.push(vcdiff::stat_section(files, Area::Revision));
    }
    sections.extend(vcdiff::file_sections(
        files,
        Area::Revision,
        key,
        vcdiff::fold_large(files),
    ));
    sections
}

/// The sides of a change's diff: its parent and itself, the working tree for the working
/// copy.
pub(crate) fn change_sides(rev: &str, working_copy: bool) -> (Side, Side) {
    let new = if working_copy {
        Side::WorkTree
    } else {
        Side::Rev(rev.to_owned())
    };
    (Side::Rev(format!("{rev}-")), new)
}

/// jj's program that reads `path` as `rev` has it: `jj file show -r REV FILESET`. jj has no
/// index: `None` is the working copy (vc R67).
pub(crate) fn blob_step(
    ed: &Ed,
    repo: &Path,
    rev: Option<&str>,
    path: &str,
) -> Result<Step, WireError> {
    let rev = jj::a_name(rev.unwrap_or("@"))?;
    Ok(jj::step(
        ed,
        repo,
        [
            "file".to_owned(),
            "show".to_owned(),
            format!("--revision={rev}"),
            "--".to_owned(),
            jj::fileset(path),
        ],
    ))
}

// ----- the arguments, remembered per repository ---------------------------------------------------

fn remembered(ed: &Ed, repo: &Path) -> Vec<String> {
    majutsu_ref(ed).diff.args(repo, DEFAULT_ARGS)
}

/// The arguments a diff command uses: the menu's when one of its keys ran it (then
/// remembered for `repo`), else the remembered ones.
fn args_for(ed: &mut Ed, repo: &Path) -> Vec<String> {
    let from_menu = ed.transient_suffix_args(DIFF_MENU);
    majutsu_mut(ed).diff.chosen(repo, from_menu, DEFAULT_ARGS)
}

/// What a new view of `kind` is read with: a diff's, the remembered arguments.
pub(crate) fn default_args(ed: &Ed, kind: &ViewKind, repo: &Path) -> Option<Vec<String>> {
    match kind.get::<JjView>() {
        Some(JjView::Diff { .. } | JjView::Compare { .. }) => Some(remembered(ed, repo)),
        _ => None,
    }
}

// ----- the commands ---------------------------------------------------------------------------------

/// The changes the region covers in `buffer`, newest first as the log shows them.
fn region_changes(ed: &Ed, buffer: BufferId) -> Vec<String> {
    diffview::region_things(ed, buffer)
        .into_iter()
        .filter_map(|t| match t {
            Thing::Change { change, .. } => Some(change),
            _ => None,
        })
        .collect()
}

/// `--from OLDEST --to NEWEST` of the region, when it covers two changes or more.
fn region_compare(ed: &mut Ed, buffer: BufferId) -> Option<(String, String)> {
    let changes = match majutsu_mut(ed).diff.take_region(buffer) {
        Some(changes) => changes,
        None => region_changes(ed, buffer),
    };
    match changes.as_slice() {
        [newest, .., oldest] => Some((oldest.clone(), newest.clone())),
        _ => None,
    }
}

fn compare(
    ed: &mut Ed,
    repo: &Path,
    from: String,
    to: String,
    inter: bool,
    args: Vec<String>,
) -> Result<(), WireError> {
    ed.vc_open_with(JjView::Compare { from, to, inter }, repo, Some(args))
        .map(|_| ())
}

/// `d`: the range the region covers, else the change at point (or the working copy).
fn dwim(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let repo = jj::repo_of(ed, buffer)?;
    let args = args_for(ed, &repo);
    let region = region_compare(ed, buffer);
    leave_visual(ed);
    if let Some((from, to)) = region {
        return compare(ed, &repo, from, to, false, args);
    }
    if let Some(JjView::Compare { from, to, inter }) = ed.vc_kind_of::<JjView>(buffer).cloned() {
        return compare(ed, &repo, from, to, inter, args);
    }
    let rev = jj::rev_at_point(ed, buffer)?;
    ed.vc_open_with(JjView::Diff { rev }, &repo, Some(args))
        .map(|_| ())
}

/// `D`: the diff menu, with the arguments of the diff shown or the repository's.
fn open_menu(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let view = ed.vc_view(buffer)?;
    let repo = view.repo.clone();
    let values = if matches!(
        view.kind.get::<JjView>(),
        Some(JjView::Diff { .. } | JjView::Compare { .. })
    ) {
        view.args.clone()
    } else {
        remembered(ed, &repo)
    };
    let changes = region_changes(ed, buffer);
    majutsu_mut(ed).diff.keep_region(buffer, changes);
    leave_visual(ed);
    ed.transient_open(DIFF_MENU, buffer, Some(values))
}

/// Read a revset, completing recent change ids and bookmarks (read by a job first), then
/// `then` with it; asked only while the owner is still in `buffer`.
fn read_revset(
    ed: &mut Ed,
    buffer: BufferId,
    question: &'static str,
    initial: Option<String>,
    then: impl Fn(&mut Ed, String) -> Result<(), WireError> + Send + Sync + 'static,
) -> Result<(), WireError> {
    let repo = jj::repo_of(ed, buffer)?;
    let steps = vec![
        Step {
            may_fail: true,
            ..jj::step(
                ed,
                &repo,
                [
                    "log",
                    "--no-graph",
                    "--limit=64",
                    "-T",
                    r#"change_id.shortest(8) ++ "\x1f" ++ description.first_line() ++ "\n""#,
                ],
            )
        },
        Step {
            may_fail: true,
            ..jj::step(ed, &repo, ["bookmark", "list", "-T", r#"name ++ "\n""#])
        },
    ];
    let then = std::sync::Arc::new(then);
    ed.vc_job(&repo, steps, None, move |ed, result| {
        if ed.current_buffer() != buffer || ed.minibuffer().is_some() {
            ed.set_message("The revisions are read; the owner has moved on (ask again)");
            return;
        }
        let outputs = result.unwrap_or_default();
        let text = |i: usize| -> String {
            outputs
                .get(i)
                .filter(|o| o.ok())
                .map(|o| o.stdout.clone())
                .unwrap_or_default()
        };
        let mut candidates: Vec<Candidate> = ["@", "@-", "trunk()"]
            .into_iter()
            .map(Candidate::new)
            .collect();
        candidates.extend(text(0).lines().filter_map(|line| {
            let (id, subject) = line.split_once('\x1f')?;
            (!id.is_empty()).then(|| Candidate::annotated(id, subject))
        }));
        candidates.extend(
            text(1)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('-'))
                .map(Candidate::new),
        );
        let then = then.clone();
        let mut prompt = Prompt::call(question, move |ed, answer| {
            let rev = revset(answer)?;
            then(ed, rev)?;
            Ok(AfterPrompt::Done)
        })
        .candidates(candidates)
        .keep_order();
        if let Some(initial) = initial.clone() {
            prompt = prompt.initial_input(initial);
        }
        if let Err(error) = ed.prompt(prompt) {
            ed.set_message(error.message);
        }
    });
    Ok(())
}

/// `D r`: `--from` and `--to` read (the region's, when it covers two changes); with
/// `inter`, an interdiff.
fn range(ed: &mut Ed, buffer: BufferId, inter: bool) -> Result<(), WireError> {
    let repo = jj::repo_of(ed, buffer)?;
    let args = args_for(ed, &repo);
    let region = region_compare(ed, buffer);
    leave_visual(ed);
    if let Some((from, to)) = region {
        return compare(ed, &repo, from, to, inter, args);
    }
    let at_point = jj::rev_at_point(ed, buffer).ok();
    read_revset(ed, buffer, "Diff from: ", at_point, move |ed, from| {
        let repo = repo.clone();
        let args = args.clone();
        let asked_in = ed.current_buffer();
        read_revset(
            ed,
            asked_in,
            "Diff to: ",
            Some("@".to_owned()),
            move |ed, to| compare(ed, &repo, from.clone(), to, inter, args.clone()),
        )
    })
}

/// `D w`: the working copy against a revision read.
fn working_copy(ed: &mut Ed, buffer: BufferId) -> Result<(), WireError> {
    let repo = jj::repo_of(ed, buffer)?;
    let args = args_for(ed, &repo);
    let at_point = jj::rev_at_point(ed, buffer).ok().filter(|r| r != "@");
    read_revset(
        ed,
        buffer,
        "Diff the working copy against: ",
        at_point.or_else(|| Some("@-".to_owned())),
        move |ed, from| compare(ed, &repo, from, "@".to_owned(), false, args.clone()),
    )
}

/// Every command of majutsu's diff buffers here.
pub(crate) fn install(ed: &mut Ed) {
    use crate::{JJ_EMACS_LAYER as E, JJ_NORMAL_LAYER as N, JJ_VISUAL_LAYER as V};
    use Effect::{External, Local};

    ed.register_transient(
        Menu::new(DIFF_MENU)
            .args(vec![
                Arg::option("--", "Only these files (a,b)", PATHS_FLAG, &[]),
                Arg::switch(
                    "-b",
                    "Treat runs of spaces as equal",
                    "--ignore-space-change",
                ),
                Arg::switch("-w", "Disregard all whitespace", "--ignore-all-space"),
                Arg::option(
                    "-U",
                    "Lines of context",
                    CONTEXT_FLAG,
                    &["0", "1", "3", "5", "10"],
                ),
                Arg::switch("-s", "With counts per file", STAT_ARG),
            ])
            .group(Group::new(
                "Compare",
                &[
                    ("d", "the change at point", "majutsu-diff"),
                    ("r", "two revisions", "majutsu-diff-range"),
                    (
                        "w",
                        "the working copy with a revision",
                        "majutsu-diff-working-copy",
                    ),
                    ("i", "two changes' own diffs", "majutsu-interdiff"),
                    ("v", "how the change evolved", "majutsu-evolog"),
                ],
            ))
            .group(Group::new(
                "This diff",
                &[
                    ("g", "redo with these arguments", "majutsu-diff-refresh"),
                    (
                        "t",
                        "word-level highlighting on or off",
                        "majutsu-diff-toggle-refine-hunk",
                    ),
                    ("+", "more context", "majutsu-diff-more-context"),
                    ("=", "less context", "majutsu-diff-less-context"),
                    ("0", "the usual context", "majutsu-diff-default-context"),
                ],
            )),
    );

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
        DIFF_MENU,
        Local,
        "The diff menu: its arguments (-- files, -b, -w, -U context, -s stat), remembered for \
         the repository, and d the change at point, r from and to, w the working copy against \
         a revision, i an interdiff, v the evolution log; g reads the diff shown again with \
         them. The changes the region covers in the log are what d, r and i compare.",
        &[(N, "D"), (E, "D")],
        |ed, inv| open_menu(ed, inv.buffer)
    );
    cmd!(
        "majutsu-diff",
        External,
        "Show the change at point (or the working copy): its description and its diff; with \
         the region on two changes or more in the log, the diff from the oldest to the \
         newest.",
        &[(N, "d"), (E, "d"), (V, "d")],
        |ed, inv| dwim(ed, inv.buffer)
    );
    cmd!(
        "majutsu-diff-range",
        External,
        "Show the diff between two revisions read (jj diff --from --to), completing change \
         ids and bookmarks; the region's oldest and newest change when it covers two.",
        &[],
        |ed, inv| range(ed, inv.buffer, false)
    );
    cmd!(
        "majutsu-interdiff",
        External,
        "Show how two changes' diffs differ (jj interdiff --from --to).",
        &[],
        |ed, inv| range(ed, inv.buffer, true)
    );
    cmd!(
        "majutsu-diff-working-copy",
        External,
        "Show the working copy's changes against a revision read (jj diff --from REV --to @).",
        &[],
        |ed, inv| working_copy(ed, inv.buffer)
    );
    cmd!(
        "majutsu-diff-refresh",
        External,
        "Read the diff shown again with the diff menu's arguments, and keep them for the \
         repository.",
        &[],
        |ed, inv| {
            let view = ed.vc_view(inv.buffer)?;
            if !matches!(
                view.kind.get::<JjView>(),
                Some(JjView::Diff { .. } | JjView::Compare { .. })
            ) {
                return Err(vc_error("Not a buffer of diffs"));
            }
            let repo = view.repo.clone();
            let args = args_for(ed, &repo);
            ed.vc_diff_set_args(inv.buffer, args)
        }
    );
    cmd!(
        "majutsu-diff-toggle-refine-hunk",
        Local,
        "Show the words that changed within lines: off when on; on for the hunk at point when \
         off; with a prefix argument, for every hunk. In this buffer.",
        &[],
        |ed, inv| ed.vc_diff_toggle_refine(inv.buffer, inv.prefix_arg.is_some())
    );
    cmd!(
        "majutsu-diff-more-context",
        External,
        "Show more lines of context around each change, and read the diff again.",
        &[(N, "+"), (E, "+")],
        |ed, inv| ed.vc_diff_context(inv.buffer, ContextChange::More(count(inv.prefix_arg)))
    );
    cmd!(
        "majutsu-diff-less-context",
        External,
        "Show fewer lines of context around each change, and read the diff again.",
        &[(N, "="), (E, "-")],
        |ed, inv| ed.vc_diff_context(inv.buffer, ContextChange::Less(count(inv.prefix_arg)))
    );
    cmd!(
        "majutsu-diff-default-context",
        External,
        "Show jj's default lines of context again.",
        &[(N, "0"), (E, "0")],
        |ed, inv| ed.vc_diff_context(inv.buffer, ContextChange::Default)
    );
    cmd!(
        "majutsu-jump-to-diffstat-or-diff",
        Local,
        "On a file of the diffstat, go to its diff; elsewhere, go to the diffstat.",
        &[(N, "g d"), (E, "j")],
        |ed, inv| ed.vc_diff_jump(inv.buffer)
    );
    cmd!(
        "majutsu-diff-visit-worktree-file",
        External,
        "Visit the working copy's file at point, at the line of the hunk at point.",
        &[(N, "C-RET"), (E, "C-RET")],
        |ed, inv| ed.vc_diff_visit(inv.buffer, VisitHow::WorkTree, false)
    );
    cmd!(
        "majutsu-diff-visit-file-other-window",
        External,
        "Visit the file at point, at the line of the hunk at point, in the side of the diff \
         the line is on, in another window.",
        &[(N, "C-x 4 RET"), (E, "C-x 4 RET")],
        |ed, inv| ed.vc_diff_visit(inv.buffer, VisitHow::Dwim, true)
    );
}

pub(crate) fn majutsu_ref<'e>(ed: &'e Ed<'_>) -> &'e MajutsuState {
    static NONE: std::sync::OnceLock<MajutsuState> = std::sync::OnceLock::new();
    ed.package_state::<MajutsuState>()
        .unwrap_or_else(|| NONE.get_or_init(MajutsuState::default))
}

pub(crate) fn majutsu_mut<'e>(ed: &'e mut Ed<'_>) -> &'e mut MajutsuState {
    ed.package_state_or_default::<MajutsuState>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_owned()).collect()
    }

    // spec: packages/majutsu#R27
    #[test]
    fn only_known_arguments_reach_jj_and_paths_are_filesets() {
        let (options, filesets) = jj_options(&strings(&[
            "--stat",
            "--context=7",
            "--context=x",
            "--ignore-all-space",
            "--tool=evil",
            "-- a b.txt,c\"d",
        ]));
        assert_eq!(options, ["--context=7", "--ignore-all-space"]);
        assert_eq!(filesets, ["file:\"a b.txt\"", "file:\"c\\\"d\""]);
    }

    // spec: packages/majutsu#R28
    #[test]
    fn revisions_read_are_one_line_and_never_options() {
        assert_eq!(revset(" main@origin ").unwrap(), "main@origin");
        assert_eq!(revset("trunk()..@").unwrap(), "trunk()..@");
        assert_eq!(
            revset("--at-op=x").unwrap_err().message,
            "Not a name: --at-op=x"
        );
        assert!(revset("a\nb").is_err());
        assert!(revset(&"x".repeat(REVSET_LIMIT + 1)).is_err());
        assert_eq!(revset(" ").unwrap_err().kind, BAD_INPUT);
    }

    // spec: packages/majutsu#R29
    #[test]
    fn a_comparison_names_its_sides() {
        let (sections, info) = compare_build("a", "@", false, &[], &[]);
        assert_eq!(sections[0].heading.text, "Changes from a to @");
        assert_eq!(
            info.diff_sides,
            Some((Side::Rev("a".into()), Side::WorkTree))
        );
        let (sections, info) = compare_build("a", "b", true, &[], &[]);
        assert_eq!(sections[0].heading.text, "Interdiff from a to b");
        assert_eq!(info.diff_sides, None);
        assert_eq!(
            change_sides("xyz", false),
            (Side::Rev("xyz-".into()), Side::Rev("xyz".into()))
        );
    }
}
