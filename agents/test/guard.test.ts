import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createHash, randomBytes } from "node:crypto";
import { loadConfig } from "../src/config.js";
import { permissionHookFile } from "../src/crew.js";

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
  const id = `guard-test-${randomBytes(8).toString("hex")}`;
  const root = mkdtempSync(join(tmpdir(), "night-shift-guard-"));
  const dir = resolve("runs", id);
  return { id, root, dir, cleanup: () => { rmSync(root, { recursive: true, force: true }); rmSync(dir, { recursive: true, force: true }); } };
}

function script(file: string, body: string): void {
  writeFileSync(file, `#!${process.execPath}\n${body}\n`);
  chmodSync(file, 0o700);
}

// The fake writer publishes a session the crew can read, then either writes the guard's call
// bytes or leaves the sandbox damage in the session before it waits to be stopped.
interface WriterOptions { events: string; calls?: string; sleep?: boolean; sleepMs?: number; second?: string; result?: string; stderr?: string; session?: { dir: string; id: string }; delayMs?: number }

function writerProgram(options: WriterOptions): string {
  const result = options.result ?? "{ session_id: 'sess-guard' }";
  return `
const fs = require('node:fs');
const path = require('node:path');
const args = process.argv.slice(2);
const hooks = JSON.parse(fs.readFileSync(args[args.indexOf('--hooks-config') + 1], 'utf8'));
const guard = hooks.hooks.PreToolUse[0].hooks[0];
const calls = guard.args[guard.args.indexOf('--calls') + 1];
const attempt = guard.args[guard.args.indexOf('--attempt') + 1];
${options.delayMs ? `Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ${options.delayMs});` : ""}
const session = path.join(process.env.TIRION_HOME, 'workspaces', 'w-1', 'state', 'sessions', ${JSON.stringify(options.session?.dir ?? "sess_guard")});
fs.mkdirSync(session, { recursive: true });
fs.writeFileSync(path.join(session, 'metadata.json'), JSON.stringify({ cwd: process.cwd(), started_at_ms: Date.now(), session_id: ${JSON.stringify(options.session?.id ?? "sess-guard")} }));
fs.writeFileSync(path.join(session, 'events.jsonl'), ${JSON.stringify(options.events)});
${options.stderr ?? ""}
if (attempt === '1') {
  ${options.calls ?? ""}
  ${options.sleep ? `setTimeout(() => {}, ${options.sleepMs ?? 100000});` : `console.log(JSON.stringify(${result}));`}
} else {
  ${options.second ?? "console.log(JSON.stringify({ session_id: 'sess-guard' }));"}
}
`;
}

function sessionEvents(kind: "dead" | "rerun"): string {
  const event = kind === "dead"
    ? { ts_unix_ms: Date.now(), kind: "tool_use_started", payload: { detail: "sandbox-exec: /var/folders/xy/T/x.sb: push_jne_instr: profile exceeds maximum (65535)" } }
    : { ts_unix_ms: Date.now(), kind: "permission_effect_committed", payload: { decision: "allow", effect_id: "permission.unsandboxed_rerun.allow:call-1" } };
  return `${JSON.stringify(event)}\n`;
}

