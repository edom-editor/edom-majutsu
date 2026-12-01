//! The menus of edom's majutsu, as data (VC-0007). Each is a [`Menu`] for
//! [`Ed::define_transient`], bound to the key that opens it. The keys, flags and command
//! names are the interface majutsu's users know (majutsu-evil's keys); the group titles and
//! descriptions are edom's own, written from what each jj command does.

use edom_api::here;
use edom_api::transient::{Arg, Group, Menu};
use edom_api::Ed;

fn sw(key: &str, desc: &str, flag: &str) -> Arg {
    Arg::switch(key, desc, flag)
}

fn opt(key: &str, desc: &str, flag: &str, choices: &[&str]) -> Arg {
    Arg::option(key, desc, flag, choices)
}

pub(crate) fn install(ed: &mut Ed) {
    use crate::{JJ_EMACS_LAYER as JE, JJ_NORMAL_LAYER as JN};

    // ----- majutsu -------------------------------------------------------------------------

    ed.define_transient(
        Menu::new("majutsu-rebase")
            .args(vec![
                sw(
                    "-ke",
                    "Drop changes the move leaves empty",
                    "--skip-emptied",
                ),
                sw("-kd", "Keep changes that diverged", "--keep-divergent"),
                sw("-p", "Drop redundant parents", "--simplify-parents"),
                sw(
                    "-I",
                    "Allow rewriting immutable changes",
                    "--ignore-immutable",
                ),
            ])
            .group(Group::new(
                "What moves (then RET, A or I/B on where to)",
                &[
                    (
                        "s",
                        "this change and everything on top of it",
                        "majutsu-rebase-source",
                    ),
                    ("r", "this change alone", "majutsu-rebase-revision"),
                    ("b", "this change's whole branch", "majutsu-rebase-branch"),
                ],
            )),
        "The rebase menu (majutsu-rebase): pick what moves, then the destination in the log.",
        here!(),
        &[(JN, "r"), (JE, "r")],
    );
    ed.define_transient(
        Menu::new("majutsu-squash")
            .args(vec![
                sw(
                    "-k",
                    "Keep the source even if it ends up empty",
                    "--keep-emptied",
                ),
                sw(
                    "-u",
                    "Keep only the destination's description",
                    "--use-destination-message",
                ),
                sw(
                    "-I",
                    "Allow rewriting immutable changes",
                    "--ignore-immutable",
                ),
            ])
            .group(Group::new(
                "Fold this change",
                &[
                    ("s", "into its parent", "majutsu-squash-into-parent"),
                    (
                        "t",
                        "into a change you pick in the log",
                        "majutsu-squash-into",
                    ),
                ],
            )),
        "The squash menu (majutsu-squash).",
        here!(),
        &[(JN, "s"), (JE, "s")],
    );
    ed.define_transient(
        Menu::new("majutsu-split")
            .args(vec![
                sw("-p", "Make the parts siblings", "--parallel"),
                sw(
                    "-I",
                    "Allow rewriting immutable changes",
                    "--ignore-immutable",
                ),
            ])
            .group(Group::new(
                "Split",
                &[(
                    "s",
                    "the file at point, or files you name, into a change of their own",
                    "majutsu-split-files",
                )],
            )),
        "The split menu (majutsu-split). Files only: jj's interactive diff editor wants a \
         terminal.",
        here!(),
        &[(JN, "S"), (JE, "S")],
    );
    ed.define_transient(
        Menu::new("majutsu-absorb")
            .args(vec![sw(
                "-I",
                "Allow rewriting immutable changes",
                "--ignore-immutable",
            )])
            .group(Group::new(
                "Absorb",
                &[(
                    "a",
                    "send each hunk to the change that last touched it",
                    "majutsu-absorb-execute",
                )],
            )),
        "The absorb menu (majutsu-absorb): move each change of the change at point into the \
         ancestor that last touched its lines.",
        here!(),
        &[(JN, "a"), (JE, "a")],
    );
    ed.define_transient(
        Menu::new("majutsu-bookmark")
            .group(Group::new(
                "Name a change",
                &[
                    ("c", "new bookmark here", "majutsu-bookmark-create"),
                    ("s", "point a bookmark here", "majutsu-bookmark-set"),
                    ("m", "move a bookmark here", "majutsu-bookmark-move"),
                    (
                        "M",
                        "move a bookmark here, even backwards",
                        "majutsu-bookmark-move-allow-backwards",
                    ),
                    ("r", "rename a bookmark", "majutsu-bookmark-rename"),
                ],
            ))
            .group(Group::new(
                "Follow a remote",
                &[
                    (
                        "t",
                        "start tracking a remote bookmark",
                        "majutsu-bookmark-track",
                    ),
                    (
                        "u",
                        "stop tracking a remote bookmark",
                        "majutsu-bookmark-untrack",
                    ),
                ],
            ))
            .group(Group::new(
                "Get rid of",
                &[
                    (
                        "d",
                        "delete, also on remotes at the next push",
                        "majutsu-bookmark-delete",
                    ),
                    ("f", "forget here only", "majutsu-bookmark-forget"),
                ],
            )),
        "The bookmark menu (majutsu-bookmark).",
        here!(),
        &[(JN, "b"), (JE, "b")],
    );
    ed.define_transient(
        Menu::new("majutsu-git-push-transient")
            .args(vec![
                opt("=r", "Remote to push to", "--remote=", &["origin"]),
                opt("-b", "Bookmark to push", "--bookmark=", &[]),
                opt(
                    "-c",
                    "Change to push (names it with a new bookmark)",
                    "--change=",
                    &["@", "@-"],
                ),
                sw("-a", "Every bookmark and tag", "--all"),
                sw("-t", "Only tracked bookmarks", "--tracked"),
                sw("-D", "Deletions of bookmarks", "--deleted"),
                sw(
                    "-E",
                    "Even changes with no description",
                    "--allow-empty-description",
                ),
                sw("-P", "Even private changes", "--allow-private"),
                sw("-y", "Only show what would be sent", "--dry-run"),
            ])
            .group(Group::new(
                "Send",
                &[("p", "send to the remote", "majutsu-git-push")],
            )),
        "The push menu (majutsu-git-push-transient).",
        here!(),
        &[(JN, "P"), (JE, "P")],
    );
    ed.define_transient(
        Menu::new("majutsu-git-fetch-transient")
            .args(vec![
                opt("=r", "Remote to fetch from", "--remote=", &["origin"]),
                opt("-b", "Branch to fetch", "--branch=", &[]),
                sw("-t", "Only tracked bookmarks", "--tracked"),
                sw("-A", "Every remote", "--all-remotes"),
            ])
            .group(Group::new(
                "Download",
                &[("f", "download from the remote", "majutsu-git-fetch")],
            )),
        "The fetch menu (majutsu-git-fetch-transient).",
        here!(),
        // f and F both, magit's muscle memory.
        &[(JN, "f"), (JN, "F"), (JE, "f")],
    );
    ed.define_transient(
        Menu::new("majutsu-git").group(Group::new(
            "Exchange with git remotes",
            &[
                ("p", "send", "majutsu-git-push-transient"),
                ("f", "download", "majutsu-git-fetch-transient"),
            ],
        )),
        "The git menu (majutsu-git-transient).",
        here!(),
        &[],
    );
    ed.define_transient(
        Menu::new("majutsu-operation").group(Group::new(
            "Repository history",
            &[
                ("l", "list of operations", "majutsu-op-log"),
                ("u", "undo the last operation", "majutsu-undo"),
                ("r", "redo what was undone", "majutsu-redo"),
                ("R", "go back to an operation", "majutsu-op-restore"),
                ("V", "undo one operation", "majutsu-op-revert"),
            ],
        )),
        "The operation menu (majutsu-op-transient): the operation log, undo, redo, restore and \
         revert.",
        here!(),
        &[(JN, "X"), (JE, "X")],
    );
    ed.register_transient(
        Menu::new("majutsu-log-options")
            .args(vec![
                opt(
                    "-r",
                    "Changes to show",
                    "--revisions=",
                    &["::", "@", "all()", "trunk()..@"],
                ),
                opt("-n", "At most this many", "--limit=", &["32", "256"]),
            ])
            .group(Group::new(
                "Apply",
                &[("g", "show the log with these", "majutsu-log-apply-options")],
            )),
    );
    ed.define_transient(
        Menu::new("majutsu-dispatch")
            .group(Group::new(
                "Commands and menus",
                &[
                    ("x", "drop the change", "majutsu-abandon"),
                    ("b", "bookmarks", "majutsu-bookmark"),
                    ("c", "edit the description", "majutsu-describe"),
                    ("C", "describe and start a new change", "majutsu-commit"),
                    ("d", "show the change's diff", "majutsu-diff"),
                    ("v", "how the change evolved", "majutsu-evolog"),
                    ("e", "make it the working copy", "majutsu-edit"),
                    ("G", "git remotes", "majutsu-git"),
                    ("L", "how the log is drawn", "majutsu-log-options"),
                    ("o", "new change on top", "majutsu-new"),
                    ("r", "move changes", "majutsu-rebase"),
                    ("R", "restore files", "majutsu-restore"),
                    ("s", "fold changes", "majutsu-squash"),
                    ("S", "split the change", "majutsu-split"),
                    ("a", "absorb into ancestors", "majutsu-absorb"),
                    ("y", "copy the change", "majutsu-duplicate"),
                    ("X", "repository history", "majutsu-operation"),
                    ("u", "undo the last operation", "majutsu-undo"),
                    ("C-r", "redo what was undone", "majutsu-redo"),
                ],
            ))
            .group(Group::new(
                "Settle a conflicted file (under Unresolved conflicts)",
                &[
                    ("1", "take side 1 (:ours)", "majutsu-resolve-ours"),
                    ("2", "take side 2 (:theirs)", "majutsu-resolve-theirs"),
                ],
            ))
            .group(Group::new(
                "Other",
                &[
                    ("g", "redraw from jj", "edom-vc-refresh"),
                    ("`", "jj's output", "edom-vc-process-buffer"),
                ],
            )),
        "majutsu-dispatch: every jj command and menu with its key.",
        here!(),
        &[(JN, "?"), (JE, "?")],
    );
}
