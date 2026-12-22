# Pull the plug

Commands and file paths start at the root of the repository.

## Try the pull-the-plug test without keys

`NS_FAKE=1` fakes the Omega model, Tirion and every `ns` answer, so the crew runs
offline with no key. It still copies the workload, creates a Git copy per
attempt, writes the same events and state files, and resumes the same way. It
shows the save-and-resume mechanics only: its tests are not real, and its
verdicts, costs and measurements say nothing about a mutant.

This path needs Git, Node.js >= 22.18 and npm. Cargo is needed only for the morning
report at the end. It needs no API key, no Tirion and no cargo-mutants. The
[README](../README.md#pull-the-plug-yourself) has a shorter version to paste, without the report. On our Mac (M4 Pro), with the npm and Cargo packages already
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

## Repeat the pull-the-plug test

The keyless path in
["Try the pull-the-plug test without keys"](pull-the-plug.md#try-the-pull-the-plug-test-without-keys)
fakes the models and needs no account. The real path below runs from a fresh
checkout on macOS, top to bottom, with the key kept in the environment.

1. Open a new Terminal window, so that no `NS_FAKE` setting is left over from the test
   without keys. Check the tools: Git, `jq`, Rust with Cargo, Node.js 22.18 or later with
   npm, and Tirion:

       export TIRION_DISABLE_UPDATE_CHECK=1
       export TIRION_DISABLE_SELF_UPDATE=1
       git --version
       jq --version
       cargo --version
       node --version
       tirion --version

   Set the two `TIRION_DISABLE_*` lines before the first `tirion` command: they keep the
   version fixed, so the one printed here is the one the run uses, and the launcher
   records that version at the start and the end ([How to run a night
   shift](running.md#how-to-run-a-night-shift)).

   The runs used `tirion 0.2.0.965+fbccd80ecf14`: `runs/night1218/launcher.state` and
   each drill's `launcher.state` record the same string on their `tirion_start` line,
   `tirion_start=tirion 0.2.0.965+fbccd80ecf14 sha=158cd3eadb02562c`.

   Install the two extra tools: `cargo install --locked cargo-mutants`, and Tirion
   (the app from the Tirion site, or the installer in
   [How to run a night shift](running.md#how-to-run-a-night-shift)).

2. Build. From the repository root:

       cargo build --release -p ns
       cd agents
       npm ci --ignore-scripts
       npm run build
       cd ..

3. Sign in to Tirion once, in the configuration directory the run will use, and check
   the profile. With an empty configuration, run these three in this order; the sign-in
   stores its own credential. `TIRION_HOME` is a new, empty directory outside this checkout;
   the login opens a prompt to follow, and the status prints one row per provider:

       export TIRION_HOME="$HOME/.tirion-run"
       tirion auth login openrouter
       tirion auth status openrouter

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
   `OMEGA_OPENROUTER_API_KEY` and passes it only to the crew. The two writer models must differ:

       export OMEGA_OPENROUTER_API_KEY='<your OpenRouter key>'
       export NS_BUILD_PROFILE=openrouter
       export NS_PRIMARY_MODEL=deepseek/deepseek-v4.1-flash-1017
       export NS_SECOND_MODEL=deepseek/deepseek-v4.1-flash-1214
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
   pull the plug. From the repository root (`wrapper` is the PID of the script, not of the crew):

       NS_RUN_ID=pull-the-plug-2 \
       NS_WORKLOAD_DIR="$PWD/workload/fd" \
       NS_OUTCOMES="$PWD/target/mutants-fd/mutants.out/outcomes.json" \
       NS_MAX_TASKS=4 NS_WORK_MINUTES=30 \
       sh scripts/run-shift.sh &
       wrapper=$!

   Wait until a writer step has started. This loop ends when the line
   `writer <task id> started write_primary` appears, or when the script has stopped:

       until grep -q 'started write_primary' agents/runs/pull-the-plug-2/night-shift.log 2>/dev/null; do
         kill -0 "$wrapper" 2>/dev/null || { echo "The run stopped before a writer started."; break; }
         sleep 2
       done

   The step is running, not finished, so the restart has to run it. The run ID itself is
   in the crew's environment, and `ps` does not print another process's environment on
   this macOS, so find this run's crew through the wrapper you started: it is the
   wrapper's `node … crew.js` child, not the wrapper. This block finds that one process,
   prints it (`node … crew.js`), and kills it; when zero or more than one process matches it
   prints how many it found and kills nothing:

       set -- $(pgrep -P "$wrapper" -f 'dist/src/crew.js')
       if [ "$#" -eq 1 ]; then
         ps -o pid=,ppid=,command= -p "$1"
         kill -9 "$1"
       else
         echo "expected exactly one crew process under wrapper $wrapper, found $#"
       fi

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
   [`runs/pull-the-plug-2/driver.txt`](../runs/pull-the-plug-2/driver.txt). The crew was
   killed at 04:21:08 KST (19:21:08Z), during `write_primary` of task `3396f305` and after
   `brief` had finished; the restart at 19:21:09Z logged `continuing existing run`, kept
   the interrupted task's checkpoint (`input`, `brief`) and re-entered `write_primary`
   instead of running `brief` again. Step 8 printed these two lines for
   `agents/runs/pull-the-plug-2/events.jsonl`, with exit status 0:

       restarted_finished_steps=0
       duplicate_accepts=0

   With these changes, the steps above are the ones `pull-the-plug-2` ran, except two
   choices they now name as options: the key from the macOS keychain instead of a typed key
   (step 4), and an already signed-in `TIRION_HOME` that skips the login (step 3). On
   2026-12-23 we took the comments and the `exit 1` out of the blocks, because pasted into a
   new zsh window they broke step 6. We pasted the new blocks into zsh with stand-ins
   for Tirion, Cargo and the crew, and did not repeat the run with real models.