function setup(c: ReturnType<typeof context>, kind: "dead" | "rerun" | "ten" | "nine", second?: string, extra: Partial<WriterOptions> = {}) {
  const ns = join(c.root, "ns");
  script(ns, "process.exit(0);");
  const writer = join(c.root, "writer");
  const events = kind === "dead" ? sessionEvents("dead") : kind === "rerun" ? sessionEvents("rerun") : `${JSON.stringify({ ts_unix_ms: Date.now(), kind: "assistant_completed", payload: {} })}\n`;
  const calls = kind === "ten" ? "fs.writeFileSync(calls, 'rrrrrrrrrr');" : kind === "nine" ? "fs.writeFileSync(calls, 'rrrrrrrrra');" : "";
  const secondHalf = second ?? (kind === "ten"
    ? "const id = path.basename(path.dirname(process.cwd())).slice(0, 8);\n  fs.writeFileSync('tests/night_shift_guard_' + id + '.rs', '#[test]\\nfn guard_behavior_' + id + '() {}\\n');"
    : "console.log(JSON.stringify({ session_id: 'sess-guard' }));");
  script(writer, writerProgram({ events, calls, sleep: kind !== "nine", second: secondHalf, ...extra }));
    const env = {
      NS_FAKE_TIRION_BINARY: writer, NS_FAKE_NS_BINARY: ns, TIRION_HOME: c.root, NS_MAX_TASKS: "1",
      NS_WRITER_TIMEOUT_MS: "20000", NS_WRITER_SETTLE_GRACE_MS: "60000",
      NS_INTEGRATE: "git", NS_PUSH: "1", NS_INTEGRATION_REPO: join(c.root, "integration"),
    };
  return { env };
}

test("a dead sandbox stops the shift without a verdict, an accepted test or a push", async () => {
  const c = context();
  try {
    const { env } = setup(c, "dead");
    const result = await exit(launch(c.id, c.root, env));
    assert.equal(result.code, 0, result.stderr);
    assert.ok(existsSync(join(c.dir, "STOP")), "the run is stopped");
    assert.match(readFileSync(join(c.dir, "STOP"), "utf8"), /sandbox/);
    const events = lines(join(c.dir, "events.jsonl"));
    const stops = events.filter(event => event.event === "sandbox_stop");
    assert.equal(stops.length, 1);
    assert.equal(stops[0].attempt, 1);
    assert.equal(stops[0].session, "sess-guard");
    assert.ok(String(stops[0].reason).length > 0);
    assert.equal(events.find(event => event.event === "tirion_attempt")?.exit_classification, "sandbox_stop");
    // The record is durable and names the attempt; it goes down before the attempt's own event.
    const record = JSON.parse(readFileSync(join(c.dir, "sandbox-stop.json"), "utf8")) as Record<string, unknown>;
    assert.ok(String(record.task).length > 0);
    assert.equal(record.attempt, 1);
    assert.equal(record.session, "sess-guard");
    assert.match(String(record.reason), /sandbox/);
    assert.ok(events.findIndex(event => event.event === "sandbox_stop") > events.findIndex(event => event.event === "tirion_attempt"), "the record precedes the event");
    assert.deepEqual(events.filter(event => ["verdict", "accepted", "rejected", "pushed"].includes(event.event)), []);
    assert.ok(!existsSync(join(c.dir, "accepted.jsonl")));
    assert.deepEqual(events.filter(event => event.event === "tirion_attempt").map(event => event.attempt), [1]);
    assert.equal(events.find(event => event.event === "finished" && event.task === "shift")?.ended_by, "stop");
    const skipped = events.filter(event => event.event === "combined_not_run");
    assert.deepEqual(skipped.map(event => event.reason), ["STOP", "STOP", "STOP"]);

    // A resumed run stays stopped and does not log the stop a second time.
    assert.equal((await exit(launch(c.id, c.root, env))).code, 0);
    assert.equal(lines(join(c.dir, "events.jsonl")).filter(event => event.event === "sandbox_stop").length, 1);
  } finally { c.cleanup(); }
});

test("an allowed unsandboxed rerun stops the shift the same way", async () => {
  const c = context();
  try {
    const { env } = setup(c, "rerun");
    const result = await exit(launch(c.id, c.root, env));
    assert.equal(result.code, 0, result.stderr);
    const events = lines(join(c.dir, "events.jsonl"));
    assert.equal(events.filter(event => event.event === "sandbox_stop").length, 1);
    assert.match(String(events.find(event => event.event === "sandbox_stop")?.reason), /rerun/);
    assert.ok(existsSync(join(c.dir, "STOP")));
    assert.deepEqual(events.filter(event => ["verdict", "accepted", "pushed"].includes(event.event)), []);
    assert.equal(events.find(event => event.event === "finished" && event.task === "shift")?.ended_by, "stop");
  } finally { c.cleanup(); }
});

