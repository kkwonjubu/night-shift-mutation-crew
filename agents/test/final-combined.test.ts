import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, appendFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { loadConfig } from "../src/config.js";

const root = mkdtempSync(join(tmpdir(), "combined-phase-bin-"));
const cargo = join(root, "cargo");
writeFileSync(cargo, `#!/bin/sh
n=0
[ ! -f "$COMBINED_CALLS" ] || n=$(cat "$COMBINED_CALLS")
n=$((n+1))
echo "$n" > "$COMBINED_CALLS"
echo "$*" >> "$COMBINED_ARGS"
[ -z "$COMBINED_DELAY" ] || sleep "$COMBINED_DELAY"
failed=0
interactions=0
for f in tests/*; do
  [ -f "$f" ] || continue
  read name behavior < "$f"
  [ "$behavior" != interact ] || interactions=$((interactions+1))
done
[ "$interactions" -lt 2 ] || exit 101
for f in tests/*; do
  [ -f "$f" ] || continue
  read name behavior < "$f"
  if [ "$behavior" = compile ]; then exit 101; fi
  if [ "$behavior" = fail ] || { [ "$behavior" = flake ] && [ "$n" = 4 ]; }; then
    echo "test $name ... FAILED"; failed=1
  else
    echo "test $name ... ok"
  fi
done
exit "$failed"
`);
chmodSync(cargo, 0o700);
process.env.PATH = `${root}:${process.env.PATH}`;
after(() => rmSync(root, { recursive: true, force: true }));
const { combinedPhase } = await import("../src/crew.js");

function fixture(brokenBase = false) {
  const tmp = mkdtempSync(join(tmpdir(), "combined-phase-"));
  const repo = join(tmp, "repo"), run = `combined-final-${process.pid}-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  const runDir = resolve("runs", run), target = join(repo, "workload", "fd");
  mkdirSync(join(target, "tests"), { recursive: true });
  writeFileSync(join(target, "base"), "base\n");
  if (brokenBase) writeFileSync(join(target, "tests", "baseline.txt"), "baseline compile\n");
  const git = (...args: string[]) => execFileSync("/usr/bin/git", args, { cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  git("init", "-q", "-b", "main"); git("add", "."); git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "base");
  git("switch", "-q", "-c", `crew/${run}/all-fd`);
  const baseline = join(tmp, "baseline.json");
  const outcomes = { outcomes: [{ scenario: "Baseline", summary: "Success" }, { scenario: { Mutant: {} }, summary: "MissedMutant" }] };
  writeFileSync(baseline, JSON.stringify(outcomes));
  const ns = join(tmp, "ns");
  writeFileSync(ns, `#!${process.execPath}\nconst fs=require('node:fs'),a=process.argv;fs.writeFileSync(a[a.indexOf('--out')+1],${JSON.stringify(JSON.stringify(outcomes))});console.log(JSON.stringify({caught:0,missed:1,timeout:0,unviable:0,total:1}));\n`); chmodSync(ns, 0o700);
  const config = { ...loadConfig({ NS_FAKE: "1", NS_FAKE_NS_BINARY: ns, NS_RUN_ID: run, NS_TMP_ROOT: tmp, NS_INTEGRATE: "git", NS_INTEGRATION_REPO: repo }), outcomes: baseline };
  mkdirSync(join(runDir, "actions"), { recursive: true });
  const calls = join(tmp, "calls"), args = join(tmp, "args"); process.env.COMBINED_CALLS = calls; process.env.COMBINED_ARGS = args;
  function add(id: string, behavior = "ok", evidenceName = `test_${id.slice(0, 8)}`) {
    const name = `test_${id.slice(0, 8)}`;
    writeFileSync(join(target, "tests", `${id}.txt`), `${name} ${behavior}\n`);
    git("add", "."); git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", `test ${id}`);
    const commit = git("rev-parse", "HEAD");
    writeFileSync(join(runDir, "actions", `${id}-combine.json`), JSON.stringify({ branch: `crew/${run}/all-fd`, source: commit, parent: git("rev-parse", "HEAD^"), result: commit }));
    appendFileSync(join(runDir, "accepted.jsonl"), JSON.stringify({ key: `mutant:${id}`, mutant: `mutant-${id}`, test_names: [evidenceName] }) + "\n");
    return commit;
  }
  const events = () => readFileSync(join(runDir, "events.jsonl"), "utf8").trim().split("\n").map(line => JSON.parse(line) as Record<string, any>);
  return { tmp, target, runDir, config, calls, args, git, add, events, cleanup() { delete process.env.COMBINED_DELAY; delete process.env.NS_FAKE_FLAKE_LIMIT_MS; delete process.env.NS_FAKE_FLAKE_PASS_MS; rmSync(tmp, { recursive: true, force: true }); rmSync(runDir, { recursive: true, force: true }); } };
}

