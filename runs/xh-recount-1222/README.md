# The second `xh` count, 2026-12-22

The evidence for the correction at the top of `runs/README.md`.

- `unmodified-acf6d86.tsv`, `night1218-2f0bac4.tsv`, `night1221-38c9f95.tsv`: one line per mutant, cargo-mutants' result
  and the mutant's name.
- `night1222-start-7733a13.tsv`, `night1222-0a2394d.tsv`: the same for the start and the end of `night1222`.
- `removed-files.tsv`: every file the runner removed: which count, when (KST), before or after a test binary, and its path.
- `runner.sh.txt`: the runner. `NS_KNOWN` is the sorted list of the commit's files and `NS_STRAY` is the log.

Count the missed mutants, and the caught ones in the code this build does not compile:

    grep -c '^MissedMutant' runs/xh-recount-1222/*.tsv
    grep 'src/message_signature.rs:' runs/xh-recount-1222/unmodified-acf6d86.tsv | cut -f1 | sort | uniq -c

Each count ran in a copy of the commit's `workload/xh`:

    cargo mutants --timeout 60 --jobs 2 --no-default-features --features rustls --features network-interface

with `CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER` set to the runner.
