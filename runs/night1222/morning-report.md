# Morning report

Run: night1222

Overnight the crew recorded 1 killed, 39 attempted, 39 observed testable on this machine, 66 surviving at the start, and 1 accepted tests.

## When

- Started: 2026-12-21 17:33:18.848 UTC+00:00; ended: 2026-12-21 20:23:18.225 UTC+00:00.
- Longest continuous work: 1 h 50 min 30 s (2026-12-21 17:34:24.733 UTC+00:00 to 2026-12-21 19:24:55.490 UTC+00:00).

## Verification, permissions and timing

- End-of-shift verification: fd: check not recorded, measurement not recorded, flake not recorded; xh: check passed, measurement 66 → 74, flake 20 pass(es).
- Permissions: 240 request(s) allowed without a person in 13 of 77 attempt(s); by kind: shell: cargo ×75, git ×34, ls ×25, rustc ×19, unknown ×15, grep ×14, rustfmt ×12, sed ×12, find ×8, python3 ×7, tar ×4, awk ×3, pwd ×3; read: cargo ×18, path:<tmp> ×3, bin ×1; search: cargo ×5, ignored:* ×3; network: head ×1; edit: s ×1 (15 more group(s) in the details file); refused 1 (destructive 1); exceptions: none.
  Unexpected means a capability or path the crew does not expect a test-writing task to need: read, search, compiler and build work is expected, and so is a command that stays inside the attempt's own copy or its own temporary folder, while a command that names another absolute path such as /tmp or /Users is not. 0 of 35 group(s) were unexpected: ; the details file lists each per attempt.
- longest writer attempt: 10 min 49 s — ended: nonzero ([929cb3ba75] src/main.rs:156:8: delete ! in run, attempt 2; session sess_3ca09340ab8fa0ef).

## What was done

- Killed / attempted: 1 / 39.
- Accepted: 1.
- Rejected: 38; top reason: review flag: 38 (reason counts can overlap).
- Recorded shift resumes: 0.
- Steps run again after a resume: none.

## What was fixed

- Review: 0 test(s) flagged; 0 fixed on the second try.
- End-of-shift rework: none recorded.
- SonarQube: 1 ready, 0 need a person (1 gate read(s)); pull request #54: gate OK on the first read, merged by the crew.

## What went wrong

- Non-kill or review verdict; the crew retried or rejected as recorded (76): example ScopeBad; review not run.
- Writer exited unsuccessfully; changes were still eligible for judging (69): example attempt 1.
- rejected (38): example no verified, unflagged kill.

## Money

- Tirion ~$0.50 (~$0.48 estimated billed); Omega 51,860 tokens (~$0.52 (estimated)).
- Disk freed: 149.5 GB (removed by the crew).

## Needs you

- 70 item(s), plus 1 accepted test(s) to review.
- Accepted by file (a test that touched two files counts in both): src/decoder.rs ×1; no accepted test was flagged before passing; the per-test list is in the details file.
- [fafc2856ce] src/formatting/headers.rs:147 — delete match arm Version::HTTP_2 \| Version::HTTP_3 in HeaderFormatter<'a, W>::print_headers — rejected by review: no verified, unflagg…
- [929cb3ba75] src/main.rs:156:8: delete ! in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [c1e8e90230] src/main.rs:166:12: delete ! in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [5b5283f0d3] src/main.rs:166:29: replace && with \|\| in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [81a04731bf] src/main.rs:166:44: replace < with <= in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- 65 more item(s) in the details file.
