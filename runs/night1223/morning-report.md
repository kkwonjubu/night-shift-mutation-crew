# Morning report

Run: night1223

Overnight the crew recorded 36 killed, 40 attempted, 44 observed testable on this machine, 144 surviving at the start, and 31 accepted tests.

## When

- Started: 2026-12-22 15:49:48.282 UTC+00:00; ended: 2026-12-22 20:17:11.234 UTC+00:00.
- Longest continuous work: 3 h 28 min 41 s (2026-12-22 15:52:00.026 UTC+00:00 to 2026-12-22 19:20:41.401 UTC+00:00).

## Verification, permissions and timing

- End-of-shift verification: fd: check passed, measurement 61 → 29, flake 20 pass(es); xh: check not run: no combined branch, measurement not run: no combined branch, flake not run: no combined branch.
- Permissions: 27 request(s) allowed without a person in 8 of 51 attempt(s); by kind: destructive: mkdir ×6, mktemp ×6, rm ×3, cargo ×2, big ×1, fd ×1, fx ×1, fx2 ×1, mv ×1, touch ×1; shell: ls ×4, unknown ×4, cargo ×1, git ×1, uname ×1; network: head ×1; refused 9 (destructive 2, outside_write 3, secret 4); exceptions: none.
  Unexpected means a capability or path the crew does not expect a test-writing task to need: read, search, compiler and build work is expected, and so is a command that stays inside the attempt's own copy or its own temporary folder, while a command that names another absolute path such as /tmp or /Users is not. 0 of 16 group(s) were unexpected: ; the details file lists each per attempt.
- longest writer attempt: 15 min 0 s — timed out ([1c923b90ab] src/walk.rs:621:34: replace * with / in WorkerState::scan, attempt 2; session sess_30caddbd37c6377c).

## What was done

- Killed / attempted: 36 / 40.
- Accepted: 31.
- Rejected: 6; top reason: review flag: 6 (reason counts can overlap).
- Recorded shift resumes: 0.
- Steps run again after a resume: none.

## What was fixed

- Review: 8 test(s) flagged; 3 fixed on the second try.
- End-of-shift rework: none recorded.
- SonarQube: 1 ready, 0 need a person (1 gate read(s)); pull request #64: gate OK on the first read, merged by the crew.

## What went wrong

- Non-kill or review verdict; the crew retried or rejected as recorded (17): example Killed; review flagged.
- Writer exited unsuccessfully; changes were still eligible for judging (4): example attempt 1.
- failed (9): example verify_primary: kill EPERM.
- judge_failed (3): example kill EPERM.
- rejected (6): example no verified, unflagged kill.

## Money

- Tirion ~$0.91 (partial; some costs not reported); Omega 184,204 tokens (~$1.84 (estimated)).
- Disk freed: 54.5 GB (removed by the crew).

## Needs you

- 7 item(s), plus 31 accepted test(s) to review.
- Accepted by file (a test that touched two files counts in both): src/walk.rs ×12, src/cli.rs ×3, src/filter/time.rs ×2, src/patterns.rs ×2, src/regex_helper.rs ×2, tests/tests.rs ×2, 11 more file(s) in the details file; flagged once before passing: src/walk.rs, tests/color_parent_prefix_4e3331d9.rs; the per-test list is in the details file.
- [47de4e11fe] src/filesystem.rs:123:5: replace is_block_device -> bool with false — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [0610717211] src/filetypes.rs:55:21: delete ! in FileTypes::should_ignore — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [f73b0bdc23] src/walk.rs:449:20: delete ! in WorkerState::spawn_senders — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [80a3d154fe] src/walk.rs:621:34: replace * with + in WorkerState::scan — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [fafc2856ce] src/formatting/headers.rs:147 — delete match arm Version::HTTP_2 \| Version::HTTP_3 in HeaderFormatter<'a, W>::print_headers — rejected by review: no verified, unflagg…
- 2 more item(s) in the details file.