test("combined phase checks, measures, flakes and resumes without repeats", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa"); f.add("bbbbbbbb");
    await combinedPhase(f.config);
    assert.equal(f.events().find(e => e.event === "combined_measured")?.missed, 1);
    assert.equal(f.events().find(e => e.event === "flake_check")?.passes, 20);
    const args = readFileSync(f.args, "utf8").trim().split("\n");
    assert.equal(args.length, 21); assert.equal(args.filter(line => line.includes("--test-threads=1")).length, 10);
    assert.ok(existsSync(join(f.runDir, "combined-fd.json")));
    const calls = readFileSync(f.calls, "utf8");
    await combinedPhase(f.config);
    assert.equal(readFileSync(f.calls, "utf8"), calls);
    assert.equal(f.events().filter(e => e.event === "combined_checked").length, 1);
  } finally { f.cleanup(); }
});

test("combined phase passes configured features to cargo", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa");
    const activeTarget = { name: "fd", path: "workload/fd", workload: f.target, outcomes: f.config.outcomes, seedTarget: "", features: { default: false, list: ["example"] } };
    await combinedPhase({ ...f.config, activeTarget });
    const args = readFileSync(f.args, "utf8").trim().split("\n");
    assert.ok(args.every(line => line.includes("--no-default-features") && line.includes("--features example")));
    assert.ok(f.events().some(e => e.event === "combined_measured"));
  } finally { f.cleanup(); }
});

test("combined phase resumes after SIGKILL without repeating the completed check", async () => {
  const f = fixture();
  let child: ReturnType<typeof spawn> | undefined;
  try {
    f.add("aaaaaaaa");
    const script = `import {combinedPhase} from ${JSON.stringify(new URL("../src/crew.js", import.meta.url).href)}; await combinedPhase(${JSON.stringify(f.config)});`;
    child = spawn(process.execPath, ["--input-type=module", "-e", script], { env: { ...process.env, NS_FAKE_COMBINED_CHECK_PAUSE_MS: "30000" }, stdio: "ignore" });
    const deadline = Date.now() + 10000;
    while (!existsSync(join(f.runDir, "events.jsonl")) || !f.events().some(e => e.event === "combined_checked")) {
      if (Date.now() > deadline) throw new Error("timed out waiting for combined check");
      await new Promise(resolvePromise => setTimeout(resolvePromise, 20));
    }
    const ended = new Promise(resolvePromise => child!.once("close", resolvePromise));
    child.kill("SIGKILL"); await ended;
    assert.equal(Number(readFileSync(f.calls, "utf8")), 1);
    await combinedPhase(f.config);
    assert.equal(Number(readFileSync(f.calls, "utf8")), 21);
    assert.equal(f.events().filter(e => e.event === "combined_checked").length, 1);
  } finally { if (child && child.exitCode === null && child.signalCode === null) child.kill("SIGKILL"); f.cleanup(); }
});

test("combined phase reverts a named failure without removing good commits", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa"); const bad = f.add("bbbbbbbb", "fail"); f.add("cccccccc");
    await combinedPhase(f.config);
    assert.equal(f.events().find(e => e.event === "combined_reverted")?.commit, bad);
    assert.ok(existsSync(join(f.target, "tests", "aaaaaaaa.txt")));
    assert.ok(!existsSync(join(f.target, "tests", "bbbbbbbb.txt")));
    assert.ok(existsSync(join(f.target, "tests", "cccccccc.txt")));
    assert.equal(f.events().find(e => e.event === "flake_check")?.passes, 20);
  } finally { f.cleanup(); }
});