test("ten refusals in a row end only the attempt", async () => {
  const c = context();
  try {
    const { env } = setup(c, "ten");
    const result = await exit(launch(c.id, c.root, env));
    assert.equal(result.code, 0, result.stderr);
    const events = lines(join(c.dir, "events.jsonl"));
    const limits = events.filter(event => event.event === "writer_refusal_limit");
    assert.equal(limits.length, 1);
    assert.equal(limits[0].attempt, 1);
    assert.equal(limits[0].session, "sess-guard");
    assert.equal(limits[0].refusals, 10);
    assert.equal(events.find(event => event.event === "tirion_attempt")?.exit_classification, "refusal_limit");
    assert.ok(!existsSync(join(c.dir, "STOP")), "the shift does not stop");
    assert.equal(events.filter(event => event.event === "sandbox_stop").length, 0);
    assert.notEqual(events.find(event => event.event === "finished" && event.task === "shift")?.ended_by, "stop");
    // The attempt still reaches its verdict and the second writer still runs.
    assert.deepEqual(events.filter(event => event.event === "tirion_attempt").map(event => event.attempt), [1, 2]);
    assert.ok(events.some(event => event.event === "verdict" && event.attempt === 1));
  } finally { c.cleanup(); }
});

test("nine refusals and an allowed call do not end the attempt", async () => {
  const c = context();
  try {
    const { env } = setup(c, "nine");
    const result = await exit(launch(c.id, c.root, env));
    assert.equal(result.code, 0, result.stderr);
    const events = lines(join(c.dir, "events.jsonl"));
    assert.deepEqual(events.filter(event => event.event === "writer_refusal_limit"), []);
    assert.ok(!existsSync(join(c.dir, "STOP")));
    assert.equal(events.find(event => event.event === "tirion_attempt")?.exit_classification, "success");
    assert.ok(events.some(event => event.event === "verdict" && event.attempt === 1));
  } finally { c.cleanup(); }
});

// The hook is the line Tirion runs, so a hook that does not succeed must refuse the call itself.
test("a hook that fails, is killed or is missing refuses the call and a successful one allows it", () => {
  const root = mkdtempSync(join(tmpdir(), "guard-hook-"));
  const id = `guard-hook-${randomBytes(4).toString("hex")}`;
  try {
    const task = "a".repeat(64);
    const hookOf = (ns: string) => {
      const file = permissionHookFile(loadConfig({ NS_FAKE: "1", NS_RUN_ID: id, NS_TMP_ROOT: root, NS_FAKE_NS_BINARY: ns }), task, 1, join(root, "attempt-1"), join(root, "tmp-1"));
      assert.ok(file);
      const hooks = JSON.parse(readFileSync(file, "utf8")) as { hooks: Record<string, Array<{ hooks: Array<{ command: string; args: string[] }> }>> };
      return hooks.hooks.PreToolUse[0].hooks[0];
    };
    const nsAt = (name: string, body: string) => { const file = join(root, name); script(file, body); return file; };
    const runHook = (ns: string) => { const hook = hookOf(ns); return spawnSync(hook.command, hook.args, { encoding: "utf8" }); };
    assert.equal(runHook(nsAt("fails", "process.exit(1);")).status, 2, "a hook that exits 1 refuses");
    assert.equal(runHook(nsAt("killed", "process.kill(process.pid, 'SIGKILL');")).status, 2, "a hook killed by a signal refuses");
    assert.equal(runHook(join(root, "absent-binary")).status, 2, "a missing hook binary refuses");
    assert.equal(runHook(nsAt("passes", "process.exit(0);")).status, 0, "a successful hook allows");
  } finally { rmSync(resolve("runs", id), { recursive: true, force: true }); rmSync(root, { recursive: true, force: true }); }
});

const toolStart = `${JSON.stringify({ ts_unix_ms: Date.now(), kind: "tool_started", payload: {} })}\n`;

