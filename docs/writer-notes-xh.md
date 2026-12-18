The crew sets `TMPDIR` for every writer attempt and judge run, so run the offline
suite from the workload copy with `cargo test --locked --no-default-features
--features rustls,network-interface`. Do not create temporary directories outside
your workspace. Tests may use only local servers, as in `tests/`; no network
access is allowed.
