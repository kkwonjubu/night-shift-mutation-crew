# Running the crew

Commands and file paths start at the root of the repository.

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
- `NS_TIRION_PERMISSION_MODE`: `allow-expected` (the default), `allow-and-record`
  or `fail-on-ask`. `allow-expected` allows and records a request the crew
  expects (a read, search, build or test, or a command that stays inside the
  attempt's own copy and its own temporary folder) and refuses an unexpected
  destructive or network request, recording it with `refused: true` and the
  reason; the refusal is a denied tool call, so the attempt carries on. In
  `runs/night1220b`, 4 of 24 permission groups were unexpected (destructive `rm`
  4 of 4, `cp` 1 of 1, `grep` 1 of 2, and network `xh` 2 of 4) and all were
  allowed. `allow-and-record` keeps that old behaviour, and `fail-on-ask` ends
  the attempt at the first request. `runs/night1221` is the first long run with
  `allow-expected` (and `NS_TIRION_SHELL_SANDBOX=required`): 673 requests
  allowed without a person and 6 refused (3 destructive, 3 network), each
  listed in `runs/night1221/permission-refusals.jsonl`; the attempts carried
  on.
- `NS_TEST_SANDBOX` (unset or `off`, or `required`; macOS) runs the crew's own test runs through
  `scripts/test-sandbox.sh`. There is no fallback: if the sandbox cannot start, there is no verdict.
- `NS_TIRION_SHELL_SANDBOX` (unset, `best-effort` or `required`) is passed as
  `--shell-sandbox`. `required` refuses a command the OS sandbox cannot confine; the crew's
  `ns tool-guard` refuses the request to run it outside instead (see [Limits](limits.md)).
- `NS_MEASURE_JOBS`: optional number of mutants the end-of-shift `ns measure`
  tests at the same time. Unset (the default) passes no `--jobs`, so
  cargo-mutants keeps its own default of 4; a set value must be a whole number
  from 1 to 16 and is passed as `--jobs <n>`. It changes only how many mutants
  run at once, not which mutants are tested or how they are judged.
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
  machine-written PR per target, updated every ten accepted tests and at the end;
  a mid-run update only pushes the branch and opens or updates the pull request,
  and the end-of-run publication is the one that waits for the gatekeeper.
  `night1218` and `check1219` did not use it and stopped at a local branch;
  `gate1219b`, `night1220a` and `night1220b` ran with `NS_PUSH=1` and
  `NS_MERGE_ON_GATE=1`, so they pushed the combined branch, read SonarQube's
  quality gate and merged pull requests 20, 22 and 26 themselves. Without
  `NS_PUSH`, no push or PR is attempted.
- `NS_SONAR_PROJECT`, `NS_SONAR_HOST`, `NS_SONAR_WAIT_MINUTES`,
  `NS_SONAR_FIX_ROUNDS`, `NS_MERGE_ON_GATE`: optional SonarQube check of each
  pushed pull request. `NS_SONAR_PROJECT` is the project key and switches the
  check on; it requires `NS_PUSH=1` and `NS_INTEGRATE=git`. `NS_SONAR_HOST`
  defaults to `https://sonarcloud.io` and must be https. The crew waits up to
  `NS_SONAR_WAIT_MINUTES` (default 30) for an analysis of the pushed commit, then
  hands issues in its own files to the primary Tirion writer for a fix, at most
  `NS_SONAR_FIX_ROUNDS` rounds (default 2). Without `NS_MERGE_ON_GATE=1` a person
  merges. See `agents/NOTES.md` for the polling and resume behaviour.
- `NS_DRILL_SONAR_ISSUE=1`: optional, off unless set to exactly `1`, and only
  allowed with `NS_PUSH=1` and `NS_SONAR_PROJECT`. It plants one known SonarQube
  issue (`rust:S1764`) on purpose in the first accepted Rust file of a target,
  as an extra commit on the combined branch after the combined check and before
  the push. The plant is ordinary code — a never-called function that compares
  its argument with itself — and not a `#[test]`, because SonarCloud's Rust
  analysis does not report inside test functions: that was measured in pull
  request #33 of the fd workload, and `drill1220-gatefix2` was missed for exactly
  that reason, which is why a missed drill is now recorded and never merged (the
  pull request stays open for a person). The run is labelled a drill in its
  `start` event and its first report lines. It exists only to exercise the fix
  loop, like the kill -9 drills.

A team can point the crew at an integration branch: with `NS_BASE_BRANCH` set to
that branch, `NS_PUSH=1` pushes there and `NS_MERGE_ON_GATE=1` merges only there
once the gate passes, and the team moves that branch to `main` itself in a normal
pull request. The workflow (`.github/workflows/ci.yml`) runs on pushes to and
pull requests against `main` and `crew-integration`, so the integration branch
has its own branch analysis and a crew pull request to it gets CI and a
SonarQube analysis too. Because writer copies come from the checkout the crew
runs from while patches apply on `NS_BASE_BRANCH`, the crew refuses to start
when a target's git tree in the checkout differs from that path's tree on the
base branch, and names the target and both tree ids.

Each work copy gets its own clone of the seed target. Do not share a Cargo
target between copies: Cargo can reuse binaries from a different copy and give
false verdicts. The script removes inherited `CARGO_TARGET_DIR` from child
environments. It builds the agents and release `ns` binary as needed. The report,
events and log are in `agents/runs/<run>/`. The report separates recorded task
work, idle time, interruptions and start-up, and summarizes each target and the
reason the shift ended. Missing information is marked as not recorded. Report
timestamps default to UTC; `ns report --tz-offset-minutes` selects a fixed offset.

## How it works

- **Probe (the crew):** runs `ns survivors` and `ns probe` to find which surviving
  mutants compile and hands the compiled list to the brief step.
- **Brief (Omega):** describes the changed behavior to test and hands it to the
  Tirion writer.
- **Tirion writer:** writes a candidate test in an isolated copy and hands it to
  the judge.
- **Judge (the crew):** runs the test and cargo-mutants to decide whether it
  kills the mutant. A test is not accepted without this proof; a plausible test
  may still miss the mutation or fail for another reason. A kill is handed to the
  reviewer.
- **Reviewer (Omega):** reviews the test and hands a flagged or unflagged verdict
  to the integrator. Before it is called, the crew's own naming and test-gate
  checks flag a test whose new names lack the run ID suffix or whose `src/` test
  module is not gated with exactly `#[cfg(test)]`.
- **Integrator (the crew):** records accepted tests and commits them on local
  branches and combines them per target. `NS_PUSH=1` pushes the combined branch
  and opens one machine-written pull request per target, then hands each pushed
  commit to the gatekeeper. `night1218` and `check1219` stopped at the local
  branch; `gate1219b`, `night1220a` and `night1220b` ran with `NS_PUSH=1` and
  `NS_MERGE_ON_GATE=1`, so the crew pushed its branch, read SonarQube's quality
  gate and merged pull requests 20, 22 and 26 itself.
- **SonarQube gatekeeper (Omega and the crew):** reads SonarQube's result for
  exactly the pushed commit. Issues in the crew's own files go back to the primary
  Tirion writer as a short fix brief; a passing quality gate on an unchanged head
  is the only thing that makes a pull request ready to merge.

The gatekeeper only reads SonarQube. It never changes the quality gate or the
analysis scope. Without `NS_MERGE_ON_GATE=1` a person merges; with it the crew
merges only with `--match-head-commit` set to the commit whose gate passed.

Three runs show the gate deciding a merge. In `runs/gate1219b` (2026-12-19 16:51 → 17:28 KST)
the crew pushed `dc091da` as pull request 20 against `crew-integration` and merged it only
after the gate read said OK; the gate passed on the first read, so no fix round was needed
(`jq -c 'select(.event=="pushed" or .event=="sonar_gate" or .event=="sonar_merged")'
runs/gate1219b/events.jsonl`). `runs/night1220a` did the same after 95 minutes of unattended
work, merging pull request 22 (`81dc1aa`) with 31 tests accepted and `fd`'s missed mutants
down from 99 to 58. `runs/night1220b` accepted 88 tests on `xh` and merged pull request 26
(`85a4c84`) the same way after a restart, also with `rounds: 0`; that run has no measured
result, for the reason `runs/README.md` gives. The fix-after-a-failed-gate case is the
earlier pull request 12 (`ca89249` failed, `126a2f6` passed), where the supervisor, not the
crew, handed the fix brief to Tirion.

A disclosed drill shows the same gate deciding a merge after a fix it asked for,
with a planted issue rather than a real failure
(see [Fault-injection verification](quality-gate.md#fault-injection-verification)).

Which steps call a model, from the stages in `agents/src/crew.ts`:

| Step | Who writes the answer |
| --- | --- |
| `brief` | Omega's review model (`NS_OMEGA_MODEL`, over OpenRouter); a plain brief from the crew if that call fails |
| `write_primary`, `write_second` | Tirion, with `NS_PRIMARY_MODEL` or `NS_SECOND_MODEL`; the crew's writer stage only hands it the prompt |
| `verify_primary`, `verify_second` — the mutation verdict | `ns judge` runs cargo-mutants: plain crew code |
| `verify_primary`, `verify_second` — the review, logged as `verifier` | Omega's review model; a diff the crew's own check already finds problems in is flagged without a model call |
| `integrate` | git in the crew: plain crew code |
| discovery, the end-of-shift check, measure and flake check, the supervisor's loop, and the SonarQube gate read | `ns` and plain crew code; no model |
| SonarQube fix round | brief by Omega's review model, fix by Tirion, commit by the crew |

Commits `51d6d03` and `84b8334` added review severity and reasons after
run20b. A test that kills the mutant but is flagged gets another attempt with
those reasons. A malformed rejection still counts as a rejection. Run20b was
measured before this change, so its numbers do not include this retry.

## What happens when something breaks

- **Kill and resume:** After `kill -9` of the crew process, restart a real run
  with `scripts/run-shift.sh`, and a keyless run with the same `node
  dist/src/crew.js` command as in "Try the pull-the-plug test without keys";
  both need the same run ID and configuration. Completed work is retained, but
  independently killed workers can leave uncertain outcomes. A stop during the
  end-of-shift measurement or flake check is resumed, not recorded as finished,
  so the next start measures again and the flake check keeps the budget it had
  left; `runs/night1221` showed the old behaviour, where a stopped measurement
  was kept as a failure and the flake check ended at once with no passes.
- **Orphans:** On resume, recorded orphan processes are checked before cleanup;
  an unverifiable process is left alone.
- **Preflight:** Required tools are checked before model calls; wrapper checks
  can fail before the crew writes a report.
- **Low disk:** The crew cleans terminal copies and checks free space again
  before stopping the next task.
- **Budget:** The Omega budget counts positive provider costs or conservative
  estimates and stops further Omega calls and new tasks. An optional Tirion
  estimated billed budget stops new tasks and second attempts. Neither is a billing guarantee.
  The estimate is tokens × USD 10 per million, used only when the provider reports no
  cost, so it stands in for the budget stop rather than pricing the work. Against it,
  the key's own counter (the `omega_key` line of `launcher.state`, in USD) rose $0.056
  over `runs/night1221` (0.395782294 → 0.45173933) against ~$1.68 estimated, and $0.088
  over `runs/night1220b` (0.29192816 → 0.380399471 on its `omega_key_resume` line).
- **Tirion permissions:** With the default `allow-expected` mode, Tirion may
  approve a request that would usually ask a person, such as a file grant
  outside its workspace; the morning report lists each such attempt under
  "Needs a human" with its Tirion session ID. A request the morning report calls
  unexpected in the destructive or network kinds is refused instead, and
  recorded with `refused: true` and the reason; the refusal is a denied tool
  call, so Tirion carries on and the attempt fails only as it otherwise would.
  `NS_TIRION_PERMISSION_MODE=fail-on-ask` refuses every such request and ends
  the attempt. In `runs/night1220b`, 4 of 24 permission groups were unexpected
  (destructive `rm` 4 of 4, `cp` 1 of 1, `grep` 1 of 2, and network `xh` 2 of 4)
  and all were allowed; a real team would not leave that running overnight. In
  `runs/night1221`, the first long run with `allow-expected` (and
  `NS_TIRION_SHELL_SANDBOX=required`), the morning report counts 673 requests
  allowed without a person and 6 refused (destructive 3, network 3), each
  listed in `runs/night1221/permission-refusals.jsonl`, and the attempts
  carried on. `NS_TIRION_SHELL_SANDBOX`
  (unset, `best-effort` or `required`) is passed as `--shell-sandbox`;
  `required` alone does not keep every command inside: when the sandbox fails, Tirion can ask to run the
  command outside it, and both `allow-` modes used to say yes. `ns tool-guard` now refuses that request
  (see [Limits](limits.md)). Both settings are part of the run identity, and the report shows the settings,
  not whether the sandbox started.
- **STOP file:** Create `agents/runs/<run>/STOP` to stop before the next task;
  remove it before resuming.

See `agents/NOTES.md` for recovery limits and budget accounting.

## Tools used

- **Tirion wrote the code.** At `40e3bbc`, 78 of the 82 non-merge commits on `main` carry a `Tirion-Session`
  line. The four without it are the two imported snapshots (`b66fc1c`, `d217951`) and two commits of records and text
  by the supervisor (`454f42f`, `d7752cf`). The `Tirion-Model` lines name `gpt-6.1-terra` (41 commits) and
  `deepseek/deepseek-v4.1-flash-1017` through OpenRouter (37). Two commands print the first two numbers for any commit:

      git log --no-merges --format=%B 40e3bbc | grep -c '^Tirion-Session:'
      git rev-list --no-merges --count 40e3bbc

- **Omega** runs the crew's agent loop and supplies the review model that writes the brief
  and the review; the mutation verdict, the git integration and the supervisor's loop are plain
  crew code (see the table under [How it works](running.md#how-it-works)).
- **SonarQube Cloud** analyses every pull request into `main` and reports the quality gate (see
  [Quality gate](quality-gate.md)).
- **Claude Code (Claude Opus 5.5)** wrote the briefs Tirion worked from, checked and
  committed Tirion's work, and merged the pull requests, outside the product. It wrote
  one file the crew uses, the 33-line `scripts/test-sandbox.sh` (`f864fc5`), and none of the code in `agents/`
  or `crates/`. Its `Co-Authored-By:` line is on 38 commits (`git log --no-merges
  --format=%B e44a798 | grep -c '^Co-Authored-By: Claude'`), which is why it appears as a
  co-author on many commits.
- **Other AI models** were used only to review plans and documents, not to write the code.

## Workload

`workload/fd/` is a snapshot of [sharkdp/fd](https://github.com/sharkdp/fd) at
commit `d5e5384` (dual-licensed MIT / Apache-2.0, licenses kept in that
directory). Nothing is sent to the upstream repository.

`workload/xh/` is a snapshot of [ducaale/xh](https://github.com/ducaale/xh) at
commit `086015df21125d3f06f22bc1aaf47bcbf886dcb8` (MIT, LICENSE kept in that
directory). Nothing is sent to the upstream repository. Surviving xh mutants are
called "not caught by the offline tests" because the default `online-tests`
feature is disabled: those tests call public servers.
