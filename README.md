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

- **Probe (Omega):** runs the crew to find which surviving mutants compile and
  hands the compiled list to the brief step.
- **Brief (Omega):** describes the changed behavior to test and hands it to the
  Tirion writer.
- **Tirion writer:** writes a candidate test in an isolated copy and hands it to
  the judge.
- **Judge (the crew):** runs the test and cargo-mutants to decide whether it
  kills the mutant. A test is not accepted without this proof; a plausible test
  may still miss the mutation or fail for another reason. A kill is handed to the
  reviewer.
- **Reviewer (Omega):** reviews the test and hands a flagged or unflagged verdict
  to the integrator.
- **Integrator (the crew):** records accepted tests and commits them on local
  branches, which a person reviews; the runs reported here stop there.
  `NS_PUSH=1` is an option to push the combined branch, open one machine-written,
  unmerged pull request per target, and hand each pushed commit to the gatekeeper.
- **SonarQube gatekeeper (Omega and the crew):** reads SonarQube's result for
  exactly the pushed commit. Issues in the crew's own files go back to the primary
  Tirion writer as a short fix brief; a passing quality gate on an unchanged head
  is the only thing that makes a pull request ready to merge.

The gatekeeper only reads SonarQube. It never changes the quality gate or the
analysis scope. Without `NS_MERGE_ON_GATE=1` a person merges; with it the crew
merges only with `--match-head-commit` set to the commit whose gate passed.

Commits `51d6d03` and `84b8334` added review severity and reasons after
run20b. A test that kills the mutant but is flagged gets another attempt with
those reasons. A malformed rejection still counts as a rejection. Run20b was
measured before this change, so its numbers do not include this retry.

## What happens when something breaks

- **Kill and resume:** After `kill -9` of the crew process, restart a real run
  with `scripts/run-shift.sh`, and a keyless run with the same `node
  dist/src/crew.js` command as in "Try the pull-the-plug test without keys";
  both need the same run ID and configuration. Completed work is retained, but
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
- **Tirion permissions:** With the default `allow-and-record` mode, Tirion may
  approve a request that would usually ask a person, such as a file grant
  outside its workspace; the morning report lists each such attempt under
  "Needs a human" with its Tirion session ID.
  `NS_TIRION_PERMISSION_MODE=fail-on-ask` refuses that request instead and ends
  the attempt. `NS_TIRION_SHELL_SANDBOX` (unset, `best-effort` or `required`) is
  passed as `--shell-sandbox`; `required` refuses a command the OS sandbox
  cannot confine instead of running it unconfined. Both settings are part of the
  run identity, and the report shows the mode and sandbox setting used.
- **STOP file:** Create `agents/runs/<run>/STOP` to stop before the next task;
  remove it before resuming.

See `agents/NOTES.md` for recovery limits and budget accounting.

## Try the pull-the-plug test without keys

`NS_FAKE=1` fakes the Omega model, Tirion and every `ns` answer, so the crew runs
offline with no key. It still copies the workload, creates a Git copy per
attempt, writes the same events and state files, and resumes the same way. It
shows the save-and-resume mechanics only: its tests are not real, and its
verdicts, costs and measurements say nothing about a mutant.

This path needs Node.js >= 22.18, npm and Cargo. It needs no API key, no Tirion
and no cargo-mutants.

From the repository root, build the agents and `ns`:

    cd agents
    npm ci --ignore-scripts
    npm run build
    cd ..
    cargo build --release -p ns

Start the crew from `agents/` and note the PID of the process you started:

    cd agents
    NS_FAKE=1 NS_RUN_ID=pull-the-plug-1 \
      NS_TMP_ROOT=/tmp/night-shift-pull-the-plug NS_FAKE_PAUSE_MS=60000 \
      node dist/src/crew.js & echo $!

`NS_RUN_ID` follows the rule under "How to run a night shift". `NS_TMP_ROOT` must
be absolute and outside every Git repository, and the restart needs the same
value. `NS_FAKE_PAUSE_MS` pauses the fake writer at the start of the second
task, `fake-mutant-2`, for that many milliseconds, which leaves time to stop the
crew. It is not part of the run identity, so a restart may drop it.

Watch `runs/pull-the-plug-1/night-shift.log` in `agents/`, or `events.jsonl` in
the same directory, until this line appears:

    ... writer <task id> pause fake writer waiting before mutation

Then `kill -9` the PID you noted, wait a few seconds, and start the same command
with the same environment again.

A worker runs in its own process group, so after the crew is killed a worker may
finish the step it was on and log it, and the restart takes that result instead
of running the step again. If the worker died too, the restart checks the
recorded process before signalling it, cleans up the orphan and runs that step
again in a fresh copy. Finished tasks are not started again at all.

