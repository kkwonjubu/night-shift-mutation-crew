import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = mkdtempSync(join(tmpdir(), "night1218-bin-"));
const cargo = join(root, "cargo");
writeFileSync(cargo, `#!/bin/sh
failed=0
for f in tests/*; do
  [ -f "$f" ] || continue
  read name behavior < "$f"
  if [ "$behavior" = compile ]; then exit 101; fi
  if [ "$behavior" = fail ]; then
    echo "test $name ... FAILED"; failed=1
  else
    echo "test $name ... ok"
  fi
done
exit "$failed"
`);
chmodSync(cargo, 0o700);
const oldPath = process.env.PATH;
process.env.PATH = `${root}:${process.env.PATH}`;

const { combinedPhase, run } = await import("../src/crew.js");
const { loadConfig } = await import("../src/config.js");

function git(repo: string, ...args: string[]): string {
  return execFileSync("/usr/bin/git", args, { cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
}

function fixture(targets: string[]) {
  const tmp = mkdtempSync(join(tmpdir(), "night1218-"));
  const repo = join(tmp, "repo");
  const runId = `night1218-${process.pid}-${Date.now()}`;
  for (const target of targets) {
    mkdirSync(join(repo, "workload", target, "tests"), { recursive: true });
    writeFileSync(join(repo, "workload", target, "base"), "base\n");
  }
  git(repo, "init", "-q", "-b", "main");
  git(repo, "add", ".");
  git(repo, "-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "base");
  const runDir = resolve("runs", runId);
  mkdirSync(join(runDir, "actions"), { recursive: true });
  const baseline = join(tmp, "outcomes.json");
  writeFileSync(baseline, JSON.stringify({ outcomes: [{ scenario: "Baseline", summary: "Success" }, { scenario: { Mutant: {} }, summary: "MissedMutant" }] }));
  const ns = join(tmp, "ns");
  writeFileSync(ns, `#!/bin/sh\nout=""\nwhile [ $# -gt 0 ]; do [ "$1" = "--out" ] && out="$2"; shift; done\necho '{"outcomes":[{"scenario":"Baseline","summary":"Success"},{"scenario":{"Mutant":{}},"summary":"MissedMutant"}]}' > "$out"\necho '{"caught":0,"missed":1,"timeout":0,"unviable":0,"total":1}'\n`);
  chmodSync(ns, 0o700);
  const commit = (target: string, file: string, content: string, subject: string) => {
    writeFileSync(join(repo, "workload", target, "tests", file), content);
    git(repo, "add", ".");
    git(repo, "-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", subject);
    return git(repo, "rev-parse", "HEAD");
  };
  function accepted(target: string, id: string, source: string, parent: string, names: string[]) {
    writeFileSync(join(runDir, "actions", `${id}-combine.json`), JSON.stringify({ branch: `crew/${runId}/all-${target}`, source, parent, result: source }));
    writeFileSync(join(runDir, "accepted.jsonl"), JSON.stringify({ key: `mutant:${id}`, mutant: `mutant-${id}`, ...(targets.length > 1 ? { target } : {}), test_names: names, test_files: [`tests/${id}.txt`] }) + "\n", { flag: "a" });
  }
  return { tmp, repo, runId, runDir, baseline, ns, git, commit, accepted, cleanup() { rmSync(tmp, { recursive: true, force: true }); rmSync(runDir, { recursive: true, force: true }); } };
}

test("night1218: module-qualified names, a cfg-gated name, and a conflicting revert still verify both targets", async () => {
  const f = fixture(["fd", "xh"]);
  try {
    git(f.repo, "switch", "-q", "-c", `crew/${f.runId}/all-fd`, "main");
    const base = f.git(f.repo, "rev-parse", "main");
    const a = f.commit("fd", "a.txt", "list_details_aaaaaaaa::test_aaaaaaaa ok\n", "A");
    f.accepted("fd", "aaaaaaaa", a, base, ["list_details_aaaaaaaa::test_aaaaaaaa"]);
    const b = f.commit("fd", "b.txt", "test_bbbbbbbb fail\n", "B");
    f.accepted("fd", "bbbbbbbb", b, a, ["test_bbbbbbbb"]);
    const c = f.commit("fd", "b.txt", "test_bbbbbbbb fail\ntest_cccccccc ok\n", "C");
    f.accepted("fd", "cccccccc", c, b, ["test_cccccccc"]);
    git(f.repo, "switch", "-q", "main");
    git(f.repo, "switch", "-q", "-c", `crew/${f.runId}/all-xh`, "main");
    const xa = f.commit("xh", "x.txt", "test_xxxxxxxx ok\n", "X");
    f.accepted("xh", "xxxxxxxx", xa, base, ["test_xxxxxxxx"]);
    const xb = f.commit("xh", "y.txt", "test_yyyyyyyy ok\n", "Y");
    f.accepted("xh", "yyyyyyyy", xb, xa, ["test_yyyyyyyy"]);
    git(f.repo, "switch", "-q", "main");

    const config = loadConfig({
      NS_FAKE: "1", NS_RUN_ID: f.runId, NS_TMP_ROOT: f.tmp, NS_INTEGRATE: "git", NS_INTEGRATION_REPO: f.repo,
      NS_FAKE_NS_BINARY: f.ns, NS_FAKE_FLAKE_LIMIT_MS: "15000", NS_FAKE_FLAKE_PASS_MS: "5000",
      NS_TARGETS: (() => {
        const file = join(f.tmp, "targets.json");
        writeFileSync(file, JSON.stringify(["fd", "xh"].map(name => ({ name, workload: join(f.repo, "workload", name), path: `workload/${name}`, outcomes: f.baseline }))));
        return file;
      })(),
    });
    await combinedPhase(config);
    const events = readFileSync(join(f.runDir, "events.jsonl"), "utf8").trim().split("\n").map(line => JSON.parse(line));
    assert.equal(events.find(event => event.event === "combined_isolated")?.commit, b);
    assert.ok(events.some(event => event.event === "combined_replay_skip"), "the conflicting later commit is skipped and recorded");
    for (const target of ["fd", "xh"]) {
      assert.ok(events.some(event => event.event === "combined_measured" && event.target === target), `${target} measured`);
      assert.ok(events.some(event => event.event === "flake_check" && event.target === target && event.passes > 0), `${target} flaked`);
      assert.ok(events.some(event => event.event === "combined_checked" && event.target === target), `${target} checked`);
    }
    assert.equal(f.git(f.repo, "status", "--porcelain"), "", "the shared integration worktree is clean");
    assert.equal(existsSync(join(f.repo, "workload", "fd", "tests", "b.txt")), false, "the isolated commit is replayed out");
  } finally { f.cleanup(); }
});

test("NS_VERIFY_ONLY re-runs verification without changing task results, accepted records or shift times", async () => {
  const f = fixture(["fd"]);
  try {
    git(f.repo, "switch", "-q", "-c", `crew/${f.runId}/all-fd`, "main");
    const base = f.git(f.repo, "rev-parse", "main");
    const a = f.commit("fd", "a.txt", "test_aaaaaaaa ok\n", "A");
    f.accepted("fd", "aaaaaaaa", a, base, ["test_aaaaaaaa"]);
    git(f.repo, "switch", "-q", "main");
    mkdirSync(f.runDir, { recursive: true });
    writeFileSync(join(f.runDir, "survivors.json"), JSON.stringify({ compiled: [] }));
    const targetsFile = join(f.tmp, "verify-targets.json");
    writeFileSync(targetsFile, JSON.stringify([{ name: "fd", workload: join(f.repo, "workload", "fd"), path: "workload/fd", outcomes: f.baseline }]));
    const env = {
      NS_FAKE: "1", NS_RUN_ID: f.runId, NS_TMP_ROOT: f.tmp, NS_INTEGRATE: "git", NS_INTEGRATION_REPO: f.repo,
      NS_FAKE_NS_BINARY: f.ns, NS_FAKE_FLAKE_LIMIT_MS: "6000", NS_FAKE_FLAKE_PASS_MS: "4000",
      NS_TARGETS: targetsFile,
    };
    await run(loadConfig(env));
    const acceptedBefore = readFileSync(join(f.runDir, "accepted.jsonl"), "utf8");
    const before = readFileSync(join(f.runDir, "events.jsonl"), "utf8").trim().split("\n").map(line => JSON.parse(line));
    const shiftTimes = before.filter(event => event.task === "shift" && ["start", "finished"].includes(event.event)).map(event => event.time);

    await run(loadConfig({ ...env, NS_VERIFY_ONLY: "1" }));
    const after = readFileSync(join(f.runDir, "events.jsonl"), "utf8").trim().split("\n").map(line => JSON.parse(line));
    assert.equal(readFileSync(join(f.runDir, "accepted.jsonl"), "utf8"), acceptedBefore);
    assert.deepEqual(after.filter(event => event.task === "shift" && ["start", "finished"].includes(event.event)).map(event => event.time), shiftTimes);
    assert.ok(!after.some(event => event.event === "selected" || event.event === "verdict"), "no task work is repeated");
    assert.equal(after.filter(event => event.event === "verify_only" && event.phase === "start").length, 1);
    assert.equal(after.filter(event => event.event === "verify_only" && event.phase === "finished").length, 1);
    assert.ok(after.some(event => event.event === "combined_checked" && event.verify_only === true));
    assert.ok(after.some(event => event.event === "combined_measured" && event.verify_only === true));
    assert.ok(after.some(event => event.event === "flake_check" && event.verify_only === true));
    assert.ok(existsSync(join(f.runDir, "combined-fd-verify-only-state.json")));
    assert.ok(existsSync(join(f.runDir, "combined-fd-verified.json")));
  } finally { f.cleanup(); }
});

// The shared fake cargo reads one test per file; a replay fixture appends whole test blocks to
// one file, so this variant reads every line of each file and skips block comments.
function multiLineCargo(): string {
  return `#!/bin/sh
failed=0
for f in tests/*; do
  [ -f "$f" ] || continue
  while read name behavior; do
    [ -n "$name" ] || continue
    if [ "$behavior" = compile ]; then exit 101; fi
    if [ "$behavior" = fail ]; then
      echo "test $name ... FAILED"; failed=1
    else
      echo "test $name ... ok"
    fi
  done < "$f"
done
exit "$failed"
`;
}

test("night1218: replay keeps the commits whose diff context includes lines the isolated commit added", async () => {
  const f = fixture(["fd"]);
  const singleLine = readFileSync(cargo, "utf8");
  const record = (id: string, target: string, source: string, parent: string, names: string[], files: string[]) => {
    writeFileSync(join(f.runDir, "actions", `${id}-combine.json`), JSON.stringify({ branch: `crew/${f.runId}/all-${target}`, source, parent, result: source }));
    writeFileSync(join(f.runDir, "accepted.jsonl"), JSON.stringify({ key: `mutant:${id}`, mutant: `mutant-${id}`, target, test_names: names, test_files: files }) + "\n", { flag: "a" });
  };
  try {
    // The crew resolves cargo from the PATH it started with, so replace that one file.
    writeFileSync(cargo, multiLineCargo());
    git(f.repo, "switch", "-q", "main");
    writeFileSync(join(f.repo, "workload", "fd", "tests", "keep.txt"), "test_keep_aaaaaaaa ok\n");
    git(f.repo, "add", ".");
    git(f.repo, "-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "base tests");
    const base = f.git(f.repo, "rev-parse", "main");
    git(f.repo, "switch", "-q", "-c", `crew/${f.runId}/all-fd`, "main");
    // The isolated commit appends a block; the accepted name it claims is not in the suite.
    const iso = f.commit("fd", "keep.txt", "test_keep_aaaaaaaa ok\n\ntest_iso_present_bbbbbbbb ok\n", "Isolated");
    record("bbbbbbbbbb", "fd", iso, base, ["test_iso_absent_bbbbbbbb"], ["tests/keep.txt"]);
    // A later commit edits inside that block, so reverting it at the head conflicts.
    const edited = f.commit("fd", "keep.txt", "test_keep_aaaaaaaa ok\n\n# iso block edited\ntest_iso_present_bbbbbbbb ok\ntest_b_cccccccc ok\n", "Edited");
    record("cccccccccc", "fd", edited, iso, ["test_b_cccccccc"], ["tests/keep.txt"]);
    // These two only append, and their diff context names a line the isolated commit added.
    const appended = f.commit("fd", "keep.txt", "test_keep_aaaaaaaa ok\n\n# iso block edited\ntest_iso_present_bbbbbbbb ok\ntest_b_cccccccc ok\ntest_c_dddddddd ok\n", "Appended");
    record("dddddddddd", "fd", appended, edited, ["test_c_dddddddd"], ["tests/keep.txt"]);
    const last = f.commit("fd", "keep.txt", "test_keep_aaaaaaaa ok\n\n# iso block edited\ntest_iso_present_bbbbbbbb ok\ntest_b_cccccccc ok\ntest_c_dddddddd ok\ntest_d_eeeeeeee ok\n", "Last");
    record("eeeeeeeeee", "fd", last, appended, ["test_d_eeeeeeee"], ["tests/keep.txt"]);
    git(f.repo, "switch", "-q", "main");

    await combinedPhase(loadConfig({
      NS_FAKE: "1", NS_RUN_ID: f.runId, NS_TMP_ROOT: f.tmp, NS_INTEGRATE: "git", NS_INTEGRATION_REPO: f.repo,
      NS_FAKE_NS_BINARY: f.ns, NS_FAKE_FLAKE_LIMIT_MS: "10000", NS_FAKE_FLAKE_PASS_MS: "4000",
      NS_TARGETS: (() => {
        const file = join(f.tmp, "replay-targets.json");
        writeFileSync(file, JSON.stringify([{ name: "fd", workload: join(f.repo, "workload", "fd"), path: "workload/fd", outcomes: f.baseline }]));
        return file;
      })(),
    }));
    const events = readFileSync(join(f.runDir, "events.jsonl"), "utf8").trim().split("\n").map(line => JSON.parse(line));
    assert.equal(events.find(event => event.event === "combined_isolated")?.commit, iso, JSON.stringify(events.map(event => `${event.event}:${event.detail}`)));
    const skip = events.find(event => event.event === "combined_replay_skip" && event.commit === edited);
    assert.ok(skip, "the commit that edits the dropped block is skipped");
    assert.match(skip.command, /cherry-pick --no-commit/);
    assert.match(skip.error, /CONFLICT/);
    assert.match(skip.reason, /does not apply: git cherry-pick --no-commit .* failed: error: could not apply .*; CONFLICT \(content\)/);
    assert.ok(!events.some(event => event.event === "combined_replay_skip" && [appended, last].includes(event.commit)), "the appending commits apply");
    const state = JSON.parse(readFileSync(join(f.runDir, "combined-fd-state.json"), "utf8"));
    const passed: string[] = state.check?.result.passedNames ?? [];
    assert.ok(passed.includes("test_c_dddddddd"), JSON.stringify(passed));
    assert.ok(passed.includes("test_d_eeeeeeee"), JSON.stringify(passed));
    assert.equal(state.checked, true);
  } finally { writeFileSync(cargo, singleLine); f.cleanup(); }
});

test("night1218: an accepted test that cannot run is the only name reported missing", async () => {
  const f = fixture(["xh"]);
  try {
    git(f.repo, "switch", "-q", "main");
    writeFileSync(join(f.repo, "workload", "xh", "tests", "present.txt"), "test_present_aaaaaaaa ok\n");
    writeFileSync(join(f.repo, "workload", "xh", "tests", "gated_stuff.rs"), "test_gated_other_aaaaaaaa ok\n");
    // The build only pulls this test file in with a feature the target does not enable.
    writeFileSync(join(f.repo, "workload", "xh", "tests", "mod.rs"), "#[cfg(feature = \"http-message-signatures\")]\nmod gated_stuff;\n");
    git(f.repo, "add", ".");
    git(f.repo, "-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "base tests");
    const base = f.git(f.repo, "rev-parse", "main");
    git(f.repo, "switch", "-q", "-c", `crew/${f.runId}/all-xh`, "main");
    writeFileSync(join(f.repo, "workload", "xh", "tests", "present.txt"), "test_present_aaaaaaaa ok\n# item marker\n");
    git(f.repo, "add", ".");
    git(f.repo, "-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "Kill mutant: aaaaaaaaaa");
    const source = f.git(f.repo, "rev-parse", "HEAD");
    writeFileSync(join(f.runDir, "actions", "aaaaaaaaaa-combine.json"), JSON.stringify({ branch: `crew/${f.runId}/all-xh`, source, parent: base, result: source }));
    writeFileSync(join(f.runDir, "accepted.jsonl"), JSON.stringify({ key: "mutant:aaaaaaaaaa", mutant: "mutant-aaaaaaaaaa", target: "xh", test_names: ["test_present_aaaaaaaa", "test_gated_wanted_aaaaaaaa"], test_files: ["tests/present.txt", "tests/gated_stuff.rs"] }) + "\n");
    git(f.repo, "switch", "-q", "main");

    await combinedPhase(loadConfig({
      NS_FAKE: "1", NS_RUN_ID: f.runId, NS_TMP_ROOT: f.tmp, NS_INTEGRATE: "git", NS_INTEGRATION_REPO: f.repo,
      NS_FAKE_NS_BINARY: f.ns, NS_FAKE_FLAKE_LIMIT_MS: "10000", NS_FAKE_FLAKE_PASS_MS: "4000",
      NS_TARGETS: (() => {
        const file = join(f.tmp, "gated-targets.json");
        writeFileSync(file, JSON.stringify([{ name: "xh", workload: join(f.repo, "workload", "xh"), path: "workload/xh", outcomes: f.baseline, features: { default: false, list: ["other-feature"] } }]));
        return file;
      })(),
    }));
    const events = readFileSync(join(f.runDir, "events.jsonl"), "utf8").trim().split("\n").map(line => JSON.parse(line));
    const reverted = events.find(event => event.event === "combined_reverted");
    assert.ok(reverted, "the commit whose evidence cannot run is still reverted");
    assert.equal(reverted.reason, "accepted test missing: test_gated_wanted_aaaaaaaa (its file is compiled only with feature 'http-message-signatures', which this target does not enable)");
    assert.ok(!reverted.reason.includes("test_present_aaaaaaaa"), "a name that ran is never reported missing");
  } finally { f.cleanup(); }
});

after(() => {
  process.env.PATH = oldPath;
  rmSync(root, { recursive: true, force: true });
});
