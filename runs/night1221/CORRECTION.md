# Correction, 2026-12-22

`combined-xh-verified.json`, `events.jsonl` and the morning report in this folder count 89 missed `xh` mutants of 856,
against a baseline of 195 of 846. Both numbers are wrong. Measured again on the same commits, the unmodified `xh` has 247
missed of 846 and this run (`38c9f95`) has 178 of 856, 177 on the same 846 mutants.

One mutant made a test leave a file in the copy cargo-mutants reuses, and later mutants then looked caught. The files
here are left as they were written. Details: the correction at the top of `runs/README.md`.
