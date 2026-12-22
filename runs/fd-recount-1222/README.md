# The second `fd` count, 2026-12-22

The evidence for `fd` 99 → 38 in `night1218`. We counted twice because our first `xh` counts were wrong (see the correction
at the top of `runs/README.md`).

- `unmodified-d217951.tsv`: `fd` before the crew added tests. One line per mutant: cargo-mutants' result and the mutant's name.
- `night1218-9d9d67a.tsv`: `fd` with the tests of `night1218`. That commit is a combined branch on the build machine and was never pushed.

Count the missed mutants, then count them again on only the 526 mutants of the first file:

    cd runs/fd-recount-1222
    grep -c '^MissedMutant' *.tsv
    cut -f2 unmodified-d217951.tsv > /tmp/fd-526.txt
    grep '^MissedMutant' night1218-9d9d67a.tsv | cut -f2 | grep -cxFf /tmp/fd-526.txt

| | first count | second count, 2026-12-22 (KST) |
|---|---|---|
| before | 99 of 526, 2026-12-14 | 99 of 526, 08:13 to 08:21 |
| after | 38 of 533, 2026-12-19 ([report](../night1218/verified-after-shift/morning-report.md)) | 38 of 533, 08:21 to 08:30 |

Both times, every mutant had the same result in the second count as in the first. The 7 extra mutants are in the new tests' own
helper functions: 5 do not compile and 2 are caught. So the 38 are all among the original 526.

Each second count ran in a copy of the commit's `workload/fd`:

    cargo mutants --timeout 60 --jobs 2

with cargo-mutants 27.1.0 and the [same runner](../xh-recount-1222/runner.sh.txt) as the `xh` counts. It found no file left behind
by a test. For the second half of the `night1218` count, from 08:25, another job was running on the same Mac.
