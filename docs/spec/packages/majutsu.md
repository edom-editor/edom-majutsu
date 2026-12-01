# The majutsu package

The package `majutsu` (`packages/majutsu`) is a porcelain for jj in the manner of majutsu,
with majutsu-evil's keys: the log, a change's diff, the operation log, an operation, a
change's evolution, their commands and menus (VC-0003, VC-0004, VC-0012, VC-0013; decision
0138 named it). Views, jobs, message buffers, the process buffer and the section commands
are the [`vc`](vc.md) package's; this file says only what `majutsu` adds.

## 1. Scope

In scope: the jj views this package reads (which `jj` commands, how their templated output
becomes sections), its commands, keys and menus, the questions it asks, operations that wait
for a destination (rebase, squash), and its services.

Not in scope: anything [`vc.md`](vc.md) specifies; transient menus' behaviour (the core's).

## 2. Terms

As in [`vc.md`](vc.md#2-terms), and:

- **Jj view**: a view of kind `JjLog`, `JjDiff`, `JjOpLog`, `JjOpShow` or `JjEvolog`.
- **Change at point**: the change of the log line (or diff view) point is on; else the
  working copy `@` where a command says so.
- **Waiting operation**: a rebase (`-s`, `-r` or `-b` of a change) or squash that waits for
  the owner to pick a destination in the log (`vc`'s `Pending`).
- **Template output**: jj's `-T` output, fields separated by U+001F, strings and lists as
  JSON (VC-0003).

## 3. Interface

Manifest: `majutsu`, on by default, depends on `vc`; no programs of its own (it runs `jj`
through `vc`), faces or segments. Setting: `majutsu-diff-refine-hunk` (true, false or
`all`; default true), as magit's `magit-diff-refine-hunk` ([`vc.md#R71`](vc.md)).

Layers (`NODE_PRECEDENCE`, in this order): `jj`, `jj/normal`, `jj/emacs`, `jj/visual` (jj views);
`majutsu-op-log`, `majutsu-op-log/normal`, `majutsu-op-log/emacs` (the operation log,
after the jj layers so their keys win there). Aliases: `majutsu-mode-map` → `jj`,
`majutsu-op-log-mode-map` → `majutsu-op-log`.

Every command is `external` unless marked `local`.

| Command | `jj/normal` | `jj/emacs` |
|---|---|---|
| `majutsu-diff` | `d` (and `d` in `jj/visual`) | `d` |
| `majutsu-diff-transient` (menu, `local`) | `D` | `D` |
| `majutsu-diff-more-context` | `+` | `+` |
| `majutsu-diff-less-context` | `=` | `-` |
| `majutsu-diff-default-context` | `0` | `0` |
| `majutsu-jump-to-diffstat-or-diff` (`local`) | `g d` | `j` |
| `majutsu-diff-visit-worktree-file` | `C-RET` | `C-RET` |
| `majutsu-diff-visit-file-other-window` | `C-x 4 RET` | `C-x 4 RET` |
| `majutsu-goto-working-copy` (`local`) | `.` | |
| `majutsu-describe` | `c` | `c` |
| `majutsu-commit` | `C` | `C` |
| `majutsu-new` | `o`, `O` | `o` |
| `majutsu-new-after` | `A` | `A` |
| `majutsu-new-before` | `I` | `B` |
| `majutsu-edit` | `e` | `e` |
| `majutsu-abandon` | `x` | `k` |
| `majutsu-undo` | `u` | `C-/` |
| `majutsu-redo` | `C-r` | `C-?` |
| `majutsu-ignore` | `i` | |
| `majutsu-restore` | `R` | `R` |
| `majutsu-log-options` (`local`, menu) | `L` | `L` |
| `section-toggle`, `section-show`, `section-hide`, `section-show-children`, `section-hide-children` (`vc`'s) | `z a`, `z o`, `z c`, `z R`, `z M` | |

In `majutsu-op-log/normal` and `/emacs`: `u` `majutsu-op-log-restore-at-point`, `r`
`majutsu-op-log-revert-at-point`.

Menus (keys in `jj/normal` / `jj/emacs`):

| Menu | Keys | Arguments | Suffixes |
|---|---|---|---|
| `majutsu-rebase` | `r` / `r` | `-ke --skip-emptied`, `-kd --keep-divergent`, `-p --simplify-parents`, `-I --ignore-immutable` | `s` `majutsu-rebase-source`, `r` `majutsu-rebase-revision`, `b` `majutsu-rebase-branch` |
| `majutsu-squash` | `s` / `s` | `-k --keep-emptied`, `-u --use-destination-message`, `-I --ignore-immutable` | `s` `majutsu-squash-into-parent`, `t` `majutsu-squash-into` |
| `majutsu-split` | `S` / `S` | `-p --parallel`, `-I --ignore-immutable` | `s` `majutsu-split-files` |
| `majutsu-absorb` | `a` / `a` | `-I --ignore-immutable` | `a` `majutsu-absorb-execute` |
| `majutsu-bookmark` | `b` / `b` | | `c` create, `s` set, `m` move, `M` move-allow-backwards, `r` rename, `t` track, `u` untrack, `d` delete, `f` forget (`majutsu-bookmark-*`) |
| `majutsu-git-push-transient` | `P` / `P` | `=r --remote=`, `-b --bookmark=`, `-c --change=`, `-a --all`, `-t --tracked`, `-D --deleted`, `-E --allow-empty-description`, `-P --allow-private`, `-y --dry-run` | `p` `majutsu-git-push` |
| `majutsu-git-fetch-transient` | `f`, `F` / `f` | `=r --remote=`, `-b --branch=`, `-t --tracked`, `-A --all-remotes` | `f` `majutsu-git-fetch` |
| `majutsu-git` | none | | `p` push menu, `f` fetch menu |
| `majutsu-operation` | `X` / `X` | | `l` `majutsu-op-log`, `u` undo, `r` redo, `R` `majutsu-op-restore`, `V` `majutsu-op-revert` |
| `majutsu-log-options` | `L` / `L` | `-r --revisions=`, `-n --limit=` | `g` `majutsu-log-apply-options` |
| `majutsu-diff-transient` | `D` / `D` | `-- ` (files, `a,b`), `-b --ignore-space-change`, `-w --ignore-all-space`, `-U --context=`, `-s --stat` | `d` `majutsu-diff`, `r` `majutsu-diff-range`, `w` `majutsu-diff-working-copy`, `i` `majutsu-interdiff`, `v` `majutsu-evolog`, `g` `majutsu-diff-refresh`, `t` `majutsu-diff-toggle-refine-hunk`, `+`, `=`, `0` the context |
| `majutsu-dispatch` | `?` / `?` | | `x` abandon, `b` bookmark, `c` describe, `C` commit, `d` diff, `v` evolog, `e` edit, `G` git, `L` log options, `o` new, `r` rebase, `R` restore, `s` squash, `S` split, `a` absorb, `y` duplicate, `X` operation, `u` undo, `C-r` redo, `1` resolve-ours, `2` resolve-theirs, `g` `edom-vc-refresh`, `` ` `` `edom-vc-process-buffer` |

Commands with no key besides the menus: `majutsu-log`, `majutsu-squash-into`,
`majutsu-split-files`, `majutsu-bookmark-*`, `majutsu-git-push`, `majutsu-git-fetch`,
`majutsu-absorb-execute`, `majutsu-squash-into-parent`, `majutsu-duplicate`,
`majutsu-op-log`, `majutsu-op-restore`, `majutsu-op-revert`, `majutsu-evolog`,
`majutsu-resolve-ours`, `majutsu-resolve-theirs`, `majutsu-log-apply-options`,
`majutsu-diff-range`, `majutsu-diff-working-copy`, `majutsu-interdiff`,
`majutsu-diff-refresh`, `majutsu-diff-toggle-refine-hunk` (`local`),
`majutsu-dispatch-global` (`local`), and the three rebase commands. The example
configuration binds `SPC g j` (`majutsu-log`) and `SPC g J` (`majutsu-dispatch-global`).

Functions of the registry (edom decision 0184): `edom-majutsu-root`,
`edom-majutsu-change-at-point`, `edom-majutsu-bookmarks` (R31 to R33). majutsu.el's own
function names are not settled, so they are the package's own (design §8.7).

### majutsu's options and hooks

The audit of step 11 of edom's package model (2026-11-30): majutsu.el's user options and
hooks, and what this package does about each. majutsu.el is young and its names still move
(as its diff commands', above); a row names the option where its name is documented and
otherwise its role. **Provided** names edom's equivalent; **hard-coded** says what the
package does instead, on purpose; **out** says why there is nothing. No upstream option or
hook is mapped onto the package's (the manifest's feature, design §8.7): the refinement
setting is edom's, after magit's, and the package runs no hooks of its own.

| Option or hook | Status | What edom does, or why not |
|---|---|---|
| `majutsu-mode-hook`, `majutsu-log-mode-hook`, `majutsu-diff-mode-hook`, `majutsu-op-log-mode-hook`, `majutsu-op-diff-mode-hook`, `majutsu-evolog-mode-hook` | provided | the core runs each major mode's `MODE-hook` (`run-mode-hooks`); the modes are this package's (section 3) |
| the refinement of a diff's changed words | provided | `edom-majutsu-diff-refine-hunk`, after magit's `magit-diff-refine-hunk` ([`vc.md#R71`](vc.md)) |
| the jj program run (majutsu's executable option) | hard-coded | `jj` from the project's environment through vc ([`vc.md`](vc.md) R10); a program a package runs is named in its manifest |
| the log's revset, limit and template | hard-coded | jj's default revset and 1000 changes unless the log menu sets `-r` or `-n` (R9, R14); one template, fields as in R2 |
| the window a buffer is shown in | hard-coded | the selected window ([`vc.md`](vc.md) R1) |
| questions before abandoning, undoing, deleting and forgetting | hard-coded | they always ask (R6); pushing never does |
| hooks run after a jj command or a refresh | out | a view is read by vc's jobs and drawn when they end ([`vc.md`](vc.md) R11); no hook runs around it yet |
| the describe and commit message buffer's mode and hooks | hard-coded | vc's message buffer, in `text-mode` ([`vc.md`](vc.md) R17); `text-mode-hook` runs in it |
| the keys of majutsu-evil | hard-coded | the keys of section 3, in `jj/normal`, on whenever evil is |
| choosing a destination in the log (rebase, squash) | hard-coded | the log waits for the owner's pick (R7, R11, R18) |

Totals: 2 provided, 7 hard-coded, 1 out (rows; the functions of R31 to R33 besides).

Services provided: `vc-status-command` (`majutsu-log` for a jj head), `FocusLayer` (`jj`
in jj views, `majutsu-op-log` in the operation log).

## 4. Behaviour

### Views

- **R1.** `majutsu-log` MUST open the `JjLog` view of the nearest directory with `.jj`
  above the buffer's; outside one, fail with `vc-error` `Not inside a jj repository: DIR`.
  `majutsu-dispatch-global` opens that log first when the buffer is not a jj view, then
  opens `majutsu-dispatch` over it.
- **R2.** Reading the log MUST run `jj log -T LOG_TEMPLATE` with the view's arguments (the
  log menu's `-r`/`-n`), `jj diff --git -r @`, and, each allowed to fail,
  `jj op log -n 1 --no-graph -T description.first_line()`, the bookmark list (`jj bookmark
  list --all-remotes -T ...`) and the working copy's conflicts (`jj log -r @ --no-graph -T
  ...` over `conflicted_files()`: each path as JSON, its sides and its deletions, described
  as `jj resolve --list` describes them, `2-sided conflict including 1 deletion`; not that
  list, whose padded columns cannot say where a path with spaces ends). The log shows `Last operation: OP`
  when known, the graph of changes with their ids, bookmarks and descriptions, then the
  working copy's changes by file with their diffs folded, then `Unresolved conflicts (N)`
  with each conflicted file when there are any. Point MUST first go to the working copy.
- **R3.** A change's diff MUST run `jj log --no-graph -r REV -T DETAIL_TEMPLATE` and
  `jj diff --git -r REV`. The operation log, an operation (`jj op show --patch`) and a
  change's evolution (`jj evolog`) are read likewise.
- **R4.** Template output MUST be read as U+001F-separated fields with JSON strings and
  lists; a log line keeps its graph prefix.

### Acting on changes

- **R5.** Each command MUST run the `jj` command its doc names on the change at point
  through `vc_act` ([`vc.md#R13`](vc.md)): `describe` and `commit` open a message buffer
  ([`vc.md#R16`](vc.md)); `new` (`jj new REV`), `new-after` (`-A`), `new-before` (`-B`),
  `edit`, `duplicate`, `absorb --from`, `squash -r` (into parent), `split` with the files,
  `resolve --tool :ours|:theirs`, the bookmark commands, `git push` and `git fetch` with
  their menus' arguments.
- **R6.** These MUST ask first: `majutsu-abandon` (`Abandon change ID?`), `majutsu-undo`
  (`Undo the last operation (OP)?`, or `Undo the last operation?`), `majutsu-restore`
  (`Undo the changes to FILE in ID?` / `Undo every change in ID?`), the operation restore and
  revert (`Restore the repository to operation ID?`, `Revert operation ID?`),
  `majutsu-bookmark-delete` (`Delete bookmark NAME?`), `majutsu-bookmark-forget`
  (`Forget bookmark NAME?`). `majutsu-git-push` MUST NOT ask.
- **R7.** A rebase command (`-s`, `-r`, `-b`) and `majutsu-squash-into` MUST start a waiting
  operation on the change at point; then `RET` on a change does it onto that change (`-o`
  for rebase, `--into` for squash), `A` after it (`-A`), `I` (`B` with evil off) before it
  (`-B`); `q` leaves it ([`vc.md#R6`](vc.md)).
- **R8.** `majutsu-ignore` MUST read a pattern, starting with the file at point, and append
  it to `.gitignore` at the workspace root (written atomically through the broker), or say
  `Already ignored: PATTERN` when a line already is it.
- **R9.** `majutsu-log-apply-options` MUST read the log again with the log menu's arguments;
  outside a jj log, `vc-error` `Not a jj log`.

### Lifecycle

- **R10.** Disabling MUST remove the porcelain and the commands; `vc` then MAY be disabled.

### Settled cases

- **R11.** The "before" destination of a waiting operation (R7) is `I` in normal state and
  `B` with evil off, as `majutsu-new-before`'s keys; the rebase commands' docs MUST say both,
  and the message a rebase command leaves MUST name the key of the state it was run in:
  `Rebase MODE REV: RET on the destination (A after, I before; q leaves)`, with `B` for `I`
  when evil is off.
- **R12.** The package is `majutsu` (decision 0138), as VC-0013 (revised) says; `vc`'s
  missing-porcelain message MUST name it: `No package reads this buffer: enable majutsu
  (package-enable)` (it said `jj`).

### Bounds, names and order

- **R13.** A path MUST be given to jj as a quoted fileset string, `file:"PATH"` with `\`
  and `"` escaped as `\\` and `\"` (split, absorb, restore, resolve), so a path with spaces,
  `|`, `&`, `~`, `(`, `)`, `:` or quotes names that file and no other.
- **R14.** When the log menu sets no limit, the log MUST be read with `--limit=1000`; when
  1000 changes were read the log ends with the line `(limited to 1000 changes; L sets the
  limit)`. The operation log is read with `-n 64` (R3). A change's evolution is bounded only
  by [`vc.md#R31`](vc.md).
- **R15.** `majutsu-undo`'s question MUST name only the operation it will undo: `(OP)` is
  given only when no job has run in the repository since the read that found OP; otherwise
  it asks `Undo the last operation?`. A `jj` or `git` running or waiting to (any job,
  including the read after a change) counts as having run.
- **R16.** An answer naming a bookmark, a remote bookmark, an operation or a file that
  starts with `-` MUST be refused with `vc-error` `Not a name: ANSWER`; no answer is passed
  to jj where it could be read as an option.
- **R17.** Commands MUST name the change at point by its change id, or by its commit id when
  the change is divergent (its change id names several); a line of a change's evolution
  names its commit.
- **R18.** A waiting operation (R7) MUST survive reads of the log and end only with a
  destination, `q`, or the view's removal; while one waits, `RET` never opens a change.
- **R19.** In the operation log `x` MUST fail with `vc-error` `Not a change`, `u` and `r`
  restore and revert the operation at point after asking (R6), and `RET` shows it; with no
  operation at point `u` and `r` fail with `vc-error` `Point is not on an operation`.
- **R20.** `majutsu-ignore` (R8) settles D3: it runs no program and so needs no trust; it
  writes only `WORKSPACE/.gitignore`, never through a link ([`vc.md#R51`](vc.md)), reads it
  with a 1 MiB limit ([`vc.md#R34`](vc.md)), and refuses a pattern with a newline with
  `vc-error` `A pattern is one line`. A `.gitignore` that is a link is refused with
  `vc-error` `Not written: PATH is a link`; one that cannot be read (too large, not
  readable; not a missing one) with `file-error` `Could not read PATH: MESSAGE`, and is not
  written. In a workspace on a host it is read and written there
  ([remote-files R202](../platform/remote-files.md#R202)), the failure said in the echo
  area once the host answers.

### What the owner saw is what is acted on

- **R21.** With an operation waiting (R7), `RET`, `A` and `I` (`B`) with point on no change
  (a heading, the working copy's files, the conflicts, a blank line) MUST fail with
  `vc-error` `Not a change` and leave the operation waiting; they never fall back to the
  working copy `@`.
- **R22.** `majutsu-describe` MUST describe the change its buffer was opened for: the
  message buffer's action names that change by the id the read printed (R17's id, the
  `Change ID:` line), never `@`, so finishing after the working copy moved (`o`, `e`, a
  terminal's `jj new`) describes the change shown. `majutsu-commit` commits the working copy
  as it is when finished, as `jj commit` does, and its buffer says the change id it was
  opened on.
- **R23.** When `majutsu-undo`'s question names an operation (R15), a yes MUST undo that
  operation and no other: the job is `jj op revert OP` (or the installed jj's equivalent)
  with the operation's id the read printed, so an operation made between the question and
  the job (a read's snapshot of files saved since, a job queued before) is not the one
  undone. With no operation named, `jj undo` is run as now.

### Diffs (decision 0171, VC-0023)

majutsu.el's own diff commands are not followed here (its names are not settled); the names
are majutsu's prefix on magit's, and the keys magit's with evil-collection's changes. What
the diff buffers share with magit's is [`vc.md`](vc.md) R66 to R73.

- **R24.** `D` MUST open the diff menu (`majutsu-diff-transient`) over a jj view with the
  arguments of the diff shown (in a change's diff or a comparison), else those remembered
  for the repository: a suffix run from the menu remembers the menu's values for the
  repository for the session; a diff command run otherwise uses the remembered ones, and a
  repository with none `--stat`. `g` (`majutsu-diff-refresh`) reads the diff shown again
  with the menu's values (outside a change's diff or a comparison, `vc-error` `Not a buffer
  of diffs`).
- **R25.** `d` (`majutsu-diff`) MUST show, by the first that applies: with the region over
  two changes or more in the log (read before visual state is left), `jj diff --from
  OLDEST --to NEWEST` of them (the newest first in the log); in a comparison, it again with
  the menu's arguments; else the change at point (or the working copy), as before.
- **R26.** `D r` (`majutsu-diff-range`) MUST read `Diff from: ` (starting with the change at
  point) and `Diff to: ` (starting with `@`), completing `@`, `@-`, `trunk()`, the 64 most
  recent changes' shortest ids with their descriptions and the local bookmarks, read by a
  job first and asked only while the owner is still in the buffer and no other question is
  open; then `jj diff --git --from=FROM --to=TO`. `D i` (`majutsu-interdiff`) reads the
  same and runs `jj interdiff --git --from=FROM --to=TO`. `D w`
  (`majutsu-diff-working-copy`) reads one revision and compares it with `@`. With the
  region over two changes, `r` and `i` take them and ask nothing. Each is a `JjCompare`
  view in the repository's `majutsu-diff:` buffer, whose first line is `Changes from FROM
  to TO` or `Interdiff from FROM to TO` (with ` in FILESETS` when limited), cleaned and cut
  at 400 characters.
- **R27.** Of the menu's arguments only `--context=N` (N a whole number at most 10,000),
  `--ignore-all-space` and `--ignore-space-change` MUST reach jj; `--stat` is `vc`'s
  ([`vc.md#R68`](vc.md)); the files of `-- ` (`a,b`) MUST become quoted filesets (R13)
  after `--`. Diffs are always read with `--git` (no diff tool runs, §7).
- **R28.** A revision read by R26 MUST be one line with no control character and at most
  1,024 characters, and is given as `--from=`/`--to=`'s value; one starting with `-` is
  refused with `vc-error` `Not a name: REV` (R16), one too long with `vc-error` `A revision
  is at most 1024 characters`, one with a control character with `vc-error` `Not a
  revision: REV`, and an empty one with `bad-input` `Nothing given`.
- **R29.** A jj diff view's sides ([`vc.md#R66`](vc.md)) MUST be: a change's diff, `REV-`
  and `REV` (the working tree when the change is the working copy, which its read says);
  a comparison, FROM and TO (`@` the working tree); the log's working-copy changes, `@-`
  and the working tree; an interdiff, none (visiting the working tree's file). A
  revision's copy is read with `jj file show --revision=REV -- FILESET`.

### Hardening, seventh pass (2026-11-24)

- **R30.** *A file's name cannot write the diff.* No file name a change holds, whatever its
  characters (a line feed among them: git trees allow one and jj imports it), MUST make a
  jj diff view show a file, hunk or line that is not in the change, or take a file's lines
  for another's. A name jj prints unquoted with a line break in it MUST be shown as one
  file whose hunks are not shown (`(a name with a line break; jj diff shows it)`), not
  read line by line as `vc.md#R48` reads git's quoted output. majutsu applies no hunk, so
  what such a name can do is bounded to what is shown and visited (R47 of `vc.md` keeps
  visits in the repository); the rule is that it does not even do that.

### Functions (audit, 2026-11-30)

- **R31.** `edom-majutsu-root` MUST give the top of the jj workspace the current buffer is in
  (as R1 finds it) with a trailing `/`, or nil outside one.
- **R32.** `edom-majutsu-change-at-point` MUST give the change the commands of the current jj
  buffer act on (the change of point's line, a diff buffer's change, else `@`), and nil
  outside a jj buffer.
- **R33.** `edom-majutsu-bookmarks` MUST give the workspace's local bookmarks as the last read
  of its log found them; while none has been read in this session it MUST fail with
  `vc-error` `edom-majutsu-bookmarks: the log of REPO has not been read (majutsu-log reads
  it)`, and outside a workspace with `vc-error` `edom-majutsu-bookmarks: not inside a jj
  repository`. R31 to R33's functions MUST run no program, change nothing (`pure`), and
  refuse a non-nil argument with `bad-input` `NAME takes no arguments`.

## 5. State and persistence

The diff arguments per repository for the session, and the changes the region covered when
the diff menu opened (R24, R25); besides that, what `vc` keeps for its views. On disk it writes only `.gitignore`
(R8); every other change is made by `jj`.

## 6. Errors

| Kind | Message | When |
|---|---|---|
| `vc-error` | `Not inside a jj repository: DIR` | R1 |
| `vc-error` | `Not a jj log` | R9 |
| `vc-error` | jj's message ([`vc.md#R11`](vc.md)) | any job |
| `vc-error` | `Not a change`, `Point is not on an operation` | R19, R21 |
| `vc-error` | `There are no bookmarks`, `No conflicted file at point` | bookmark commands, `1`/`2` |
| `vc-error` | `Not a name: ANSWER`, `A pattern is one line`, `Not written: PATH is a link` | R16, R20 |
| `vc-error` | `A revision is at most 1024 characters`, `Not a revision: REV`, `Not a buffer of diffs`; `bad-input` `Nothing given` | R24, R28 |
| `file-error` | `Could not read PATH: MESSAGE` | R20 |
| `bad-input` | an empty answer: `No bookmark name given`, `No files given`, `Empty ignore pattern`, `No operation given`, `No bookmark given`, `No name given` | the prompts |
| `vc-error` | `edom-majutsu-bookmarks: the log of REPO has not been read (majutsu-log reads it)`, `edom-majutsu-bookmarks: not inside a jj repository` | R33 |
| `bad-input` | `NAME takes no arguments` | R33 |

## 7. Security

All of [`vc.md#7-security`](vc.md#7-security). Destructive commands ask (R6); pushing does
not, as magit's `P p` does not.

A trusted jj repository's configuration (`.jj/repo/config.toml`) may name programs (a
signing backend, `fix` tools, `ui.diff.tool`); trust consents to them, and the views ask for
diffs with `--git`, so no diff tool runs to read one. Untrusted, nothing runs
([`vc.md#R9`](vc.md)). What a repository's names and paths can do is bounded: a path cannot
select other files (R13) or leave the workspace ([`vc.md#R47`](vc.md)); a name is never
an option (R16); `.gitignore` cannot redirect the write (R20).

## 8. Performance

None beyond [`vc.md#8-performance`](vc.md#8-performance).

## 9. Conformance

Tests are in this crate: `tests/majutsu_views.rs` (V, moved from vc's
tests), `tests/majutsu_menus.rs` (M) and `tests/majutsu.rs`
(J); unit tests in `src/` (U).

| Rule | Test |
|---|---|
| R1 | V `the_jj_log_shows_changes_and_the_working_copy`; outside a repository: V `a_failing_or_missing_jj_says_why` |
| R2 | V `the_jj_log_shows_changes_and_the_working_copy`; J `a_conflicted_path_is_read_whole` |
| R3 | M `jj_absorb_op_log_bookmarks_and_split_on_a_real_repository`; U `jj_more.rs::tests::operations_and_evolution_are_read` |
| R4 | U `jj.rs::tests::json_strings_and_lists_are_read`, `jj.rs::tests::log_lines_are_read_with_their_graph`, `jj_more.rs::tests::conflicts_are_listed_by_file` |
| R5 | V `jj_commands_act_on_the_change_at_point`, `the_jj_porcelain_works_on_a_real_repository`; M `jj_absorb_op_log_bookmarks_and_split_on_a_real_repository`, `jj_conflicts_rebase_options_and_dispatch_on_a_real_repository` |
| R6 | V `jj_commands_act_on_the_change_at_point` (abandon, undo); others unchecked individually |
| R7 | V `jj_commands_act_on_the_change_at_point`; M `jj_conflicts_rebase_options_and_dispatch_on_a_real_repository` |
| R8 | J `ignore_appends_one_line_and_never_replaces_what_it_could_not_read` |
| R9 | M `jj_conflicts_rebase_options_and_dispatch_on_a_real_repository` (log options) |
| R10 | V `the_vc_packages_can_be_disabled_and_the_mode_line_shows_no_branch` |
| R11 | V `jj_commands_act_on_the_change_at_point` |
| R12 | V `a_jj_view_without_its_porcelain_names_majutsu` |
| R13 | J `a_path_is_given_to_jj_as_a_quoted_fileset`; U `jj.rs::tests::a_path_is_a_quoted_fileset_naming_it_alone` |
| R14 | J `the_log_is_read_with_a_limit_of_its_own`; U `jj.rs::tests::the_log_is_limited_unless_the_menu_sets_a_limit` |
| R15 | J `undo_names_the_operation_only_when_nothing_ran_since_it_was_read` |
| R16 | J `an_answer_starting_with_a_dash_is_not_a_name`; U `jj.rs::tests::an_answer_that_looks_like_an_option_is_not_a_name` |
| R17 | U `jj.rs::tests::log_lines_are_read_with_their_graph` (divergent by commit) |
| R18 | V `jj_commands_act_on_the_change_at_point` (in part) |
| R19 | unchecked |
| R20 | J `ignore_appends_one_line_and_never_replaces_what_it_could_not_read` (the limit, the append); the link and the newline unchecked (MemFs has no links; keys put no line break in an answer) |
| R24 | D `majutsus_diffs_on_a_real_repository` (the menu, `g` through `+`); remembering across buffers unchecked for jj (magit's: magit R40) |
| R25 | D `majutsus_diffs_on_a_real_repository` |
| R26 | D `majutsus_diffs_on_a_real_repository` (`r`, `i`, `w`) |
| R27 | U `diff.rs::tests::only_known_arguments_reach_jj_and_paths_are_filesets` |
| R28 | U `diff.rs::tests::revisions_read_are_one_line_and_never_options`; D `majutsus_diffs_on_a_real_repository` |
| R29 | U `diff.rs::tests::a_comparison_names_its_sides`; D `majutsus_diffs_on_a_real_repository` (a change's removed line) |
| R30 | unchecked (seventh pass, 2026-11-24) |
| R31 | V `majutsu_functions_answer_from_the_workspace_and_the_log` |
| R32 | V `majutsu_functions_answer_from_the_workspace_and_the_log` |
| R33 | V `majutsu_functions_answer_from_the_workspace_and_the_log` |

D is `tests/majutsu_diffs.rs`.

| R21, R22, R23 | untested (third pass) |

Unchecked: most questions of R6; R19; R21, R22, R23; in part R18 and R20 (the link and the
newline).

### Tests to tag

- `tests/majutsu_views.rs::the_jj_log_shows_changes_and_the_working_copy`: R1, R2.
- `tests/majutsu_views.rs::jj_commands_act_on_the_change_at_point` (tagged R7, R11): R5, R6, R18.
- `tests/majutsu_views.rs::a_failing_or_missing_jj_says_why`: R1.
- `tests/majutsu_views.rs::the_jj_porcelain_works_on_a_real_repository`: R5.
- `tests/majutsu_views.rs::the_vc_packages_can_be_disabled_and_the_mode_line_shows_no_branch`: R10.
- `tests/majutsu_menus.rs::jj_
absorb_op_log_bookmarks_and_split_on_a_real_repository`: R3, R5.
- `tests/majutsu_menus.rs::jj_
conflicts_rebase_options_and_dispatch_on_a_real_repository`: R5, R7, R9.
- `src/jj_more.rs::tests::conflicts_are_listed_by_file` (tagged R4): R2.

## 10. Divergences

Resolved on branch `package-fixes-wgrep-majutsu` (VC-0022):

- **D3.** Settled by R20 (no trust needed).
- **D4** (fixed). R13: filesets were written `file:PATH` unquoted, so `R` on `a|b` restored
  `a` and `b`. Every path is now `jj::fileset`'s quoted string (split, absorb, restore,
  resolve), and the file at point is one path for `split` (it was split at spaces):
  `a_path_is_given_to_jj_as_a_quoted_fileset`.
- **D5** (fixed). R14: the log is read with `--limit=1000` unless the log menu sets a limit,
  and ends with R14's line when 1000 changes came: `the_log_is_read_with_a_limit_of_its_own`,
  `the_log_is_limited_unless_the_menu_sets_a_limit`. When the menu's own limit is 1000 the
  line is shown too (the view's read does not know whose limit it was); harmless.
- **D6** (fixed). R15: the question names the operation only while no `jj` or `git` runs or
  waits (`vc_busy`, which covers the read after a change):
  `undo_names_the_operation_only_when_nothing_ran_since_it_was_read`. A job in another
  repository also counts, so the question is sometimes plainer than it need be.
- **D7** (fixed). R16: bookmark, remote bookmark, rename (both names), operation and split
  file answers starting with `-` are refused with `Not a name: ANSWER`:
  `an_answer_starting_with_a_dash_is_not_a_name`.
- **D8** (fixed in majutsu). R20: a `.gitignore` that is a link is refused before the write,
  the read is held to 1 MiB, an unreadable file is no longer taken for an empty one (it was
  `unwrap_or_default`, so the write replaced it with the one pattern), and a pattern with a
  line break is refused: `ignore_appends_one_line_and_never_replaces_what_it_could_not_read`.
  The link check is majutsu's own (`is_symlink` before `write_atomic`); `write_atomic`
  itself following links is `vc`'s ([`vc.md#R51`](vc.md)).

Found in the third pass (2026-11-21); the rules stand, the code is to follow:

- **D9 and D10: resolved on 2026-11-22 (branch `data-and-packages`), untested.** D9 (R21):
  `finish_pending` refuses a line that shows no change (`No change on this line: ...`)
  instead of taking `@`. D10 (R22): the describe buffer's action names the change id the
  read printed (`change_id.short(12)`), not the revision asked with, so finishing describes
  that change and a later `@` does not reuse its buffer. D11 is left. The texts as found:
- **D9 (R21).** `finish_pending` takes its destination from `rev_at_point`
  (`src/jj.rs:598`), which in a log with no change at point returns `@`
  (`:546-556`): `RET` on a heading or a file line rebases or squashes onto the working copy.
- **D10 (R22).** `describe` puts the revision it was asked with in the action
  (`MessageAction::JjDescribe { rev: rev.clone() }`, `src/jj.rs:670`),
  and that is `@` whenever point is on no change (`:546-556`); the buffer shows the id the read
  printed but finishing describes whatever `@` is then. A message buffer of `JjDescribe
  { rev: "@" }` is also reused (vc R16) for a later `@`, with the earlier change's id in it.
- **D11 (R23).** `majutsu-undo` runs `jj undo` (`src/jj.rs:1150`), which
  undoes the operation that is last when it runs; R15's check is made when the question is
  asked (`:1146-1148`), not when the job runs, and the question names the operation by its
  description, not its id (`last_op` is `description.first_line()`, `:364-370`).

Found in the seventh pass of 2026-11-24, by reading the diff views' code (decision 0171):

- **D12 (R30; unsure).** majutsu reads `jj diff --git` with git's parser
  (`src/diff.rs:168`, `packages/vc/src/diff.rs:103-191`), which relies on
  git quoting a name that holds a line break (vc R48); whether every jj release quotes
  such names in `--git` output has not been checked, and no test gives jj one. If jj does
  not, a name `x\n@@ -1 +1 @@\n+...` makes hunks of its own in the view. Not serious: no
  hunk of a jj view is applied, and visits keep R47. Round 7 (2026-11-24) left it open:
  jj's quoting has still not been checked. vc R77 now takes a path from a `diff --git`
  line only when it splits evenly or is quoted, which narrows what such a name does but
  does not close it (VC-0024).
- **D13 (vc R78).** Resolved (round 7, 2026-11-24, VC-0024): with vc D33: a copy is shown from its buffer
  only for a full commit id; a change id, `@` or `REV-` is read again into the same
  buffer. Tested through git (`packages/vc/tests/vc_diffs.rs::a_copy_of_head_is_read_again_after_a_commit_on_a_real_repository`);
  jj's names take the same path. As found: A change's copy is kept by the revision's text (`REV-`, a change id,
  `@`; `packages/vc/src/diffview.rs:567-573`), and a change's id names a new commit each
  time it is rewritten, so `RET` on a removed line after `jj squash` or `jj describe` shows
  the parent's text from before (vc D33).

### Eighth pass (2026-11-24)

- **D14 (R20, vc R81; low).** Resolved in part (round 8, 2026-11-24) with vc D36: the
  bytes are kept. Left: a host's `.gitignore` is still written with no precondition. As
  found: The ignore command's `.gitignore`, here and on a host, is
  decoded lossily and written back whole (vc D36): a file with bytes that are not UTF-8
  gets U+FFFD in their place. A host's `.gitignore` is also read and written back with no
  precondition (`remote_write_file`, `src/jj.rs:930-972`), so an edit to
  it saved between the two (the owner's own buffer of it, on a slow link) is lost; here
  the window is the time between a read and a write on the editor's thread.

### Ninth pass (2026-11-24)

D14 was checked against the code: the bytes are kept (`ignore_appended`,
`src/jj.rs:926-942`; test
`tests/majutsu.rs::ignore_keeps_the_bytes_it_did_not_change`, through
the real command), and a host's `.gitignore` is still written with no precondition
(`ignore_remote`, `:945-977`), so D14 stays open in that part. Nothing new was found.
