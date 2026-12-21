# Morning report

Run: night1221

Overnight the crew recorded 50 killed, 52 attempted, 220 observed testable on this machine, 294 surviving at the start, and 49 accepted tests.

## When

- Started: 2026-12-20 19:20:01.307 UTC+00:00; ended: 2026-12-21 05:54:31.277 UTC+00:00.
- Longest continuous work: 6 h 18 min 44 s (2026-12-20 19:23:44.105 UTC+00:00 to 2026-12-21 01:42:28.894 UTC+00:00).

## Verification, permissions and timing

- End-of-shift verification (verified after the shift, with the crew's current code; the shift's full configuration matched): fd: check not run: no combined branch, measurement not run: no combined branch, flake not run: no combined branch [verify-only re-run: measurement, flake]; xh: check passed, measurement 195 → 89, flake 20 pass(es) [verify-only re-run: check, measurement, flake].
  - fd: no combined branch existed: no fd task was attempted before the run ended (work_time, after 52 task(s)); discovery found 76 compiled fd survivor(s) and none was selected, so the check, measurement and flake check had nothing to run.
- Permissions: 673 request(s) allowed without a person in 56 of 62 attempt(s); by kind: shell: cargo ×196, rustc ×86, ls ×51, unknown ×36, git ×34, rustfmt ×27, find ×24; read: cargo ×115, path:<tmp> ×13, workspa ×12, unknown ×2, bin ×1, rustup ×1; search: cargo ×51, ignored:* ×9, path:~ ×1, runtime ×1, rustup ×1, workspa ×1; network: domain:docs.rs ×3 (38 more group(s) in the details file); refused 6 (destructive 3, network 3); exceptions: none.
  Unexpected means a capability or path the crew does not expect a test-writing task to need: read, search, compiler and build work is expected, and so is a command that stays inside the attempt's own copy or its own temporary folder, while a command that names another absolute path such as /tmp or /Users is not. 2 of 58 group(s) were unexpected: shell sandbox-exec 3 of 3 request(s), shell date 1 of 2 request(s); the details file lists each per attempt.
- longest writer attempt: 14 min 55 s — ended: nonzero ([eee2d02740] src/download.rs:260:53: replace - with + in download_file, attempt 2; session sess_2bbdaba5fc0deb14).

## What was done

- Killed / attempted: 50 / 52.
- Accepted: 49.
- Rejected: 3; top reason: review flag: 3 (reason counts can overlap).
- Recorded shift resumes: 1.
- Steps run again after a resume: none.

## What was fixed

- Review: 5 test(s) flagged; 4 fixed on the second try.
- End-of-shift rework: none recorded.
- SonarQube: 0 ready, 1 need a person (1 gate read(s)).

## What went wrong

- Non-kill or review verdict; the crew retried or rejected as recorded (13): example TestsFail; review not run.
- Resume after interruption (1): example resuming existing run; completed checkpoints and durable results retained.
- Writer exited unsuccessfully; changes were still eligible for judging (25): example attempt 1.
- rejected (3): example no verified, unflagged kill.

## Money

- Tirion ~$1.35 (~$1.32 estimated billed); Omega 168,233 tokens (~$1.68 (estimated)).
- Disk freed: 199.2 GB (removed by the crew).

## Needs you

- 5 item(s), plus 49 accepted test(s) to review.
- Accepted by file (a test that touched two files counts in both): src/cli.rs ×10, tests/cli.rs ×7, src/buffer.rs ×6, src/error_reporting.rs ×5, src/formatting/mod.rs ×5, tests/cases/download.rs ×4, 16 more file(s) in the details file; flagged once before passing: src/decoder.rs, src/formatting/mod.rs, tests/cases/download.rs, tests/header_hyperlink_d3035eda.rs; the per-test list is in the details file.
- [6a653a7852] src/buffer.rs:317:60: delete ! in Buffer::guess_pretty — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [256baa686f] src/decoder.rs:202:79: replace * with + in decompress — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [3799941686] src/formatting/palette.rs:62 — replace util::extract_default -> ColorSpec with Default::default() — rejected by review: no verified, unflagged kill; inspect the review…
- The work clock expired; decide whether to schedule more work time.
- PR #45 (xh) on 38c9f9566728: SonarQube did not analyze the pushed commit; the quality gate is unknown.
