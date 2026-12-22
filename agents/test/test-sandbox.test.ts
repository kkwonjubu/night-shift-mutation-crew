import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createHash, randomBytes } from "node:crypto";
import { loadConfig } from "../src/config.js";

// The crew resolves `cargo` from PATH when the module loads, so the fake cargo goes first.
const binRoot = mkdtempSync(join(tmpdir(), "test-sandbox-bin-"));
const cargo = join(binRoot, "cargo");
writeFileSync(cargo, `#!/bin/sh
for f in tests/*; do
  [ -f "$f" ] || continue
  read name rest < "$f"
  echo "test $name ... ok"
done
exit 0
`);
chmodSync(cargo, 0o700);
process.env.PATH = `${binRoot}:${process.env.PATH}`;
after(() => rmSync(binRoot, { recursive: true, force: true }));
const { combinedPhase, discover, verify } = await import("../src/crew.js");

// A fake sandbox script: it records what it was handed, then runs the command it wraps.
function sandboxScript(root: string): { script: string; record: string } {
  const script = join(root, "fake-sandbox.sh");
  const record = join(root, "sandbox-calls");
  writeFileSync(script, "#!/bin/sh\n{ printf '%s\\t' \"$@\"; printf '\\n'; } >> \"$NS_T64_RECORD\"\nshift 3\nexec \"$@\"\n");
  process.env.NS_T64_RECORD = record;
  return { script, record };
}
function calls(record: string): string[][] {
  if (!existsSync(record)) return [];
  return readFileSync(record, "utf8").trim().split("\n").filter(Boolean).map(line => line.split("\t").filter(Boolean));
}
function context(): { id: string; root: string } {
  const id = `test-${randomBytes(8).toString("hex")}`;
  return { id, root: mkdtempSync(join(tmpdir(), "test-sandbox-")) };
}
function cleanup(id: string, root: string): void {
  rmSync(root, { recursive: true, force: true });
  rmSync(resolve("runs", id), { recursive: true, force: true });
}

// One target, its workload and an outcomes path; discovery checks it and probes one survivor.
function targetFixture(c: ReturnType<typeof context>): { file: string; workload: string } {
  const workload = join(c.root, "alpha");
  mkdirSync(join(workload, "tests"), { recursive: true });
  const file = join(c.root, "targets.json");
  writeFileSync(file, JSON.stringify([{ name: "alpha", workload, path: "workload/alpha", outcomes: join(c.root, "alpha.json") }]));
  return { file, workload };
}
function fakeNs(root: string, name: string): string {
  const ns = join(root, name);
  writeFileSync(ns, `#!${process.execPath}
const fs = require("node:fs"), args = process.argv.slice(2);
fs.appendFileSync(process.env.NS_T64_NS, JSON.stringify(args) + "\\n");
console.log(JSON.stringify(args[0] === "check" ? { passed: true, tests_passed: 1, failing_tests: [], mutant: "m", mutant_result: "Killed", reason: "ok" }
  : args[0] === "survivors" ? ["same"] : args[0] === "probe" ? "Compiled" : "Killed"));
`);
  chmodSync(ns, 0o700);
  process.env.NS_T64_NS = join(root, "ns-calls");
  return ns;
}
function nsCalls(root: string): string[][] {
  return readFileSync(join(root, "ns-calls"), "utf8").trim().split("\n").filter(Boolean).map(line => JSON.parse(line) as string[]);
}
function realConfig(c: ReturnType<typeof context>, file: string, ns: string, sandbox: string): ReturnType<typeof loadConfig> {
  return loadConfig({
    NS_RUN_ID: c.id, NS_TMP_ROOT: c.root, NS_TARGETS: file, NS_BINARY: ns, NS_TIRION_BINARY: ns, TIRION_HOME: c.root,
    NS_BUILD_PROFILE: "p", NS_PRIMARY_MODEL: "a", NS_SECOND_MODEL: "b", NS_OMEGA_MODEL: "review",
    NS_TEST_SANDBOX: "required", NS_TEST_SANDBOX_SCRIPT: sandbox,
  });
}
// An attempt copy the judge can re-check: a git repository with one added test file.
function attemptCopy(c: ReturnType<typeof context>, id: string): string {
  const work = join(c.root, c.id, id, "attempt-1");
  mkdirSync(work, { recursive: true });
  const git = (...args: string[]) => execFileSync("git", args, { cwd: work });
  git("init", "-q"); git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "--allow-empty", "-qm", "base");
  writeFileSync(join(work, "bad.rs"), "#[test]\nfn bad() {}\n");
  return work;
}