The log shows the resume:

- `resume resuming existing run; completed checkpoints and durable results
  retained` from the supervisor.
- `resume checkpoint after_superstep; retained: input, brief; remaining steps
  may be re-run` for the interrupted task: the steps it already finished are
  kept.
- `resume resumed at <step> of <task>: checking durable result or re-running
  step` for each step the restart reaches. A step with a recorded result is not
  run a second time.
- `accepted.jsonl` keeps one line per accepted test, and a record that is
  already there is not appended again.

A direct run writes no morning report. When the restart finishes, run from the
repository root:

    target/release/ns report --run agents/runs/pull-the-plug-1

That writes `agents/runs/pull-the-plug-1/morning-report.md` and
`morning-report-details.md`. The summary counts
the restart in its "Recorded shift resumes" line, and it reports the combined
check, measurement and flake steps as not run, because this run has no Git
integration.

## How to run a night shift

Install Node.js >= 22.18 with npm, and Rust with Cargo. Then install
`cargo-mutants` and Tirion:

    cargo install --locked cargo-mutants
    curl -fsSL https://raw.githubusercontent.com/tirioncode/tirion/main/install.sh | sh

The Tirion desktop app from the Tirion site works too. Prepare a
cargo-mutants outcomes file. Git integration needs a clean integration worktree;
pushing and opening pull requests also needs authenticated Git and `gh`.
For our runs, update checks and self-update were turned off (`TIRION_DISABLE_UPDATE_CHECK=1`, `TIRION_DISABLE_SELF_UPDATE=1`) to keep the Tirion version fixed, and the launcher records the version at the start and the end.

Set these environment variables, then run `sh scripts/run-shift.sh`:

- `OMEGA_OPENROUTER_API_KEY`: OpenRouter key, provided only in the environment.
- `NS_RUN_ID`: unique run ID of at most 80 characters, starting with a letter or
  digit, then only letters, digits, `_` or `-`. This is the rule
  `scripts/run-shift.sh` enforces, and the stricter one to use. Started directly,
  `crew.js` also accepts `.` (not `..`) and up to 128 characters.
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
- `NS_WRITER_TIMEOUT_MS`: optional limit for one Tirion attempt (default
  1,500,000 ms, 25 minutes), separate from `NS_TIMEOUT_MS` and part of the run
  identity.
- `NS_VERIFY_ONLY=1`: for a finished run, run only the end-of-shift check,
  measurement and flake check again. It requires a matching `loop-end.json` and
  a matching verification-relevant configuration: run id, integration repository,
  base branch, and each target's name, path, workload, outcomes content, seed
  target and features. Writer notes, models, budgets and timeouts may differ; the
  summary says whether the full identity also matched. It records `verify_only`
  events and does not change task results, accepted records or the shift's times.
- `NS_WORK_MINUTES`: optional work-clock duration in minutes; the deadline is
  retained on resume and running tasks finish after it.
- `NS_OMEGA_BUDGET_USD`: Omega spending stop (default $6.50).
- `NS_TIRION_BUDGET_USD`: optional estimated billed Tirion budget; blocks the second writer when reached.
- `NS_PRIMARY_PLAN_LIMIT_USD`: optional subscription-covered spending reserve for the primary writer, per run.
- `NS_WRITER_NOTES`: optional absolute path to a regular, non-symlink text file
  of at most 4,000 characters, appended to the writer prompt. For fd, see
  `docs/writer-notes-fd.md`; for xh, see `docs/writer-notes-xh.md`.
- `NS_INTEGRATE=git`, `NS_INTEGRATION_REPO`, `NS_BASE_BRANCH`, `NS_PUSH=1`:
  optional Git integration and worktree, base branch, and combined-branch
  push. Accepted tests are committed on local branches, and task branches stay
  local. `NS_PUSH=1` is an option to push the combined branch and open one
  machine-written, unmerged PR per target, updated every ten accepted tests and
  at the end; the runs reported here did not use it. Without `NS_PUSH`, no push
  or PR is attempted.
