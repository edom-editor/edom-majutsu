//! jj's views in the manner of majutsu, over vc (docs/design/decisions/vc.md), driven
//! through `Editor::handle_key` with evil on: scripted `jj` (MemProcesses) checks what is
//! run and how it is shown; the real one, on temporary repositories, checks that the
//! templates, the parsing and the commands fit the program. A test that needs a real
//! program it cannot find says so and passes. Moved from vc's tests (VC-0013).

use edom_api::host::Host;
use edom_core::{Editor, Effect, FakeRun, KeyOutcome, MemFs, MemProcesses, ProcessCommand, Value};
use edom_example_config as example_config;
use edom_majutsu::JJ_NORMAL_LAYER;
use edom_test_support::{keys, type_str};
use edom_vc::{Vc, VC_NORMAL_LAYER};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn ran(command: &str) -> KeyOutcome {
    KeyOutcome::Ran {
        command: command.to_owned(),
    }
}

/// Answer the open prompt with `answer`.
fn answer(ed: &mut Editor, answer: &str) {
    assert!(ed.minibuffer().is_some(), "a prompt is open");
    type_str(ed, answer);
    keys(ed, "RET");
}

fn prompt(ed: &Editor) -> String {
    ed.minibuffer()
        .expect("a prompt is open")
        .prompt()
        .to_owned()
}