test("required sends check, probe and judge through the script once each, in that order", async () => {
  const c = context();
  try {
    const { file } = targetFixture(c);
    const ns = fakeNs(c.root, "ns");
    const { script, record } = sandboxScript(c.root);
    const config = realConfig(c, file, ns, script);
    mkdirSync(config.runDir, { recursive: true });
    await discover(config);
    const id = createHash("sha256").update("alpha\0same").digest("hex");
    attemptCopy(c, id);
    await verify(config, id, "same", 1);
    const recorded = calls(record);
    assert.deepEqual(recorded.map(parts => parts[4]), ["check", "probe", "judge"]);
    const probeDir = join(c.root, c.id, "discovery", "probe-alpha");
    for (const parts of recorded) {
      assert.equal(parts[2], join(config.runDir, "test-sandbox.jsonl"));
      assert.equal(parts[3], ns);
    }
    assert.equal(recorded[0][0], probeDir);
    assert.ok(recorded[0][1].startsWith(join(c.root, c.id, "discovery")));
    assert.equal(recorded[1][0], probeDir);
    assert.equal(recorded[1][1], probeDir);
    assert.equal(recorded[2][0], join(c.root, c.id, id, "judge-copy-1"));
    assert.equal(recorded[2][1], join(c.root, c.id, id, "judge-1"));
    // The script ran the command it recorded, with the crew's own arguments after its own.
    assert.deepEqual(recorded.map(parts => parts.slice(4)), nsCalls(c.root).filter(parts => parts[0] !== "survivors"));
  } finally { cleanup(c.id, c.root); }
});

test("off never calls the script and leaves the commands as they were", async () => {
  const c = context();
  try {
    const { file } = targetFixture(c);
    const ns = fakeNs(c.root, "ns");
    const { script, record } = sandboxScript(c.root);
    const config = loadConfig({
      NS_RUN_ID: c.id, NS_TMP_ROOT: c.root, NS_TARGETS: file, NS_BINARY: ns, NS_TIRION_BINARY: ns, TIRION_HOME: c.root,
      NS_BUILD_PROFILE: "p", NS_PRIMARY_MODEL: "a", NS_SECOND_MODEL: "b", NS_OMEGA_MODEL: "review",
      NS_TEST_SANDBOX: "off", NS_TEST_SANDBOX_SCRIPT: script,
    });
    assert.equal(config.testSandbox, undefined);
    mkdirSync(config.runDir, { recursive: true });
    await discover(config);
    const id = createHash("sha256").update("alpha\0same").digest("hex");
    attemptCopy(c, id);
    await verify(config, id, "same", 1);
    assert.deepEqual(calls(record), []);
    assert.deepEqual(nsCalls(c.root).map(parts => parts[0]), ["check", "survivors", "probe", "judge"]);
  } finally { cleanup(c.id, c.root); }
});

