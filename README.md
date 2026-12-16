# night-shift-mutation-crew

A small crew of AI agents that works overnight on a Rust codebase: it finds
mutants that the existing test suite fails to catch, writes tests that kill
them, proves each new test with a mutation run, and leaves a morning report.

Built with **Tirion** (Sonar's coding agent), runs on **Omega** (Future AGI's
agent framework), checked by **SonarQube Cloud**. Entry for the WeMakeDevs
Night Shift hackathon (Dec 17–23, 2026).

## Status

Work in progress — hacking started Dec 17, 2026. This first commit holds only
the workload snapshot, the license and this README.

## Workload

`workload/fd/` is a snapshot of [sharkdp/fd](https://github.com/sharkdp/fd) at
commit `d5e5384` (dual-licensed MIT / Apache-2.0, licenses kept in that
directory). Nothing is sent to the upstream repository.
