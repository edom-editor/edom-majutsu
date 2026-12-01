//! majutsu's diff views (decision 0171, VC-0023; spec/packages/vc.md R66 to R69,
//! majutsu.md R24 to R29), on a temporary repository of the real jj. A test that needs a
//! program it cannot find says so and passes. Moved from vc's tests (VC-0013).

use edom_api::host::Host;
use edom_core::{Editor, KeyOutcome, Op, TxnSource};
use edom_example_config as example_config;
use edom_test_support::{keys, type_str};
use edom_vc::Vc;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Answer the open prompt with `answer`, in place of what its input starts with; what the
/// last key did.
fn answer(ed: &mut Editor, answer: &str) -> KeyOutcome {
    let mb = ed.minibuffer_buffer().expect("a prompt is open");
    let len = ed.buffer(mb).unwrap().len_chars() as u64;
    ed.apply_ops(
        mb,
        &[Op::Delete { start: 0, end: len }],
        TxnSource::User,
        None,
    )
    .unwrap();
    type_str(ed, answer);
    keys(ed, "RET")
}

/// What a key's failure said, or else the message.
fn said(ed: &Editor, outcome: &KeyOutcome) -> String {
    match outcome {
        KeyOutcome::Failed { error, .. } => error.message.clone(),
        _ => ed.message().unwrap_or_default().to_owned(),
    }
}

fn prompt(ed: &Editor) -> String {
    ed.minibuffer()
        .map(|m| m.prompt().to_owned())
        .unwrap_or_else(|| format!("(no prompt; message {:?})", ed.message()))
}

/// Poll until no job runs and `done` holds (a refinement arrives on a thread of its own).
fn settle_until(ed: &mut Editor, done: impl Fn(&mut Editor) -> bool) {
    let started = Instant::now();
    loop {
        ed.poll_background();
        if !ed.api().vc_busy() {
            ed.poll_background();
            if !ed.api().vc_busy() && done(ed) {
                return;
            }
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "timed out waiting for git or jj"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn settle(ed: &mut Editor) {
    settle_until(ed, |_| true);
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

fn name(ed: &Editor) -> String {
    ed.buffer_name(ed.current_buffer()).unwrap_or("").to_owned()
}

/// The current view's arguments.
fn view_args(ed: &mut Editor) -> Vec<String> {
    let buffer = ed.current_buffer();
    ed.api()
        .vc_view(buffer)
        .map(|v| v.args.clone())
        .unwrap_or_default()
}

// ----- real git -------------------------------------------------------------------------------------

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
            std::env::temp_dir().join(format!("edom-vc-diffs-{}-{n}-{tag}", std::process::id()));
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

// ----- real jj ----------------------------------------------------------------------------------------

/// majutsu's diffs: `d` on the region of two changes compares them; `D r` reads `--from`
/// and `--to`; `D i` an interdiff; `D w` the working copy against a revision; `RET` on a
/// removed line of a change shows its parent's copy; `+` widens the context.
// spec: packages/majutsu#R24, packages/majutsu#R25, packages/majutsu#R26, packages/majutsu#R28, packages/majutsu#R29, packages/vc#R66, packages/vc#R67, packages/vc#R69
#[test]
fn majutsus_diffs_on_a_real_repository() {
    if !have("jj") {
        return;
    }
    let dir = TempDir::new("jj");
    let env = quiet_env(&dir);
    let repo = dir.path("repo");
    std::fs::create_dir(&repo).unwrap();
    let jj = |args: &[&str]| run(&env, &repo, "jj", args);
    jj(&["git", "init"]);
    std::fs::write(repo.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    jj(&["describe", "-m", "first"]);
    jj(&["new", "-m", "second"]);
    std::fs::write(repo.join("a.txt"), "one\nTWO\nthree\n").unwrap();
    jj(&["new", "-m", "third"]);
    std::fs::write(repo.join("a.txt"), "one\nTWO\nthree\nfour\n").unwrap();
    let id = |rev: &str| {
        jj(&["log", "--no-graph", "-r", rev, "-T", "change_id.short(8)"])
            .trim()
            .to_owned()
    };
    let (first, second) = (id("@--"), id("@-"));
    let mut ed = real_editor(&env, &repo.join("a.txt"));
    keys(&mut ed, "SPC g j");
    settle(&mut ed);

    // The region over second and first: from first to second.
    goto(&mut ed, &second);
    keys(&mut ed, "V j");
    keys(&mut ed, "d");
    settle(&mut ed);
    assert_eq!(name(&ed), "majutsu-diff: repo");
    let text = ed.text();
    assert!(text.starts_with(&format!("Changes from {first}")), "{text}");
    assert!(text.contains("+TWO") && !text.contains("+four"), "{text}");

    // D r: from and to read.
    keys(&mut ed, "D");
    assert_eq!(ed.transient_menu(), Some("majutsu-diff-transient"));
    keys(&mut ed, "r");
    settle(&mut ed);
    assert_eq!(prompt(&ed), "Diff from: ");
    answer(&mut ed, &first);
    settle(&mut ed);
    assert_eq!(prompt(&ed), "Diff to: ");
    answer(&mut ed, "@");
    settle(&mut ed);
    assert_eq!(
        ed.text().lines().next(),
        Some(format!("Changes from {first} to @").as_str())
    );
    assert!(ed.text().contains("+four"));

    // +: more context, read again with --context=4.
    keys(&mut ed, "+");
    settle(&mut ed);
    assert!(view_args(&mut ed).iter().any(|a| a == "--context=4"));

    // D i: the interdiff of two changes.
    keys(&mut ed, "D i");
    settle(&mut ed);
    answer(&mut ed, &first);
    settle(&mut ed);
    answer(&mut ed, &second);
    settle(&mut ed);
    assert_eq!(
        ed.text().lines().next(),
        Some(format!("Interdiff from {first} to {second}").as_str())
    );

    // A refused revision.
    keys(&mut ed, "D w");
    settle(&mut ed);
    let outcome = answer(&mut ed, "--at-op=x");
    assert_eq!(said(&ed, &outcome), "Not a name: --at-op=x");
    if ed.minibuffer().is_some() {
        keys(&mut ed, "C-g");
    }

    // RET on a removed line of the second change: its parent's copy.
    keys(&mut ed, "SPC g j");
    settle(&mut ed);
    goto(&mut ed, &second);
    keys(&mut ed, "d");
    settle(&mut ed);
    goto(&mut ed, "-two");
    keys(&mut ed, "RET");
    settle(&mut ed);
    assert!(name(&ed).starts_with("a.txt.~"), "{}", name(&ed));
    assert_eq!(line_at_point(&ed), "two");
}