test("combined phase detects a swallowed accepted test", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa"); const bad = f.add("bbbbbbbb", "ok", "swallowed_bbbbbbbb");
    await combinedPhase(f.config);
    const reverted = f.events().find(e => e.event === "combined_reverted");
    assert.equal(reverted?.commit, bad); assert.match(reverted?.reason, /missing/);
  } finally { f.cleanup(); }
});

test("combined phase uses bisection when the suite does not compile", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa"); const bad = f.add("bbbbbbbb", "compile"); f.add("cccccccc");
    await combinedPhase(f.config);
    assert.equal(f.events().find(e => e.event === "combined_reverted")?.commit, bad);
    assert.ok(existsSync(join(f.target, "tests", "cccccccc.txt")));
  } finally { f.cleanup(); }
});

test("combined phase isolates an interaction between commits", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa", "interact"); f.add("bbbbbbbb", "interact"); f.add("cccccccc");
    await combinedPhase(f.config);
    assert.equal(f.events().filter(e => e.event === "combined_reverted").length, 1);
    assert.ok(f.events().some(e => e.event === "combined_measured"));
    assert.ok(existsSync(join(f.target, "tests", "cccccccc.txt")));
    assert.equal(["aaaaaaaa", "bbbbbbbb"].filter(id => existsSync(join(f.target, "tests", `${id}.txt`))).length, 1);
  } finally { f.cleanup(); }
});

test("combined phase refuses to blame a commit when the base suite fails", async () => {
  const f = fixture(true);
  try {
    f.add("aaaaaaaa", "compile"); f.add("bbbbbbbb");
    await combinedPhase(f.config);
    assert.ok(f.events().some(e => e.event === "combined_failed"));
    assert.ok(!f.events().some(e => e.event === "combined_reverted"));
  } finally { f.cleanup(); }
});

test("combined phase refuses commits without accepted evidence", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa"); rmSync(join(f.runDir, "accepted.jsonl"));
    await combinedPhase(f.config);
    assert.ok(f.events().some(e => e.event === "combined_failed"));
    assert.ok(!f.events().some(e => e.event === "combined_reverted"));
  } finally { f.cleanup(); }
});

test("combined phase respects STOP before any check", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa"); writeFileSync(join(f.runDir, "STOP"), "");
    await combinedPhase(f.config);
    assert.equal(f.events().filter(e => e.event === "combined_not_run").length, 3);
    assert.ok(!existsSync(f.calls));
  } finally { f.cleanup(); }
});

test("combined phase still checks flakes when measurement fails", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa"); await combinedPhase({ ...f.config, ns: "/usr/bin/false" });
    assert.ok(f.events().some(e => e.event === "combined_measure_failed"));
    assert.equal(f.events().find(e => e.event === "flake_check")?.passes, 20);
    assert.ok(!f.events().some(e => e.event === "combined_measured"));
  } finally { f.cleanup(); }
});

test("combined phase records intermittent test failures", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa", "flake"); await combinedPhase(f.config);
    const flake = f.events().find(e => e.event === "flake_check");
    assert.equal(flake?.passes, 20); assert.deepEqual(flake?.failed_tests, ["test_aaaaaaaa"]);
  } finally { f.cleanup(); }
});

test("combined phase reports the actual passes under its deadline", async () => {
  const f = fixture();
  try {
    f.add("aaaaaaaa"); process.env.NS_FAKE_FLAKE_LIMIT_MS = "20000"; process.env.NS_FAKE_FLAKE_PASS_MS = "5000";
    await combinedPhase(f.config);
    const flake = f.events().find(e => e.event === "flake_check");
    assert.ok(flake && flake.passes > 0 && flake.passes < 20); assert.equal(flake.time_limit, true);
    const calls = Number(readFileSync(f.calls, "utf8"));
    assert.equal(flake.passes, calls - 1);
  } finally { f.cleanup(); }
});
