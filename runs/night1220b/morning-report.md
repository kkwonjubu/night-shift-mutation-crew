# Morning report

Run: night1220b

Overnight the crew recorded 89 killed, 100 attempted, 220 observed testable on this machine, 294 surviving at the start, and 88 accepted tests.

## When

- Started: 2026-12-19 22:00:35.835 UTC+00:00; ended: 2026-12-20 04:46:08.193 UTC+00:00.
- Longest continuous work: 6 h 0 min 6 s (2026-12-19 22:03:05.306 UTC+00:00 to 2026-12-20 04:03:12.010 UTC+00:00).

## Verification, permissions and timing

- End-of-shift verification (verified after the shift, with the crew's current code; the shift's full configuration matched): fd: check not run: no combined branch, measurement not run: no combined branch, flake not run: no combined branch; xh: check passed, measurement not run: command stopped by SIGTERM, flake 20 pass(es) [verify-only re-run: check, measurement].
  - fd: no combined branch existed: no fd task was attempted before the run ended (max_tasks, after 100 task(s)); discovery found 76 compiled fd survivor(s) and none was selected, so the check, measurement and flake check had nothing to run.
- Permissions: 48 request(s) allowed without a person in 18 of 120 attempt(s); by kind: shell: unknown ×10, ls ×9, git ×4, cargo ×3, grep ×3, rustc ×2; read: cargo ×16, ns- ×1; network: cargo ×4, xh ×4, grep ×3, sed ×2, === ×1, X ×1; destructive: rm ×4, cargo ×3, grep ×2, mkdir ×2, cp ×1; search: cargo ×3 (4 more group(s) in the details file); refused 0; exceptions: none.
  Unexpected means a capability or path the crew does not expect a test-writing task to need: read, search, compiler and build work is expected, and so is a command that stays inside the attempt's own copy or its own temporary folder, while a command that names another absolute path such as /tmp or /Users is not. 4 of 24 group(s) were unexpected: destructive rm 4 of 4 request(s), network xh 2 of 4 request(s), destructive cp 1 of 1 request(s), destructive grep 1 of 2 request(s); the details file lists each per attempt.
- longest writer attempt: 6 min 30 s — finished ([929cb3ba75] src/main.rs:156:8: delete ! in run, attempt 1; session sess_df482e55308e54e1).

## What was done

- Killed / attempted: 89 / 100.
- Accepted: 88.
- Rejected: 12; top reason: review flag: 12 (reason counts can overlap).
- Recorded shift resumes: 1.
- Steps run again after a resume: none.

## What was fixed

- Review: 6 test(s) flagged; 5 fixed on the second try.
- End-of-shift rework: none recorded.
- SonarQube: 1 ready, 0 need a person (1 gate read(s)); pull request #26: gate OK on the first read, merged by the crew.

## What went wrong

- Non-kill or review verdict; the crew retried or rejected as recorded (32): example Killed; review flagged.
- Resume after interruption (1): example resuming existing run; completed checkpoints and durable results retained.
- Writer exited unsuccessfully; changes were still eligible for judging (1): example attempt 1.
- rejected (12): example no verified, unflagged kill.

## Money

- Tirion ~$1.50 (partial; some costs not reported); Omega 283,262 tokens (~$2.83 (estimated)).
- Disk freed: 457.3 GB (removed by the crew).

## Needs you

- 13 item(s), plus 88 accepted test(s) to review.
- Accepted by file (a test that touched two files counts in both): tests/cli.rs ×20, src/cli.rs ×9, src/printer.rs ×9, tests/cases/mod.rs ×7, src/buffer.rs ×6, src/error_reporting.rs ×5, 33 more file(s) in the details file; flagged once before passing: src/cli.rs, src/decoder.rs, src/formatting/mod.rs, tests/cases/auth_message_signature.rs, tests/ipv4_local_address_8b965337.rs; the per-test list is in the details file.
- [929cb3ba75] src/main.rs:156:8: delete ! in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [c1e8e90230] src/main.rs:166:12: delete ! in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [5b5283f0d3] src/main.rs:166:29: replace && with \|\| in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [81a04731bf] src/main.rs:166:44: replace < with <= in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [56a07628a7] src/main.rs:166:44: replace < with == in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- 8 more item(s) in the details file.
