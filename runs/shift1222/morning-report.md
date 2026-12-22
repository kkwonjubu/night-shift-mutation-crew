# Morning report

Run: shift1222

Overnight the crew recorded 52 killed, 66 attempted, 69 observed testable on this machine, 136 surviving at the start, and 52 accepted tests.

## When

- Started: 2026-12-22 03:40:19.749 UTC+00:00; ended: 2026-12-22 10:53:21.965 UTC+00:00.
- Longest continuous work: 6 h 16 min 48 s (2026-12-22 03:41:59.078 UTC+00:00 to 2026-12-22 09:58:47.105 UTC+00:00).

## Verification, permissions and timing

- End-of-shift verification: fd: check not recorded, measurement not recorded, flake not recorded; xh: check passed, measurement 136 → 60, flake 20 pass(es).
- Permissions: 15 request(s) allowed without a person in 9 of 84 attempt(s); by kind: shell: ls ×5, unknown ×4, cargo ×2, xh ×2, -u ×1, find ×1, git ×1, v ×1; destructive: rm ×4, <tmp> ×1, args ×1, cp ×1, git ×1, grep ×1, pwd ×1; network: xh ×3, <tmp> ×2, grep ×1, ls ×1; search: cargo ×1; refused 39 (destructive 1, outside_sandbox 2, outside_write 27, secret 9); exceptions: none.
  Unexpected means a capability or path the crew does not expect a test-writing task to need: read, search, compiler and build work is expected, and so is a command that stays inside the attempt's own copy or its own temporary folder, while a command that names another absolute path such as /tmp or /Users is not. 0 of 20 group(s) were unexpected: ; the details file lists each per attempt.
- longest writer attempt: 15 min 0 s — timed out ([6f04fc390e] src/printer.rs:340 — delete match arm ContentType::Css in Printer::print_body_stream, attempt 1; session sess_53037e2d463daa83).

## What was done

- Killed / attempted: 52 / 66.
- Accepted: 52.
- Rejected: 13; top reason: review flag: 13 (reason counts can overlap).
- Recorded shift resumes: 0.
- Steps run again after a resume: none.

## What was fixed

- Review: 4 test(s) flagged; 4 fixed on the second try.
- End-of-shift rework: none recorded.
- SonarQube: 0 ready, 1 need a person (1 gate read(s)).

## What went wrong

- Non-kill or review verdict; the crew retried or rejected as recorded (31): example Survived; review not run.
- Writer exited unsuccessfully; changes were still eligible for judging (2): example attempt 1.
- failed (3): example verify_primary: kill EPERM.
- judge_failed (1): example kill EPERM.
- rejected (13): example no verified, unflagged kill.

## Money

- Tirion ~$1.19 (partial; some costs not reported); Omega 219,190 tokens (~$2.19 (estimated)).
- Disk freed: 353.3 GB (removed by the crew).

## Needs you

- 15 item(s), plus 52 accepted test(s) to review.
- Accepted by file (a test that touched two files counts in both): tests/cases/mod.rs ×14, src/printer.rs ×13, tests/cli.rs ×5, src/to_curl.rs ×4, src/buffer.rs ×1, src/nested_json.rs ×1, 31 more file(s) in the details file; flagged once before passing: src/printer.rs, src/session.rs, src/utils.rs, tests/cases/mod.rs, tests/cases/tld_encoding_d29aaef1.rs; the per-test list is in the details file.
- [fafc2856ce] src/formatting/headers.rs:147 — delete match arm Version::HTTP_2 \| Version::HTTP_3 in HeaderFormatter<'a, W>::print_headers — rejected by review: no verified, unflagg…
- [929cb3ba75] src/main.rs:156:8: delete ! in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [c1e8e90230] src/main.rs:166:12: delete ! in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [5b5283f0d3] src/main.rs:166:29: replace && with \|\| in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [81a04731bf] src/main.rs:166:44: replace < with <= in run — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- 10 more item(s) in the details file.