test("only off and required are accepted and required is refused without its script", () => {
  const root = mkdtempSync(join(tmpdir(), "test-sandbox-config-"));
  try {
    const base = { NS_FAKE: "1", NS_RUN_ID: "sandbox", NS_TMP_ROOT: root };
    assert.equal(loadConfig({ ...base }).testSandbox, undefined);
    assert.equal(loadConfig({ ...base, NS_TEST_SANDBOX: "off" }).testSandbox, undefined);
    for (const value of ["yes", "on", "REQUIRED", ""]) assert.throws(() => loadConfig({ ...base, NS_TEST_SANDBOX: value }), /Invalid NS_TEST_SANDBOX/);
    const missing = join(root, "missing.sh");
    assert.throws(() => loadConfig({ ...base, NS_TEST_SANDBOX: "required", NS_TEST_SANDBOX_SCRIPT: missing }), /NS_TEST_SANDBOX=required needs/);
    // The repository's own script needs /usr/bin/sandbox-exec; a named script does not.
    const own = { ...base, NS_TEST_SANDBOX: "required" };
    if (existsSync("/usr/bin/sandbox-exec")) assert.equal(loadConfig(own).testSandbox, "required");
    else assert.throws(() => loadConfig(own), /NS_TEST_SANDBOX=required needs \/usr\/bin\/sandbox-exec/);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("required finds the repository script from the compiled file's place", { skip: !existsSync("/usr/bin/sandbox-exec") }, () => {
  const config = loadConfig({ NS_FAKE: "1", NS_RUN_ID: "sandbox", NS_TMP_ROOT: tmpdir(), NS_TEST_SANDBOX: "required" });
  assert.equal(config.testSandbox, "required");
  assert.equal(config.testSandboxScript, resolve("..", "scripts", "test-sandbox.sh"));
});

test("a script that fails gives no verdict, so no test is accepted", async () => {
  const c = context();
  try {
    const { file } = targetFixture(c);
    const ns = fakeNs(c.root, "ns");
    const { script, record } = sandboxScript(c.root);
    writeFileSync(script, "#!/bin/sh\n{ printf '%s\\t' \"$@\"; printf '\\n'; } >> \"$NS_T64_RECORD\"\nexit 71\n");
    const config = realConfig(c, file, ns, script);
    mkdirSync(config.runDir, { recursive: true });
    const id = createHash("sha256").update("alpha\0same").digest("hex");
    attemptCopy(c, id);
    await assert.rejects(verify(config, id, "same", 1), /command exit 71/);
    assert.deepEqual(calls(record).map(parts => parts[4]), ["judge"]);
    const events = readFileSync(join(config.runDir, "events.jsonl"), "utf8").trim().split("\n").map(line => JSON.parse(line) as Record<string, string>);
    assert.ok(events.some(event => event.event === "judge_failed"));
    assert.ok(!events.some(event => event.event === "verdict" && event.detail.startsWith("Killed")));
    assert.equal(existsSync(join(config.runDir, "accepted.jsonl")), false);
  } finally { cleanup(c.id, c.root); }
});

// The end-of-shift combined phase is where the crew starts cargo test and the measurement itself.
function combinedFixture(root: string) {
  const repo = join(root, "repo");
  const runId = `sandbox-${randomBytes(6).toString("hex")}`;
  const runDir = resolve("runs", runId);
  const target = join(repo, "workload", "fd");
  mkdirSync(join(target, "tests"), { recursive: true });
  writeFileSync(join(target, "base"), "base\n");
  const git = (...args: string[]) => execFileSync("/usr/bin/git", args, { cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  git("init", "-q", "-b", "main"); git("add", "."); git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "base");
  git("switch", "-q", "-c", `crew/${runId}/all-fd`);
  const baseline = join(root, "baseline.json");
  const outcomes = { outcomes: [{ scenario: "Baseline", summary: "Success" }, { scenario: { Mutant: {} }, summary: "MissedMutant" }] };
  writeFileSync(baseline, JSON.stringify(outcomes));
  const ns = join(root, "ns-measure");
  writeFileSync(ns, `#!${process.execPath}\nconst fs=require('node:fs'),a=process.argv;fs.writeFileSync(a[a.indexOf('--out')+1],${JSON.stringify(JSON.stringify(outcomes))});console.log(JSON.stringify({caught:0,missed:1,timeout:0,unviable:0,total:1}));\n`);
  chmodSync(ns, 0o700);
  const { script, record } = sandboxScript(root);
  const config = {
    ...loadConfig({ NS_FAKE: "1", NS_FAKE_NS_BINARY: ns, NS_RUN_ID: runId, NS_TMP_ROOT: root, NS_INTEGRATE: "git", NS_INTEGRATION_REPO: repo, NS_TEST_SANDBOX: "required", NS_TEST_SANDBOX_SCRIPT: script }),
    outcomes: baseline,
  };
  mkdirSync(join(runDir, "actions"), { recursive: true });
  const id = "aaaaaaaa";
  writeFileSync(join(target, "tests", `${id}.txt`), `test_${id} ok\n`);
  git("add", "."); git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", `test ${id}`);
  const commit = git("rev-parse", "HEAD");
  writeFileSync(join(runDir, "actions", `${id}-combine.json`), JSON.stringify({ branch: `crew/${runId}/all-fd`, source: commit, parent: git("rev-parse", "HEAD^"), result: commit }));
  writeFileSync(join(runDir, "accepted.jsonl"), JSON.stringify({ key: `mutant:${id}`, mutant: `mutant-${id}`, test_names: [`test_${id}`] }) + "\n");
  return { root, runId, runDir, ns, record, config, cleanup: () => { delete process.env.NS_FAKE_FLAKE_LIMIT_MS; rmSync(root, { recursive: true, force: true }); rmSync(runDir, { recursive: true, force: true }); } };
}

test("required sends cargo test and the measurement through the script once each", async () => {
  const f = combinedFixture(mkdtempSync(join(tmpdir(), "test-sandbox-combined-")));
  // No repeated passes: the check's one cargo test and the one measurement are the whole run.
  process.env.NS_FAKE_FLAKE_LIMIT_MS = "0";
  try {
    await combinedPhase(f.config);
    const recorded = calls(f.record);
    assert.deepEqual(recorded.map(parts => [parts[3], parts[4]]), [[cargo, "test"], [f.ns, "measure"]]);
    for (const parts of recorded) {
      assert.equal(parts[2], join(f.runDir, "test-sandbox.jsonl"));
      assert.ok(existsSync(parts[0]));
    }
    // cargo test has no --out, so its output folder is its work folder.
    assert.equal(recorded[0][1], recorded[0][0]);
    assert.equal(recorded[1][0], recorded[0][0]);
    // The measurement writes into the run folder.
    assert.equal(recorded[1][1], f.runDir);
    assert.ok(recorded[1].includes(join(f.runDir, "combined-fd.json")));
  } finally { f.cleanup(); }
});