/// Wait until every `jj` and `git` the editor started has finished and been shown.
fn settle(ed: &mut Editor) {
    let started = Instant::now();
    loop {
        ed.poll_background();
        if !ed.api().vc_busy() {
            ed.poll_background();
            if !ed.api().vc_busy() {
                return;
            }
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "timed out waiting for jj or git"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn line_at_point(ed: &Editor) -> String {
    let b = ed.buffer(ed.current_buffer()).unwrap();
    let line = b.line_of(b.point());
    b.substring(b.line_start(line), b.line_end(line)).unwrap()
}

/// Put point at the start of the first line containing `needle`.
fn goto(ed: &mut Editor, needle: &str) {
    let id = ed.current_buffer();
    let b = ed.buffer(id).unwrap();
    let line = b
        .text()
        .lines()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("no line with {needle:?} in\n{}", b.text()));
    let pos = b.line_start(line);
    ed.set_point(id, pos).unwrap();
}

fn face_at(ed: &Editor, needle: &str) -> Option<String> {
    let b = ed.buffer(ed.current_buffer()).unwrap();
    let text = b.text();
    let byte = text.find(needle)?;
    let pos = text[..byte].chars().count();
    match b.prop_at(pos, "face") {
        Some(Value::Str(face)) => Some(face.clone()),
        _ => None,
    }
}

// ----- scripted jj -----------------------------------------------------------------------------

const LOG: &str = "@  \u{1f}vnymkllu\u{1f}v\u{1f}vnymklluxuwtoxrn\u{1f}7dfb920f\u{1f}7dfb920fed75\u{1f}[]\u{1f}[]\u{1f}[]\u{1f}@\u{1f}\"me@x\"\u{1f}1 minute ago\u{1f}\"\"\n\
○  \u{1f}lzwxmpyt\u{1f}l\u{1f}lzwxmpytqqqqqq\u{1f}17b18853\u{1f}17b18853abcd\u{1f}[\"feat\"]\u{1f}[]\u{1f}[]\u{1f}\u{1f}\"me@x\"\u{1f}2 minutes ago\u{1f}\"first change\"\n\
◆  \u{1f}zzzzzzzz\u{1f}z\u{1f}zzzzzzzzzzzz\u{1f}00000000\u{1f}000000000000\u{1f}[]\u{1f}[]\u{1f}[]\u{1f}eir\u{1f}\"\"\u{1f}56 years ago\u{1f}\"\"\n";

const WC_DIFF: &str = "diff --git a/a.txt b/a.txt\nindex 1..2 100644\n--- a/a.txt\n+++ b/a.txt\n\
@@ -1,1 +1,2 @@\n a\n+aa\n";

/// The jj subcommand of a command line: what follows the global options.
fn sub(command: &ProcessCommand) -> Vec<&str> {
    command.args.iter().skip(3).map(String::as_str).collect()
}

fn fake_jj(processes: &MemProcesses) {
    processes.program("jj", |command| {
        let args = sub(command);
        match args.as_slice() {
            ["log", "-T", ..] => FakeRun::prints(LOG),
            ["diff", "--git", "-r", "@"] => FakeRun::prints(WC_DIFF),
            ["op", "log", ..] => FakeRun::prints("new empty commit\n"),
            ["bookmark", "list", ..] => FakeRun::prints("\"feat\"\n"),
            ["log", "--no-graph", "-r", _, "-T", t] if t.contains("json(description)") => {
                FakeRun::prints("vnymklluxuwt\u{1f}\"Old words\\n\"")
            }
            ["abandon", ..] | ["edit", ..] | ["new", ..] | ["rebase", ..] | ["squash", ..] => {
                FakeRun {
                    stderr: "Working copy  (@) now at: abc".to_owned(),
                    ..FakeRun::prints("")
                }
            }
            ["describe", ..] => FakeRun::prints(""),
            _ => FakeRun::fails(1, format!("Error: unexpected {args:?}")),
        }
    });
}

fn jj_editor() -> (Editor, Arc<MemFs>, Arc<MemProcesses>) {
    let fs = Arc::new(MemFs::new());
    fs.set_home_dir("/home/me");
    fs.set_current_dir("/home/me/proj");
    fs.add_dir("/home/me/proj/.jj");
    fs.add_dir("/home/me/proj/.git");
    fs.add_file("/home/me/proj/a.txt", "a\naa\n");
    let processes = Arc::new(MemProcesses::new());
    fake_jj(&processes);
    let mut ed = example_config::editor_with(crate::packages());
    ed.set_file_system(fs.clone());
    ed.set_process_runner(processes.clone());
    ed.set_evil(true);
    ed.trust_directory(Path::new("/home/me/proj"), false)
        .unwrap();
    ed.open_file("/home/me/proj/a.txt").unwrap();
    (ed, fs, processes)
}

/// The jj subcommands run so far that change something.
fn actions(processes: &MemProcesses) -> Vec<Vec<String>> {
    processes
        .spawned()
        .iter()
        .filter(|c| c.program == "jj")
        .map(|c| sub(c).iter().map(|s| (*s).to_owned()).collect::<Vec<_>>())
        .filter(|a| {
            !matches!(
                a.first().map(String::as_str),
                Some("log" | "diff" | "op" | "bookmark" | "resolve")
            ) || a.get(1).is_some_and(|s| s == "set" || s == "move")
        })
        .collect()
}

// spec: packages/majutsu#R1, packages/majutsu#R2, packages/vc#R1, packages/vc#R2, packages/vc#R3
// spec: packages/vc#R25
#[test]
fn the_jj_log_shows_changes_and_the_working_copy() {
    let (mut ed, _, processes) = jj_editor();
    assert_eq!(keys(&mut ed, "SPC g j"), ran("majutsu-log"));
    let log = ed.current_buffer();
    assert_eq!(ed.buffer_name(log), Some("jj: proj"));
    // majutsu's mode, a special one (decision 0097): q and g as in any special buffer.
    assert_eq!(ed.major_mode(log), Some("majutsu-log-mode"));
    for parent in ["majutsu-mode", "magit-section-mode", "special-mode"] {
        assert!(ed.derived_mode_p(log, parent), "{parent}");
    }
    settle(&mut ed);
    assert_eq!(
        ed.text(),
        "Last operation: new empty commit\n\
         Log\n\
         @  vnymkllu (no description set)  7dfb920f me@x 1 minute ago\n\
         ○  lzwxmpyt feat first change  17b18853 me@x 2 minutes ago\n\
         ◆  zzzzzzzz root()  00000000\n\
         Working copy changes (1 file, +1 -0)\n\
         modified   a.txt  +1 -0…"
    );
    // Every jj runs in the repository, without an editor to wait for.
    let first = &processes.spawned()[0];
    assert_eq!(first.dir.as_deref(), Some(Path::new("/home/me/proj")));
    assert!(first
        .env
        .contains(&("JJ_EDITOR".to_owned(), "true".to_owned())));
    // Point starts on the working copy's change id.
    assert!(line_at_point(&ed).starts_with("@  vnymkllu"));
    assert_eq!(
        ed.buffer(log).unwrap().point() - ed.text().find("@  ").unwrap(),
        3
    );
    assert_eq!(face_at(&ed, "feat").as_deref(), Some("edom-vc-bookmark"));
    assert_eq!(
        face_at(&ed, "Working copy").as_deref(),
        Some("edom-vc-section-heading")
    );
    assert!(ed.buffer(log).unwrap().is_read_only());

    // C-n and C-p go from section to section.
    assert_eq!(keys(&mut ed, "C-n"), ran("section-forward"));
    assert!(line_at_point(&ed).starts_with("○  lzwxmpyt"));
    keys(&mut ed, "C-n");
    keys(&mut ed, "C-n");
    assert!(line_at_point(&ed).starts_with("Working copy"));
    keys(&mut ed, "C-n");
    assert!(line_at_point(&ed).starts_with("modified"));
    // TAB shows the file's hunk, coloured.
    assert_eq!(keys(&mut ed, "TAB"), ran("section-toggle"));
    assert!(ed
        .text()
        .ends_with("modified   a.txt  +1 -0\n@@ -1,1 +1,2 @@\n a\n+aa"));
    assert_eq!(face_at(&ed, "+aa").as_deref(), Some("diff-added"));
    assert_eq!(face_at(&ed, "@@ -1").as_deref(), Some("diff-hunk-heading"));
    keys(&mut ed, "C-n");
    assert!(line_at_point(&ed).starts_with("@@"));
    keys(&mut ed, "j");
    keys(&mut ed, "C-p");
    assert!(
        line_at_point(&ed).starts_with("@@"),
        "back to the hunk's heading"
    );
    keys(&mut ed, "C-p");
    assert!(line_at_point(&ed).starts_with("modified"));
    // `z c` folds again; the fold stays across a refresh.
    keys(&mut ed, "z o");
    keys(&mut ed, "z c");
    assert!(ed.text().ends_with("a.txt  +1 -0…"));
    assert_eq!(keys(&mut ed, "g r"), ran("edom-vc-refresh"));
    settle(&mut ed);
    assert!(ed.text().ends_with("a.txt  +1 -0…"));
    assert!(line_at_point(&ed).starts_with("modified"), "point stays");

    // RET on a hunk line visits the file at that line.
    keys(&mut ed, "TAB");
    goto(&mut ed, "+aa");
    assert_eq!(keys(&mut ed, "RET"), ran("edom-vc-visit"));
    let file = ed.current_buffer();
    assert_eq!(ed.buffer_file(file), Some(Path::new("/home/me/proj/a.txt")));
    let b = ed.buffer(file).unwrap();
    assert_eq!(b.line_of(b.point()), 1);
    assert!(actions(&processes).is_empty(), "nothing was changed");
}

// spec: packages/majutsu#R7, packages/majutsu#R11
// spec: packages/majutsu#R5, packages/majutsu#R6, packages/vc#P1, packages/vc#R6, packages/vc#R8
// spec: packages/vc#R10, packages/vc#R13, packages/vc#R14, packages/vc#R16, packages/vc#R29
#[test]
fn jj_commands_act_on_the_change_at_point() {
    let (mut ed, _, processes) = jj_editor();
    keys(&mut ed, "SPC g j");
    settle(&mut ed);
    let log = ed.current_buffer();
    goto(&mut ed, "lzwxmpyt");

    for (key, command, effect, file) in [
        ("e", "majutsu-edit", Effect::External, "src/jj.rs"),
        ("x", "majutsu-abandon", Effect::External, "src/jj.rs"),
        ("u", "majutsu-undo", Effect::External, "src/jj.rs"),
        ("c", "majutsu-describe", Effect::External, "src/jj.rs"),
        ("o", "majutsu-new", Effect::External, "src/jj.rs"),
        ("R", "majutsu-restore", Effect::External, "src/jj_more.rs"),
        ("L", "majutsu-log-options", Effect::Local, "src/jj_more.rs"),
        // majutsu's transients are menus (VC-0007).
        ("s", "majutsu-squash", Effect::Local, "src/menus.rs"),
        ("r", "majutsu-rebase", Effect::Local, "src/menus.rs"),
        ("b", "majutsu-bookmark", Effect::Local, "src/menus.rs"),
        (
            "P",
            "majutsu-git-push-transient",
            Effect::Local,
            "src/menus.rs",
        ),
        (
            "f",
            "majutsu-git-fetch-transient",
            Effect::Local,
            "src/menus.rs",
        ),
        ("S", "majutsu-split", Effect::Local, "src/menus.rs"),
        ("a", "majutsu-absorb", Effect::Local, "src/menus.rs"),
        ("X", "majutsu-operation", Effect::Local, "src/menus.rs"),
        ("?", "majutsu-dispatch", Effect::Local, "src/menus.rs"),
    ] {
        let found = ed.describe_key(&key.parse().unwrap()).expect(key);
        assert_eq!(found.command, command, "{key}");
        assert_eq!(found.layer, JJ_NORMAL_LAYER, "{key}");
        let spec = found.spec.unwrap();
        assert_eq!(spec.effect, effect, "{key}");
        assert!(spec.source.file.ends_with(file), "{spec:?}");
    }
    for (key, command) in [
        ("C-n", "section-forward"),
        ("TAB", "section-toggle"),
        ("q", "edom-vc-quit"),
    ] {
        let found = ed.describe_key(&key.parse().unwrap()).expect(key);
        assert_eq!(
            (found.command.as_str(), found.layer.as_str()),
            (command, VC_NORMAL_LAYER)
        );
    }
    // The leader still works here.
    assert_eq!(
        ed.describe_key(&"SPC g g".parse().unwrap())
            .unwrap()
            .command,
        "magit-status"
    );

    assert_eq!(keys(&mut ed, "e"), ran("majutsu-edit"));
    settle(&mut ed);
    assert_eq!(actions(&processes), [["edit", "lzwxmpytqqqqqq"]]);
    assert_eq!(ed.message(), Some("Working copy  (@) now at: abc"));

    // Abandoning asks first; no says no.
    goto(&mut ed, "lzwxmpyt");
    keys(&mut ed, "x");
    assert_eq!(prompt(&ed), "Abandon change lzwxmpyt? (yes or no) ");
    answer(&mut ed, "no");
    settle(&mut ed);
    assert_eq!(actions(&processes).len(), 1);
    keys(&mut ed, "x");
    answer(&mut ed, "yes");
    settle(&mut ed);
    assert_eq!(actions(&processes)[1], ["abandon", "lzwxmpytqqqqqq"]);

    // Undo says what it undoes.
    keys(&mut ed, "u");
    assert_eq!(
        prompt(&ed),
        "Undo the last operation (new empty commit)? (yes or no) "
    );
    keys(&mut ed, "C-g");

    // A rebase waits for a destination picked in the log.
    goto(&mut ed, "vnymkllu");
    assert_eq!(keys(&mut ed, "r s"), ran("majutsu-rebase-source"));
    assert!(ed.message().unwrap().starts_with("Rebase -s vnymkllu"));
    assert!(
        ed.message()
            .unwrap()
            .ends_with("(A after, I before; q leaves)"),
        "{:?}",
        ed.message()
    );
    goto(&mut ed, "zzzzzzzz");
    assert_eq!(keys(&mut ed, "RET"), ran("edom-vc-visit"));
    settle(&mut ed);
    assert_eq!(
        actions(&processes)[2],
        ["rebase", "-s", "vnymklluxuwtoxrn", "-o", "zzzzzzzzzzzz"]
    );
    assert_eq!(
        ed.current_buffer(),
        log,
        "RET did the rebase, it did not visit"
    );
    // ... or after one, with A; q leaves a picked operation.
    goto(&mut ed, "lzwxmpyt");
    keys(&mut ed, "r r");
    goto(&mut ed, "vnymkllu");
    keys(&mut ed, "A");
    settle(&mut ed);
    assert_eq!(
        actions(&processes)[3],
        ["rebase", "-r", "lzwxmpytqqqqqq", "-A", "vnymklluxuwtoxrn"]
    );
    // With evil off the "before" key is B (I inserts), and the message says so.
    ed.set_evil(false);
    let _ = ed.run_command("majutsu-rebase-branch", None);
    assert!(
        ed.message()
            .unwrap()
            .ends_with("(A after, B before; q leaves)"),
        "{:?}",
        ed.message()
    );
    ed.set_evil(true);
    keys(&mut ed, "r b");
    keys(&mut ed, "q");
    assert_eq!(ed.message(), Some("Cancelled"));
    assert_eq!(ed.current_buffer(), log);

    // Squash: s s squashes into the parent, s t then RET into the change at point.
    goto(&mut ed, "vnymkllu");
    keys(&mut ed, "s");
    assert_eq!(ed.transient_menu(), Some("majutsu-squash"));
    keys(&mut ed, "s");
    assert_eq!(ed.transient_menu(), None);
    assert_eq!(ed.current_buffer(), log, "back in the log");
    settle(&mut ed);
    assert_eq!(actions(&processes)[4], ["squash", "-r", "vnymklluxuwtoxrn"]);
    keys(&mut ed, "s t");
    goto(&mut ed, "lzwxmpyt");
    keys(&mut ed, "RET");
    settle(&mut ed);
    assert_eq!(
        actions(&processes)[5],
        [
            "squash",
            "--from",
            "vnymklluxuwtoxrn",
            "--into",
            "lzwxmpytqqqqqq"
        ]
    );

    // Bookmarks are read with completion of the ones there are.
    keys(&mut ed, "b m");
    answer(&mut ed, "fe");
    settle(&mut ed);
    assert_eq!(
        actions(&processes)[6],
        ["bookmark", "move", "feat", "--to", "lzwxmpytqqqqqq"]
    );

    // Describe opens the description in a buffer, in insert state; C-c C-c describes.
    goto(&mut ed, "vnymkllu");
    keys(&mut ed, "c");
    settle(&mut ed);
    let message = ed.current_buffer();
    assert_eq!(
        ed.buffer_name(message),
        Some("majutsu-describe: vnymklluxuwt")
    );
    assert!(ed
        .text()
        .starts_with("Old words\n\nJJ: Change ID: vnymklluxuwt\n"));
    assert_eq!(ed.evil_state(), Some(edom_core::EvilState::Insert));
    type_str(&mut ed, " and new");
    assert_eq!(keys(&mut ed, "C-c C-c"), ran("edom-vc-message-finish"));
    assert_eq!(ed.current_buffer(), log, "back to the log");
    assert!(ed.buffer(message).is_none(), "the message buffer is gone");
    settle(&mut ed);
    assert_eq!(
        actions(&processes)[7],
        ["describe", "vnymklluxuwtoxrn", "-m", "Old words and new"]
    );
}

// spec: packages/vc#R11, packages/vc#R36
#[test]
fn a_failing_or_missing_jj_says_why() {
    let (mut ed, _, processes) = jj_editor();
    processes.program("jj", |_| {
        FakeRun::fails(1, "Error: There is no jj repo in \".\"")
    });
    keys(&mut ed, "SPC g j");
    settle(&mut ed);
    assert_eq!(ed.text(), "Error: There is no jj repo in \".\"");
    assert_eq!(ed.message(), Some("Error: There is no jj repo in \".\""));
    processes.remove_program("jj");
    keys(&mut ed, "g r");
    settle(&mut ed);
    assert_eq!(ed.message(), Some("There is no jj on PATH"));

    // Outside a repository there is nothing to show.
    let (mut ed, fs, _) = jj_editor();
    fs.add_file("/elsewhere/x.txt", "");
    ed.open_file("/elsewhere/x.txt").unwrap();
    keys(&mut ed, "SPC g j");
    assert_eq!(
        ed.message(),
        Some("vc-error: Not inside a jj repository: /elsewhere")
    );
}

// ----- the real jj and git ---------------------------------------------------------------------

fn have(program: &str) -> bool {
    let found = Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !found {
        edom_test_support::skip(program, &format!("there is no {program} on PATH"));
    }
    found
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("edom-vc-test-{}-{n}-{tag}", std::process::id()));
        std::fs::create_dir(&path).expect("a fresh temporary directory");
        TempDir(path.canonicalize().expect("the directory exists"))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An environment that keeps the user's own configuration out.
fn quiet_env(dir: &TempDir) -> Vec<(String, String)> {
    let config = dir.path("jj-config.toml");
    std::fs::write(
        &config,
        "[user]\nname = \"Test\"\nemail = \"test@example.com\"\n",
    )
    .unwrap();
    vec![
        ("JJ_CONFIG".into(), config.display().to_string()),
        ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
        ("GIT_AUTHOR_NAME".into(), "Test".into()),
        ("GIT_AUTHOR_EMAIL".into(), "test@example.com".into()),
        ("GIT_COMMITTER_NAME".into(), "Test".into()),
        ("GIT_COMMITTER_EMAIL".into(), "test@example.com".into()),
    ]
}

fn run(env: &[(String, String)], dir: &Path, program: &str, args: &[&str]) -> String {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .envs(env.iter().map(|(a, b)| (a, b)))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn real_editor(env: &[(String, String)], file: &Path) -> Editor {
    let mut ed = example_config::editor_with(crate::packages());
    for (name, value) in env {
        ed.api().set_vc_env(name.clone(), value.clone());
    }
    ed.set_evil(true);
    ed.trust_directory(file.parent().unwrap(), false).unwrap();
    ed.open_file(file).unwrap();
    ed
}

fn jj_description(env: &[(String, String)], repo: &Path, rev: &str) -> String {
    run(
        env,
        repo,
        "jj",
        &["log", "--no-graph", "-r", rev, "-T", "description"],
    )
}

// spec: packages/majutsu#R5, packages/vc#P1, packages/vc#R8, packages/vc#R9
#[test]
fn the_jj_porcelain_works_on_a_real_repository() {
    if !have("jj") {
        return;
    }
    let dir = TempDir::new("jj");
    let env = quiet_env(&dir);
    let repo = dir.path("repo");
    std::fs::create_dir(&repo).unwrap();
    run(&env, &repo, "jj", &["git", "init"]);
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    std::fs::write(repo.join("b.txt"), "two\n").unwrap();
    let mut ed = real_editor(&env, &repo.join("a.txt"));

    keys(&mut ed, "SPC g j");
    settle(&mut ed);
    let log = ed.current_buffer();
    let text = ed.text();
    assert!(text.contains("(no description set)"), "{text}");
    assert!(
        text.contains("Working copy changes (2 files, +2 -0)"),
        "{text}"
    );
    assert!(text.contains("new file   a.txt  +1 -0"), "{text}");
    assert!(text.contains("root()"), "{text}");
    assert!(
        line_at_point(&ed).starts_with('@'),
        "{}",
        line_at_point(&ed)
    );

    // Describe the working copy.
    keys(&mut ed, "c");
    settle(&mut ed);
    assert!(ed
        .buffer_name(ed.current_buffer())
        .unwrap()
        .starts_with("majutsu-describe: "));
    type_str(&mut ed, "Add two files");
    keys(&mut ed, "C-c C-c");
    settle(&mut ed);
    assert_eq!(jj_description(&env, &repo, "@"), "Add two files\n");
    assert!(ed.text().contains("Add two files"), "{}", ed.text());

    // Split a.txt off into a change of its own.
    goto(&mut ed, "Add two files");
    keys(&mut ed, "S s");
    assert!(prompt(&ed).starts_with("Split "));
    answer(&mut ed, "a.txt");
    settle(&mut ed);
    let files = |rev: &str| run(&env, &repo, "jj", &["diff", "--name-only", "-r", rev]);
    assert_eq!(files("@-"), "a.txt\n");
    assert_eq!(files("@"), "b.txt\n");

    // A new change, then undo it.
    goto(&mut ed, "@ ");
    keys(&mut ed, "o");
    settle(&mut ed);
    assert_eq!(files("@"), "");
    keys(&mut ed, "u");
    assert!(
        prompt(&ed).starts_with("Undo the last operation (new empty commit)"),
        "{}",
        prompt(&ed)
    );
    answer(&mut ed, "yes");
    settle(&mut ed);
    assert_eq!(files("@"), "b.txt\n");

    // Bookmark the change with a.txt.
    let change_of = |rev: &str| {
        run(
            &env,
            &repo,
            "jj",
            &["log", "--no-graph", "-r", rev, "-T", "change_id.short(8)"],
        )
    };
    let first = change_of("@-");
    goto(&mut ed, &first);
    keys(&mut ed, "b c");
    answer(&mut ed, "feat");
    settle(&mut ed);
    assert_eq!(change_of("feat"), first);
    assert!(
        ed.text().contains(&format!("{first} feat ")),
        "{}",
        ed.text()
    );

    // Rebase the working copy onto the root, picked in the log.
    let wc = change_of("@");
    goto(&mut ed, &wc);
    keys(&mut ed, "r r");
    goto(&mut ed, "root()");
    keys(&mut ed, "RET");
    settle(&mut ed);
    assert_eq!(change_of("@-"), change_of("root()"), "{}", ed.text());

    // Squash the working copy into feat: both descriptions are kept.
    goto(&mut ed, &wc);
    keys(&mut ed, "s t");
    goto(&mut ed, &first);
    keys(&mut ed, "RET");
    settle(&mut ed);
    assert_eq!(files("feat"), "a.txt\nb.txt\n");
    let description = jj_description(&env, &repo, "feat");
    assert!(description.contains("Add two files"), "{description:?}");

    // The diff of a change, by RET on it.
    goto(&mut ed, &first);
    keys(&mut ed, "RET");
    settle(&mut ed);
    let diff = ed.current_buffer();
    assert_ne!(diff, log);
    assert!(ed.text().contains("Bookmark feat"), "{}", ed.text());
    assert!(ed.text().contains("+two"), "{}", ed.text());
    assert_eq!(face_at(&ed, "+two").as_deref(), Some("diff-added"));
    keys(&mut ed, "q");
    assert_eq!(ed.current_buffer(), log);

    // Abandon it after a yes.
    goto(&mut ed, &first);
    keys(&mut ed, "x");
    answer(&mut ed, "yes");
    settle(&mut ed);
    assert!(!ed.text().contains("Add two files"), "{}", ed.text());

    // Editing a change reverts the buffers of files that change.
    keys(&mut ed, "u");
    answer(&mut ed, "yes");
    settle(&mut ed);
    goto(&mut ed, "root()");
    keys(&mut ed, "e");
    settle(&mut ed);
    let a = ed
        .buffers()
        .into_iter()
        .find(|b| ed.buffer_file(*b) == Some(repo.join("a.txt").as_path()))
        .unwrap();
    assert!(!repo.join("a.txt").exists());
    assert_eq!(
        ed.buffer(a).unwrap().text(),
        "one\n",
        "a buffer of a file that went stays"
    );
}

/// The porcelains are packages (VC-0013): `vc` cannot go while `jj` or `magit` needs it;
/// with all three disabled, the mode line shows no branch, the commands are gone and
/// nothing else breaks; enabled again, the views work as before.
/// A jj view read again without its porcelain says which package reads it.
// spec: packages/majutsu#R12, packages/vc#R3, packages/vc#R28
#[test]
fn a_jj_view_without_its_porcelain_names_majutsu() {
    let (mut ed, _, _) = jj_editor();
    assert_eq!(keys(&mut ed, "SPC g j"), ran("majutsu-log"));
    settle(&mut ed);
    assert!(edom_vc::is_vc_view(&ed.view(), ed.current_buffer()));
    ed.package_disable("edom-majutsu").unwrap();
    let outcome = ed.run_command("edom-vc-refresh", None);
    let said = match &outcome {
        KeyOutcome::Failed { error, .. } => error.message.clone(),
        _ => ed.message().unwrap_or_default().to_owned(),
    };
    assert!(
        said.contains("enable edom-majutsu (package-enable)"),
        "{said} ({outcome:?})"
    );
}

// spec: engine/faces-themes#R53, packages/magit#R15, packages/majutsu#R10, packages/vc#R20
// spec: packages/vc#R26
#[test]
fn the_vc_packages_can_be_disabled_and_the_mode_line_shows_no_branch() {
    let (mut ed, _, _) = jj_editor();
    let file = ed.current_buffer();
    // The mode line asks; the head is found between commands.
    let vc_segment = |ed: &edom_core::Editor| {
        ed.mode_line_segments(file)
            .into_iter()
            .find(|s| s.name == "vc")
            .map(|s| s.text.text)
    };
    let _ = vc_segment(&ed);
    settle(&mut ed);
    let error = ed.package_disable("edom-vc").unwrap_err();
    assert!(error.message.contains("vc is needed by"), "{error}");
    ed.package_disable("edom-majutsu").unwrap();
    assert!(ed.command("majutsu-log").is_none());
    assert!(ed.command("magit-status").is_some());
    ed.package_disable("edom-magit").unwrap();
    ed.package_disable("edom-vc").unwrap();
    assert!(ed.command("magit-status").is_none());
    assert!(ed.command("section-forward").is_none());
    assert_eq!(vc_segment(&ed), None);
    assert!(edom_vc::vc_buffer(&ed.view(), file).is_none());
    // Typing, saving and trusting go on without them.
    keys(&mut ed, "i");
    type_str(&mut ed, "x");
    keys(&mut ed, "ESC");
    ed.poll_background();
    assert!(ed.text().starts_with('x'));
    // Back again: the log opens and shows the working copy.
    ed.package_enable("edom-vc").unwrap();
    ed.package_enable("edom-majutsu").unwrap();
    ed.package_enable("edom-magit").unwrap();
    assert_eq!(keys(&mut ed, "SPC g j"), ran("majutsu-log"));
    settle(&mut ed);
    assert!(edom_vc::is_vc_view(&ed.view(), ed.current_buffer()));
    assert!(ed.text().contains("vnymkllu"), "{}", ed.text());
}

/// Call the registry's function `name` with `args` through `Ed::call`, as another package
/// would, and return what it answered.
fn call(ed: &mut Editor, name: &str, args: Vec<Value>) -> Result<Value, String> {
    let answer = Arc::new(std::sync::Mutex::new(None));
    let keep = answer.clone();
    ed.api().call(name, args, move |_, value| {
        *keep.lock().unwrap() = Some(value.map_err(|e| e.message));
    });
    let value = answer.lock().unwrap().take();
    value.expect("a native function answers at once")
}

/// The workspace, the change at point and the bookmarks, for any language, without jj.
// spec: packages/majutsu#R31, packages/majutsu#R32, packages/majutsu#R33
#[test]
fn majutsu_functions_answer_from_the_workspace_and_the_log() {
    let (mut ed, fs, processes) = jj_editor();
    let file = ed.current_buffer();
    assert_eq!(
        call(&mut ed, "edom-majutsu-root", vec![]),
        Ok(Value::Str("/home/me/proj/".into()))
    );
    assert_eq!(
        call(&mut ed, "edom-majutsu-change-at-point", vec![]),
        Ok(Value::nil()),
        "not a jj buffer"
    );
    assert_eq!(
        call(&mut ed, "edom-majutsu-bookmarks", vec![]),
        Err(
            "edom-majutsu-bookmarks: the log of ~/proj has not been read \
             (majutsu-log reads it)"
                .to_owned()
        )
    );
    assert!(processes.spawned().is_empty(), "no jj ran");
    keys(&mut ed, "SPC g j");
    settle(&mut ed);
    // Point starts on the working copy; then on the change of its line.
    assert_eq!(
        call(&mut ed, "edom-majutsu-change-at-point", vec![]),
        Ok(Value::Str("vnymklluxuwtoxrn".into()))
    );
    goto(&mut ed, "lzwxmpyt");
    assert_eq!(
        call(&mut ed, "edom-majutsu-change-at-point", vec![]),
        Ok(Value::Str("lzwxmpytqqqqqq".into()))
    );
    ed.switch_to_buffer(file).unwrap();
    assert_eq!(
        call(&mut ed, "edom-majutsu-bookmarks", vec![]),
        Ok(Value::List(vec![Value::Str("feat".into())]))
    );
    assert_eq!(
        call(&mut ed, "edom-majutsu-root", vec![Value::Int(1)]),
        Err("edom-majutsu-root takes no arguments".to_owned())
    );
    fs.add_file("/home/me/loose.txt", "x\n");
    ed.open_file("/home/me/loose.txt").unwrap();
    assert_eq!(call(&mut ed, "edom-majutsu-root", vec![]), Ok(Value::nil()));
    assert_eq!(
        call(&mut ed, "edom-majutsu-bookmarks", vec![]),
        Err("edom-majutsu-bookmarks: not inside a jj repository".to_owned())
    );
}
