# Limits and what went wrong

Commands and file paths start at the root of the repository.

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
([`runs/night1220b/morning-report.md`](../runs/night1220b/morning-report.md)). Its `xh`
measurement still did not finish: the launcher stopped it twice at its own memory limit, at
`rss=7GB` and `rss=20GB` in [`runs/night1220b/launcher.state`](../runs/night1220b/launcher.state),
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
of 856 mutants, and that count was wrong too: measured again it is 178, or 177 on the original 846. The
evidence is in the
[night1221 section of `runs/README.md`](../runs/README.md#night1221--six-hours-on-xh-a-slow-measurement-and-a-re-run).
`runs/shift1222` was the first six-hour run to finish its measurement inside its shift, at 19:36 KST on 2026-12-22
([its section](../runs/README.md#shift1222--six-hours-by-day-and-a-test-that-builds-its-own-program)).
`runs/night1222` had finished one before that, but that run worked for under two hours: our API key reached its spending
limit, and the crew kept trying the rest of its list instead of stopping ([night1222 section](../runs/README.md#night1222--cut-short-by-our-own-key-limit)).

**Our `xh` counts were wrong until 2026-12-22, and we found it ourselves.** One mutant
(`src/main.rs:728`, a deleted match arm) makes a test leave `downloaded_file.png` in the working copy
that cargo-mutants reuses. From then on that test failed for every later mutant in that copy, so mutants
no test had caught were counted as caught. We measured the same code again and removed every new file
before and after each test binary. On the same 846 mutants, the unmodified `xh` has 247 missed, not 195;
`night1218` left 227 and `night1221` left 177, not 88. The accepted tests were not affected: each one is
judged in a fresh copy, and the mutants behind the accepted `xh` tests of those two nights (11 and 49)
are all missed in the new count of the original code and all caught in the new count with the tests. As a
check on the new numbers, we used the 43 mutants of `src/message_signature.rs`. This build leaves that whole file
out, so its own tests cannot catch them, and none was counted as caught. They are not all the mutants that this
build leaves out: `src/buffer.rs`, `src/cli.rs`, `src/main.rs` and `src/redirect.rs` have more. The `fd` counts are not affected: measured again the same way, they match
the recorded results mutant by mutant. `ns measure` now removes such files before and after each
test binary, and gives 247 for the unmodified `xh`, the same as our recount mutant by mutant. The numbers are in the
[correction in `runs/README.md`](../runs/README.md#correction-2026-12-22--the-xh-missed-counts).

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
it cannot read is left to the sandbox. No run before `shift1222` had it. In
`shift1222` it refused 39 calls and in `night1223` 9, and no command ran outside the sandbox in either.

The crew's own checks (`ns judge`, the combined check and the measurement) also run the new tests, and in every run before
`shift1222` they ran as ordinary programs. `NS_TEST_SANDBOX=required` (macOS), used in `shift1222`, runs them through
`scripts/test-sandbox.sh`: network to this machine only, writes only to the work and output folders, no reading of
key folders. It is off by default, and then the tests run unconfined.

## Known faults, not fixed yet

- **A test that never ends holds the crew until a time limit stops it.** A new test has no time limit of its own while the writer or the judge
  runs it, only the crew's limit for one writer attempt and for any command (`NS_WRITER_TIMEOUT_MS`, `NS_TIMEOUT_MS`; an hour for a command
  unless you set it). On 2026-12-22, in `shift1222`, one such test held the crew from 14:50 to 16:05 KST: 15 minutes for the
  writer, 60 for the judge. The crew then recorded the task as failed, with the reason `kill EPERM` instead of a time-out, and went on. We do
  not know yet why stopping the test gave that error. Four processes that the writer had
  started were still there after the run ended, idle and inside the sandbox. The crew stops the process group it started, but the writer's
  shell runs in a group of its own.
  In `night1223`, with both limits at 15 minutes, it happened four times and cost 1 h 45 min in all. In each case the test itself was
  written wrongly: it waited for something that could not come ([which lines](../runs/README.md#night1223--the-breaks-that-were-left-and-four-tests-that-never-ended)).
- **The report gives the wrong reason for some rejections.** It says "review flag" for every one. In `night1223` that was right for 4 of 6
  ([correction](../runs/README.md#correction-2026-12-22--review-flag-in-the-old-morning-reports)).
- **The crew does not stop when the writer keeps failing.** In `night1222` our key reached its limit and 63 writer calls in a row failed. The
  crew went through the rest of its list instead of stopping. It still does that.
- **One failed request ends the wait for SonarQube.** At the end of `shift1222` one network request failed, and the crew stopped waiting after
  14 minutes instead of trying again. It merges nothing in that case, so this is safe, but a person has to finish the job.
- **The Omega budget stops far too early.** Omega reports no cost for our OpenRouter model, so the crew counts a high price for each token. In
  `shift1222` it counted $2.19. The key's own counter rose $0.064 (0.471481964 two seconds before the start, 0.535346402 at 21:14 KST, 81
  minutes after the end; we found no other run that used the key in between). A budget stop based on the crew's count comes about 34 times too soon.

## Fixed after shift1222

We fixed these three on the evening of 2026-12-22. `night1223` is the first run that used them. They change no number we published.

- **A test could build a program of its own.** One accepted test of `shift1222` did
  ([what happened](../runs/README.md#shift1222--six-hours-by-day-and-a-test-that-builds-its-own-program)). `ns scope` now refuses a test that
  starts `cargo`, `rustc` or `rustup`. We ran it on the 52 tests accepted in that run: it refuses that one and none of the other 51. It reads
  one line of text at a time, so a program name put together from pieces or passed in from elsewhere gets past it. It does not look for new
  programs a test has built. In `night1223` it was on and refused nothing.
- **Lines the build leaves out got on the list.** The probe checked whether the function compiles, not the changed line. In `shift1222` the crew
  spent 36 minutes on five breaks at `src/main.rs:166` in `xh`, behind the `native-tls` feature, which our build does not turn on. No test of
  this build can catch them, and all five were rejected. The probe now checks the line. On the 859 breaks of `xh` it reports 10 more as not in
  the build, all missed before; its answer did not change for any of the 625 the tests caught. In `night1223` those 10 were not handed to the
  writer. They stay in the 859.
- **The memory guard could leave a test running with no limit.** If `ps` failed, `ns memguard` gave up and left the test alive. It happened
  while Tirion worked on this code in a sandbox that does not allow `ps`: a test grew to 20 GB in 18 minutes before we stopped it. We have no
  record of it in a crew run. The guard now does not start a test when it cannot read memory, and after four failed readings in a row it
  stops the test and the children it knows of. A child started after the last good reading can still get away, and a break whose test was
  stopped this way counts as caught. We found no record of it stopping a test in `night1223`.
