#!/bin/sh
# Runs one command that executes test code under macOS sandbox-exec.
# Usage: test-sandbox.sh <work folder> <output folder> <log file> <command> [arguments...]
# Network: this machine only (and sockets inside TMPDIR). Writes: the work folder, the output
# folder, TMPDIR and Cargo's lock files. A few key folders cannot be read. /bin/ps is a setuid
# program the memory guard needs, so it runs without the profile.
# There is no fallback: if the sandbox cannot start, the command does not run.
set -u
[ "$#" -ge 4 ] || { echo "usage: test-sandbox.sh <work> <out> <log> <command> [args...]" >&2; exit 64; }
mkdir -p "$2" || exit 71
real() { (cd "$1" 2>/dev/null && pwd -P); }
W=$(real "$1") && O=$(real "$2") && T=$(real "${TMPDIR:?}") && C=$(real "${CARGO_HOME:-$HOME/.cargo}") || { echo "test-sandbox: a folder is missing" >&2; exit 71; }
L=$3; shift 3
printf '{"time":"%s","program":"%s","action":"%s"}\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$(basename "$1")" "${2:-}" >> "$L" || exit 71
exec /usr/bin/sandbox-exec -D W="$W" -D O="$O" -D T="$T" -D C="$C" -D H="$HOME" -p '(version 1)
(allow default)
(deny network*)
(allow network-bind network-inbound (local ip "localhost:*"))
(allow network-outbound (remote ip "localhost:*"))
(allow network* (subpath (param "T")))
(deny file-write*)
(allow file-write*
  (subpath (param "W")) (subpath (param "O")) (subpath (param "T"))
  (literal (string-append (param "C") "/.package-cache"))
  (literal (string-append (param "C") "/.package-cache-mutate"))
  (regex #"^/dev/(null|zero|tty|ptmx|fd/|stdout|stderr|dtracehelper|ttys)"))
(deny file-read*
  (subpath (string-append (param "H") "/.ssh"))
  (subpath (string-append (param "H") "/.aws"))
  (subpath (string-append (param "H") "/.gnupg"))
  (subpath (string-append (param "H") "/.config/gh"))
  (subpath (string-append (param "H") "/Library/Keychains")))
(allow process-exec (with no-sandbox) (literal "/bin/ps"))' "$@"
