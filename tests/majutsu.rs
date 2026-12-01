//! majutsu's names, paths, limits and questions (spec/packages/majutsu.md R13 to R16, R20),
//! against a scripted `jj` (MemProcesses) and files in memory (MemFs).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use edom_api::host::Host;
use edom_core::{Editor, FakeRun, KeyOutcome, MemFs, MemProcesses, ProcessCommand};
use edom_test_support::{keys, type_str};
use edom_vc::Vc;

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

/// Wait until every `jj` the editor started has finished and been shown.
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
            "timed out waiting for jj"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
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

const LOG: &str = "@  \u{1f}vnymkllu\u{1f}v\u{1f}vnymklluxuwtoxrn\u{1f}7dfb920f\u{1f}7dfb920fed75\u{1f}[]\u{1f}[]\u{1f}[]\u{1f}@\u{1f}\"me@x\"\u{1f}1 minute ago\u{1f}\"\"\n\
◆  \u{1f}zzzzzzzz\u{1f}z\u{1f}zzzzzzzzzzzz\u{1f}00000000\u{1f}000000000000\u{1f}[]\u{1f}[]\u{1f}[]\u{1f}eir\u{1f}\"\"\u{1f}56 years ago\u{1f}\"\"\n";

/// A working copy that changed a file whose name is a fileset of two files if unquoted.
const WC_DIFF: &str = "diff --git a/a|b b/a|b\nindex 1..2 100644\n--- a/a|b\n+++ b/a|b\n\
@@ -1,1 +1,2 @@\n a\n+aa\n";

/// The jj subcommand of a command line: what follows the global options.
fn sub(command: &ProcessCommand) -> Vec<String> {
    command.args.iter().skip(3).cloned().collect()
}

fn jj_editor() -> (Editor, Arc<MemFs>, Arc<MemProcesses>) {
    jj_editor_with(None)
}

/// [`jj_editor`] with the working copy's conflicts as jj prints them: `jj resolve --list`'s
/// lines, and the same through the conflicts template (`json(path) \x1f sides \x1f
/// deletions`).
fn jj_editor_with(
    conflicts: Option<(&'static str, &'static str)>,
) -> (Editor, Arc<MemFs>, Arc<MemProcesses>) {
    let fs = Arc::new(MemFs::new());
    fs.set_home_dir("/home/me");
    fs.set_current_dir("/home/me/proj");
    fs.add_dir("/home/me/proj/.jj");
    fs.add_dir("/home/me/proj/.git");
    fs.add_file("/home/me/proj/a|b", "a\naa\n");
    let processes = Arc::new(MemProcesses::new());
    processes.program("jj", move |command| {
        let args = sub(command);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match args.as_slice() {
            ["log", "-T", ..] => FakeRun::prints(LOG),
            ["diff", "--git", "-r", "@"] => FakeRun::prints(WC_DIFF),
            ["op", "log", ..] => FakeRun::prints("new empty commit\n"),
            ["bookmark", "list", ..] => FakeRun::prints(""),
            ["resolve", "--list"] => match conflicts {
                Some((listed, _)) => FakeRun::prints(listed),
                None => FakeRun::fails(1, "Error: No conflicts found"),
            },
            ["log", "-r", "@", "--no-graph", "-T", template]
                if template.contains("conflicted_files") =>
            {
                FakeRun::prints(conflicts.map_or("", |(_, templated)| templated))
            }
            _ => FakeRun::prints(""),
        }
    });
    let mut ed = edom_dist::editor_with(crate::packages());
    ed.set_file_system(fs.clone());
    ed.set_process_runner(processes.clone());
    ed.set_evil(true);
    ed.trust_directory(Path::new("/home/me/proj"), false)
        .unwrap();
    ed.open_file("/home/me/proj/a|b").unwrap();
    assert!(matches!(
        ed.run_command("majutsu-log", None),
        KeyOutcome::Ran { .. }
    ));
    settle(&mut ed);
    (ed, fs, processes)
}

/// The jj subcommands run so far, but the reads.
fn actions(processes: &MemProcesses) -> Vec<Vec<String>> {
    processes
        .spawned()
        .iter()
        .filter(|c| c.program == "jj")
        .map(sub)
        .filter(|a| {
            !matches!(
                a.first().map(String::as_str),
                Some("log" | "diff" | "op" | "resolve")
            ) && !(a.first().is_some_and(|s| s == "bookmark")
                && a.get(1).is_some_and(|s| s == "list"))
        })
        .collect()
}

// spec: packages/majutsu#R2
#[test]
fn a_conflicted_path_is_read_whole() {
    // A path that ends in two spaces, and one with two spaces inside: jj pads its list
    // with spaces, so only the template says where a path ends.
    let (ed, _, _) = jj_editor_with(Some((
        "trail      2-sided conflict\nx  y.txt   2-sided conflict including 1 deletion\n",
        "\"trail  \"\u{1f}2\u{1f}0\n\"x  y.txt\"\u{1f}2\u{1f}1\n",
    )));
    let text = ed.buffer(ed.current_buffer()).unwrap().text();
    let conflicts: Vec<&str> = text
        .lines()
        .skip_while(|l| !l.starts_with("Unresolved conflicts"))
        .collect();
    assert_eq!(
        conflicts,
        [
            "Unresolved conflicts (2)",
            "trail    2-sided conflict",
            "x  y.txt  2-sided conflict including 1 deletion",
        ],
        "{text}"
    );
}

