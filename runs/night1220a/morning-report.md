# Morning report

Run: night1220a

Overnight the crew recorded 33 killed, 34 attempted, 220 observed testable on this machine, 294 surviving at the start, and 31 accepted tests.

## When

- Started: 2026-12-19 16:15:54.976 UTC+00:00; ended: 2026-12-19 18:25:01.833 UTC+00:00.
- Longest continuous work: 1 h 34 min 3 s (2026-12-19 16:18:19.239 UTC+00:00 to 2026-12-19 17:52:22.841 UTC+00:00).

## Verification, permissions and timing

- End-of-shift verification: fd: check passed, measurement 99 → 58, flake 20 pass(es); xh: check not run: no combined branch, measurement not run: no combined branch, flake not run: no combined branch.
  - xh: no combined branch existed: no xh task was attempted before the run ended (work_time, after 34 task(s)); discovery found 144 compiled xh survivor(s) and none was selected, so the check, measurement and flake check had nothing to run.
- Permissions: 46 request(s) allowed without a person in 13 of 42 attempt(s); by kind: shell: unknown ×19, cargo ×5, git ×3, ls ×2, mktemp ×1; destructive: mktemp ×11, <tmp> ×5, rm ×3, -e ×1, cargo ×1, cp ×1; search: cargo ×1; refused 0; exceptions: none.
  Unexpected means a capability or path the crew does not expect a test-writing task to need: read, search, compiler and build work is expected, and so is a command that stays inside the attempt's own copy or its own temporary folder, while a command that names another absolute path such as /tmp or /Users is not. 3 of 12 group(s) were unexpected: destructive mktemp 3 of 11 request(s), destructive cp 1 of 1 request(s), destructive rm 1 of 3 request(s); the details file lists each per attempt.
- longest writer attempt: 5 min 24 s — finished ([b12baf8d74] src/config.rs:138:9: replace Config::is_printing -> bool with false, attempt 1; session sess_5adc82a4e89a56bf).

## What was done

- Killed / attempted: 33 / 34.
- Accepted: 31.
- Rejected: 3; top reason: review flag: 3 (reason counts can overlap).
- Recorded shift resumes: 0.
- Steps run again after a resume: none.

## What was fixed

- Review: 6 test(s) flagged; 4 fixed on the second try.
- End-of-shift rework: none recorded.
- SonarQube: 1 ready, 0 need a person (1 gate read(s)); pull request #22: gate OK on the first read, merged by the crew.

## What went wrong

- Non-kill or review verdict; the crew retried or rejected as recorded (11): example NoChange; review not run.
- rejected (3): example no verified, unflagged kill.

## Money

- Tirion ~$0.52 (~$0.51 estimated billed); Omega 127,411 tokens (~$1.27 (estimated)).
- Disk freed: 29.9 GB (removed by the crew).

## Needs you

- 5 item(s), plus 31 accepted test(s) to review.
- Accepted by file (a test that touched two files counts in both): tests/tests.rs ×16, src/dir_entry.rs ×6, src/filetypes.rs ×4, src/cli.rs ×2, src/filesystem.rs ×1, tests/char_device_8ff8c7b1.rs ×1, 4 more file(s) in the details file; flagged once before passing: src/dir_entry.rs, src/filetypes.rs, tests/tests.rs; the per-test list is in the details file.
- [7afee128ed] src/cli.rs:798 — replace Opts::gen_completions -> anyhow::Result<Option<Shell>> with Ok(None) — rejected by review: no verified, unflagged kill; inspect the review fee…
- [47de4e11fe] src/filesystem.rs:123:5: replace is_block_device -> bool with false — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [0610717211] src/filetypes.rs:55:21: delete ! in FileTypes::should_ignore — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [7afee128ed] src/cli.rs:798 — replace Opts::gen_completions -> anyhow::Result<Option<Shell>> with Ok(None) — 2 NoChange verdict(s); inspect the mutant and decide whether it is equi…
- The work clock expired; decide whether to schedule more work time.
