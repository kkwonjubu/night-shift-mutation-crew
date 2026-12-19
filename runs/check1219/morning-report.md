# Morning report

Run: check1219

Overnight the crew recorded 13 killed, 14 attempted, 220 observed testable on this machine, 294 surviving at the start, and 13 accepted tests.

## When

- Started: 2026-12-19 01:08:07.198 UTC+00:00; ended: 2026-12-19 02:01:29.273 UTC+00:00.
- Longest continuous work: 44 min 22 s (2026-12-19 01:10:33.215 UTC+00:00 to 2026-12-19 01:54:55.494 UTC+00:00).

## This run's three fixes

- End-of-shift verification: fd: check passed, measurement 99 → 77, flake 20 pass(es); xh: check not run: no combined branch, measurement not run: no combined branch, flake not run: no combined branch.
  - xh: no combined branch existed: no xh task was attempted before the run ended (max_tasks, after 14 task(s)); discovery found 144 compiled xh survivor(s) and none was selected, so the check, measurement and flake check had nothing to run.
- Permissions: 35 request(s) allowed without a person in 12 of 14 attempt(s); by kind: destructive: rm ×20, mkdir ×4, ls ×2, rmdir ×2, unknown ×2, cargo ×1, cp ×1, git ×1, mktemp ×1, stat ×1, touch ×1; shell: mktemp ×2, grep ×1, stat ×1; refused 0; exceptions: none.
  Unexpected means a capability or path the crew does not expect a test-writing task to need: read, search, compiler and build work is expected, and so is a command that stays inside the attempt's own copy or its own temporary folder, while a command that names another absolute path such as /tmp or /Users is not. 5 of 14 group(s) were unexpected: destructive rm 11 of 20 request(s), destructive ls 1 of 2 request(s), destructive mkdir 1 of 4 request(s), destructive rmdir 1 of 2 request(s), destructive stat 1 of 1 request(s); the details file lists each per attempt.
- longest writer attempt: 4 min 50 s — finished ([b12baf8d74] src/config.rs:138:9: replace Config::is_printing -> bool with false, attempt 1; session sess_1ef6c218530d4c52).

## What was done

- Killed / attempted: 13 / 14.
- Accepted: 13.
- Rejected: 0; top reason: none recorded.
- Recorded shift resumes: 0.
- Steps run again after a resume: none.

## What was fixed

- Review: 0 test(s) flagged; 0 fixed on the second try.
- End-of-shift rework: none recorded.

## What went wrong

- Writer exited unsuccessfully; changes were still eligible for judging (1): example attempt 1.
- failed (3): example verify_primary: command exit 1.
- judge_failed (1): example command exit 1.
- task_failed (1): example workflow failed: Worker failed.

## Money

- Tirion ~$0.32 (~$0.31 estimated billed); Omega 49,838 tokens (~$0.50 (estimated)).
- Disk freed: 12.4 GB (removed by the crew).

## Needs you

- 1 item(s), plus 13 accepted test(s) to review.
- Accepted by file (a test that touched two files counts in both): src/dir_entry.rs ×5, tests/tests.rs ×4, src/cli.rs ×3, src/config.rs ×1, tests/completions_7afee128.rs ×1, tests/printing_sigint_b12baf8d.rs ×1, 1 more file(s) in the details file; no accepted test was flagged before passing; the per-test list is in the details file.
- The task limit was reached; decide whether to raise it and continue.
