# night-shift-mutation-crew

A small crew of AI agents that works overnight on a Rust codebase: it finds
mutants that the existing test suite fails to catch, writes tests that kill
them, proves each new test with a mutation run, and leaves a morning report.

Built with **Tirion** (Sonar's coding agent), runs on **Omega** (Future AGI's
agent framework), checked by **SonarQube Cloud**. Entry for the WeMakeDevs
Night Shift hackathon (Dec 17–23, 2026).

## Status

Work in progress. Real unattended operation and provider integrations need validation.

## How to run a night shift

Prerequisites: Node.js >= 22.18, npm, Rust and Cargo, `cargo-mutants`, Tirion,
and a prepared cargo-mutants outcomes file. For Git/PR integration also prepare a
clean integration worktree and, for PRs, authenticated `git` and `gh`.

Set these environment variables before running `sh scripts/run-shift.sh`:

- `OMEGA_OPENROUTER_API_KEY`: OpenRouter key, provided only in the environment.
- `NS_RUN_ID`: unique run ID (letters, digits, `_`, `-`).
- `NS_WORKLOAD_DIR`, `NS_OUTCOMES`: workload directory and mutants outcomes file.
- `TIRION_HOME`: Tirion configuration directory.
- `NS_PRIMARY_MODEL`, `NS_SECOND_MODEL`: distinct writer model IDs.
- `NS_PRIMARY_PROFILE`, `NS_SECOND_PROFILE`: Tirion profiles (or use `NS_BUILD_PROFILE` for both).
- `NS_OMEGA_MODEL`: OpenRouter review model ID, without `openrouter:`.
- `NS_TIRION_BINARY`: optional Tirion executable; otherwise looked up on PATH.
- `NS_TMP_ROOT`: optional absolute temporary root, outside **every** Git repository;
  by default a new system temporary directory is saved for reuse on resume.
- `NS_SEED_TARGET_DIR`: optional absolute path to a `target/` pre-built from the pristine workload. If omitted, the script builds a seed once per run in a temporary copy outside Git.
- `NS_MIN_FREE_GIB`: minimum free space on the temporary-root volume before starting a task (default 40 GiB). Terminal copies are cleaned and space is checked again before stopping.
- `NS_MAX_TASKS`, `NS_TIMEOUT_MS`, `NS_MAX_MODEL_TOKENS`: task, call timeout and model token limits.
- `NS_OMEGA_BUDGET_USD`: estimated Omega spending stop (default 6.5 USD).
- `NS_INTEGRATE=git`, `NS_INTEGRATION_REPO`, `NS_BASE_BRANCH`, `NS_PUSH=1`:
  optional Git integration, worktree, base (default `main`), and push/PR creation.

Each work copy gets its own clone of the seed target. Never share a Cargo target
between work copies: Cargo's freshness checks can reuse workspace binaries built
from a different copy, producing false verdicts. Inherited `CARGO_TARGET_DIR` is
removed from child environments. Terminal tasks retain their diffs and judge output
in the run directory; their work copies are deleted. The discovery copy is swept
at shift end, but the seed target is retained. The report totals measured volume free-space changes from cleanup.

The script builds missing/outdated agents and the release `ns` binary, runs the
crew, and writes `agents/runs/<run>/morning-report.md`. Events and the readable
log are in the same run directory. To stop before the next task, create
`agents/runs/<run>/STOP`; remove it before resuming. For a kill-and-resume drill,
`kill -9` the Node crew process and restart the script with the same `NS_RUN_ID`
and configuration. Completed steps are retained; independently killed workers
can leave uncertain outcomes requiring investigation. See `agents/NOTES.md` for
recovery limitations and budget accounting. No unattended duration is claimed.

## Quality gate

SonarQube Cloud uses the built-in, unmodified Sonar way quality gate. CI runs
workspace tests, fd's full all-features test suite with coverage, and Clippy
analysis, then scans pushes and pull requests when the `SONAR_TOKEN` secret is
available. Rust coverage includes both the workspace and `workload/fd`.

## Workload

`workload/fd/` is a snapshot of [sharkdp/fd](https://github.com/sharkdp/fd) at
commit `d5e5384` (dual-licensed MIT / Apache-2.0, licenses kept in that
directory). Nothing is sent to the upstream repository.
