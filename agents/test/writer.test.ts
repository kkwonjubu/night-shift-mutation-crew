import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn, type ChildProcess } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { randomBytes, createHash } from "node:crypto";
import { childEnv, run, runIdentity } from "../src/crew.js";
import { loadConfig } from "../src/config.js";

const executable = resolve("dist/src/crew.js");

function launch(id: string, root: string, extra: NodeJS.ProcessEnv = {}): ChildProcess {
  return spawn(process.execPath, [executable], {
    cwd: process.cwd(),
    env: { ...process.env, NS_FAKE: "1", NS_RUN_ID: id, NS_TMP_ROOT: root, ...extra },
    stdio: ["ignore", "ignore", "pipe"],
  });
}

function exit(child: ChildProcess): Promise<{ code: number | null; stderr: string }> {
  let stderr = "";
  child.stderr?.on("data", data => { stderr += String(data); });
  return new Promise((resolvePromise, reject) => {
    child.once("error", reject);
    child.once("close", code => resolvePromise({ code, stderr }));
  });
}

function lines(path: string): Array<Record<string, any>> {
  return readFileSync(path, "utf8").trim().split("\n").filter(Boolean).map(line => JSON.parse(line) as Record<string, any>);
}

function context(): { id: string; root: string; dir: string; cleanup: () => void } {
  const id = `writer-test-${randomBytes(8).toString("hex")}`;
  const root = mkdtempSync(join(tmpdir(), "night-shift-writer-"));
  const dir = resolve("runs", id);
  return { id, root, dir, cleanup: () => { rmSync(root, { recursive: true, force: true }); rmSync(dir, { recursive: true, force: true }); } };
}

function script(file: string, body: string): void {
  writeFileSync(file, `#!${process.execPath}\n${body}\n`);
  chmodSync(file, 0o700);
}

function shellScript(file: string, body: string): void {
  writeFileSync(file, `#!/bin/sh\n${body}\n`);
  chmodSync(file, 0o700);
}

const MAIN_IDENTITY_KEYS = [
  "fake", "runId", "runDir", "tmpRoot", "workload", "outcomes",
  "targets", "targetContent", "ns", "tirion", "tirionHome",
  "primaryProfile", "secondProfile", "primary", "second", "seedTarget",
  "omegaBudget", "tirionBudget", "primaryPlanLimit", "writerNotes", "integrate",
  "integrationRepo", "baseBranch", "push", "permissionMode", "shellSandbox",
  "reviewModel", "workMinutes", "minFreeGiB", "maxTasks", "timeoutMs",
  "maxModelTokens", "fakePauseMs", "fakeFlagMutant",
];

// Main's identity was hash(JSON.stringify({ ...c, fakePauseMs: 0 })). This builds
// that object from main's key list, in main's insertion order, without the new code.
function mainIdentity(config: Record<string, any>): string {
  const object: Record<string, unknown> = {};
  for (const key of MAIN_IDENTITY_KEYS) if (config[key] !== undefined) object[key] = config[key];
  object.fakePauseMs = 0;
  if (object.fake) object.tirionHome = "";
  return createHash("sha256").update(JSON.stringify(object)).digest("hex");
}