// Tirion's own stderr says the hook never reached a tool call.
test("a hook Tirion dropped on stderr stops the shift", async () => {
  const c = context();
  try {
    const { env } = setup(c, "dead", undefined, {
      events: `${JSON.stringify({ ts_unix_ms: Date.now(), kind: "assistant_completed", payload: {} })}\n`, sleep: false, calls: "",
      stderr: "process.stderr.write('[hooks] --hooks-config /run/hooks.json was dropped: duplicate hook id\\n');",
    });
    const result = await exit(launch(c.id, c.root, env));
    assert.equal(result.code, 0, result.stderr);
    const events = lines(join(c.dir, "events.jsonl"));
    assert.equal(events.filter(event => event.event === "sandbox_stop").length, 1);
    assert.match(String(events.find(event => event.event === "sandbox_stop")?.reason), /tool guard/);
    assert.ok(existsSync(join(c.dir, "sandbox-stop.json")));
    assert.deepEqual(events.filter(event => ["verdict", "accepted", "pushed"].includes(event.event)), []);
    // A stop logged once stays logged once on a resume.
    assert.equal((await exit(launch(c.id, c.root, env))).code, 0);
    assert.equal(lines(join(c.dir, "events.jsonl")).filter(event => event.event === "sandbox_stop").length, 1);
  } finally { c.cleanup(); }
});

function guardRun(c: ReturnType<typeof context>, options: { hooks: boolean; session: string; result?: string }) {
  const { env } = setup(c, "dead", undefined, {
    events: options.session, sleep: false, calls: "",
    ...(options.result === undefined ? {} : { result: options.result }),
  });
  return { ...env, ...(options.hooks ? { NS_FAKE_HOOKS: "1" } : {}) };
}

test("a tool call the guard never saw stops the shift", async () => {
  const c = context();
  try {
    const env = guardRun(c, { hooks: true, session: toolStart });
    const result = await exit(launch(c.id, c.root, env));
    assert.equal(result.code, 0, result.stderr);
    const events = lines(join(c.dir, "events.jsonl"));
    assert.equal(events.filter(event => event.event === "sandbox_stop").length, 1);
    assert.match(String(events.find(event => event.event === "sandbox_stop")?.reason), /tool guard/);
    assert.match(readFileSync(join(c.dir, "STOP"), "utf8"), /tool guard/);
    assert.equal(events.find(event => event.event === "tirion_attempt")?.exit_classification, "sandbox_stop");
    assert.deepEqual(events.filter(event => ["verdict", "accepted", "pushed"].includes(event.event)), []);
  } finally { c.cleanup(); }
});

test("a fake that honours hooks and records the call keeps the shift running", async () => {
  const c = context();
  try {
    // Both attempts record their own call bytes: the guard ran and wrote to each calls file.
    const { env } = setup(c, "dead", "fs.writeFileSync(calls, 'a');\n  console.log(JSON.stringify({ session_id: 'sess-guard' }));", { events: toolStart, sleep: false, calls: "fs.writeFileSync(calls, 'a');" });
    const result = await exit(launch(c.id, c.root, { ...env, NS_FAKE_HOOKS: "1" }));
    assert.equal(result.code, 0, result.stderr);
    const events = lines(join(c.dir, "events.jsonl"));
    assert.deepEqual(events.filter(event => event.event === "sandbox_stop"), []);
    assert.ok(!existsSync(join(c.dir, "STOP")));
    assert.ok(events.some(event => event.event === "verdict" && event.attempt === 1));
  } finally { c.cleanup(); }
});

test("a fake that does not run hooks is not treated as a dropped guard", async () => {
  const c = context();
  try {
    const env = guardRun(c, { hooks: false, session: toolStart });
    assert.equal((await exit(launch(c.id, c.root, env))).code, 0);
    const events = lines(join(c.dir, "events.jsonl"));
    assert.deepEqual(events.filter(event => event.event === "sandbox_stop"), []);
    assert.ok(!existsSync(join(c.dir, "STOP")));
    assert.ok(events.some(event => event.event === "verdict" && event.attempt === 1));
  } finally { c.cleanup(); }
});

