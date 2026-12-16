import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { mkdtempSync, readFileSync, existsSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createHash, randomBytes } from "node:crypto";

const executable = resolve("dist/src/crew.js");
function launch(id: string, root: string, pause = false, flag = "", pauseIntegration = false): ChildProcess {
  return spawn(process.execPath, [executable], { cwd: process.cwd(), env: { ...process.env, NS_FAKE: "1", NS_RUN_ID: id, NS_TMP_ROOT: root, NS_FAKE_FLAG_MUTANT: flag, ...(pause ? { NS_FAKE_PAUSE_MS: "1500" } : {}), ...(pauseIntegration ? { NS_FAKE_INTEGRATE_PAUSE: "1" } : {}) }, stdio: ["ignore", "ignore", "pipe"] });
}
function exit(child: ChildProcess): Promise<{ code: number | null; signal: NodeJS.Signals | null; stderr: string }> {
  let stderr = "";
  child.stderr?.on("data", data => { stderr += String(data); });
  return new Promise((resolvePromise, reject) => {
    child.once("error", reject);
    child.once("close", (code, signal) => resolvePromise({ code, signal, stderr }));
  });
}
function lines(path: string): Array<Record<string, string>> {
  return readFileSync(path, "utf8").trim().split("\n").filter(Boolean).map(line => JSON.parse(line) as Record<string, string>);
}
function context(): { id: string; root: string; dir: string; cleanup: () => void } {
  const id = `test-${randomBytes(8).toString("hex")}`;
  const root = mkdtempSync(join(tmpdir(), "night-shift-test-"));
  const dir = resolve("runs", id);
  return { id, root, dir, cleanup: () => { rmSync(root, { recursive: true, force: true }); rmSync(dir, { recursive: true, force: true }); } };
}

test("fake shift processes three tasks and retries a surviving primary", async () => {
  const c = context();
  try {
    const result = await exit(launch(c.id, c.root, false, "fake-mutant-3"));
    assert.equal(result.code, 0, result.stderr);
    const accepted = lines(join(c.dir, "accepted.jsonl"));
    assert.equal(accepted.length, 2);
    assert.equal(new Set(accepted.map(row => row.key)).size, 2);
    const task = createHash("sha256").update("fake-mutant-2").digest("hex");
    for (const attempt of [1, 2]) {
      const copy = join(c.root, c.id, task, `attempt-${attempt}`);
      assert.ok(existsSync(join(copy, "tests", "night_shift_fake.rs")));
      assert.ok(execFileSync("git", ["rev-parse", "HEAD"], { cwd: copy, encoding: "utf8" }).trim());
      assert.match(execFileSync("git", ["status", "--porcelain"], { cwd: copy, encoding: "utf8" }), /night_shift_fake\.rs/);
    }
    const events = lines(join(c.dir, "events.jsonl"));
    assert.equal(events.filter(e => e.event === "probe" && e.detail.includes("cannot be verified on this platform")).length, 2);
    assert.ok(events.some(e => e.event === "probe" && e.detail === "Unknown"));
    assert.ok(events.some(e => e.event === "verdict" && e.detail === "Killed; review flagged"));
    assert.equal(events.filter(e => e.event === "rejected").length, 1);
    assert.equal(events.filter(e => e.event === "verdict" && e.detail.startsWith("Survived")).length, 1);
    assert.equal(events.filter(e => e.event === "verdict" && e.detail.startsWith("Killed")).length, 3);
  } finally { c.cleanup(); }
});

test("SIGKILL mid-task resumes without rerunning completed steps or duplicating integration", async () => {
  const c = context();
  let child: ChildProcess | undefined;
  try {
    child = launch(c.id, c.root, true);
    const ended = exit(child);
    const eventsFile = join(c.dir, "events.jsonl");
    const deadline = Date.now() + 20000;
    while (Date.now() < deadline) {
      if (existsSync(eventsFile) && lines(eventsFile).some(e => e.event === "pause")) break;
      if (child.exitCode !== null) throw new Error("child exited before pause");
      await new Promise(resolvePromise => setTimeout(resolvePromise, 25));
    }
    assert.ok(existsSync(eventsFile) && lines(eventsFile).some(e => e.event === "pause"), "child did not reach mid-task pause");
    const before = lines(eventsFile);
    const finished = before.filter(e => e.event === "finished").map(e => `${e.task}:${e.detail}`);
    child.kill("SIGKILL");
    assert.equal((await ended).signal, "SIGKILL");
    child = undefined;
    const resumed = await exit(launch(c.id, c.root));
    assert.equal(resumed.code, 0, resumed.stderr);
    const after = lines(eventsFile);
    for (const key of finished) assert.equal(after.filter(e => e.event === "started" && `${e.task}:${e.detail}` === key).length, 1, key);
    assert.ok(after.some(e => e.event === "resume"));
    assert.equal(after.filter(e => e.event === "pause").length, 1, "detached writer was not started twice");
    const again = await exit(launch(c.id, c.root));
    assert.equal(again.code, 0, again.stderr);
    const finalEvents = lines(eventsFile);
    assert.equal(finalEvents.filter(e => e.event === "started").length, after.filter(e => e.event === "started").length);
    const accepted = lines(join(c.dir, "accepted.jsonl"));
    assert.equal(accepted.length, 3);
    assert.equal(new Set(accepted.map(row => row.key)).size, 3);
  } finally { child?.kill("SIGKILL"); c.cleanup(); }
});

test("SIGKILL after integration append reconciles the action without a duplicate", async () => {
  const c = context();
  let child: ChildProcess | undefined;
  try {
    child = launch(c.id, c.root, false, "", true);
    const ended = exit(child);
    const eventsFile = join(c.dir, "events.jsonl");
    const deadline = Date.now() + 30000;
    while (Date.now() < deadline) {
      if (existsSync(eventsFile) && lines(eventsFile).some(e => e.detail === "fake pause after accepted append")) break;
      if (child.exitCode !== null) throw new Error("child exited before integration pause");
      await new Promise(resolvePromise => setTimeout(resolvePromise, 25));
    }
    assert.ok(existsSync(eventsFile) && lines(eventsFile).some(e => e.detail === "fake pause after accepted append"));
    assert.equal(lines(join(c.dir, "accepted.jsonl")).length, 2);
    child.kill("SIGKILL");
    assert.equal((await ended).signal, "SIGKILL");
    child = undefined;
    const resumed = await exit(launch(c.id, c.root));
    assert.equal(resumed.code, 0, resumed.stderr);
    const accepted = lines(join(c.dir, "accepted.jsonl"));
    assert.equal(accepted.length, 3);
    assert.equal(new Set(accepted.map(row => row.key)).size, 3);
  } finally { child?.kill("SIGKILL"); c.cleanup(); }
});