test("run identity accepts config-hash.json written by main, including verify-only", async () => {
  const c = context();
  try {
    const config = loadConfig({ NS_FAKE: "1", NS_RUN_ID: c.id, NS_TMP_ROOT: c.root, TIRION_HOME: c.root });
    const old = mainIdentity(config as unknown as Record<string, any>);
    assert.equal(runIdentity(config), old, "single-target identity matches main");
    assert.equal(runIdentity({ ...config, verifyOnly: true }), old, "verify-only keeps the identity");
    assert.equal(runIdentity({ ...config, writerTimeoutMs: 1_500_000 }), old, "default timeout stays out");

    mkdirSync(c.dir, { recursive: true });
    writeFileSync(join(c.dir, "config-hash.json"), JSON.stringify(old));
    writeFileSync(join(c.dir, "survivors.json"), JSON.stringify({ compiled: [] }));
    await run(config);
    await run({ ...config, verifyOnly: true });
    assert.ok(lines(join(c.dir, "events.jsonl")).some(event => event.event === "verify_only" && event.phase === "start"));

    const refused = context();
    try {
      mkdirSync(refused.dir, { recursive: true });
      const refusedConfig = loadConfig({ NS_FAKE: "1", NS_RUN_ID: refused.id, NS_TMP_ROOT: refused.root, TIRION_HOME: refused.root });
      writeFileSync(join(refused.dir, "config-hash.json"), JSON.stringify(mainIdentity(refusedConfig as unknown as Record<string, any>)));
      await assert.rejects(run({ ...refusedConfig, writerTimeoutMs: 2500 }), /Run configuration changed/);
      await assert.rejects(run({ ...refusedConfig, sonar: { project: "p", host: "https://sonarcloud.io", waitMinutes: 30, fixRounds: 2, mergeOnGate: false } }), /Run configuration changed/);
    } finally { refused.cleanup(); }

    const targetsFile = join(c.root, "targets.json");
    writeFileSync(targetsFile, JSON.stringify([{ name: "fd", workload: join(c.root, "workload"), path: "workload/fd", outcomes: join(c.root, "outcomes.json") }]));
    const multi = loadConfig({ NS_FAKE: "1", NS_RUN_ID: c.id, NS_TMP_ROOT: c.root, TIRION_HOME: c.root, NS_TARGETS: targetsFile });
    const multiOld = mainIdentity(multi as unknown as Record<string, any>);
    assert.equal(runIdentity(multi), multiOld, "NS_TARGETS identity matches main");
    assert.equal(runIdentity({ ...multi, verifyOnly: true }), multiOld, "NS_TARGETS verify-only keeps the identity");
    assert.notEqual(runIdentity({ ...multi, writerTimeoutMs: 2500 }), multiOld, "a non-default setting changes it");
  } finally { c.cleanup(); }
});

test("verify-only accepts changed writer notes, but a normal resume does not", async () => {
  const c = context();
  try {
    const notes = join(c.root, "notes.txt");
    writeFileSync(notes, "old writer notes");
    const env = { NS_FAKE: "1", NS_RUN_ID: c.id, NS_TMP_ROOT: c.root, TIRION_HOME: c.root, NS_WRITER_NOTES: notes };
    mkdirSync(c.dir, { recursive: true });
    writeFileSync(join(c.dir, "survivors.json"), JSON.stringify({ compiled: [] }));
    await run(loadConfig(env));

    writeFileSync(notes, "new writer notes, changed after the shift");
    await assert.rejects(run(loadConfig(env)), /Run configuration changed/);
    await run(loadConfig({ ...env, NS_VERIFY_ONLY: "1" }));
    const start = lines(join(c.dir, "events.jsonl")).find(event => event.event === "verify_only" && event.phase === "start");
    assert.equal(start?.identity_matched, false);
    assert.ok(existsSync(join(c.dir, "verify-manifest.json")));
  } finally { c.cleanup(); }
});

test("verify-only refuses an unfinished run", async () => {
  const c = context();
  try {
    const config = loadConfig({ NS_FAKE: "1", NS_RUN_ID: c.id, NS_TMP_ROOT: c.root, TIRION_HOME: c.root, NS_VERIFY_ONLY: "1" });
    await assert.rejects(run(config), /needs a finished shift: loop-end\.json is missing/);
  } finally { c.cleanup(); }
});

test("verify-only refuses a changed target path or outcomes file", async () => {
  const c = context();
  try {
    const outcomes = join(c.root, "outcomes.json");
    const targetsFile = join(c.root, "targets.json");
    const target = (path: string) => [{ name: "fd", workload: join(c.root, "workload"), path, outcomes }];
    writeFileSync(outcomes, JSON.stringify({ outcomes: [{ scenario: "Baseline", summary: "Success" }] }));
    writeFileSync(targetsFile, JSON.stringify(target("workload/fd")));
    mkdirSync(c.dir, { recursive: true });
    writeFileSync(join(c.dir, "survivors.json"), JSON.stringify({ compiled: [] }));
    const env = { NS_FAKE: "1", NS_RUN_ID: c.id, NS_TMP_ROOT: c.root, TIRION_HOME: c.root, NS_TARGETS: targetsFile };
    await run(loadConfig(env));

    writeFileSync(targetsFile, JSON.stringify(target("workload/other")));
    await assert.rejects(run(loadConfig({ ...env, NS_VERIFY_ONLY: "1" })), /NS_VERIFY_ONLY refused: target fd path changed/);

    writeFileSync(targetsFile, JSON.stringify(target("workload/fd")));
    writeFileSync(outcomes, JSON.stringify({ outcomes: [{ scenario: "Baseline", summary: "Success" }, { scenario: { Mutant: {} }, summary: "MissedMutant" }] }));
    await assert.rejects(run(loadConfig({ ...env, NS_VERIFY_ONLY: "1" })), /NS_VERIFY_ONLY refused: target fd outcomes file content changed/);
  } finally { c.cleanup(); }
});

