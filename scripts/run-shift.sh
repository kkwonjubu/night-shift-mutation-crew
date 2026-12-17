#!/bin/sh
set -eu

# Keep the key out of every subprocess except the crew itself.
unset _ns_key
_ns_key=${OMEGA_OPENROUTER_API_KEY:?Set OMEGA_OPENROUTER_API_KEY in the environment}
unset OMEGA_OPENROUTER_API_KEY
# Cargo must never inherit a target directory shared by independent copies.
unset CARGO_TARGET_DIR
: "${NS_RUN_ID:?Set NS_RUN_ID}"
case "$NS_RUN_ID" in *[!a-zA-Z0-9_-]*|'') echo 'Invalid NS_RUN_ID' >&2; exit 1;; esac
case "$NS_RUN_ID" in [!a-zA-Z0-9]*) echo 'Invalid NS_RUN_ID' >&2; exit 1;; esac
[ "${#NS_RUN_ID}" -le 80 ] || { echo 'Invalid NS_RUN_ID' >&2; exit 1; }

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
node_version=$(node -p 'process.versions.node')
node -e 'const [a,b] = process.versions.node.split(".").map(Number); if (a < 22 || (a === 22 && b < 18)) process.exit(1)' || { echo "Node >= 22.18 required (found $node_version)" >&2; exit 1; }
command -v cargo >/dev/null
command -v cargo-mutants >/dev/null || { echo 'cargo-mutants is required' >&2; exit 1; }
tirion=${NS_TIRION_BINARY:-tirion}
tirion=$(command -v "$tirion") || { echo 'tirion is required' >&2; exit 1; }
case "$tirion" in /*) ;; *) tirion=$(CDPATH= cd -- "$(dirname -- "$tirion")" && pwd -P)/$(basename -- "$tirion");; esac
export NS_TIRION_BINARY="$tirion"

run_dir="$root/agents/runs/$NS_RUN_ID"
mkdir -p "$run_dir"
if [ -z "${NS_TMP_ROOT:-}" ]; then
  if [ -f "$run_dir/tmp-root" ]; then
    NS_TMP_ROOT=$(cat "$run_dir/tmp-root")
  else
    NS_TMP_ROOT=$(mktemp -d "${TMPDIR:-/tmp}/night-shift.XXXXXXXX")
    printf '%s\n' "$NS_TMP_ROOT" > "$run_dir/tmp-root"
  fi
fi
case "$NS_TMP_ROOT" in /*) ;; *) echo 'NS_TMP_ROOT must be absolute' >&2; exit 1;; esac
mkdir -p "$NS_TMP_ROOT"
if git -C "$NS_TMP_ROOT" rev-parse --git-dir >/dev/null 2>&1; then
  echo 'NS_TMP_ROOT must not be inside any git repository' >&2; exit 1
fi
export NS_TMP_ROOT

if [ -z "${NS_TARGETS:-}" ]; then
if [ -z "${NS_SEED_TARGET_DIR:-}" ]; then
  : "${NS_WORKLOAD_DIR:?Set NS_WORKLOAD_DIR}"
  seed_parent="$NS_TMP_ROOT/$NS_RUN_ID"
  mkdir -p "$seed_parent"
  seed="$seed_parent/seed-workload"
  if [ ! -f "$seed/.night-shift-seed-ready" ]; then
    [ ! -e "$seed" ] || { echo 'Incomplete seed exists; inspect before retrying' >&2; exit 1; }
    seed_tmp=$(mktemp -d "$seed_parent/seed.XXXXXXXX")
    trap 'rm -rf "$seed_tmp"' EXIT HUP INT TERM
    cp -R "$NS_WORKLOAD_DIR/." "$seed_tmp/"
    rm -rf "$seed_tmp/target"
    (cd "$seed_tmp" && cargo build --tests --locked)
    touch "$seed_tmp/.night-shift-seed-ready"
    mv "$seed_tmp" "$seed"
    trap - EXIT HUP INT TERM
  fi
  NS_SEED_TARGET_DIR="$seed/target"
fi
case "$NS_SEED_TARGET_DIR" in /*) ;; *) echo 'NS_SEED_TARGET_DIR must be absolute' >&2; exit 1;; esac
[ -d "$NS_SEED_TARGET_DIR" ] || { echo 'NS_SEED_TARGET_DIR must be a directory' >&2; exit 1; }
export NS_SEED_TARGET_DIR
fi

cd "$root"
cargo build --release -p ns
export NS_BINARY="$root/target/release/ns"
cd "$root/agents"
if [ ! -d node_modules ] || [ ! -f dist/src/crew.js ] || [ package-lock.json -nt dist/src/crew.js ] || [ package.json -nt dist/src/crew.js ] || [ tsconfig.json -nt dist/src/crew.js ] || [ src/config.ts -nt dist/src/crew.js ] || [ src/crew.ts -nt dist/src/crew.js ] || [ src/log.ts -nt dist/src/crew.js ] || [ src/report.ts -nt dist/src/report.js ]; then
  npm ci --ignore-scripts
  npm run build
fi
status=0
OMEGA_OPENROUTER_API_KEY="$_ns_key" node dist/src/crew.js || status=$?
"$NS_BINARY" report --run "$run_dir" || { report_status=$?; [ "$status" -ne 0 ] || status=$report_status; }
node --input-type=module -e 'import { addDiskTotal } from "./dist/src/report.js"; addDiskTotal(process.argv[1]);' "$run_dir" || { report_status=$?; [ "$status" -ne 0 ] || status=$report_status; }
[ -f "$run_dir/morning-report.md" ] && echo "Morning report: $run_dir/morning-report.md"
exit "$status"
