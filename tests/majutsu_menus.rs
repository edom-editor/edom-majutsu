//! majutsu's menus and what their keys do to real jj repositories (docs/design/decisions/vc.md,
//! VC-0007 to VC-0012). A test that needs a program it cannot find says so and passes.

use crate::common::*;

use edom_api::host::Host;

use edom_test_support::keys;
use edom_vc::VcProcessLog;

// spec: packages/majutsu#R3, packages/majutsu#R5
#[test]
fn jj_absorb_op_log_bookmarks_and_split_on_a_real_repository() {
    if !have("jj") {
        return;
    }
    let dir = TempDir::new("jj-a");
    let jj = Jj::new(&dir);
    jj.write("a.txt", "one\ntwo\n");
    jj.run(&["describe", "-m", "first"]);
    jj.run(&["new"]);
    jj.write("a.txt", "one\nTWO\n");
    let mut ed = real_editor(&jj.env, &jj.repo.join("a.txt"));
    keys(&mut ed, "SPC g j");
    settle(&mut ed);
    let log = ed.current_buffer();

    // a a on the working copy: its change goes into the change that wrote the line.
    keys(&mut ed, "a");
    assert_eq!(ed.transient_menu(), Some("majutsu-absorb"));
    keys(&mut ed, "a");
    settle(&mut ed);
    assert_eq!(jj.files("@"), "");
    assert_eq!(jj.run(&["file", "show", "-r", "@-", "a.txt"]), "one\nTWO\n");

    // X l: the operation log; u on the operation before the absorb restores it.
    keys(&mut ed, "X l");
    settle(&mut ed);
    assert_eq!(name(&ed), "majutsu-op-log: repo");
    assert!(
        line_at_point(&ed).is_empty() || ed.text().starts_with("Operations\n@ "),
        "{}",
        ed.text()
    );
    let ops = ed.text();
    assert!(ops.lines().nth(1).unwrap().contains("absorb"), "{ops}");
    goto_from(&mut ed, "", 2);
    keys(&mut ed, "u");
    assert!(
        prompt(&ed).starts_with("Restore the repository to operation "),
        "{}",
        prompt(&ed)
    );
    answer(&mut ed, "yes");
    settle(&mut ed);
    assert_eq!(jj.files("@"), "a.txt\n", "the absorb is undone");
    // RET shows an operation.
    goto_from(&mut ed, "", 1);
    keys(&mut ed, "RET");
    settle(&mut ed);
    assert_eq!(name(&ed), "jj-op: repo");
    assert!(ed.text().starts_with("Operation "), "{}", ed.text());
    keys(&mut ed, "SPC g j");
    settle(&mut ed);
    assert_eq!(ed.current_buffer(), log);

    // Undo in the log asks, then undoes the restore.
    keys(&mut ed, "u");
    answer(&mut ed, "yes");
    settle(&mut ed);
    assert_eq!(jj.files("@"), "");

    // Bookmarks: b c, b r renames, b f forgets after a yes.
    let first = jj.template("@-", "change_id.short(8)");
    goto(&mut ed, &first);
    keys(&mut ed, "b c");
    answer(&mut ed, "feat");
    settle(&mut ed);
    assert_eq!(jj.template("feat", "change_id.short(8)"), first);
    keys(&mut ed, "b r");
    answer(&mut ed, "feat");
    assert_eq!(prompt(&ed), "Rename feat to: ");
    answer(&mut ed, "topic");
    settle(&mut ed);
    assert!(
        jj.run(&["bookmark", "list"]).starts_with("topic:"),
        "{}",
        jj.run(&["bookmark", "list"])
    );
    keys(&mut ed, "b f");
    answer(&mut ed, "topic");
    assert_eq!(prompt(&ed), "Forget bookmark topic? (yes or no) ");
    answer(&mut ed, "yes");
    settle(&mut ed);
    assert_eq!(jj.run(&["bookmark", "list"]), "");

    // S s splits the change with the file read into a change of its own.
    jj.write("b.txt", "b\n");
    jj.write("c.txt", "c\n");
    keys(&mut ed, "g r");
    settle(&mut ed);
    goto(&mut ed, "@  ");
    keys(&mut ed, "S s");
    assert!(prompt(&ed).starts_with("Split "), "{}", prompt(&ed));
    answer(&mut ed, "b.txt");
    settle(&mut ed);
    assert_eq!(jj.files("@-"), "b.txt\n");
    assert_eq!(jj.files("@"), "c.txt\n");

    // L - r: the log of a revset; g reads it with it.
    keys(&mut ed, "L");
    assert_eq!(ed.transient_menu(), Some("majutsu-log-options"));
    keys(&mut ed, "- r");
    answer(&mut ed, "@");
    assert_eq!(ed.transient_values(), ["--revisions=@"]);
    keys(&mut ed, "g");
    settle(&mut ed);
    assert!(!ed.text().contains("root()"), "{}", ed.text());
    // The log keeps its revset: L starts with it, and taking it off shows everything.
    keys(&mut ed, "L");
    assert_eq!(ed.transient_values(), ["--revisions=@"]);
    keys(&mut ed, "- r g");
    settle(&mut ed);
    assert!(ed.text().contains("root()"), "{}", ed.text());

    // ? v: the evolution of the change at point.
    goto(&mut ed, "@  ");
    keys(&mut ed, "? v");
    settle(&mut ed);
    assert_eq!(name(&ed), "majutsu-evolog: repo");
    assert!(ed.text().starts_with("Evolution of "), "{}", ed.text());
    keys(&mut ed, "q");

    // The process buffer lists what jj ran.
    keys(&mut ed, "`");
    assert!(ed.text().contains("jj absorb --from "), "{}", ed.text());
    assert!(
        ed.text().contains("jj bookmark rename feat topic"),
        "{}",
        ed.text()
    );
}