test("the session the result names is read when it is not the one the watcher found", async () => {
  const c = context();
  try {
    const env = guardRun(c, { hooks: true, session: `${JSON.stringify({ ts_unix_ms: Date.now(), kind: "assistant_completed", payload: {} })}\n`, result: "{ session_id: 'sess-other' }" });
    // The result names another session, and that one started a tool call the guard never saw.
    const other = join(c.root, "workspaces", "w-2", "state", "sessions", "sess_other");
    mkdirSync(other, { recursive: true });
    writeFileSync(join(other, "metadata.json"), JSON.stringify({ cwd: c.root, started_at_ms: Date.now(), session_id: "sess-other" }));
    writeFileSync(join(other, "events.jsonl"), toolStart);
    const result = await exit(launch(c.id, c.root, { ...env, NS_FAKE_TIRION_RESULT: "sess-other" }));
    assert.equal(result.code, 0, result.stderr);
    const events = lines(join(c.dir, "events.jsonl"));
    assert.equal(events.filter(event => event.event === "sandbox_stop").length, 1);
    assert.match(String(events.find(event => event.event === "sandbox_stop")?.reason), /tool guard/);
    assert.deepEqual(events.filter(event => ["verdict", "accepted", "pushed"].includes(event.event)), []);
  } finally { c.cleanup(); }
});

test("a result that reports a degraded sandbox stops the shift", async () => {
  const c = context();
  try {
    const env = guardRun(c, { hooks: false, session: toolStart, result: "{ session_id: 'sess-guard', sandbox_degraded: true }" });
    assert.equal((await exit(launch(c.id, c.root, env))).code, 0);
    const events = lines(join(c.dir, "events.jsonl"));
    assert.equal(events.filter(event => event.event === "sandbox_stop").length, 1);
    assert.match(String(events.find(event => event.event === "sandbox_stop")?.reason), /sandbox/);
    assert.deepEqual(events.filter(event => ["verdict", "accepted", "pushed"].includes(event.event)), []);
  } finally { c.cleanup(); }
});

test("a stopped run stays stopped after a person removes STOP", async () => {
  const c = context();
  try {
    const marker = join(c.root, "marker");
    const { env } = setup(c, "dead", undefined, { stderr: `require('node:fs').writeFileSync(${JSON.stringify(marker)}, 'started');` });
    assert.equal((await exit(launch(c.id, c.root, env))).code, 0);
    const before = lines(join(c.dir, "events.jsonl"));
    assert.equal(before.filter(event => event.event === "sandbox_stop").length, 1);
    // A crash right after the attempt's event: the record exists, STOP and the stop event do not.
    rmSync(join(c.dir, "STOP"));
    rmSync(marker, { force: true });
    writeFileSync(join(c.dir, "events.jsonl"), before.filter(event => event.event !== "sandbox_stop").map(event => JSON.stringify(event)).join("\n") + "\n");
    assert.equal((await exit(launch(c.id, c.root, env))).code, 0);
    assert.ok(!existsSync(marker), "no writer starts");
    const after = lines(join(c.dir, "events.jsonl"));
    const judged = (events: Array<Record<string, any>>) => events.filter(event => ["tirion_attempt", "verdict", "accepted", "rejected", "pushed"].includes(event.event)).map(event => event.event);
    assert.deepEqual(judged(after), judged(before.filter(event => event.event !== "sandbox_stop")), "nothing is judged again");
    assert.equal(after.filter(event => event.event === "finished" && event.task === "shift").at(-1)?.ended_by, "stop");
    assert.deepEqual(after.filter(event => event.event === "combined_not_run").map(event => event.reason), ["STOP", "STOP", "STOP"]);
  } finally { c.cleanup(); }
});