test("writer and judge environments use a fresh group-correct TMPDIR under the run root", () => {
  const c = context();
  try {
    const config = loadConfig({ NS_FAKE: "1", NS_RUN_ID: c.id, NS_TMP_ROOT: c.root });
    const writer = childEnv(config, "writer-task");
    const judge = childEnv(config, "judge-task");
    const gid = typeof process.getegid === "function" ? process.getegid() : process.getgid!();
    for (const env of [writer, judge]) {
      assert.ok(env.TMPDIR, "TMPDIR is set");
      assert.ok(env.TMPDIR!.startsWith(`${c.root}/`), env.TMPDIR);
      assert.equal(statSync(env.TMPDIR!).gid, gid);
    }
    assert.notEqual(writer.TMPDIR, judge.TMPDIR);
  } finally { c.cleanup(); }
});

test("writer timeout and verify-only settings validate and stay in the run identity", () => {
  const c = context();
  try {
    const base = { NS_FAKE: "1", NS_RUN_ID: c.id, NS_TMP_ROOT: c.root };
    assert.equal(loadConfig(base).writerTimeoutMs, 1_500_000);
    assert.equal(loadConfig({ ...base, NS_WRITER_TIMEOUT_MS: "2500" }).writerTimeoutMs, 2500);
    for (const value of ["", "0", "-1", "NaN"]) {
      assert.throws(() => loadConfig({ ...base, NS_WRITER_TIMEOUT_MS: value }), /Invalid NS_WRITER_TIMEOUT_MS/);
    }
    assert.equal(loadConfig(base).verifyOnly, false);
    assert.equal(loadConfig({ ...base, NS_VERIFY_ONLY: "1" }).verifyOnly, true);
  } finally { c.cleanup(); }
});

test("writer notes no longer send the writer outside its workspace", () => {
  for (const file of ["../docs/writer-notes-fd.md", "../docs/writer-notes-xh.md"]) {
    const notes = readFileSync(resolve(file), "utf8");
    assert.doesNotMatch(notes, /mktemp|chgrp/, file);
    assert.match(notes, /TMPDIR/, file);
  }
});

test("a writer that completes then lingers is settled, its session id is recorded, and the copy is judged", async () => {
  const c = context();
  const tirion = join(c.root, "writer");
  try {
    script(tirion, `
const fs = require('node:fs');
const path = require('node:path');
const home = process.env.TIRION_HOME;
const dir = path.join(home, 'workspaces', 'w-1', 'state', 'sessions', 'sess_test');
fs.mkdirSync(dir, { recursive: true });
fs.writeFileSync(path.join(dir, 'metadata.json'), JSON.stringify({ cwd: process.cwd(), started_at_ms: Date.now(), session_id: 'sess-test' }));
const now = Date.now();
fs.writeFileSync(path.join(dir, 'events.jsonl'), [
  { ts_unix_ms: now - 1000, kind: 'assistant_completed', turn_id: 'turn-1', payload: {} },
  { ts_unix_ms: now - 500, kind: 'soft_completion', turn_id: 'turn-1', payload: { incomplete_reason: 'pending_task_work' } },
].map(item => JSON.stringify(item)).join('\\n') + '\\n');
const id = path.basename(path.dirname(process.cwd())).slice(0, 8);
fs.writeFileSync('tests/night_shift_fake_' + id + '.rs', '#[test]\\nfn fake_behavior_' + id + '() {}\\n');
setTimeout(() => {}, 100000);
`);
    const result = await exit(launch(c.id, c.root, {
      NS_FAKE_TIRION_BINARY: tirion,
      TIRION_HOME: c.root,
      NS_WRITER_SETTLE_GRACE_MS: "200",
      NS_WRITER_TIMEOUT_MS: "5000",
      NS_MAX_TASKS: "1",
    }));
    assert.equal(result.code, 0, result.stderr);
    const events = lines(join(c.dir, "events.jsonl"));
    const attempt = events.find(event => event.event === "tirion_attempt");
    assert.equal(attempt?.session_id, "sess-test");
    assert.equal(attempt?.exit_classification, "settled");
    assert.equal(events.find(event => event.event === "writer_settled")?.session_id, "sess-test");
    assert.ok(existsSync(join(c.dir, "accepted.jsonl")));
  } finally { c.cleanup(); }
});

