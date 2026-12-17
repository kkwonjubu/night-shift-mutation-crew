# night-shift-mutation-crew

This crew helps Rust maintainers add tests for bugs their current tests miss.
Omega runs the crew and reviews tests. Tirion writes them. A mutation run checks
whether each test catches the changed code.

In **run20b**, on commit `138ae9a` on 2026-12-17, the crew ran for 57 minutes
with no human input. It attempted 20 mutants and killed 20: 19 on the first
attempt and 1 on the second. The reviewer accepted 18 tests and rejected 2.
Tirion used about $1.01 of models, mostly covered by a subscription, with about
$0.02 estimated billed. Omega used 45,623 tokens.

The workload was `fd`. It had 99 surviving mutants, of which 76 compiled on the
macOS machine used. The run took the first 20 of those 76. This is one run.
Reviewer decisions can differ between runs.

## How it works

- **Probe:** Omega runs the crew to find which surviving mutants compile.
- **Brief:** Omega describes the changed behavior to test.
- **Write:** Tirion writes a test in an isolated copy.
- **Judge:** The crew runs the test and uses cargo-mutants to decide whether it
  kills the mutant. A test is not accepted without this proof; a plausible test
  may still miss the mutation or fail for another reason.
- **Review:** Omega reviews the test. A flagged test is not accepted on that
  attempt.
- **Integrate:** The crew records accepted tests. It can also commit them on
  branches and open pull requests.

Commits `51d6d03` and `84b8334` added review severity and reasons after
run20b. A test that kills the mutant but is flagged gets another attempt with
those reasons. A malformed rejection still counts as a rejection. Run20b was
measured before this change, so its numbers do not include this retry.

## What happens when something breaks

- **Kill and resume:** After `kill -9` of the crew process, restart the script
  with the same run ID and configuration; completed work is retained, but
  independently killed workers can leave uncertain outcomes.
- **Orphans:** On resume, recorded orphan processes are checked before cleanup;
  an unverifiable process is left alone.
- **Preflight:** Required tools are checked before model calls; wrapper checks
  can fail before the crew writes a report.
- **Low disk:** The crew cleans terminal copies and checks free space again
  before stopping the next task.
- **Budget:** The Omega budget counts positive provider costs or conservative
  estimates and stops further Omega calls and new tasks. An optional Tirion
  estimated billed budget stops new tasks and second attempts. Neither is a billing guarantee.
- **STOP file:** Create `agents/runs/<run>/STOP` to stop before the next task;
  remove it before resuming.

See `agents/NOTES.md` for recovery limits and budget accounting.

## How to run a night shift

Install Node.js, npm, Rust and Cargo, `cargo-mutants`, and Tirion. Prepare a
cargo-mutants outcomes file. Git integration needs a clean integration worktree;
pushing and opening pull requests also needs authenticated Git and `gh`.
For our runs, update checks and self-update were turned off (`TIRION_DISABLE_UPDATE_CHECK=1`, `TIRION_DISABLE_SELF_UPDATE=1`) to keep the Tirion version fixed, and the launcher records the version at the start and the end.

Set these environment variables, then run `sh scripts/run-shift.sh`:

- `OMEGA_OPENROUTER_API_KEY`: OpenRouter key, provided only in the environment.
- `NS_RUN_ID`: unique run ID, starting with a letter or digit and containing
  only letters, digits, `_` or `-`.
- `NS_WORKLOAD_DIR`, `NS_OUTCOMES`: workload directory and mutants outcomes file
  for a single target. Alternatively, set `NS_TARGETS` to the absolute path of an ordered JSON array of
  targets: `{ "name", "workload", "path", "outcomes", "seed_target"?,
  "features"?, "writer_notes"? }`. Names are unique letters, digits or hyphens;
  `workload` is an absolute directory and `path` is its repository-relative
  destination without `..`. `outcomes`, `seed_target` and `writer_notes` follow
  their single-target variable rules. `features`, if present, is
  `{ "default": boolean, "list": ["feature-name"] }`. See `agents/NOTES.md`
  for discovery, resume and integration details.
- `TIRION_HOME`: Tirion configuration directory.
- `NS_PRIMARY_MODEL`, `NS_SECOND_MODEL`: distinct writer model IDs.
- `NS_PRIMARY_PROFILE`, `NS_SECOND_PROFILE`: Tirion profiles; alternatively,
  use `NS_BUILD_PROFILE` for both.