// The record goes down before the attempt is saved: a death between the two leaves nothing to judge.
test("a crash right after the stop record leaves the attempt unsaved and the resume judges nothing", async () => {
  const c = context();
  try {
    const marker = join(c.root, "marker");
    const { env } = setup(c, "dead", undefined, { sleep: false, calls: "", stderr: `require('node:fs').writeFileSync(${JSON.stringify(marker)}, 'started');` });
    await exit(launch(c.id, c.root, { ...env, NS_FAKE_CRASH_AFTER_STOP: "1" }));
    assert.ok(existsSync(join(c.dir, "sandbox-stop.json")), "the stop record is written first");
    assert.ok(existsSync(marker), "the writer ran before the crash");
    const saved = readdirSync(join(c.dir, "tasks")).flatMap(id => {
      const file = join(c.dir, "tasks", id, "state.json");
      return existsSync(file) ? [JSON.parse(readFileSync(file, "utf8")) as Record<string, unknown>] : [];
    });
    assert.deepEqual(saved.filter(record => record.attempt1 !== undefined), [], "the attempt is not saved before the record");
    const before = lines(join(c.dir, "events.jsonl"));
    assert.deepEqual(before.filter(event => event.event === "tirion_attempt"), [], "the attempt's event never follows the crash");
    // A later start reads the record alone: it starts no writer and judges nothing more.
    rmSync(marker, { force: true });
    const resumed = await exit(launch(c.id, c.root, env));
    assert.equal(resumed.code, 0, resumed.stderr);
    assert.ok(!existsSync(marker), "no writer starts on the resume");
    const after = lines(join(c.dir, "events.jsonl"));
    const judged = (events: Array<Record<string, any>>) => events.filter(event => ["tirion_attempt", "verdict", "accepted", "rejected", "pushed"].includes(event.event)).map(event => event.event);
    assert.deepEqual(judged(after), judged(before), "nothing is judged after the resume");
    assert.equal(after.filter(event => event.event === "finished" && event.task === "shift").at(-1)?.ended_by, "stop");
  } finally { c.cleanup(); }
});

// A resume finds the previous process's session in the same work copy; its tool call is not this
// process's evidence.
test("an older session with a tool call in the same workspace does not stop the shift", async () => {
  const c = context();
  try {
    // An earlier process left its session in this work copy, with a tool call the guard never saw.
    const task = createHash("sha256").update("fake-mutant-1").digest("hex");
    const attempt = join(c.root, c.id, task, "attempt-1");
    mkdirSync(attempt, { recursive: true });
    const older = join(c.root, "workspaces", "w-1", "state", "sessions", "sess_guard");
    mkdirSync(older, { recursive: true });
    writeFileSync(join(older, "metadata.json"), JSON.stringify({ cwd: attempt, started_at_ms: Date.now() - 60000, session_id: "sess-guard" }));
    writeFileSync(join(older, "events.jsonl"), toolStart);
    // This process's own session starts no tool call, and it appears after the watcher has looked.
    const { env } = setup(c, "dead", "console.log(JSON.stringify({ session_id: 'sess-new' }));", {
      events: `${JSON.stringify({ ts_unix_ms: Date.now(), kind: "assistant_completed", payload: {} })}\n`,
      calls: "", result: "{ session_id: 'sess-new' }", session: { dir: "sess_new", id: "sess-new" }, delayMs: 400,
    });
    const result = await exit(launch(c.id, c.root, { ...env, NS_FAKE_HOOKS: "1" }));
    assert.equal(result.code, 0, result.stderr);
    assert.ok(existsSync(join(c.dir, "tasks", task, "state.json")), "the older session names this attempt's own work copy");
    const events = lines(join(c.dir, "events.jsonl"));
    assert.deepEqual(events.filter(event => event.event === "sandbox_stop"), [], "the older session is not read as this attempt's");
    assert.ok(!existsSync(join(c.dir, "STOP")), "the shift does not stop");
    assert.ok(events.some(event => event.event === "verdict" && event.attempt === 1), "the attempt is judged");
  } finally { c.cleanup(); }
});