test("a writer that hangs without completing hits the writer timeout and the second model is used", async () => {
  const c = context();
  const tirion = join(c.root, "writer");
  const calls = join(c.root, "calls");
  try {
    script(tirion, `
const fs = require('node:fs');
const path = require('node:path');
const calls = ${JSON.stringify(calls)};
const count = fs.existsSync(calls) ? fs.readFileSync(calls, 'utf8').trim().split('\\n').filter(Boolean).length : 0;
fs.appendFileSync(calls, 'x\\n');
if (count === 0) { setTimeout(() => {}, 100000); }
else {
  const id = path.basename(path.dirname(process.cwd())).slice(0, 8);
  fs.writeFileSync('tests/night_shift_fake_' + id + '.rs', '#[test]\\nfn fake_behavior_' + id + '() {}\\n');
  console.log(JSON.stringify({ session_id: 'second' }));
}
`);
    const result = await exit(launch(c.id, c.root, {
      NS_FAKE_TIRION_BINARY: tirion,
      TIRION_HOME: c.root,
      NS_WRITER_TIMEOUT_MS: "500",
      NS_MAX_TASKS: "1",
    }));
    assert.equal(result.code, 0, result.stderr);
    const attempts = lines(join(c.dir, "events.jsonl")).filter(event => event.event === "tirion_attempt");
    assert.deepEqual(attempts.map(event => event.model), ["fake-primary", "fake-second"]);
    assert.equal(attempts[0].exit_classification, "timeout");
    assert.equal(attempts[1].exit_classification, "success");
  } finally { c.cleanup(); }
});

test("judge-time names come from tests that ran; diff names are kept as extra evidence", async () => {
  const c = context();
  const tools = join(c.root, "tools");
  mkdirSync(tools, { recursive: true });
  const id8 = createHash("sha256").update("fake-mutant-1").digest("hex").slice(0, 8);
  const module = `list_details_${id8}`;
  const gated = `test_list_details_uses_gnu_ls_flags_${id8}`;
  const pref = `test_list_details_prefers_gnu_ls_${id8}`;
  const flags = `test_list_details_uses_module_flags_${id8}`;
  const cargo = join(tools, "cargo");
  shellScript(cargo, `echo "test ${module}::${pref} ... ok"\necho "test ${module}::${flags} ... ok"\nexit 0`);
  const tirion = join(c.root, "writer");
  const ns = join(c.root, "ns");
  shellScript(ns, "exit 0");
  script(tirion, `
const fs = require('node:fs');
const id = ${JSON.stringify(id8)};
fs.writeFileSync('tests/tests_' + id + '.rs', '#[cfg(test)]\\nmod list_details_' + id + ' {\\n#[test]\\nfn test_list_details_prefers_gnu_ls_' + id + '() {}\\n#[test]\\nfn test_list_details_uses_module_flags_' + id + '() {}\\n#[test]\\n#[cfg(not(target_os = "macos"))]\\nfn test_list_details_uses_gnu_ls_flags_' + id + '() {}\\n}\\n');
console.log(JSON.stringify({ session_id: 'names', final_text: 'CHECKS: names' }));
`);
  try {
    const result = await exit(launch(c.id, c.root, {
      NS_FAKE_TIRION_BINARY: tirion,
      NS_FAKE_NS_BINARY: ns,
      TIRION_HOME: c.root,
      PATH: `${tools}:${process.env.PATH}`,
      NS_MAX_TASKS: "1",
    }));
    assert.equal(result.code, 0, result.stderr);
    const accepted = lines(join(c.dir, "accepted.jsonl"))[0];
    assert.deepEqual(accepted.test_names, [`${module}::${pref}`, `${module}::${flags}`]);
    assert.deepEqual(accepted.diff_test_names, [pref, flags, gated]);
    assert.equal(accepted.test_names_source, "suite");
    assert.ok(!accepted.test_names.includes(gated), "a cfg-gated name never ran and is not accepted");
  } finally { c.cleanup(); }
});