// spec: packages/majutsu#R13
#[test]
fn a_path_is_given_to_jj_as_a_quoted_fileset() {
    let (mut ed, _, processes) = jj_editor();
    goto(&mut ed, "a|b");
    keys(&mut ed, "R");
    assert_eq!(prompt(&ed), "Undo the changes to a|b in @? (yes or no) ");
    answer(&mut ed, "yes");
    settle(&mut ed);
    assert_eq!(
        actions(&processes),
        [["restore", "--changes-in", "@", "file:\"a|b\""]]
    );
}

// spec: packages/majutsu#R14
#[test]
fn the_log_is_read_with_a_limit_of_its_own() {
    let (_ed, _, processes) = jj_editor();
    let log = processes
        .spawned()
        .iter()
        .filter(|c| c.program == "jj")
        .map(sub)
        .find(|a| a.first().is_some_and(|s| s == "log") && a.get(1).is_some_and(|s| s == "-T"))
        .expect("the log was read");
    assert_eq!(log.last().map(String::as_str), Some("--limit=1000"));
}

// spec: packages/majutsu#R15
#[test]
fn undo_names_the_operation_only_when_nothing_ran_since_it_was_read() {
    let (mut ed, _, _) = jj_editor();
    keys(&mut ed, "u");
    assert_eq!(
        prompt(&ed),
        "Undo the last operation (new empty commit)? (yes or no) "
    );
    keys(&mut ed, "C-g");
    // A change is made; before the log is read again, the last read's operation is not
    // the last one.
    goto(&mut ed, "vnymkllu");
    keys(&mut ed, "o");
    keys(&mut ed, "u");
    assert_eq!(prompt(&ed), "Undo the last operation? (yes or no) ");
    keys(&mut ed, "C-g");
    settle(&mut ed);
    keys(&mut ed, "u");
    assert_eq!(
        prompt(&ed),
        "Undo the last operation (new empty commit)? (yes or no) "
    );
    keys(&mut ed, "C-g");
}

// spec: packages/majutsu#R16
#[test]
fn an_answer_starting_with_a_dash_is_not_a_name() {
    let (mut ed, _, processes) = jj_editor();
    goto(&mut ed, "vnymkllu");
    ed.run_command("majutsu-bookmark-set", None);
    answer(&mut ed, "--allow-backwards");
    settle(&mut ed);
    assert!(actions(&processes).is_empty(), "{:?}", actions(&processes));
    let said = ed.message().unwrap_or_default().to_owned();
    assert!(said.contains("Not a name: --allow-backwards"), "{said}");
}

// spec: packages/majutsu#R8, packages/majutsu#R20, packages/vc#R34
#[test]
fn ignore_appends_one_line_and_never_replaces_what_it_could_not_read() {
    let (mut ed, fs, _) = jj_editor();
    fs.add_file("/home/me/proj/.gitignore", "target");
    goto(&mut ed, "vnymkllu");
    keys(&mut ed, "i");
    answer(&mut ed, "*.log");
    assert_eq!(
        fs.file("/home/me/proj/.gitignore").as_deref(),
        Some(&b"target\n*.log\n"[..])
    );
    keys(&mut ed, "i");
    answer(&mut ed, "*.log");
    assert_eq!(ed.message(), Some("Already ignored: *.log"));

    // Too large to read: refused, and the file is as it was.
    let big = "x\n".repeat(600 * 1024);
    fs.add_file("/home/me/proj/.gitignore", &big);
    keys(&mut ed, "i");
    answer(&mut ed, "*.tmp");
    assert_eq!(
        fs.file("/home/me/proj/.gitignore").as_deref(),
        Some(big.as_bytes())
    );
    let said = ed.message().unwrap_or_default().to_owned();
    assert!(said.contains(".gitignore is larger than 1 MiB"), "{said}");
}

/// A `.gitignore` holding bytes that are not UTF-8 keeps them: the pattern is appended to
/// the bytes as they were read (spec/packages/majutsu.md D14, spec/packages/vc.md D36).
// spec: packages/vc#R81
#[test]
fn ignore_keeps_the_bytes_it_did_not_change() {
    let (mut ed, fs, _) = jj_editor();
    fs.add_file("/home/me/proj/.gitignore", b"caf\xe9/\nCRLF\r\n".as_slice());
    goto(&mut ed, "vnymkllu");
    keys(&mut ed, "i");
    answer(&mut ed, "*.log");
    assert_eq!(
        fs.file("/home/me/proj/.gitignore").as_deref(),
        Some(&b"caf\xe9/\nCRLF\r\n*.log\n"[..])
    );
}
