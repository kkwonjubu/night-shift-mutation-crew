Run the offline suite from `workload/xh/`:
```sh
cargo test --locked --no-default-features --features rustls,network-interface
```
Tests may use only local servers, as in `tests/`; no network access is allowed.
