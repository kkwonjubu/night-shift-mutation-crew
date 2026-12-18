The crew sets `TMPDIR` for every writer attempt and judge run: a fresh directory
under the run's temporary root whose group matches your user's current group.
The fd test `test_owner_current_group` expects files to have that group, so it
passes without any extra setup from you.

Run the suite from the workload copy with `cargo test`. Do not create temporary
directories outside your workspace, and do not change or skip
`test_owner_current_group`.
