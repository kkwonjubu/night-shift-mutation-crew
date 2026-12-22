# Correction, 2026-12-22

`morning-report.md` and `morning-report-details.md` in this folder say `xh` went from 195 to 178 missed mutants. That
is wrong. Measured again on the same code (the unmodified `xh` of `d217951`, and this run's
combined branch `2f0bac4`), it went from 247 of 846 to 228 of 852; on the same 846 mutants the second number is 227.

One mutant made a test leave a file in the copy cargo-mutants reuses, and later mutants then looked caught. The 11 `xh`
tests this run accepted are not affected: their mutants are all missed in the first new count and all caught in the
second. The files here are left as they were written. Details: the correction at the top of `runs/README.md`.