// spec: packages/majutsu#R5, packages/majutsu#R7, packages/majutsu#R9
#[test]
fn jj_conflicts_rebase_options_and_dispatch_on_a_real_repository() {
    if !have("jj") {
        return;
    }
    let dir = TempDir::new("jj-b");
    let jj = Jj::new(&dir);
    let id = |jj: &Jj| jj.template("@", "change_id").trim().to_owned();
    jj.write("a.txt", "base\n");
    jj.run(&["describe", "-m", "base"]);
    let base = id(&jj);
    jj.run(&["new", "-m", "left"]);
    jj.write("a.txt", "left\n");
    let left = id(&jj);
    jj.run(&["new", "-m", "right", &base]);
    jj.write("a.txt", "right\n");
    let right_id = id(&jj);
    jj.run(&["new", &left, &right_id]);
    let mut ed = real_editor(&jj.env, &jj.repo.join("a.txt"));

    // SPC g J from a file: the log, and the dispatch menu over it.
    keys(&mut ed, "SPC g J");
    assert_eq!(ed.transient_menu(), Some("majutsu-dispatch"));
    keys(&mut ed, "q");
    settle(&mut ed);
    assert_eq!(name(&ed), "jj: repo");
    let text = ed.text();
    assert!(
        text.contains("Unresolved conflicts (1)\na.txt  2-sided conflict"),
        "{text}"
    );

    // ? 1 on the file keeps side 1.
    goto(&mut ed, "2-sided conflict");
    keys(&mut ed, "? 1");
    settle(&mut ed);
    assert!(!ed.text().contains("Unresolved conflicts"), "{}", ed.text());
    assert_eq!(
        std::fs::read_to_string(jj.repo.join("a.txt")).unwrap(),
        "left\n"
    );

    // r with -ke on: the switch reaches jj rebase.
    let right = jj.template(&right_id, "change_id.short(8)");
    goto(&mut ed, &right);
    keys(&mut ed, "r - k e r");
    goto(&mut ed, "root()");
    keys(&mut ed, "RET");
    settle(&mut ed);
    let ran: Vec<String> = ed
        .api()
        .vc_process_log(&jj.repo)
        .into_iter()
        .map(|(line, _, _)| line)
        .collect();
    assert!(
        ran.iter()
            .any(|l| l.starts_with("jj rebase -r ") && l.ends_with("--skip-emptied")),
        "{ran:?}"
    );
    assert_eq!(
        jj.template(&format!("{right_id}-"), "change_id.short(8)"),
        jj.template("root()", "change_id.short(8)")
    );
}
