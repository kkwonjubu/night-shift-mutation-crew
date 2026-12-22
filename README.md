# night-shift-mutation-crew

On the same 526 mutants of `fd`, the project's own tests miss 99. With the tests this
crew added in one unattended six-hour night, they miss 38.

This crew helps Rust maintainers add tests for bugs their current tests miss.
Omega runs the crew and reviews tests. Tirion writes them. A mutation run checks
whether each test catches the changed code. You can see the crew get killed and
resume without any key: [a few commands, under two minutes](#try-the-pull-the-plug-test-without-keys)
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
failure (see [Fault-injection verification](#fault-injection-verification)).

`runs/night1221`, the latest six-hour run, accepted 49 tests on `xh`, but its pull request 45
was opened against a branch CI does not cover, so it has no SonarQube analysis and the crew did
not merge it.

The one fix after a failed gate that a person handed over (pull request 12,
`ca89249` → `126a2f6`) went to Tirion through the supervisor, not through the
crew.

SonarQube Cloud's quality gate — the built-in "Sonar way", unchanged — passes on
`main`. On pull request 12 it failed on `ca89249` with two issues, Tirion fixed
them in `126a2f6`, and the gate then passed; the responses and the issue list are
in [`runs/sonarqube/`](runs/sonarqube/).

The repository's own top-level `LICENSE` is MIT. The snapshots under `workload/` keep
their own licences: `workload/fd` is dual-licensed MIT / Apache-2.0, in
`workload/fd/LICENSE-MIT` and `workload/fd/LICENSE-APACHE`, and `workload/xh` is MIT, in
`workload/xh/LICENSE`.

## One night, unattended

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
  price; [Budget](#what-happens-when-something-breaks) has the rate and the reading that
  can be checked. This night predates the key-counter line: `runs/night1218` records no
  `omega_key`, so there is no reading of the key's own usage counter for it.

Its end-of-shift verification did not finish that night. The next morning, 2026-12-19
08:09–08:31 KST, the fixed crew re-ran only the verification (`NS_VERIFY_ONLY=1`): `fd`
went from 99 to 38 surviving mutants, with 20 of 20 flake-check passes on each workload. The
`xh` count in that report, 195 to 178, was wrong: measured again on 2026-12-22 it is 247 to 228
(227 on the same 846 mutants); [Limits](#limits) says why. The `fd` branch also recorded 14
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

Open these first: [`runs/check1219/morning-report.md`](runs/check1219/morning-report.md) (the
fixed crew) and
[`runs/night1218/verified-after-shift/morning-report.md`](runs/night1218/verified-after-shift/morning-report.md).
The full night report of `night1218`,
[`runs/night1218/morning-report.md`](runs/night1218/morning-report.md), is kept as it was
written that night. Every log is in `runs/`; start with [`runs/README.md`](runs/README.md).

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
(see [Fault-injection verification](#fault-injection-verification)).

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

## Run logs

The crew's own records are copied unchanged into `runs/`, one directory per run:
`events.jsonl`, `night-shift.log`, `accepted.jsonl`, `loop-end.json`, `work-clock.json`,
`launcher.state` and the morning reports. [`runs/README.md`](runs/README.md) describes each
run and how to read it; this section gives the times and the commands.

| Run | Start (KST) | End (KST) | Code | Open first |
| --- | --- | --- | --- | --- |
| `night1218` | 2026-12-18 20:59:51 | 2026-12-19 03:43:55 | `946ff6f` | [`morning-report.md`](runs/night1218/morning-report.md) |
| `night1218` verification | 2026-12-19 08:09:05 | 2026-12-19 08:31:37 | `4485785` | [`verified-after-shift/morning-report.md`](runs/night1218/verified-after-shift/morning-report.md) |
| `check1219` | 2026-12-19 10:08:06 | 2026-12-19 11:01:41 | `cd03e8b` | [`morning-report.md`](runs/check1219/morning-report.md) |
| `gate1219b` | 2026-12-19 16:51:41 | 2026-12-19 17:28:27 | `e7a9006` | [`morning-report.md`](runs/gate1219b/morning-report.md) |
| `night1220a` | 2026-12-20 01:15:54 | 2026-12-20 03:25:01 | `5db6ba3` | [`morning-report.md`](runs/night1220a/morning-report.md) |
| `night1220b` | 2026-12-20 07:00:33 | 2026-12-20 13:46:27 | `acf6d86` | [`morning-report.md`](runs/night1220b/morning-report.md) |
| `night1221` | 2026-12-21 04:20:01 | 2026-12-21 14:54:31 | `ce1963e` | [`morning-report.md`](runs/night1221/morning-report.md) |
| `night1221` verification | 2026-12-21 14:55:15 | 2026-12-21 15:20:13 | `03ed648` | [`morning-report.md`](runs/night1221/morning-report.md) |
| `night1222` | 2026-12-22 02:33:18 | 2026-12-22 05:23:18 | `7733a13` | [`morning-report.md`](runs/night1222/morning-report.md) |
| `drill1218-1` | 2026-12-18 18:47:31 | 2026-12-18 18:58:01 | `946ff6f` | [`events.jsonl`](runs/drill1218-1/events.jsonl) |
| `drill1218-2` | 2026-12-18 19:30:28 | 2026-12-18 19:39:03 | `946ff6f` | [`events.jsonl`](runs/drill1218-2/events.jsonl) |
| `drill1218-3` | 2026-12-18 19:50:29 | 2026-12-18 19:57:30 | `946ff6f` | [`events.jsonl`](runs/drill1218-3/events.jsonl) |
| SonarQube on PR 12 | 2026-12-19 07:11 | 2026-12-19 08:02 | `ca89249`, then `126a2f6` | [`checkrun_ca89249.json`](runs/sonarqube/checkrun_ca89249.json) |

The three SonarQube drills of 2026-12-20 and 2026-12-21 are also copied here —
[`drill1220-gatefix3`](runs/drill1220-gatefix3/events.jsonl),
[`drill1220-gatefix4`](runs/drill1220-gatefix4/events.jsonl) and
[`drill1220-gatefix5`](runs/drill1220-gatefix5/events.jsonl) — and
[`runs/README.md`](runs/README.md) describes all five drills, including the two
whose directories are not here.

`night1218` and the three drills ran on `946ff6f` (the merge of pull request 11): the build
machine's `main` was at that commit from 2026-12-18 06:14 KST until 2026-12-19 08:04 KST,
and its tree is identical to `104c7e3`. `run20b`, the earlier 57-minute run, predates these
logs and is not part of `runs/`.

`runs/README.md` also has the one `jq` command that reads the 6-hour timeline out of
`events.jsonl`, and the notes on the report problems `check1219` showed.

### Repeat the pull-the-plug test

The keyless path in
["Try the pull-the-plug test without keys"](#try-the-pull-the-plug-test-without-keys)
fakes the models and needs no account. The real path below runs from a fresh
checkout on macOS, top to bottom, with the key kept in the environment.

1. Check the tools. Git, `jq`, Rust with Cargo, Node.js >= 22.18 with npm, and Tirion:

       export TIRION_DISABLE_UPDATE_CHECK=1
       export TIRION_DISABLE_SELF_UPDATE=1
       git --version
       jq --version
       cargo --version
       node --version        # v22.18 or later
       tirion --version      # tirion 0.2.0.965+fbccd80ecf14

   Set the two `TIRION_DISABLE_*` lines before the first `tirion` command: they keep the
   version fixed, so the one printed here is the one the run uses, and the launcher
   records that version at the start and the end ([How to run a night
   shift](#how-to-run-a-night-shift)).

   `tirion --version` prints the build the runs used: `runs/night1218/launcher.state` and
   each drill's `launcher.state` record the same string on their `tirion_start` line,
   `tirion_start=tirion 0.2.0.965+fbccd80ecf14 sha=158cd3eadb02562c`.

   Install the two extra tools: `cargo install --locked cargo-mutants`, and Tirion
   (the app from the Tirion site, or the installer above).

2. Build. From the repository root:

       cargo build --release -p ns
       cd agents
       npm ci --ignore-scripts
       npm run build
       cd ..

3. Sign in to Tirion once, in the configuration directory the run will use, and check
   the profile. With an empty configuration, run these three in this order; the sign-in
   stores its own credential:

       export TIRION_HOME="$HOME/.tirion-run"    # a new, empty directory outside this checkout
       tirion auth login openrouter              # follow the prompt it opens
       tirion auth status openrouter             # one row per provider

   The `openrouter` row reads `openrouter  ✓  ok   stored (User)` when `TERM` names a
   terminal (for example `xterm-256color` in a Terminal window), and
   `openrouter  + ok    stored (User)` when `TERM` is unset or `dumb` (for example a
   command run over `ssh` without a terminal). Check the status column only:
   it says `ok`, as `✓` or as `+`, and `source` says where the credential came from. If the
   row does not say `ok` (`✓` or `+`), the login did not take; repeat it. Tirion prints
   this table on standard error, so a script that checks it must capture stderr (`2>&1`).
   No secret is written by these commands.

   A `TIRION_HOME` that is already signed in can skip the login and run the status check
   alone, as `pull-the-plug-2` did.

4. Put the key and the model names in the environment. `scripts/run-shift.sh` reads
   `OMEGA_OPENROUTER_API_KEY` and passes it only to the crew:

       export OMEGA_OPENROUTER_API_KEY='<your OpenRouter key>'
       export NS_BUILD_PROFILE=openrouter
       export NS_PRIMARY_MODEL=deepseek/deepseek-v4.1-flash-1017
       export NS_SECOND_MODEL=deepseek/deepseek-v4.1-flash-1214   # must differ
       export NS_OMEGA_MODEL=deepseek/deepseek-v4.1-flash-1017

   If the key is kept in the macOS keychain, read it into the same variable instead
   (`<service>` and `<account>` are placeholders); this is what `pull-the-plug-2` did, and
   the variable is all the crew reads either way:

       export OMEGA_OPENROUTER_API_KEY="$(security find-generic-password -s <service> -a <account> -w)"

   These are the values the runs here used. `NS_OMEGA_MODEL` is the review model that
   writes the brief and the review. The `writers=` line of `launcher.state` names the two
   writer models only, so the review model comes from the events, which record it on every
   `omega_usage` line:

       jq -r 'select(.event=="omega_usage") | .model' runs/night1218/events.jsonl | sort -u
       deepseek/deepseek-v4.1-flash-1017

   `runs/check1219` and the three drills record the same model. `NS_PRIMARY_PROFILE` and
   `NS_SECOND_PROFILE` replace `NS_BUILD_PROFILE` when the writers need different
   profiles.

5. Make the mutation-results file the crew reads. `cargo mutants --output DIR` writes
   `mutants.out/` (with `outcomes.json`) inside `DIR`, and `target/` is git-ignored:

       cd workload/fd
       cargo mutants --output "$PWD/../../target/mutants-fd" --timeout 60 --jobs 4
       cd ../..
       test -f target/mutants-fd/mutants.out/outcomes.json

   The crew reads that file as `NS_OUTCOMES` and the workload as `NS_WORKLOAD_DIR`
   (step 6); both must be absolute.

6. Start the run with a new run ID — the keyless path above used `pull-the-plug-1`, so
   this one is `pull-the-plug-2` — wait for the writer, find the crew's Node process, and
   pull the plug. From the repository root:

       NS_RUN_ID=pull-the-plug-2 \
       NS_WORKLOAD_DIR="$PWD/workload/fd" \
       NS_OUTCOMES="$PWD/target/mutants-fd/mutants.out/outcomes.json" \
       NS_MAX_TASKS=4 NS_WORK_MINUTES=30 \
       sh scripts/run-shift.sh &
       wrapper=$!                        # the script's PID, not the crew's

   Wait until a writer step has started. This loop ends by itself when the line
   `writer <task id> started write_primary` appears (`pull-the-plug-2` waited this way):

       until grep -q 'started write_primary' agents/runs/pull-the-plug-2/night-shift.log 2>/dev/null; do
         sleep 2
       done

   The step is running, not finished, so the restart has to run it. The run ID itself is
   in the crew's environment, and `ps` does not print another process's environment on
   this macOS, so find this run's crew through the wrapper you started: it is the
   wrapper's `node … crew.js` child, not the wrapper. This block finds that one process,
   prints it, and kills it; when zero or more than one process matches it prints how many
   it found and exits without killing anything:

       set -- $(pgrep -P "$wrapper" -f 'dist/src/crew.js')
       if [ "$#" -ne 1 ]; then
         echo "expected exactly one crew process under wrapper $wrapper, found $#" >&2
         exit 1
       fi
       ps -o pid=,ppid=,command= -p "$1"   # confirm it is node … crew.js
       kill -9 "$1"                        # not the wrapper's PID

7. Restart with the same run ID and the same environment: repeat the command from
   step 6, and keep the new `wrapper` PID. The wrapper reuses the temporary root it
   recorded in `agents/runs/pull-the-plug-2/tmp-root`, so the crew continues the run
   instead of starting over. The run identity — workload, outcomes, features, models,
   profile, limits — must match.

   The restart's own log says what it kept. These are four raw lines of
   `runs/drill1218-3/events.jsonl`, a drill that was killed after 19:51:18 and then
   started again with the same run ID:

       {"time":"2026-12-18T10:51:54.534Z","agent":"supervisor","task":"shift","event":"start","detail":"continuing existing run","permission_mode":"allow-and-record","shell_sandbox":"required"}
       {"time":"2026-12-18T10:51:54.535Z","agent":"supervisor","task":"shift","event":"resume","detail":"resuming existing run; completed checkpoints and durable results retained"}
       {"time":"2026-12-18T10:51:54.623Z","agent":"supervisor","task":"7afee128ed88b191a07618392e767511625aec8aa3ab9782a42b4c01763a993b","event":"resume","detail":"checkpoint after_superstep; retained: input, brief; remaining steps may be re-run","mutant":"src/cli.rs:798:9: replace Opts::gen_completions -> anyhow::Result<Option<Shell>> with Ok(None)"}
       {"time":"2026-12-18T10:51:54.632Z","agent":"writer","task":"7afee128ed88b191a07618392e767511625aec8aa3ab9782a42b4c01763a993b","event":"resume","detail":"resumed at write_primary of src/cli.rs:798:9: replace Opts::gen_completions -> anyhow::Result<Option<Shell>> with Ok(None): checking durable result or re-running step","mutant":"src/cli.rs:798:9: replace Opts::gen_completions -> anyhow::Result<Option<Shell>> with Ok(None)"}

   The first line is the restart itself; the second says the run continues; the third names
   the checkpoint it kept for the interrupted task (`input`, `brief`); the fourth says it
   re-entered `write_primary` instead of running `brief` again, because `brief` had
   already finished. In `runs/drill1218-2`, killed while `brief` was still running, the
   restart resumed at `brief` instead.

8. Check that no finished step ran twice and no accepted test was recorded twice. The
   restart is the shift's `resume` line, so the check only reports when the run has exactly
   one of them and at least one step finished before it; otherwise it says what is missing
   and exits non-zero instead of printing zeros:

       jq -e -s -r '
         ([.[]|select(.event=="resume" and .task=="shift")|.time]) as $r
         | ([.[]|select(.event=="finished" and .time < ($r[0] // ""))]|length) as $done
         | if ($r|length) != 1 then
             "no single resume event for this run (\($r|length) found); not checking" | halt_error(1)
           elif $done == 0 then
             "no step finished before the restart; not checking" | halt_error(1)
           else ([.[]|select(.event=="finished" and .time < $r[0])|"\(.task)\t\(.detail)"]|unique) as $before
             | ([.[]|select(.event=="started" and .time > $r[0])|"\(.task)\t\(.detail)"]|unique) as $after
             | ([.[]|select(.event=="accepted")|.task]|group_by(.)|map(length-1)|add // 0) as $dupes
             | "restarted_finished_steps=\([$before[]|select(. as $x|$after|index($x))]|length)",
               "duplicate_accepts=\($dupes)"
           end
       ' agents/runs/pull-the-plug-2/events.jsonl

   `restarted_finished_steps` counts the (task, step) pairs that finished before the
   `resume` and started again after it; `duplicate_accepts` counts accepted records beyond
   the first for a task. On the two drills that were killed and restarted the same way,
   this prints, with exit status 0:

       restarted_finished_steps=0
       duplicate_accepts=0

   for `runs/drill1218-2/events.jsonl`, and the same two lines for
   `runs/drill1218-3/events.jsonl`. In `drill1218-2`, `brief` of task `5586e1ec` started
   twice — once before the kill and once after the restart — and finished once, so it is
   not counted. The crew appends one `accepted` event per accepted test and does not append
   it again on a resume: on a run that also copies `accepted.jsonl`, `jq -r '.key'
   runs/check1219/accepted.jsonl | sort | uniq -d | wc -l` prints `0`. A run with no
   `resume` event fails the check instead of printing zeros: the block prints `no single
   resume event for this run (0 found); not checking` and exits 1, as
   `head -20 runs/drill1218-2/events.jsonl` fed to the same block shows.

   These steps were run on a fresh clone of `31cbdb1` with real models, as the run
   `pull-the-plug-2`; its driver record is
   [`runs/pull-the-plug-2/driver.txt`](runs/pull-the-plug-2/driver.txt). The crew was
   killed at 04:21:08 KST (19:21:08Z), during `write_primary` of task `3396f305` and after
   `brief` had finished; the restart at 19:21:09Z logged `continuing existing run`, kept
   the interrupted task's checkpoint (`input`, `brief`) and re-entered `write_primary`
   instead of running `brief` again. Step 8 printed these two lines for
   `agents/runs/pull-the-plug-2/events.jsonl`, with exit status 0:

       restarted_finished_steps=0
       duplicate_accepts=0

   With these changes, the steps above are the ones `pull-the-plug-2` ran, except two
   choices they now name as options: the key from the macOS keychain instead of a typed key
   (step 4), and an already signed-in `TIRION_HOME` that skips the login (step 3).

Which commits Tirion wrote: at `1aa9ea7` (main before the drill write-up), 65 of the 68 non-merge commits
on `main` carry a `Tirion-Session` line; the three without it are the same three as at `e44a798`, named next. At `e44a798`, where this paragraph was first written, the
same two commands printed 57 of 60; the three commits without the line there were the imported
`fd` and `xh` snapshots (`b66fc1c`, `d217951`) and one commit the supervisor wrote to redact a
display name in a saved SonarQube response (`454f42f`). These two commands print the two numbers
at the commit you give them, and later commits change them:

    git log --no-merges --format=%B HEAD | grep -c '^Tirion-Session:'
    git rev-list --no-merges --count HEAD

Give them `1aa9ea7` instead of `HEAD` to get 65 and 68.

## Tools used

- **Tirion wrote the code.** At `1aa9ea7`, 65 of the 68 non-merge commits
  on `main` carry a `Tirion-Session` line (at `e44a798` it was 57 of 60; the other three there
  are the two imported `fd` and `xh` snapshots, `b66fc1c` and `d217951`, and `454f42f`, the
  display-name redaction). At `e44a798` the `Tirion-Model` lines named the models it ran:
  `gpt-6.1-terra` (41 commits) and `deepseek/deepseek-v4.1-flash-1017` through OpenRouter (16
  commits), counted the same way:
  `git log --no-merges --format=%B e44a798 | grep -c '^Tirion-Model: <model>'`.
- **Omega** runs the crew's agent loop and supplies the review model that writes the brief
  and the review; the mutation verdict, the git integration and the supervisor's loop are plain
  crew code (see the table under [How it works](#how-it-works)).
- **SonarQube Cloud** analyses every pull request and reports the quality gate (see
  [Quality gate](#quality-gate)).
- **Claude Code (Claude Opus 5.5)** wrote the briefs Tirion worked from, checked and
  committed Tirion's work, and merged the pull requests, outside the product; it did not
  write the crew's code. Its `Co-Authored-By:` line is on 38 commits (`git log --no-merges
  --format=%B e44a798 | grep -c '^Co-Authored-By: Claude'`), which is why it appears as a
  co-author on many commits.
- **Other AI models** were used only to review plans and documents, not to write the code.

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
  (see [Limits](#limits)). Both settings are part of the run identity, and the report shows the settings,
  not whether the sandbox started.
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
and no cargo-mutants. On our Mac (M4 Pro), with the npm and Cargo packages already
downloaded, the build took 11 seconds and the kill and restart 76 seconds.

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
  `ns tool-guard` refuses the request to run it outside instead (see [Limits](#limits)).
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

The main analysis of `0d1243a` is
`0d1243ac1b8a619f7b38239818820f2a3ede28fe`, analysis id
`9cac17fa-d6ec-4ed8-a47c-202125f3f8ef`, dated 2026-12-20 18:12 UTC, and the gate
response taken at the same time is `OK` — every condition passes and
`ignoredConditions` is `false`
([`gate_main_0d1243a.json`](runs/sonarqube/gate_main_0d1243a.json),
[`analysis_main_0d1243a.json`](runs/sonarqube/analysis_main_0d1243a.json)). The
`revision` comes from the analysis search, the first of these two requests; the
second is the gate itself:

    curl -s "https://sonarcloud.io/api/project_analyses/search?project=kkwonjubu_night-shift-mutation-crew&branch=main&ps=1"
    curl -s "https://sonarcloud.io/api/qualitygates/project_status?projectKey=kkwonjubu_night-shift-mutation-crew&branch=main"

| Condition | Threshold | Value at `0d1243a` | Status |
| --- | --- | --- | --- |
| `new_reliability_rating` | GT 1 | 1 | OK |
| `new_security_rating` | GT 1 | 1 | OK |
| `new_maintainability_rating` | GT 1 | 1 | OK |
| `new_coverage` | LT 80 | 89.9 | OK |
| `new_duplicated_lines_density` | GT 3 | 0.1 | OK |
| `new_security_hotspots_reviewed` | LT 100 | 100.0 | OK |

The period is `previous_version`, dated 2026-12-16 22:23 UTC. Check that the
analysis `revision` equals the commit you are looking at before reading the
status as that commit's result. `gate_main_3a74dca.json` is the earlier analysis
of `3a74dca`, and `gate_main_1219.json` the earlier one of `cd03e8b`
([`runs/sonarqube/gate_main_3a74dca.json`](runs/sonarqube/gate_main_3a74dca.json));
the latest analysis of main is on
[SonarQube Cloud](https://sonarcloud.io/project/overview?id=kkwonjubu_night-shift-mutation-crew).

On pull request 12 the gate failed on `ca89249` with two issues in
`agents/src/crew.ts`. Tirion fixed both in `126a2f6`, and the gate on that commit
passed. The rows come from
[`issues_pr12_resolved.json`](runs/sonarqube/issues_pr12_resolved.json) and
`git log -1 126a2f6`:

| Rule | Severity, type | File and line at `ca89249` | Message | Created → closed (UTC) | Resolution | Fix |
| --- | --- | --- | --- | --- | --- | --- |
| `typescript:S2871` | CRITICAL, BUG | `agents/src/crew.ts:1285` | Provide a compare function that depends on "String.localeCompare", to reliably sort elements alphabetically. | 2026-12-18 19:52:47 → 23:02:02 | `FIXED`, closed | `126a2f6`, Tirion `sess_073c3ba1ebda0a18` |
| `typescript:S8786` | MAJOR, CODE_SMELL | `agents/src/crew.ts:349` | Simplify this regular expression to reduce its runtime, as it has super-linear performance due to backtracking. | 2026-12-18 21:52:31 → 23:02:02 | `FIXED`, closed | `126a2f6`, Tirion `sess_073c3ba1ebda0a18` |

Both issues were created on the pull request and closed by the same commit: the
`SonarCloud Code Analysis` check on `ca89249` says "Quality Gate failed" and the one on
`126a2f6` says "Quality Gate passed" with 0 new issues
([`checkrun_ca89249.json`](runs/sonarqube/checkrun_ca89249.json),
[`checkrun_126a2f6.json`](runs/sonarqube/checkrun_126a2f6.json)).

### Analysis scope

SonarQube scans `crates`, `agents/src`, `workload/fd/src` and `workload/xh/src`
as source. It also includes `agents/test`, `workload/fd/tests` and
`workload/xh/tests` as test scope. The configuration excludes target,
node_modules and dist directories. fd's and xh's own CI files do not run in this
repository and are outside the scan. An earlier baseline included fd's CI files
and reported 4 vulnerabilities there. We did not fix those; they are simply not
scanned.

## Fault-injection verification

The three real runs above never failed the gate, so the fix-after-a-failure path
had no real failure to exercise. A separate, disclosed run covers it:
`NS_DRILL_SONAR_ISSUE=1` makes the crew plant one known issue (`rust:S1764`) on
purpose, in the first accepted Rust file of a target. It is a drill, not a real
failure, and its records say so — the `start` event carries
`"drill":"sonar_issue"`, the integrator records `drill_planted`, and the morning
report has a `Drill:` line.

`runs/drill1220-gatefix5` (2026-12-21 00:47 → 02:22 KST) planted it at
`workload/fd/src/cli.rs:1592` and opened pull request 40 against
`crew-integration`. The gate on `f85cbee` read ERROR (`1 issue(s) in
machine-written files`, `new_reliability_rating: 3 GT 1 (ERROR)`); Tirion's fix
was accepted in round 1 at `0e96ea3`; the gate read OK on `0e96ea32732a`; the crew
merged pull request 40.

The SonarCloud side of that pull request is saved in
[`runs/drill1220-gatefix5/sonarqube/`](runs/drill1220-gatefix5/sonarqube/). The
`SonarCloud Code Analysis` check run on the planted commit reports
`"conclusion":"failure"`, `"head_sha":"f85cbeef9d8003f6037c94c31696746bf4cbf77a"`
and `output.title` `"Quality Gate failed"`
([`checkrun_f85cbee.json`](runs/drill1220-gatefix5/sonarqube/checkrun_f85cbee.json)).
The one issue the gate raised, `AaKUV3OQgDY9Fuzk6Dgd` (`rust:S1764`), is `CLOSED`
with resolution `FIXED`
([`issues_pr40_resolved.json`](runs/drill1220-gatefix5/sonarqube/issues_pr40_resolved.json)).
The check run on the fix reports `"conclusion":"success"`,
`"head_sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0"` and
`output.title` `"Quality Gate passed"`
([`checkrun_0e96ea3.json`](runs/drill1220-gatefix5/sonarqube/checkrun_0e96ea3.json)),
and the gate for pull request 40 after the fix read `OK` with `ignoredConditions`
`false` ([`gate_pr40.json`](runs/drill1220-gatefix5/sonarqube/gate_pr40.json)).
One command prints the five events:

    jq -c 'select(.event=="drill_planted" or .event=="sonar_gate" or .event=="sonar_fix" or .event=="sonar_merged")' runs/drill1220-gatefix5/events.jsonl
    {"time":"2026-12-20T16:13:42.824Z","agent":"integrator","task":"drill","event":"drill_planted","detail":"planted rust:S1764 in workload/fd/src/cli.rs","target":"fd","file":"workload/fd/src/cli.rs","line":1592,"rule":"rust:S1764","commit":"f85cbeef9d8003f6037c94c31696746bf4cbf77a"}
    {"time":"2026-12-20T16:46:06.878Z","agent":"sonar","task":"sonar-fd","event":"sonar_gate","detail":"round 1: 1 issue(s) in machine-written files","target":"fd","pr":40,"sha":"f85cbeef9d8003f6037c94c31696746bf4cbf77a","gate_key":"f85cbeef9d8003f6037c94c31696746bf4cbf77a:fixing","result":"fixing","rounds":1,"gate_status":"ERROR","conditions":["new_reliability_rating: 3 GT 1 (ERROR)"],"crew_issues":["AaKUV3OQgDY9Fuzk6Dgd"],"other_issues":[],"crew_count":1,"other_count":0}
    {"time":"2026-12-20T16:49:45.250Z","agent":"sonar","task":"sonar-fd","event":"sonar_fix","detail":"round 1: fixed 1 issue(s) in 1 file(s)","target":"fd","pr":40,"round":1,"parent":"f85cbeef9d8003f6037c94c31696746bf4cbf77a","crew_issues":["AaKUV3OQgDY9Fuzk6Dgd"],"fix_key":"f85cbeef9d8003f6037c94c31696746bf4cbf77a:1","result":"committed","commit":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","fixed_files":["src/cli.rs"],"judged_mutants":3,"exit_classification":"success"}
    {"time":"2026-12-20T17:22:00.892Z","agent":"sonar","task":"sonar-fd","event":"sonar_gate","detail":"quality gate OK on 0e96ea32732a; no open issues in machine-written files","target":"fd","pr":40,"sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","gate_key":"0e96ea32732ac56de6aa4871e51db395d3d8beb0:ready","result":"ready","rounds":1,"gate_status":"OK","conditions":[],"crew_issues":[],"other_issues":[],"crew_count":0,"other_count":0}
    {"time":"2026-12-20T17:22:04.555Z","agent":"sonar","task":"sonar-fd","event":"sonar_merged","detail":"merged PR #40 after the quality gate passed","target":"fd","pr":40,"sha":"0e96ea32732ac56de6aa4871e51db395d3d8beb0","result":"merged"}

[`runs/README.md`](runs/README.md) lists all five SonarQube drills and what each
one fixed.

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
- The end-of-shift measurement runs every test binary through `ns memguard`, which
  kills a test process tree that grows past `--test-rss-limit-mb` (default
  4096 MB) and records that limit in its output. Some mutants make a test produce
  output forever, and in `night1220b` one mutant alone grew to about 21 GB inside
  the 60-second timeout (two others reached about 7 GB), which is why the launcher
  stopped that run twice at its own memory limit. A killed test fails, so
  cargo-mutants counts the mutant as caught, which is the honest outcome. The
  guard removes `CARGO_TARGET_*_RUNNER` from the test's own environment, so a
  test that starts the crate's binary through `assert_cmd` is not guarded a
  second time (the outer guard already counts that process); it also returns as
  soon as the test exits.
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
  `morning-report-details.md` (everything else). The summary opens with the run's
  start and end time and its longest continuous stretch of work; permissions are
  grouped by capability and program (every program group up to twenty, then the six
  largest with the rest per attempt in the details file), it says what
  "unexpected" means, how many groups were unexpected and which ones; approval bypasses
  and degraded sandboxes are listed as the exceptions. The details file keeps the
  per-attempt list with the raw command shapes and Tirion session ids.
- The crew creates a fresh, group-correct `TMPDIR` under the run's temporary
  root for each writer attempt and judge run. The writer notes no longer tell
  Tirion to create directories outside its workspace.
- `NS_WRITER_TIMEOUT_MS` (default 25 minutes) limits one Tirion attempt,
  separately from `NS_TIMEOUT_MS`. A writer that finishes and then lingers on
  background work is settled after 90 seconds without a new turn, recorded as
  `writer_settled`, and its copy is judged as usual.

`runs/night1220b` is the second six-hour run of the fixed crew: `xh`, pull request 26,
88 accepted tests, 2026-12-19 22:00 → 2026-12-20 04:46 UTC, merged on the first gate read
([`runs/night1220b/morning-report.md`](runs/night1220b/morning-report.md)). Its `xh`
measurement still did not finish: the launcher stopped it twice at its own memory limit, at
`rss=7GB` and `rss=20GB` in [`runs/night1220b/launcher.state`](runs/night1220b/launcher.state),
which `runs/night1220b/events.jsonl` records as two `combined_measure_failed` events
("command stopped by SIGTERM", 04:08:35 and 04:59:25 UTC, the second one under
`NS_VERIFY_ONLY=1`). `ns memguard` (pull request 28, merged as `e44a798`) is the fix for that.
`runs/night1221`, the next six-hour run (2026-12-21 04:20 → 14:54 KST), shows the same thing:
52 attempted, 50 killed, 49 accepted, the combined check passing on `38c9f95`, but its
measurement did not finish inside the shift either — the launcher stopped it at its safe end
time (`combined_measure_failed`, "command stopped by SIGTERM"), because `ns memguard` left
`CARGO_TARGET_*_RUNNER` in the test environment, which pull request 46 fixes. With the fix,
`NS_VERIFY_ONLY=1` re-ran the verification on the same run (`verify_only: true`,
`identity_matched: true`, 14:55 → 15:20 KST), with 20 of 20 flake-check passes. It counted 89 missed
of 856 mutants, and that count was wrong too: measured again it is 178, or 177 on the original 846. No
six-hour run has yet finished its measurement inside its shift; the evidence is in the
[night1221 section of `runs/README.md`](runs/README.md#night1221--six-hours-on-xh-a-slow-measurement-and-a-re-run).
`runs/night1222` did finish it, but that run worked for under two hours: our API key reached its spending
limit, and the crew kept trying the rest of its list instead of stopping ([night1222 section](runs/README.md#night1222--cut-short-by-our-own-key-limit)).

**Our `xh` counts were wrong until 2026-12-22, and we found it ourselves.** One mutant
(`src/main.rs:728`, a deleted match arm) makes a test leave `downloaded_file.png` in the working copy
that cargo-mutants reuses. From then on that test failed for every later mutant in that copy, so mutants
no test had caught were counted as caught. We measured the same code again and removed every new file
before and after each test binary. On the same 846 mutants, the unmodified `xh` has 247 missed, not 195;
`night1218` left 227 and `night1221` left 177, not 88. The accepted tests were not affected: each one is
judged in a fresh copy, and the mutants behind the accepted `xh` tests of those two nights (11 and 49)
are all missed in the new count of the original code and all caught in the new count with the tests. As a
check on the new numbers, 43 mutants sit in code this build does not compile, so no test can catch them,
and none was counted as caught. The `fd` counts are not affected: measured again the same way, they match
the recorded results mutant by mutant. `ns measure` now removes such files before and after each
test binary, and gives 247 for the unmodified `xh`, the same as our recount mutant by mutant. The numbers are in the
[correction in `runs/README.md`](runs/README.md#correction-2026-12-22--the-xh-missed-counts).

**Our permission setting let commands run outside the sandbox.** We found this on 2026-12-22 by reading Tirion's
session records. We ran Tirion with `--shell-sandbox required` (in `pull-the-plug-2` it was not set) and let it
answer its own permission requests. We took that to mean "never outside the sandbox". It does not: when the
sandbox fails, Tirion asks to run the command outside it, and our setting said yes.

- **Runs in which the sandbox could not start: 862 commands ran outside it.** 445 in `night1221`, 203 in
  `night1222` and 214 in five drills (`drill1220-gatefix2` to `gatefix5` and `pull-the-plug-2`).
- **Runs in which the sandbox worked: 13 commands ran outside it,** 3 of them in `night1218`. Each time `rustfmt`
  crashed inside the sandbox and Tirion ran it again outside.
- While we built and tested the crew, Tirion ran another 406 outside it, 390 of them in our own checkouts.

We read every one of these commands. None used the network or opened a key file, and we found no key in their output.
They did read outside the work folder: the crew's own folders, Tirion's settings, the Cargo cache, crash reports. One
attempt printed its environment variables, which held no key. They wrote temporary files in `/tmp`. The text Tirion
reads and the output of its commands go to the model provider, as in any Tirion call. The crew's own check still
refused the 6 requests listed for `night1221`, but it did not look at this kind of request.

Why the sandbox could not start: Tirion adds a rule for every working copy it has seen. The crew makes one per attempt
and we never removed them, so the macOS sandbox profile passed its size limit. In our builds it works with 478
folders and fails with 479; we had 880. The morning reports print the setting ("shell sandbox: required"), not
whether the sandbox started, so they did not show it.

What changed: before every tool call `ns tool-guard` now refuses a run outside the sandbox, a write or delete outside
the work folder, network commands, reading keys and settings, and Python. If the guard itself fails, the call is
refused. The crew stops the shift, and pushes nothing, if the sandbox dies, the guard did not run, or one command
still ran outside. We check this with real Tirion calls before a shift, because our first version passed its unit
tests and still let one kind of rerun through. The guard reads command text and is not a sandbox itself; a command
it cannot read is left to the sandbox. The runs recorded up to 2026-12-22 did not have it.

The crew's own checks (`ns judge`, the combined check and the measurement) also run the new tests, and in every run up to
2026-12-22 they ran as ordinary programs. `NS_TEST_SANDBOX=required` (macOS) now runs them through
`scripts/test-sandbox.sh`: network to this machine only, writes only to the work and output folders, no reading of
key folders. It is off by default, and then the tests run unconfined.

## Workload

`workload/fd/` is a snapshot of [sharkdp/fd](https://github.com/sharkdp/fd) at
commit `d5e5384` (dual-licensed MIT / Apache-2.0, licenses kept in that
directory). Nothing is sent to the upstream repository.

`workload/xh/` is a snapshot of [ducaale/xh](https://github.com/ducaale/xh) at
commit `086015df21125d3f06f22bc1aaf47bcbf886dcb8` (MIT, LICENSE kept in that
directory). Nothing is sent to the upstream repository. Surviving xh mutants are
called "not caught by the offline tests" because the default `online-tests`
feature is disabled: those tests call public servers.
