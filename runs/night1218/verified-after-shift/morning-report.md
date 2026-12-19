# Morning report

Run: night1218

Overnight the crew recorded 87 killed, 87 attempted, 220 observed testable on this machine, 294 surviving at the start, and 79 accepted tests.

## This run's three fixes

- End-of-shift verification (verified after the shift, with the crew's current code; the shift's full configuration differs (writer notes, models or limits are not used by verification)): fd: check passed, measurement 99 → 38, flake 20 pass(es), 1 isolated, 14 replay skip(s); xh: check passed, measurement 195 → 178, flake 20 pass(es), 1 reverted.
- Permissions: 672 request(s) allowed without a person in 104 of 113 attempt(s); groups: ; refused 0; exceptions: none.
- longest writer attempt: 1 h 0 min — timed out ([ded01c19bd] src/main.rs:279:68: delete ! in construct_config, attempt 1; session unknown).

## What was done

- Killed / attempted: 87 / 87.
- Accepted: 79.
- Rejected: 8; top reason: review flag: 8 (reason counts can overlap).
- Recorded shift resumes: 0.
- Steps run again after a resume: none.

## What was fixed

- Review: 24 test(s) flagged; 16 fixed on the second try.
- End-of-shift rework: 1 reverted, 1 isolated, 14 replay skip(s).

## What went wrong

- Non-kill or review verdict; the crew retried or rejected as recorded (34): example Killed; review flagged.
- Writer exited unsuccessfully; changes were still eligible for judging (2): example attempt 1.
- rejected (8): example no verified, unflagged kill.

## Money

- Tirion ~$1.76 (partial; some costs not reported); Omega 401,958 tokens (~$4.02 (estimated)).
- Disk freed: 73.8 GB (volume free-space change).

## Needs you

- 9 item(s), plus 79 accepted test(s) to review.
- [cb57fa8bfd] src/config.rs:138:9: replace Config::is_printing -> bool with true — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [47de4e11fe] src/filesystem.rs:123:5: replace is_block_device -> bool with false — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [8ff8c7b1fc] src/filesystem.rs:133:5: replace is_char_device -> bool with false — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [0610717211] src/filetypes.rs:55:21: delete ! in FileTypes::should_ignore — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the test.
- [8aad6e022d] src/filetypes.rs:74:21: replace \|\| with && in FileTypes::should_ignore — rejected by review: no verified, unflagged kill; inspect the review feedback and revise the …
- 4 more item(s) in the details file.