- `NS_OMEGA_MODEL`: OpenRouter review model ID, without `openrouter:`.
- `NS_TIRION_BINARY`: optional Tirion executable; otherwise found on PATH.
- `NS_TMP_ROOT`: optional absolute temporary root outside every Git repository.
  By default, the script creates a temporary directory and reuses it on resume.
- `NS_SEED_TARGET_DIR`: optional absolute path to a target directory built from
  the pristine workload. Otherwise, the script builds a seed in a temporary copy
  for single-target runs. With `NS_TARGETS`, it builds no seed; each target may
  specify its own `seed_target`.
- `NS_MIN_FREE_GIB`: optional minimum free GiB on the temporary-root volume
  before starting a task.
- `NS_MAX_TASKS`, `NS_TIMEOUT_MS`, `NS_MAX_MODEL_TOKENS`: optional task, call
  timeout and model token limits.
- `NS_WORK_MINUTES`: optional work-clock duration in minutes; the deadline is
  retained on resume and running tasks finish after it.
- `NS_OMEGA_BUDGET_USD`: Omega spending stop (default $6.50).
- `NS_TIRION_BUDGET_USD`: optional estimated billed Tirion budget; blocks the second writer when reached.
- `NS_PRIMARY_PLAN_LIMIT_USD`: optional subscription-covered spending reserve for the primary writer, per run.
- `NS_WRITER_NOTES`: optional absolute path to a regular, non-symlink text file
  of at most 4,000 characters, appended to the writer prompt. For fd, see
  `docs/writer-notes-fd.md`; for xh, see `docs/writer-notes-xh.md`.
- `NS_INTEGRATE=git`, `NS_INTEGRATION_REPO`, `NS_BASE_BRANCH`, `NS_PUSH=1`:
  optional Git integration and worktree, base branch, and combined-branch push/PR creation. Each target gets one machine-written, unmerged PR, updated every ten accepted tests and at the end; task branches stay local.

Each work copy gets its own clone of the seed target. Do not share a Cargo
target between copies: Cargo can reuse binaries from a different copy and give
false verdicts. The script removes inherited `CARGO_TARGET_DIR` from child
environments. It builds the agents and release `ns` binary as needed. The report,
events and log are in `agents/runs/<run>/`. The report separates recorded task
work, idle time, interruptions and start-up, and summarizes each target and the
reason the shift ended. Missing information is marked as not recorded. Report
timestamps default to UTC; `ns report --tz-offset-minutes` selects a fixed offset.

## Quality gate

SonarQube Cloud uses the built-in Sonar way quality gate, without changes.
PR #1 first failed with 1 bug, 8 vulnerabilities and 1 code smell. The issues
were fixed in `c691c82`, and the gate passed.

That fix also broke the child PATH: it missed cargo-mutants, so every real
verdict became Error. All fake-mode tests still passed. One real task exposed
the problem. Commit `507dbe2` fixed it and added a test that fails on the old
code.

On main at `138ae9a`, the gate passed. New-code coverage was 92.4%; overall
coverage was 88.3%. There were 0 bugs and 0 vulnerabilities.

### Analysis scope

SonarQube scans `crates`, `agents/src`, `workload/fd/src` and `workload/xh/src`
as source. It also includes `agents/test`, `workload/fd/tests` and
`workload/xh/tests` as test scope. The configuration excludes target,
node_modules and dist directories. fd's and xh's own CI files do not run in this
repository and are outside the scan. An earlier baseline included fd's CI files
and reported 4 vulnerabilities there. We did not fix those; they are simply not
scanned.

## Limits

Only one Rust workload has been tried. The measured run was on macOS. Longer
unattended runs have not yet been measured.

## Workload

`workload/fd/` is a snapshot of [sharkdp/fd](https://github.com/sharkdp/fd) at
commit `d5e5384` (dual-licensed MIT / Apache-2.0, licenses kept in that
directory). Nothing is sent to the upstream repository.

`workload/xh/` is a snapshot of [ducaale/xh](https://github.com/ducaale/xh) at
commit `086015df21125d3f06f22bc1aaf47bcbf886dcb8` (MIT, LICENSE kept in that
directory). Nothing is sent to the upstream repository. Surviving xh mutants are
called "not caught by the offline tests" because the default `online-tests`
feature is disabled: those tests call public servers.