- `NS_SONAR_PROJECT`, `NS_SONAR_HOST`, `NS_SONAR_WAIT_MINUTES`,
  `NS_SONAR_FIX_ROUNDS`, `NS_MERGE_ON_GATE`: optional SonarQube check of each
  pushed pull request. `NS_SONAR_PROJECT` is the project key and switches the
  check on; it requires `NS_PUSH=1` and `NS_INTEGRATE=git`. `NS_SONAR_HOST`
  defaults to `https://sonarcloud.io` and must be https. The crew waits up to
  `NS_SONAR_WAIT_MINUTES` (default 30) for an analysis of the pushed commit, then
  hands issues in its own files to the primary Tirion writer for a fix, at most
  `NS_SONAR_FIX_ROUNDS` rounds (default 2). Without `NS_MERGE_ON_GATE=1` a person
  merges. See `agents/NOTES.md` for the polling and resume behaviour.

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
The crew reads it and never changes it.
PR #1 first failed with 1 bug, 8 vulnerabilities and 1 code smell. The issues
were fixed in `c691c82`, and the gate passed.

That fix also broke the child PATH: it missed cargo-mutants, so every real
verdict became Error. All fake-mode tests still passed (see [Try the
pull-the-plug test without keys](#try-the-pull-the-plug-test-without-keys)). One
real task exposed the problem. Commit `507dbe2` fixed it and added a test that fails on the old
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

The first 6-hour run (`night1218`: 6 h 41 min, 87 tasks, 79 tests accepted, 0
failures) did **not** finish its end-of-shift verification. The combined `fd`
check passed 440 test names, but the accepted records stored bare names taken
from the diff while Cargo reported one task's tests as
`list_details_7f84418d::test_list_details_prefers_gnu_ls_7f84418d`. Exact
matching failed. One of that task's three names is cfg-gated and never ran on
this machine, so a diff name was not proof that the test ran. The crew then
tried to `git revert` the task's middle-of-branch commit; later commits changed
the same file, the revert conflicted, and the shared integration worktree was
left mid-revert. The `xh` target then failed with "Integration worktree is
dirty". Neither target got its measurement or flake check.

The fixes since then:

- Accepted names are the names that actually ran and passed in the task copy.
  Matching still accepts a passed name that equals an accepted name or ends with
  `::` plus it. The names taken from the diff remain in the record as
  `diff_test_names`, but they never stand in for proof that a test ran.
- Each target's check, measurement and flake check run in a fresh, crew-owned
  `git worktree` under the run's temporary root, never in the shared integration
  worktree. The worktree is removed afterwards; one target's failure cannot
  block another.
- A revert that conflicts is aborted and the commit is recorded as `isolated`.
  The branch is rebuilt from the base in a fresh worktree by replaying its
  commits in order; a commit that does not apply is skipped and recorded as
  `combined_replay_skip`. Measurement and the flake check then run on the best
  verified branch. Only a missing toolchain, STOP or a disk stop may skip them.
- `NS_VERIFY_ONLY=1` re-runs only the end-of-shift verification (check, measure,
  flake) for a finished run. It requires `loop-end.json` and a matching
  verification-relevant configuration: run id, integration repository, base
  branch, and each target's name, path, workload, outcomes content, seed target
  and features. Writer notes, models, budgets and timeouts may differ; the report
  says whether the full identity also matched. It records `verify_only` events
  with their own start and end time and labels the report "verified after the
  shift". It does not change task results, accepted records or the shift's start
  and finish times.
- The morning report is split into `morning-report.md` (a one-page summary) and
  `morning-report-details.md` (everything else). Permissions are grouped in the
  summary by capability and a short command shape, with approval bypasses,
  degraded sandboxes and unexpected kinds listed as the exceptions; the
  per-attempt list with Tirion session ids is in the details file.
- The crew creates a fresh, group-correct `TMPDIR` under the run's temporary
  root for each writer attempt and judge run. The writer notes no longer tell
  Tirion to create directories outside its workspace.
- `NS_WRITER_TIMEOUT_MS` (default 25 minutes) limits one Tirion attempt,
  separately from `NS_TIMEOUT_MS`. A writer that finishes and then lingers on
  background work is settled after 90 seconds without a new turn, recorded as
  `writer_settled`, and its copy is judged as usual.

Two Rust workloads (`fd` and `xh`) were run in the 6-hour shift. The runs were
on macOS. The fixes above have not yet been exercised by a second full-night
run.

## Workload

`workload/fd/` is a snapshot of [sharkdp/fd](https://github.com/sharkdp/fd) at
commit `d5e5384` (dual-licensed MIT / Apache-2.0, licenses kept in that
directory). Nothing is sent to the upstream repository.

`workload/xh/` is a snapshot of [ducaale/xh](https://github.com/ducaale/xh) at
commit `086015df21125d3f06f22bc1aaf47bcbf886dcb8` (MIT, LICENSE kept in that
directory). Nothing is sent to the upstream repository. Surviving xh mutants are
called "not caught by the offline tests" because the default `online-tests`
feature is disabled: those tests call public servers.
