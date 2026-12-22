# Run logs

Every run in this directory is a copy of the crew's own records: `events.jsonl` (one JSON
event per line), `night-shift.log` (the same events as text), `accepted.jsonl` (one line per
accepted test), `loop-end.json`, `work-clock.json`, `launcher.state` and the morning reports.
Nothing here was edited, except the redaction described at the end.

Times are Korean standard time (UTC+09:00); the event files themselves are UTC. Open a
report first, then the events when you want the evidence.

## Five to open first

- **`night1223`** — the latest run: the 44 breaks that were left, 31 tests accepted, and four that never ended
  ([report](night1223/morning-report.md), [what happened](#night1223--the-breaks-that-were-left-and-four-tests-that-never-ended)).
- **`shift1222`** — six hours by day on `xh`: 52 tests accepted, one of them bad, and a second count without it
  ([report](shift1222/morning-report.md), [what the report gets wrong](#shift1222--six-hours-by-day-and-a-test-that-builds-its-own-program)).
- **[`night1218`](#night1218--the-first-6-hour-unattended-run)** — the first six hours alone: 79 tests accepted, `fd` from 99 to 38
  ([report](night1218/verified-after-shift/morning-report.md); its `xh` count is wrong, see the correction below).
- **[`pull-the-plug-2`](#pull-the-plug-2--the-readmes-own-steps-killed-and-restarted-with-real-models)** — killed and restarted with real
  models ([record](pull-the-plug-2/driver.txt)).
- **[`drill1220-gatefix5`](#the-sonarqube-drills--drill1220-gatefix-to-drill1220-gatefix5)** — the gate fails on an issue we planted, Tirion
  fixes it, the crew merges ([events](drill1220-gatefix5/events.jsonl)).

Everything else is under [Archive](#archive).

The crew's pull requests say "they were not merged". The crew writes that text when it opens them and does not change it after a merge.

## Correction, 2026-12-22 — the `xh` missed counts

Every `xh` missed count recorded before this date is too low. A mutant at `src/main.rs:728:17` makes the test
`error_code_416_is_not_ignored_when_not_resuming_download` leave `downloaded_file.png` in the package directory.
cargo-mutants reuses one copy per job and restores only the source, so in that copy the test fails for every later
mutant and each one is counted as caught.

| measured commit | recorded | measured again | caught among the 43 in `message_signature.rs` (not compiled) |
|---|---|---|---|
| `d217951`, `xh` unmodified (measured from `acf6d86`, whose `workload/xh` is the same tree) | 195 of 846 | 247 of 846 | 0 |
| `2f0bac4`, `night1218` (a combined branch on the build machine, never pushed) | 178 of 852 | 228 of 852 (227 on the original 846) | 0 |
| `38c9f95`, `night1221` | 89 of 856 (88 on the original 846) | 178 of 856 (177 on the original 846) | 0 |

On the unmodified `xh`, all 195 mutants first recorded as missed are among the 247; the other 52 had been wrongly
counted as caught.

The second measurement ran cargo-mutants 27.1.0 with the same features and a 60 s timeout, two jobs, one measurement
at a time, and a runner that deletes every file the commit does not have before and after each test binary. The
three runs each logged five such files: `downloaded_file.png`, two with random names, two under `sessions/`.
The result of every mutant, the removed files and the runner are in [`runs/xh-recount-1222`](xh-recount-1222/README.md).

Accepted tests are not affected. `ns judge` runs each one in a fresh copy. All 11 mutants behind the `xh` tests
accepted in `night1218` and all 49 behind those of `night1221` are missed on the unmodified `xh` in the new counts
and caught on that night's commit. No mutant went from caught to missed on either commit.

The crew picks its targets from the baseline count, so it could not pick those 52 mutants from that baseline: none of
them was selected in `night1218`, `night1220b` or `night1221`.

The recorded files are unchanged. The READMEs on the `crew-integration` branch still show the old `xh` counts; `main` is
correct. "294 surviving at the start" in the reports is 99 for `fd` plus the wrong 195 for `xh`.

The `fd` counts are not affected. Measured again the same way, four of them match the recorded results mutant by
mutant: 99 of 526 unmodified, 38 of 533 for `night1218`, 58 of 539 for `night1220a` and 77 of 526 for `check1219`. No
test left a file behind. The 97 of `gate1219b` was not measured again. The result of every mutant in the first two is in
[`runs/fd-recount-1222`](fd-recount-1222/README.md).

## Correction, 2026-12-22 — "review flag" in the old morning reports

The reports give "review flag" as the reason for every rejection. That is a bug in `ns report`: it looked for "flagged" and also
matched "no verified, unflagged kill". From the verdicts in `events.jsonl`, the review flagged 8 of 8 rejected tasks in `night1218`,
2 of 3 in `night1220a`, 1 of 12 in `night1220b`, 1 of 3 in `night1221`, 0 of 38 in `night1222`, 0 of 13 in `shift1222` and 4 of 6 in
`night1223`. The bug is still there. The reports are kept as written.

## Archive

### night1218 — the first 6-hour unattended run

2026-12-18 20:59:51 → 2026-12-19 03:43:55 (11:59:51Z → 18:43:55Z), on commit `946ff6f`, the
merge of pull request 11: the build machine's `main` was at `946ff6f` from 2026-12-18
06:14 KST until 2026-12-19 08:04 KST, and its tree is identical to `104c7e3`. Two Rust
workloads, `fd` and `xh`. The crew attempted 87 mutants, killed 87 and accepted 79 tests;
8 were rejected, all on the review flag. Nobody touched it: no stop, no refused permission
request, no resume.

Open first `runs/night1218/morning-report.md`, the report as written that night by the code
before the fixes (324,896 bytes). Then `events.jsonl` (2,235 events) or `night-shift.log` for
the evidence, `accepted.jsonl` (79 lines) for the accepted tests, and `loop-end.json`
(`ended_by: work_time`, 87 tasks).

### night1218/verified-after-shift — the end-of-shift verification, re-run the next morning

2026-12-19 08:09:05 → 08:31:37 (23:09:06Z → 23:31:24Z), on commit `4485785` (the merge of
pull request 12), by the fixed crew with `NS_VERIFY_ONLY=1`. It re-runs only the check,
measurement and flake check of a finished run; task results, accepted records and the shift's
own times are untouched. Its `fd` record has 14 replay skips: the isolated commit plus 13 that
did not apply.

Open first `runs/night1218/verified-after-shift/morning-report.md`. Its full detail is in
`morning-report-details.md`, and `verify-events.jsonl` (24 events) holds the evidence.
`launcher.state` records the run ID, the commit and the window.
Its `xh` count, 195 → 178, is wrong; see the correction at the top.

### check1219 — a short run of the fixed crew

2026-12-19 10:08:06 → 11:01:41 (01:08:07Z → 02:01:29Z), on commit `cd03e8b`, 60 minutes of
work plus end-of-shift verification. It attempted 14 mutants, killed 13 and accepted 13 tests
with no rejections; `fd` measured 99 → 77 surviving mutants with 20 flake-check passes, and
`xh` had no combined branch that run, so its check, measurement and flake check say "not run".

Open first `runs/check1219/morning-report.md`. `events.jsonl` has 649 events, `accepted.jsonl`
13 lines, and `loop-end.json` says `ended_by: max_tasks` with 14 tasks.

This run also showed two report problems, both fixed since: the one-page summary listed
about forty raw command prefixes one by one and then repeated them as exceptions, and some
command shapes carried the macOS per-user temporary root. The summary now groups permissions
by capability and program (every program group, up to twenty of them, then the six largest
with the rest per attempt in the details file) and says
what "unexpected" means; the temporary root becomes `<tmp>`. Its "Needs you" section now also
counts the accepted tests by source file and names the files whose test the reviewer flagged
once before it passed, leaving the per-test list in the details file. The records here were
redacted again and both reports regenerated, as described under Redaction below.

The first version of that grouping called every group unexpected, which was wrong: it judged
only the capability, so `rm` and `mkdir` inside the attempt's own copy counted the same as a
write to shared `/tmp`. A kind is now judged by its command shape, and the regenerated summary
calls 5 of 14 groups unexpected instead of 14, the 9 others being commands that only touch the
attempt's copy (relative paths, `$PWD`) or its own temporary folder (`$TMPDIR`, `<tmp>`). The 5
that stay unexpected name an absolute path outside both (`/tmp`, `/private/tmp`,
`/tmp_3850d732_pls`), which is what a team would restrict: `NS_TIRION_PERMISSION_MODE=fail-on-ask`
refuses such a request instead of approving it, and these runs already pass
`NS_TIRION_SHELL_SANDBOX=required` (that setting alone does not keep every command inside; see
[Limits](../docs/limits.md)).

The five unexpected groups are `destructive rm` (11 of its 20 requests), `destructive mkdir`,
`destructive rmdir`, `destructive ls` and `destructive stat`, the five kinds whose command
shape names `/tmp`, `/private/tmp` or `/tmp_3850d732_pls`; the details file marks each such
kind `unexpected`. The summary of this run names only the six largest groups, so it does not
list them; `crates/ns-core/src/report_summary.rs` now names the unexpected groups with the
requests that were unexpected in each, and adds a line under the verification bullet that
says why a target with no combined branch had nothing to run.

The 35 requests allowed without a person are the sum of `auto_approved` over the run's 14
`tirion_attempt` events, 12 of which record at least one:

    jq -s 'map(select(.event=="tirion_attempt") | .auto_approved) | add' runs/check1219/events.jsonl
    35

Those are Tirion's own permission prompts, approved under `allow-and-record`. The details
file lists every kind with its count, one line per attempt; the summary names the six
largest, and the five unexpected kinds are listed above. Most are local setup: `rm` (20
requests) and `mkdir` (4) inside the attempt's copy or `$TMPDIR`, then `ls`, `mktemp`,
`grep` and `stat`; the rest are one each of `rmdir`, `cargo`, `cp`, `git`, `touch` and a
second `mktemp` and `stat` under the other capability. The summary's own line for this run
reads:

    - Permissions: 35 request(s) allowed without a person in 12 of 14 attempt(s); by kind: destructive: rm ×20, mkdir ×4, ls ×2; shell: mktemp ×2, grep ×1, stat ×1 (8 more group(s) in the details file); refused 0; exceptions: none.

`refused 0` counts attempts that ended in `permission_fail`; five requests were denied by
Tirion itself inside attempts that kept going (`permission_denied` sums to 5), which is not
the crew's permission mode refusing a request.

Why `xh` had nothing to verify: no `xh` task was ever attempted. Discovery did look at
`xh` — `target_discovery` records 195 surviving mutants, 144 of them compiled (the 195 is corrected at
the top; the unmodified `xh` has 247) — but the run
reached the 14-task limit before any `xh` mutant was selected, so there was no `xh` branch
for the check, measurement and flake check to run on:

    jq -r 'select(.event=="selected") | .target' runs/check1219/events.jsonl | sort | uniq -c
      14 fd

`loop-end.json` says `ended_by: max_tasks` with 14 tasks, and the three `combined_not_run`
events carry `"reason":"no combined branch"` for `xh`.

### gate1219b — the crew merges a pull request by itself

2026-12-19 16:51:41 → 17:28:27 KST (07:51:41Z → 08:28:27Z), on `main` at `e7a9006`, with
`NS_MERGE_ON_GATE=1` and nobody touching it. It attempted 2 mutants, killed 2 and accepted 2
tests; the end-of-shift check passed, `fd` measured 99 → 97 surviving mutants with 20
flake-check passes, and `xh` had no combined branch again. The crew pushed the combined branch
`crew/gate1219b/all-fd` at `dc091da` as pull request 20 against `crew-integration`, read
SonarQube's quality gate (OK, no open issues in the machine-written files, 0 fix rounds) and
merged the pull request itself with `--match-head-commit` set to that commit.

Open first `runs/gate1219b/morning-report.md`; `events.jsonl` has 370 events and
`loop-end.json` says `ended_by: max_tasks` with 2 tasks. One command prints the whole gate
decision — the push, the gate read and the merge:

    jq -c 'select(.event=="pushed" or .event=="sonar_gate" or .event=="sonar_merged")' runs/gate1219b/events.jsonl
    {"time":"2026-12-19T08:06:06.491Z","agent":"integrator","task":"fd","event":"pushed","detail":"combined branch pushed","branch":"crew/gate1219b/all-fd","commit":"dc091da0833654de6f6f61e5fcb5ab8a3f7f7676","count":2}
    {"time":"2026-12-19T08:28:21.572Z","agent":"sonar","task":"sonar-fd","event":"sonar_gate","detail":"quality gate OK on dc091da08336; no open issues in machine-written files","target":"fd","pr":20,"sha":"dc091da0833654de6f6f61e5fcb5ab8a3f7f7676","gate_key":"dc091da0833654de6f6f61e5fcb5ab8a3f7f7676:ready","result":"ready","rounds":0,"gate_status":"OK","conditions":[],"crew_issues":[],"other_issues":[],"crew_count":0,"other_count":0}
    {"time":"2026-12-19T08:28:25.966Z","agent":"sonar","task":"sonar-fd","event":"sonar_merged","detail":"merged PR #20 after the quality gate passed","target":"fd","pr":20,"sha":"dc091da0833654de6f6f61e5fcb5ab8a3f7f7676","result":"merged"}

### night1220a — 95 minutes of unattended work, then the same decision

2026-12-20 01:15:54 → 03:25:01 KST (2026-12-19 16:15:54Z → 18:25:01Z), on `5db6ba3`, the tip
of `crew-integration`, so the writer copies and the integration base were the same tree. The
crew attempted 34 mutants, killed 33, accepted 31 tests and rejected 3 (2 on the review flag; for 1 the writer changed no file),
with 0 resumes; the end-of-shift fd check passed, `fd` measured 99 → 58 surviving mutants
with 20 flake-check passes, and no `xh` mutant was selected before the work time ran out, so
`xh` has no result. It pushed `crew/night1220a/all-fd` at `81dc1aa` as pull request 22 against
`crew-integration`, read the quality gate (OK, 0 fix rounds) and merged it itself. Three
mid-run attempts to open the pull request failed with `command exit 126`
(`grep -n 'exit 126' runs/night1220a/night-shift.log`, lines 551, 802 and 1058); the
end-of-run publication from the main process worked.

Open first `runs/night1220a/morning-report.md`; `events.jsonl` has 1,097 events and
`loop-end.json` says `ended_by: work_time` with 34 tasks. The same command prints six lines —
four earlier pushes of the same branch, then the gate read and the merge:

    jq -c 'select(.event=="pushed" or .event=="sonar_gate" or .event=="sonar_merged")' runs/night1220a/events.jsonl
    {"time":"2026-12-19T18:24:57.054Z","agent":"sonar","task":"sonar-fd","event":"sonar_gate","detail":"quality gate OK on 81dc1aa12d8f; no open issues in machine-written files","target":"fd","pr":22,"sha":"81dc1aa12d8fe9aa5b229a59dc793c2d16229cc1","gate_key":"81dc1aa12d8fe9aa5b229a59dc793c2d16229cc1:ready","result":"ready","rounds":0,"gate_status":"OK","conditions":[],"crew_issues":[],"other_issues":[],"crew_count":0,"other_count":0}
    {"time":"2026-12-19T18:25:00.562Z","agent":"sonar","task":"sonar-fd","event":"sonar_merged","detail":"merged PR #22 after the quality gate passed","target":"fd","pr":22,"sha":"81dc1aa12d8fe9aa5b229a59dc793c2d16229cc1","result":"merged"}

The 95 minutes are the work clock we gave it, counted from the start (`work-clock.json`): after that it took no new task. The 1 h 34 min in
the report and the main README is the longest stretch of work without a gap, from the first task to the end of the last one.

### night1220b — six hours on xh, one stop of our own, and a merge after the restart

2026-12-20 07:00:33 → 13:46:27 KST (2026-12-19 22:00:33Z → 2026-12-20 04:46:27Z), on `acf6d86`,
the tip of `crew-integration` (it includes pull request 21), with the gatekeeper on and the
targets in the order `xh` then `fd`. The crew attempted 100 mutants, killed 89 and accepted 88
tests; 12 were rejected, all on `xh` (1 on the review flag; for 11 no test caught the mutant or a test touched other files), and no `fd` mutant was selected, because
the work loop reached its task limit first (`loop-end.json`: `ended_by: max_tasks`, 100 tasks).
The combined branch `crew/night1220b/all-xh` (`85a4c84`) passed the combined check at 13:03 KST.

The measurement step is where this run went wrong, and the mistake is ours: at 13:08 the
supervisor's launcher stopped the crew because its process-memory limit — a night-time setting
left in by mistake — was exceeded (`launcher.state`: `stop 13:08:29: … rss=7GB`). The measurement
is recorded as `combined_measure_failed` (`command stopped by SIGTERM`) and the flake check as
`combined_not_run` (`STOP`). At 13:12 the supervisor started the crew again with the same
configuration (the launcher kept the work clock so the configuration hash would match), and the
crew resumed instead of starting over: it ran no new task,
repeated the flake check (20 passes, 0 failures), pushed `85a4c84` to pull request 26, which it had opened
against `crew-integration` at 07:31, read the quality gate (OK on `85a4c84`, no open issues in the
machine-written files, 0 fix rounds) and merged pull request 26 itself at 13:46.

At 13:48 the supervisor ran the crew's `NS_VERIFY_ONLY=1` mode to get the measurement that stop
had lost; its events carry `verify_only: true`. The combined check passed again, and the launcher
stopped that measurement too, at 13:59, when the crew's process tree reached a size it recorded
as `rss=20GB` against a 16 GB limit. `xh` therefore has no measured result from this run, neither
from the shift nor from the re-run, and this file states none.

Open first `runs/night1220b/morning-report.md`; `events.jsonl` has 2,576 events. `launcher.state`
holds the stop and both restarts — the new run, the resume at 13:12 and the verify-only re-run at
13:48 — and nobody else touched the crew. One command prints the nine branch pushes (eight during
work, one at the end), the gate read and the merge:

    jq -c 'select(.event=="pushed" or .event=="sonar_gate" or .event=="sonar_merged")' runs/night1220b/events.jsonl
    {"time":"2026-12-20T04:13:44.848Z","agent":"integrator","task":"xh","event":"pushed","detail":"combined branch pushed","branch":"crew/night1220b/all-xh","commit":"85a4c8451ca64d1b47df598768b6573dd3d3f85b","count":88}
    {"time":"2026-12-20T04:46:03.625Z","agent":"sonar","task":"sonar-xh","event":"sonar_gate","detail":"quality gate OK on 85a4c8451ca6; no open issues in machine-written files","target":"xh","pr":26,"sha":"85a4c8451ca64d1b47df598768b6573dd3d3f85b","gate_key":"85a4c8451ca64d1b47df598768b6573dd3d3f85b:ready","result":"ready","rounds":0,"gate_status":"OK","conditions":[],"crew_issues":[],"other_issues":[],"crew_count":0,"other_count":0}
    {"time":"2026-12-20T04:46:07.819Z","agent":"sonar","task":"sonar-xh","event":"sonar_merged","detail":"merged PR #26 after the quality gate passed","target":"xh","pr":26,"sha":"85a4c8451ca64d1b47df598768b6573dd3d3f85b","result":"merged"}

### night1221 — six hours on xh, a slow measurement, and a re-run

2026-12-21 04:20:01 → 14:54:31 KST (2026-12-20 19:20:01Z → 2026-12-21 05:54:31Z), on `ce1963e`, from
`crew-base-1221` (`acf6d86`, the same workload as `night1220b`), gatekeeper on, 375-minute work clock.
The crew attempted 52 mutants, killed 50 and accepted 49 tests, 3 rejected (1 on the review flag; 2 because the tests failed or touched other files), all on
`xh`; no `fd` task was selected before the work clock ran out (`loop-end.json`: `ended_by: work_time`,
52 tasks). `crew/night1221/all-xh` (`38c9f95`) passed the combined check at 10:42:39 KST (01:42:39Z).

The measurement is where the run went wrong, and the mistake is ours: at 12:50:09 the supervisor's
launcher stopped the crew at its safe end time (`launcher.state`: `stop 12:50:09`, rc=143), and
`events.jsonl` records `combined_measure_failed` (`command stopped by SIGTERM`) at 12:50:19. Pull
request 46 (`e63a3b9`) fixes the cause: `ns memguard` left `CARGO_TARGET_*_RUNNER` in the test's
environment, so every `xh` binary `assert_cmd` launched went through the guard again and `tests/cli`
took 35.7 s instead of about 3 s; the fix removes that variable and polls every 10 ms. At 13:39:51,
after two earlier starts stopped in the launcher (13:38:12, 13:38:53), the supervisor restarted the same
run on `03ed648`. It treated the failed measurement as a completed step and did not measure again:
its flake check ended at once on its own deadline (`passes: 0`, `time_limit: true`); it pushed
`38c9f95` at 13:39:58 and waited for SonarQube on pull request 45.

That wait ended at 14:54:30 with `no analysis of 38c9f9566728 within 75 minute(s)`; `sonar-xh.json`
says `result: not_analyzed`. Pull request 45 has no CI and no analysis: it was opened against the run's
base `crew-base-1221`, and `.github/workflows/ci.yml` runs only for pull requests against `main` and
`crew-integration`, a mistake in the launch script. The crew did not merge it; it is left open.
At 14:55:15 `NS_VERIFY_ONLY=1` re-ran the end-of-shift verification (`verify_only: true`,
`identity_matched: true`, code `03ed648`, `launcher-verify.state`): the combined check passed at
14:55:27, the measurement took 1,418 s, the flake check made 20 passes with no failures, and the
re-run finished at 15:20:13. `combined-xh-verified.json` has 856 mutants — 673 caught, 89 missed,
10 timeout, 84 unviable — against a baseline of 195 missed of 846.

The total is 856 and not 846 because cargo-mutants 27.1.0 mutated the helper functions inside three
`#[cfg(all(test, feature = "rustls"))]` test modules the crew added to `src/error_reporting.rs`:
`cargo mutants --list` prints 846 lines on `crew-base-1221` and 856 on `38c9f95`, all 10 extra in
those modules (5 caught, 4 unviable, 1 missed at `src/error_reporting.rs:208:39`), so on the original
846 mutants the result is 88 missed (195 → 88). These counts are wrong; see the
correction at the top.

Open first `runs/night1221/morning-report.md`; the crew wrote it after the re-run, so it includes
that result. `events.jsonl` has 1,900 events. Its Omega figure, 168,233 tokens at ~$1.68, is the
crew's conservative estimate (tokens × USD 10 per million) and not a measured charge: all 106
`omega_usage` events carry `cost_source: "estimate"`, and the key's own counter — the `omega_key`
line of `launcher.state` — rose $0.056 over the run, 0.395782294 to 0.45173933 (the same value
`launcher-resume.state` and `launcher-verify.state` carry):

    grep omega_key runs/night1221/launcher*.state

One command prints the timeline:

    jq -c 'select(.event=="pushed" or .event=="sonar_gate" or .event=="combined_measure_failed" or .event=="combined_measured" or .event=="verify_only")|[.time,.event,.detail]' runs/night1221/events.jsonl
    ["2026-12-20T20:38:58.482Z","pushed","combined branch pushed"]
    ["2026-12-20T21:25:48.210Z","pushed","combined branch pushed"]
    ["2026-12-20T23:17:24.561Z","pushed","combined branch pushed"]
    ["2026-12-21T00:22:24.486Z","pushed","combined branch pushed"]
    ["2026-12-21T03:50:19.838Z","combined_measure_failed","command stopped by SIGTERM"]
    ["2026-12-21T04:39:58.069Z","pushed","combined branch pushed"]
    ["2026-12-21T05:54:30.968Z","sonar_gate","no analysis of 38c9f9566728 within 75 minute(s)"]
    ["2026-12-21T05:55:15.255Z","verify_only","end-of-shift verification started"]
    ["2026-12-21T06:19:06.164Z","combined_measured","mutant total differs from baseline"]
    ["2026-12-21T06:20:13.607Z","verify_only","end-of-shift verification finished"]

### night1222 — cut short by our own key limit

2026-12-22 02:33:18 → 05:23:18 KST (2026-12-21 17:33:18Z → 20:23:18Z), on `7733a13` (a local merge of `main`
`8198a21` into `crew-integration` `0590343`, not pushed), `xh` only, gatekeeper on, 375-minute work clock.

It worked for 1 h 50 min 30 s, not six hours. At 04:06:14 KST the model provider began to refuse Tirion's calls
because the API key had reached its own spending limit. The mistake is ours: the launcher checks the limit of
Omega's key before the start, but not the limit of Tirion's. The crew went on through its list: 63 of the 77 writer
attempts came from that time on, all ended with an error, 62 changed no file, and the list was empty at 04:24:55
(`loop-end.json`: `ended_by: list`, 39 tasks). The crew does not stop when every call to the writer fails, and it should. The provider's messages are not in these
records, because they carry a link for managing the key.

In the 15 attempts that reached the model, the shell sandbox did not start. 203 commands ran outside it, allowed
without a person; the README explains this under Limits. The same happened in `night1221` (445 commands) and in five
drills (214).

Before that, 14 attempts on 8 mutants gave one accepted test, for `src/decoder.rs:272:54`. The report's "Rejected: 38;
top reason: review flag: 38" is misleading: no review ran for those 38, as the verdicts in `events.jsonl` show.

The end of the shift worked without a person: the combined check passed at 04:25:11, the measurement finished at
04:51:25, the flake check made 20 passes, the crew pushed `0a2394d` at 04:52:50, read the quality gate (OK, no open
issues in its files) at 05:23:11, and merged pull request 54 into `crew-integration`.

The report's "measurement 66 → 74" is wrong, for the reason in the correction at the top; that odd rise is how we found
it. Measured again:

| measured commit | recorded that night | measured again | caught among the 43 in `message_signature.rs` (not compiled) |
|---|---|---|---|
| `7733a13`, the start | 66 of 859 (70 in a second run) | 137 of 859 and one false timeout, so 138 | 0 |
| `0a2394d`, the end | 74 of 859 | 137 of 859 | 0 |

The false timeout is `src/message_signature.rs:335:5`. It is in code this build does not compile, so this build's tests can only
miss it, and the other four counts say so; in this one its tests passed the 60 s limit. We do not know why. The one
other difference between the two counts is the mutant of the accepted test, from missed to caught.

The launcher needed three starts. The first refused to start on a wrong check of the CI file (`launcher-try1.state`).
The second measured the starting point, then did not find its own result (`launcher-try2.state`). `baseline.json` is that
measurement and `baseline-second.json` a second one made after the run.

    jq -r 'select(.event=="tirion_attempt")|[.time[11:16],.exit_status]|@tsv' runs/night1222/events.jsonl

### shift1222 — six hours by day, and a test that builds its own program

2026-12-22 12:40:19 → 19:53:21 KST (03:40:19Z → 10:53:21Z), on `3519bf5`, `xh` only, gatekeeper on, 375-minute work
clock. It ran by day, not overnight, and nobody touched it: 0 restarts. It took new tasks for 6 h 15 min, until the work
clock ran out at 18:55:19 KST (`work-clock.json`); the task in progress ended at 18:58:42. The longest stretch of work without a gap,
which the reports and the main README give, was 6 h 16 min 48 s.

66 breaks taken, 84 writer attempts: 52 tests accepted, 13 rejected (12 did not catch the break, 1 touched files it may not
touch) and 1 failed to run (a test that never ended held the crew from 14:50 to 16:05, and
stopping it gave `kill EPERM`; see [known faults](../docs/limits.md#known-faults-not-fixed-yet)). This is the first run with the
tool guard. It saw 2,424 tool calls (`tool-guard-calls.tsv`). 39 calls were refused (`permission-refusals.jsonl`), and no command ran outside
the sandbox.

The end of the shift: the combined suite passed at 18:59:20, the measurement finished at 19:36:27, 20 of 20 repeats passed,
and the crew pushed `c0979b7` as pull request 58 at 19:39:08. One test failed in CI, so SonarQube
never ran on it. While the crew waited for the gate, one network request failed (`fetch failed`) and it gave up at 19:53:20 instead of
trying again. The crew left pull request 58 open.

The report says "review flag: 13". That is the bug in the correction above: the review flagged 4 tests, all 4 passed on the second
try, and it rejected none. The report is kept as the crew wrote it.

**One accepted test should not have been accepted.** `message_signature_guard_allows_valid_requests_35a24ce4` runs
`cargo rustc --offline` inside the test, to build a second `xh` with the `http-message-signatures` feature. It passes on our Mac,
where the packages that build needs are already downloaded, and fails on GitHub, where they are not. The crew judges tests
only on our Mac, so it did not notice. It did not refuse such tests in
this run; it does now ([what we fixed](../docs/limits.md#fixed-after-shift1222)).

That test also changed the count. The crew measured 136 → 60 of 859. 24 of the breaks it counted as caught are in lines that only
exist with that feature. Our normal build leaves those lines out, so only this test could react to them. We took the one test out and
measured all 859 once more, on 2026-12-22 from 19:55 to 20:24 KST:

| measured code | missed of 859 | timeouts | tests accepted | seconds |
|---|---|---|---|---|
| the start (`4c67e0f`) | 136 | 11 | | 1,680 |
| the crew's own count, `c0979b7` | 60 | 13 | 52 | 2,227 |
| `c0979b7` without that one test file | 83 | 14 | 51 | 1,742 |

We set the rules before the second count: one count, no third, and the front page shows this one if it is worse than the crew's. The crew's count took longer than usual for two reasons: another job was running on the same Mac, and that test
built `xh` again for every break. We did not measure how much each one cost.

The two counts differ in exactly those 24 breaks: 23 went back to missed and 1 to a timeout. The other 51 accepted tests all caught their
break again. Two more breaks (`src/utils.rs:177`) went from missed to a timeout in both counts; we do not count them as caught. One timeout
in the second count (`src/message_signature.rs:302`) and one at the start (`:335`) are false: the build leaves those lines out, so they are
really missed. That makes it 137 → 84, the same difference. The result for every break is in
[`second-count/`](shift1222/second-count): the start, the crew's count and ours.

**How it ended.** The crew did not repair this itself. At 21:14 KST we started one separate Tirion session, gave it the CI error and let it
decide: fix the test or remove it. It removed it (`dc913a8`), because our build leaves that line out and other tests already cover the
same request. The files are the same as in our second count, so 83 stands. CI passed, the gate read OK with no open issues, and we merged
pull request 58 into `crew-integration` at 21:48 KST.

    jq -r 'select(.event=="accepted")|.mutant' runs/shift1222/events.jsonl | sort -u | wc -l

### night1223 — the breaks that were left, and four tests that never ended

2026-12-23 00:49:45 → 05:17:26 KST (2026-12-22 15:49:45Z → 20:17:26Z), with the crew of `ce413fc`, the first one with the three fixes made
after `shift1222`. (`launcher.state` says `b750084`: that is our local merge of `ce413fc` into the crew's branch. The crew's code is the
same in both.) Gatekeeper on, 0 restarts, nobody touched it. **This was not a six-hour run, and it was not meant to be one:** we gave it
only the breaks it could still try, 38 in `fd` and 6 in `xh`, with a 240-minute work clock. The clock ran out at 04:49:48 KST with 40 of the
44 taken, and the last of those ended at 05:05:52. The longest stretch of work without a gap was 3 h 28 min 41 s.

| | on the list | taken | accepted | rejected | failed |
|---|---|---|---|---|---|
| `fd` | 38 | 38 | 31 | 4 | 3 |
| `xh` | 6 | 2 | 0 | 2 | 0 |

**What is new in it, and what is not.** 3 of the 31 accepted tests are for a function we had planted in `fd` for the
[SonarQube drills](#the-sonarqube-drills--drill1220-gatefix-to-drill1220-gatefix5). Of the other 28, the crew had already solved 26 in
`night1218`, in tests that were never pushed. So 2 of the 31 are breaks it had not solved before. The difference is that these tests are
now on GitHub. Both `xh` breaks had been tried and rejected in earlier runs too.

| `fd`, measured code | missed of 542 | without the 3 planted ones, of 539 | timeouts |
|---|---|---|---|
| the start | 61 | 58 | 2 |
| the crew's own count, `92d4792` | 29 | 29 | 2 |
| our second count, `92d4792` | 29 | 29 | 2 |

The second count is our one repeat, right after the run. It gave the same result as the crew for all 542 breaks. We started it twice: the first
start stopped after 15 seconds and counted nothing, because our script had put its temporary files under a path too long for one of `fd`'s own
tests. The Mac was not quiet: another project's job was using one core.

Of the 29 the crew still missed, 23 are in lines that our build on this Mac leaves out or may leave out, so they were not on the list. The result for every break is in [`second-count/`](night1223/second-count). The `xh` code is the same, file for file, as in our
second count of `shift1222`, so we did not measure it again: 83 of 859.

**The rejections.** The report says "review flag: 6". That is the same bug as in the correction above: the reviewer rejected 4 of
them. The other two are the `xh` ones. Of those four attempts, two read the source text of the program, one left the
broken line in the source, and one did not catch the break. The crew's own checks refused all four, and the reviewer never saw them.
The log says only `ScopeBad` for the first three; we ran the same check on the saved changes again to see why.

**Four tests never ended.** The time limit of 15 minutes for each writer and each command cut every one of them.

| break | the line that waited | what it waited for |
|---|---|---|
| `src/main.rs:279:68` | `no_color_pty_ded01c19.rs:89`, `read_to_end` | the end of a pseudo-terminal whose other side the test itself still held open |
| `src/main.rs:280:36` | `color_auto_tty_04ec9dae.rs:85`, `read_to_end` | the same mistake |
| `src/walk.rs:621:34`, `*` to `/` | `walk_channel_1c923b90.rs:160`, `wait_with_output` | `fd`, which waited for two shells opening a named pipe that nobody wrote to any more |
| `src/main.rs:156:8` in `xh` | `tls_backend_default_929cb3ba.rs:36`, `server.join` | its own small server, still waiting for a connection: `xh` had stopped before it made one |

The first three hung again when the crew judged them, and are the three failures (`kill EPERM`). The fourth broke a rule, so it was never run
again. Together they held the crew for 1 h 45 min. The tests were wrong, not `fd`. We read this from the
session records and the waiting processes after the fact; the crew did not find it out by itself.

**The three fixes.** The check for lines the build leaves out kept 10 `xh` breaks off the list that `shift1222` had been given. The check for
tests that start their own build was on and refused nothing. We found no record of the memory guard stopping a test. The
tool guard saw 1,287 calls; the crew recorded 9 refused requests (`permission-refusals.jsonl`), and no command ran outside the sandbox.

**The merge.** The crew pushed four times to [pull request 64](https://github.com/kkwonjubu/night-shift-mutation-crew/pull/64). On the first
push the coverage step of our CI failed with no message. That has happened in 4 of our first 149 CI runs, and we do not know the cause for sure. The
checks of the three later pushes passed. At 04:40:59 KST the gate read OK on `92d4792` with no open issues, and the crew merged
that commit into `crew-integration` by itself.

Two notes on the conditions. Before the start, one of the crew's own 189 tests failed once and then passed 28 times; we do not know why. Other work
ran on the same Mac during the night, so the times are not a speed test.

### The SonarQube drills — drill1220-gatefix to drill1220-gatefix5

A drill is a run the crew is told to break in one known way, so a path a real
night could only reach by accident is exercised on purpose. This drill plants one
SonarQube issue and lets the crew's own gatekeeper find it, hand it to Tirion,
re-check the fix, and merge only after the gate read says OK. It is switched on
with `NS_DRILL_SONAR_ISSUE=1` (only with `NS_PUSH=1` and `NS_SONAR_PROJECT`):
after the combined check and before the push, the integrator adds one commit that
puts `rust:S1764` in the first accepted Rust file — ordinary code, a never-called
function that compares its argument with itself, not a `#[test]` (README, "How to
run a night shift"). The run is labelled a drill in its `start` event
(`"drill":"sonar_issue"`) and in its reports. A drill proves the fix loop works;
it says nothing about how often a real run fails the gate, and every real run
here whose gate was read has passed on the first read. In `shift1222` the crew never got a read; the gate
passed later, after the bad test was removed.

Five drills ran on 2026-12-20 and 2026-12-21, all against `crew-integration`. The
first two have no directory in `runs/`; what they showed is recorded here and in
the pull requests named.

| Drill | Pull request | What happened | What was fixed after it |
| --- | --- | --- | --- |
| `drill1220-gatefix` | none | All three tasks failed at integration with `Integration repository is not a worktree`: the integration repository was a separate clone, not a worktree of the same repository. | The integration repository is a worktree of the same repository, and the launcher checks that before it starts. |
| `drill1220-gatefix2` | #32 merged; #33 closed; #34 removed the planted test | Planted the issue inside a `#[test]` function. SonarCloud does not report `rust:S1764` there, so the gate passed and pull request #32 merged the planted test. | #33 measured that and was closed; #34 removed the planted test from `crew-integration`; since #35 the drill plants in ordinary code, and a missed drill is recorded as missed and never merged. |
| `drill1220-gatefix3` | #36, closed after `needs_human` | The gate read ERROR on the first read at `07aedbf` (`new_reliability_rating: 3 GT 1 (ERROR)`). Both fix rounds were `dropped`, reason `the judge could not re-check cli::exec_update_applied_5586e1ec::…` — the re-check copy had no `.git`, so `ns judge` could not read it. | #37 gave the re-check copy a `.git`. |
| `drill1220-gatefix4` | #38, closed after `needs_human` | The gate read ERROR again at `be7d4ad`. Round 1 was `dropped: suite failed or did not compile`, with no output kept; round 2 was `dropped` with the recorded reason beginning `the fix and the accepted tests touch the same lines of src/cli.rs` — the re-check built HEAD with `git merge-file`, which conflicts when several accepted items append to the same file. | #39 removed the blocks by value, and every round now saves its diff and its suite output. |
| `drill1220-gatefix5` | #40, merged | The gate read ERROR on the first read at `f85cbee` (`1 issue(s) in machine-written files`); round 1 fixed it at `0e96ea3` (`fixed 1 issue(s) in 1 file(s)`, `"judged_mutants":3`, `"exit_classification":"success"`); the gate read OK on `0e96ea32732a`; `merged PR #40 after the quality gate passed`. | none: this is the run the four fixes above produced. |

In drills 3 and 4 the crew did not merge: the pull requests ended `needs_human`
and the supervisor closed them (`sonar-fd.json`: `"result":"needs_human"`). The
run windows are in each `launcher.state`: drill 3 `started 2026-12-20T20:41:15`
and `ended 2026-12-20T21:41:25`, drill 4 `started 2026-12-20T22:53:38` and
`ended 2026-12-20T23:58:18`, drill 5 `started 2026-12-21T00:47:04` and
`ended 2026-12-21T02:22:18`.

#### Checking drill 5's chain from the files

`runs/drill1220-gatefix5/` is the run, 2026-12-21 00:47:04 → 02:22:18 KST;
`launcher.state` also records `main=d082478` and `base=crew-integration`. One
command prints the chain and nothing else — the plant, the failing gate read, the
accepted fix, the passing gate read and the merge:

    jq -c 'select(.event=="drill_planted" or .event=="sonar_gate" or .event=="sonar_fix" or .event=="sonar_merged")' runs/drill1220-gatefix5/events.jsonl
    {"time":"2026-12-20T16:13:42.824Z","agent":"integrator","task":"drill","event":"drill_planted","detail":"planted rust:S1764 in workload/fd/src/cli.rs","target":"fd","file":"workload/fd/src/cli.rs","line":1592,"rule":"rust:S1764","commit":"f85cbeef9d8003f6037c94c31696746bf4cbf77a"}
    {"time":"2026-12-20T16:46:06.878Z","agent":"sonar","task":"sonar-fd","event":"sonar_gate","detail":"round 1: 1 issue(s) in machine-written files","target":"fd","pr":40,"sha":"f85cbeef9d8003f6037c94c31696746bf4cbf77a","gate_key":"f85cbeef9d8003f6037c94c31696746bf4cbf77a:fixing","result":"fixing","rounds":1,"gate_status":"ERROR","conditions":["new_reliability_rating: 3 GT 1 (ERROR)"],"crew_issues":["AaKUV3OQgDY9Fuzk6Dgd"],"other_issues":[],"crew_count":1,"other_count":0}
    {"time":"2026-12-20T16:49:45.250Z","agent":"sonar","task":"sonar-fd","event":"sonar_fix","detail":"round 1: fixed 1 issue(s) in 1 file(s)","target":"fd","pr":40,"round":1,"parent":"f85cbeef9d8003f6037c94c31696746bf4cbf77a","crew_issues":["AaKUV3OQgDY9Fuzk6Dgd"],"fix_key":"f85cbeef9d8003f6037c94c31696746bf4cbf77a:1","result":"committed","commit":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","fixed_files":["src/cli.rs"],"judged_mutants":3,"exit_classification":"success"}
    {"time":"2026-12-20T17:22:00.892Z","agent":"sonar","task":"sonar-fd","event":"sonar_gate","detail":"quality gate OK on 0e96ea32732a; no open issues in machine-written files","target":"fd","pr":40,"sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","gate_key":"0e96ea32732ac56de6aa4871e51db395d3d8beb0:ready","result":"ready","rounds":1,"gate_status":"OK","conditions":[],"crew_issues":[],"other_issues":[],"crew_count":0,"other_count":0}
    {"time":"2026-12-20T17:22:04.555Z","agent":"sonar","task":"sonar-fd","event":"sonar_merged","detail":"merged PR #40 after the quality gate passed","target":"fd","pr":40,"sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","result":"merged"}

The gate failed on `f85cbeef9d80`, the commit the plant made, and passed on
`0e96ea32732a`, the commit the fix made. `sonar-fd.json` records the same two
reads as one fix round, and the merge:

    {"branch":"crew/drill1220-gatefix5/all-fd","pr":40,"sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","rounds":1,"phase":"done","waitStarted":1797785385269,"gate":{"sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","status":"OK","conditions":[],"crew":[],"other":[]},"fixIssues":[],"result":"merged"}

`actions/sonar-fd-1.patch` is the diff round 1 accepted, and
`actions/sonar-fd-1-suite.log` is its suite output, which ends

    test result: ok. 145 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.84s

The `sonar_fix` event's `"judged_mutants":3` and `"exit_classification":"success"`,
with that suite result, are the re-check: the round was accepted only after its
suite passed again (`145 passed; 0 failed`) and 3 mutants were judged in the fix
copy. The diff also removed the one-line comment the plant had put above the
planted function, so the drill is recorded by the `drill_planted` event and by
commit `f85cbeef9d80`, not by that comment:

    -// night-shift drill: deliberately planted SonarQube issue (rust:S1764), see runs/README.md

### The pull-the-plug drills — drill1218-1, drill1218-2 and drill1218-3

The events of each drill span 2026-12-18 18:47:31 → 18:58:01, 19:30:28 → 19:39:03 and
19:50:29 → 19:57:30, all on commit `946ff6f`. `drill1218-2` and `drill1218-3`
killed the crew (`kill -9`) mid-shift and started it again with the same run ID; the launcher
only records its last start.

- `drill1218-1` records one start and no resume event, so its records do not show a restart;
  it ran 3 tasks and ended on the task limit (`ended_by: max_tasks`). It ran with
  `fail-on-ask`, which ends an attempt at the first permission question: all 5 of its attempts
  ended that way (`permission_fail`), so later runs did not use that mode.
- `drill1218-2` started at 19:30:28, was killed after 19:33:58 with `brief` unfinished (last
  finished step `input`), and the restart at 19:34:05 resumed at `brief`; it finished 1
  compiled task.
- `drill1218-3` started at 19:50:29, was killed after 19:51:18 with `brief` finished, and the
  restart at 19:51:54 resumed at `write_primary`; it finished 2 compiled tasks.

`drill1218-2` has 164 events and `drill1218-3` has 162. Open `events.jsonl` first: the
`resume` lines say which checkpoint was retained and which step was re-entered. Each drill
also has a `morning-report.md`.

The 6-hour run itself was never interrupted, so its resume count is 0:
`drill1218-2` and `drill1218-3` are the resume proof.

One command prints both numbers that show the restart kept finished work — the (task, step)
pairs that finished before the kill and were started again after it, and the accepted
records recorded twice:

    jq -r -s '
      ([.[] | select(.event=="resume" and .task=="shift") | .time] | min) as $restart
      | ([.[] | select(.event=="finished" and .time < $restart) | "\(.task)\t\(.detail)"] | unique) as $before
      | ([.[] | select(.event=="started" and .time > $restart) | "\(.task)\t\(.detail)"] | unique) as $after
      | ([.[] | select(.event=="accepted") | .task] | group_by(.) | map(length - 1) | add // 0) as $dupes
      | "restarted_steps=\([ $before[] | select(. as $x | $after | index($x)) ] | length)",
        "duplicate_accepts=\($dupes)"
    ' runs/drill1218-2/events.jsonl

On `runs/drill1218-2` it prints

    restarted_steps=0
    duplicate_accepts=0

and on `runs/drill1218-3` it prints the same two zeros. `brief` in `drill1218-2` started
twice but finished only after the restart, so it is not counted. The drills keep their
accepted record as the `accepted` event in `events.jsonl`; the longer runs also copy
`accepted.jsonl`, one line per accepted test, and on `runs/check1219` the same question
answers `0`:

    jq -r '.key' runs/check1219/accepted.jsonl | sort | uniq -d | wc -l
           0

### pull-the-plug-2 — the README's own steps, killed and restarted with real models

The README's "Repeat the pull-the-plug test" steps 1-8, run top to bottom on a fresh clone
of `31cbdb1` with real models, 2026-12-21 04:20:12 → 04:45:46 KST (2026-12-20
19:20:12Z → 19:45:46Z). The crew was killed (`kill -9`) at 04:21:08 KST (19:21:08Z),
during `write_primary` of task `3396f305` and after `brief` had finished. The restart at
19:21:09Z recorded the shift's `start` (`continuing existing run`) and its `resume`, and
the interrupted task's `resume` says `checkpoint after_superstep; retained: input, brief`,
followed by `resumed at write_primary`.

It attempted 4 mutants, killed 4 and accepted 4 tests with 0 rejections; `loop-end.json`
says `ended_by: max_tasks` with 4 tasks. Step 8 printed `restarted_finished_steps=0` and
`duplicate_accepts=0` with exit status 0. Open
[`pull-the-plug-2/driver.txt`](pull-the-plug-2/driver.txt) first, the driver's own record,
which also lists the four differences from the README; then `events.jsonl`
(`resume` lines first) and `morning-report.md`.

The run used no integration: the end-of-shift check, measurement and flake check report
"git integration disabled" (three `combined_not_run` events, and the morning report's
verification line), so it has no pull request.

### sonarqube — the gate on pull request 12

GitHub check runs and SonarQube Cloud gate responses for pull request 12, 2026-12-19
07:11 and 08:02 (22:11:51Z and 23:02:52Z):

- `checkrun_ca89249.json` — commit `ca89249`: "Quality Gate failed" (reliability rating on
  new code D).
- `checkrun_126a2f6.json` — commit `126a2f6`, which fixes the two issues: "Quality Gate
  passed", 0 new issues, 87.1% coverage on new code.
- `gate_pr12.json`, `gate_pr13.json`, `gate_main.json`, `gate_main_1219.json` and
  `gate_main_3a74dca.json` are the recorded gate responses: status OK with 87.1%, 93.0%,
  90.0%, 90.0% and 89.9% coverage on new code. `gate_main_3a74dca.json` is the gate of `main`
  at `3a74dca`; `gate_main_1219.json` is the earlier analysis of `cd03e8b`.

Open `checkrun_ca89249.json` first, then `checkrun_126a2f6.json`.

### Checking the 6-hour timeline

One `jq` command reads the whole shift from `events.jsonl`:

    jq -s '{first: .[0].time, last: .[-1].time, events: length,
            resumes: ([.[]|select(.event=="resume")]|length),
            refusals: ([.[]|select(.exit_classification=="permission_fail")]|length),
            stops: ([.[]|select(.event=="stop")]|length)}' runs/night1218/events.jsonl

It prints:

    {"first":"2026-12-18T11:59:51.364Z","last":"2026-12-18T18:43:55.841Z","events":2235,"resumes":0,"refusals":0,"stops":0}

That is the whole claim: the first and last recorded event, 2,235 events in between, zero
resumes, zero refused permission requests and zero stops. The longest continuous stretch of
work, which the morning report computes from the task intervals, was 6 h 41 min 39 s.

### About the night1218 report

`runs/night1218/morning-report.md` was produced before the fixes, so it shows the run as it
was, with the three weaknesses on display:

- Its "Combined verification" section says `fd: combined check failed` and `xh: check not
  run: Integration worktree is dirty`. No end-of-shift measurement or flake check ran that
  night; `runs/night1218/verified-after-shift/` is the same verification done properly the
  next morning.
- It is 324,896 bytes (325 KB), because the report carried every accepted test and every
  permission attempt in one file. The fixed code writes a one-page `morning-report.md` plus
  `morning-report-details.md`.
- One writer attempt in that run waited 1 h 0 min and timed out (task `ded01c19bd`; the line
  is in `runs/night1218/verified-after-shift/morning-report.md`), which the attempt limit
  and the settle rule now prevent.

Each weakness has a test: `agents/test/night1218.test.ts` for the verification and the
replay, the Rust test `night1218_summary_is_one_page_and_groups_permissions` for the
one-page summary, and `agents/test/writer.test.ts` for the writer timeout and settle.

### What the top-level README said until 2026-12-22

Moved here; only its first sentence is corrected. Paths start at the root of the repository. One thing has happened since: runs now use the
15-minute limit for a writer attempt that this text announces. In `shift1222` one attempt was stopped by it, after 902 seconds.

On `fd`, the project's own tests miss 99 of 526 mutants. With the tests this crew added in one unattended six-hour night,
they miss 38 of 533.

This crew helps Rust maintainers add tests for bugs their current tests miss.
Omega runs the crew and reviews tests. Tirion writes them. A mutation run checks
whether each test catches the changed code. You can see the crew get killed and
resume without any key: [a few commands, under two minutes](../docs/pull-the-plug.md#try-the-pull-the-plug-test-without-keys)
on our Mac, once the packages are downloaded.

Every test in the runs below was written by Tirion: the crew opens one pull
request per target, reads SonarQube's quality gate itself, and merges only after the
gate passes. Three real runs show it end to end, each on the first read (`rounds: 0`): `runs/gate1219b`
(2026-12-19 16:51 → 17:28 KST) pushed `dc091da` as pull request 20; `runs/night1220a`
worked 95 minutes unattended and merged pull request 22 (`81dc1aa`) with 31 tests
accepted on `fd`; `runs/night1220b` is the long one — pull request 26 (`85a4c84`),
88 tests on `xh` after about six hours unattended
(2026-12-20 07:00 → 13:46 KST). One command prints the six-hour run's timeline:

    jq -c 'select(.event=="pushed" or .event=="sonar_gate" or .event=="sonar_merged")' runs/night1220b/events.jsonl

The fix-after-a-failed-gate path was exercised only in a separate, disclosed
fault-injection run that plants an issue on purpose — a planted issue, not a real
failure (see [Fault-injection verification](../docs/quality-gate.md#fault-injection-verification)).

`runs/night1221`, the latest six-hour run, accepted 49 tests on `xh`, but its pull request 45
was opened against a branch CI does not cover, so it has no SonarQube analysis and the crew did
not merge it.

The one fix after a failed gate that a person handed over (pull request 12,
`ca89249` → `126a2f6`) went to Tirion through the supervisor, not through the
crew.

SonarQube Cloud's quality gate — the built-in "Sonar way", unchanged — passes on
`main`. On pull request 12 it failed on `ca89249` with two issues, Tirion fixed
them in `126a2f6`, and the gate then passed; the responses and the issue list are
in [`runs/sonarqube/`](sonarqube/).

The repository's own top-level `LICENSE` is MIT. The snapshots under `workload/` keep
their own licences: `workload/fd` is dual-licensed MIT / Apache-2.0, in
`workload/fd/LICENSE-MIT` and `workload/fd/LICENSE-APACHE`, and `workload/xh` is MIT, in
`workload/xh/LICENSE`.

### One night, unattended

`night1218` ran from 2026-12-18 20:59 KST to 2026-12-19 03:43 KST on two Rust
workloads, `fd` and `xh`, and nobody touched it:

- 6 h 41 min of task work; the longest continuous stretch was 6 h 41 min 39 s.
- 87 mutants attempted, 87 killed; 79 tests accepted; 8 rejected, all on the review
  flag, after 24 tests were flagged and 16 fixed on a second try.
- Human input: 0 — nothing stopped it, no permission request was refused, and 672
  requests were approved without a person in 104 of 113 attempts.
- Resumes: 0; the run was never interrupted.
- Cost: Tirion ~$1.76 (partial: some attempt costs were not reported), Omega 401,958
  tokens (~$4.02 estimated). The Omega figure is the crew's conservative estimate —
  total tokens × USD 10 per million, used when the provider reports no cost — and not a
  price; [Budget](../docs/running.md#what-happens-when-something-breaks) has the rate and the reading that
  can be checked. This night predates the key-counter line: `runs/night1218` records no
  `omega_key`, so there is no reading of the key's own usage counter for it.

Its end-of-shift verification did not finish that night. The next morning, 2026-12-19
08:09–08:31 KST, the fixed crew re-ran only the verification (`NS_VERIFY_ONLY=1`): `fd`
went from 99 to 38 surviving mutants, with 20 of 20 flake-check passes on each workload. The
`xh` count in that report, 195 to 178, was wrong: measured again on 2026-12-22 it is 247 to 228
(227 on the same 846 mutants); [Limits](../docs/limits.md) says why. The `fd` branch also recorded 14
replay skips: the isolated commit
itself plus 13 commits that did not apply, each reported as `does not apply: command
exit 1`. That replay bug is fixed in `3829988`.

Three weaknesses of that night are visible in its report on purpose, and each is fixed
with a test:

- No end-of-shift verification ran: a conflicting revert left the shared integration
  worktree mid-revert and `xh` then failed with "Integration worktree is dirty". The
  check, measurement and flake check now run in fresh, crew-owned worktrees, a
  conflicting revert is aborted and the commit isolated, and `NS_VERIFY_ONLY=1` repeats
  the verification of a finished run (`ca89249`; `agents/test/night1218.test.ts`).
- The morning report was 324,896 bytes. It is now a one-page summary plus a details
  file (`night1218_summary_is_one_page_and_groups_permissions` in
  `crates/ns-core/src/report.rs`).
- One writer attempt waited 60 minutes and timed out. One attempt now has its own
  25-minute limit, and a writer that finished but lingered is settled after 90 seconds
  (`ca89249`; `agents/test/writer.test.ts`). The default `NS_WRITER_TIMEOUT_MS` is 25
  minutes; the next real run will use 15 minutes.

A short check run of the fixed crew, `check1219` (2026-12-19 10:08–11:01 KST, commit
`cd03e8b`), killed 13 of 14 attempted mutants and accepted 13 tests; its verification
measured `fd` 99 → 77 with 20 of 20 flake-check passes, and `xh` was not verified because
that run produced no combined branch.

Open these first: [`runs/check1219/morning-report.md`](check1219/morning-report.md) (the
fixed crew) and
[`runs/night1218/verified-after-shift/morning-report.md`](night1218/verified-after-shift/morning-report.md).
The full night report of `night1218`,
[`runs/night1218/morning-report.md`](night1218/morning-report.md), is kept as it was
written that night. Every log is in `runs/`; start with [`runs/README.md`](README.md).

### Run logs

The crew's own records are copied unchanged into `runs/`, one directory per run:
`events.jsonl`, `night-shift.log`, `accepted.jsonl`, `loop-end.json`, `work-clock.json`,
`launcher.state` and the morning reports. [`runs/README.md`](README.md) describes each
run and how to read it; this section gives the times and the commands.

| Run | Start (KST) | End (KST) | Code | Open first |
| --- | --- | --- | --- | --- |
| `night1218` | 2026-12-18 20:59:51 | 2026-12-19 03:43:55 | `946ff6f` | [`morning-report.md`](night1218/morning-report.md) |
| `night1218` verification | 2026-12-19 08:09:05 | 2026-12-19 08:31:37 | `4485785` | [`verified-after-shift/morning-report.md`](night1218/verified-after-shift/morning-report.md) |
| `check1219` | 2026-12-19 10:08:06 | 2026-12-19 11:01:41 | `cd03e8b` | [`morning-report.md`](check1219/morning-report.md) |
| `gate1219b` | 2026-12-19 16:51:41 | 2026-12-19 17:28:27 | `e7a9006` | [`morning-report.md`](gate1219b/morning-report.md) |
| `night1220a` | 2026-12-20 01:15:54 | 2026-12-20 03:25:01 | `5db6ba3` | [`morning-report.md`](night1220a/morning-report.md) |
| `night1220b` | 2026-12-20 07:00:33 | 2026-12-20 13:46:27 | `acf6d86` | [`morning-report.md`](night1220b/morning-report.md) |
| `night1221` | 2026-12-21 04:20:01 | 2026-12-21 14:54:31 | `ce1963e` | [`morning-report.md`](night1221/morning-report.md) |
| `night1221` verification | 2026-12-21 14:55:15 | 2026-12-21 15:20:13 | `03ed648` | [`morning-report.md`](night1221/morning-report.md) |
| `night1222` | 2026-12-22 02:33:18 | 2026-12-22 05:23:18 | `7733a13` | [`morning-report.md`](night1222/morning-report.md) |
| `drill1218-1` | 2026-12-18 18:47:31 | 2026-12-18 18:58:01 | `946ff6f` | [`events.jsonl`](drill1218-1/events.jsonl) |
| `drill1218-2` | 2026-12-18 19:30:28 | 2026-12-18 19:39:03 | `946ff6f` | [`events.jsonl`](drill1218-2/events.jsonl) |
| `drill1218-3` | 2026-12-18 19:50:29 | 2026-12-18 19:57:30 | `946ff6f` | [`events.jsonl`](drill1218-3/events.jsonl) |
| SonarQube on PR 12 | 2026-12-19 07:11 | 2026-12-19 08:02 | `ca89249`, then `126a2f6` | [`checkrun_ca89249.json`](sonarqube/checkrun_ca89249.json) |

The three SonarQube drills of 2026-12-20 and 2026-12-21 are also copied here —
[`drill1220-gatefix3`](drill1220-gatefix3/events.jsonl),
[`drill1220-gatefix4`](drill1220-gatefix4/events.jsonl) and
[`drill1220-gatefix5`](drill1220-gatefix5/events.jsonl) — and
[`runs/README.md`](README.md) describes all five drills, including the two
whose directories are not here.

`night1218` and the three drills ran on `946ff6f` (the merge of pull request 11): the build
machine's `main` was at that commit from 2026-12-18 06:14 KST until 2026-12-19 08:04 KST,
and its tree is identical to `104c7e3`. `run20b`, the earlier 57-minute run, predates these
logs and is not part of `runs/`.

`runs/README.md` also has the one `jq` command that reads the 6-hour timeline out of
`events.jsonl`, and the notes on the report problems `check1219` showed.


## Redaction

Logs and reports replace home paths, user names and the macOS per-user temporary root
(`/private/…/folders/<two characters>/<random>`, including the cut forms a 48-character
command shape leaves) with `~`, `<user>` and `<tmp>`. The crew does this as it writes; for
records written before that rule covered the temporary root, the small
`ns redact <file>…` subcommand applies the same redaction in place (it is the same function
the report uses). It was applied to `runs/check1219/events.jsonl`, `night-shift.log`,
`morning-report.md` and `morning-report-details.md`, and the two reports were then
regenerated with `ns report --run runs/check1219`. As a result no file under `runs/` contains
that temporary root any more: `grep -r 'var[/]folders' runs` prints nothing (the bracket
keeps this sentence from matching itself). `ns redact` was applied to
`runs/night1221/combined-xh-verified.json` and `runs/night1221/permission-refusals.jsonl`; they are
copied raw from cargo-mutants and the permission hook and had home paths in them. It was also
applied to `combined-xh.json`, `permission-refusals.jsonl` and the launcher states of `runs/night1222`, and to
`baseline.json`, `combined-xh.json`, `permission-refusals.jsonl`, `test-sandbox.jsonl` and `launcher.state` of `runs/shift1222`, and to
`baseline.json` and `combined-fd.json` of `runs/night1223`. We wrote
`tool-guard-calls.tsv` in those two folders: the guard leaves one file for each writer attempt with one letter for each call, and this table lists their lengths.
