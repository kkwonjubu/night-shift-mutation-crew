Tirion commands use a temporary directory under `/private/tmp` whose group is `wheel`.
The fd test `test_owner_current_group` expects files to have the user's primary group,
so it can fail there even when fd is correct. In 11 of 24 first attempts Tirion
exited non-zero; inspected sessions investigated this failure, and one ended without a test.
Before running the suite, create a fresh directory outside every Git repository,
change its group with `chgrp "$(id -g)" "$tmp"`, and set `TMPDIR` for the test command:
```sh
tmp=$(mktemp -d /tmp/fd-tests.XXXXXXXX) && chgrp "$(id -g)" "$tmp"
TMPDIR="$tmp" cargo test
```
Do not change or skip `test_owner_current_group`.
