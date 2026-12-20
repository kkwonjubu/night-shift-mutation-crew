# Run logs

Every run in this directory is a copy of the crew's own records: `events.jsonl` (one JSON
event per line), `night-shift.log` (the same events as text), `accepted.jsonl` (one line per
accepted test), `loop-end.json`, `work-clock.json`, `launcher.state` and the morning reports.
Nothing here was edited, except the redaction described at the end.

Times are Korean standard time (UTC+09:00); the event files themselves are UTC. Open a
report first, then the events when you want the evidence.

## night1218 — the first 6-hour unattended run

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

## night1218/verified-after-shift — the end-of-shift verification, re-run the next morning

2026-12-19 08:09:05 → 08:31:37 (23:09:06Z → 23:31:24Z), on commit `4485785` (the merge of
pull request 12), by the fixed crew with `NS_VERIFY_ONLY=1`. It re-runs only the check,
measurement and flake check of a finished run; task results, accepted records and the shift's
own times are untouched. Its `fd` record has 14 replay skips: the isolated commit plus 13 that
did not apply.

Open first `runs/night1218/verified-after-shift/morning-report.md`. Its full detail is in
`morning-report-details.md`, and `verify-events.jsonl` (24 events) holds the evidence.
`launcher.state` records the run ID, the commit and the window.

## check1219 — a short run of the fixed crew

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
`NS_TIRION_SHELL_SANDBOX=required`.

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
`xh` — `target_discovery` records 195 surviving mutants, 144 of them compiled — but the run
reached the 14-task limit before any `xh` mutant was selected, so there was no `xh` branch
for the check, measurement and flake check to run on:

    jq -r 'select(.event=="selected") | .target' runs/check1219/events.jsonl | sort | uniq -c
      14 fd

`loop-end.json` says `ended_by: max_tasks` with 14 tasks, and the three `combined_not_run`
events carry `"reason":"no combined branch"` for `xh`.

## gate1219b — the crew merges a pull request by itself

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

## night1220a — 95 minutes of unattended work, then the same decision

2026-12-20 01:15:54 → 03:25:01 KST (2026-12-19 16:15:54Z → 18:25:01Z), on `5db6ba3`, the tip
of `crew-integration`, so the writer copies and the integration base were the same tree. The
crew attempted 34 mutants, killed 33, accepted 31 tests and rejected 3 on the review flag,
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

## night1220b — six hours on xh, one stop of our own, and a merge after the restart

2026-12-20 07:00:33 → 13:46:27 KST (2026-12-19 22:00:33Z → 2026-12-20 04:46:27Z), on `acf6d86`,
the tip of `crew-integration` (it includes pull request 21), with the gatekeeper on and the
targets in the order `xh` then `fd`. The crew attempted 100 mutants, killed 89 and accepted 88
tests; 12 were rejected on the review flag, all on `xh`, and no `fd` mutant was selected, because
the work loop reached its task limit first (`loop-end.json`: `ended_by: max_tasks`, 100 tasks).
The combined branch `crew/night1220b/all-xh` (`85a4c84`) passed the combined check at 13:03 KST.

The measurement step is where this run went wrong, and the mistake is ours: at 13:08 the
supervisor's launcher stopped the crew because its process-memory limit — a night-time setting
left in by mistake — was exceeded (`launcher.state`: `stop 13:08:29: … rss=7GB`). The measurement
is recorded as `combined_measure_failed` (`command stopped by SIGTERM`) and the flake check as
`combined_not_run` (`STOP`). At 13:12 the supervisor started the crew again with the same
configuration (the launcher kept the work clock so the configuration hash would match), and the
crew resumed instead of starting over: it ran no new task,
repeated the flake check (20 passes, 0 failures), pushed `85a4c84`, opened pull request 26
against `crew-integration`, read the quality gate (OK on `85a4c84`, no open issues in the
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

## The pull-the-plug drills — drill1218-1, drill1218-2 and drill1218-3

The events of each drill span 2026-12-18 18:47:31 → 18:58:01, 19:30:28 → 19:39:03 and
19:50:29 → 19:57:30, all on commit `946ff6f`. The drills killed the crew (`kill -9`)
mid-shift and started it again with the same run ID; the launcher only records its last
start.

- `drill1218-1` records one start and no resume event, so its records do not show a restart;
  it ran 3 tasks and ended on the task limit (`ended_by: max_tasks`).
- `drill1218-2` started at 19:30:28, was killed after 19:33:58 with `brief` unfinished (last
  finished step `input`), and the restart at 19:34:05 resumed at `brief`; it finished 1
  compiled task.
- `drill1218-3` started at 19:50:29, was killed after 19:51:18 with `brief` finished, and the
  restart at 19:51:54 resumed at `write_primary`; it finished 2 compiled tasks.

`drill1218-2` has 164 events and `drill1218-3` has 162. Open `events.jsonl` first: the
`resume` lines say which checkpoint was retained and which step was re-entered. Each drill
also has a `morning-report.md`.

The 6-hour run itself was never interrupted, so its resume count is 0: these three drills
are the resume proof.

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

## sonarqube — the gate on pull request 12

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

## Checking the 6-hour timeline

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

## About the night1218 report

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
keeps this sentence from matching itself).
