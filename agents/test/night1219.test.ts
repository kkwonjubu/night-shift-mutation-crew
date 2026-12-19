import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createHash } from "node:crypto";
import { checkIntegrationBase, childPath, gitIntegrate } from "../src/crew.js";
import { loadConfig } from "../src/config.js";

const crewUrl = new URL("../src/crew.js", import.meta.url).href;
const configUrl = new URL("../src/config.js", import.meta.url).href;
const executable = resolve("dist/src/crew.js");

function git(repo: string, ...args: string[]): string {
  return execFileSync("/usr/bin/git", args, { cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
}
function commit(repo: string, message: string): string {
  git(repo, "add", ".");
  git(repo, "-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", message);
  return git(repo, "rev-parse", "HEAD");
}
function events(dir: string): Array<Record<string, string>> {
  const file = join(dir, "events.jsonl");
  return existsSync(file) ? readFileSync(file, "utf8").trim().split("\n").filter(Boolean).map(line => JSON.parse(line) as Record<string, string>) : [];
}
function launch(id: string, root: string, extra: NodeJS.ProcessEnv, cwd = process.cwd()): ChildProcess {
  return spawn(process.execPath, [executable], { cwd, env: { ...process.env, NS_FAKE: "1", NS_RUN_ID: id, NS_TMP_ROOT: root, ...extra }, stdio: ["ignore", "ignore", "pipe"] });
}
function exit(child: ChildProcess): Promise<{ code: number | null; stderr: string }> {
  let stderr = "";
  child.stderr?.on("data", data => { stderr += String(data); });
  return new Promise((resolvePromise, reject) => {
    child.once("error", reject);
    child.once("close", code => resolvePromise({ code, stderr }));
  });
}
function fixture() {
  const tmp = mkdtempSync(join(tmpdir(), "night1219-"));
  const repo = join(tmp, "repo");
  const run = `night1219-${process.pid}-${Date.now()}-${Math.trunc(Math.random() * 1e6)}`;
  const dir = resolve("runs", run);
  return { tmp, repo, run, dir, cleanup() { rmSync(tmp, { recursive: true, force: true }); rmSync(dir, { recursive: true, force: true }); } };
}

test("night1219: a pushing child PATH resolves gh and a non-pushing child does not", () => {
  const root = mkdtempSync(join(tmpdir(), "night1219-path-"));
  try {
    writeFileSync(join(root, "gh"), "#!/bin/sh\nexit 0\n");
    chmodSync(join(root, "gh"), 0o700);
    const script = `import {childPath} from ${JSON.stringify(crewUrl)};console.log(childPath({ns:'',tirion:'',push:true}));console.log(childPath({ns:'',tirion:'',push:false}));`;
    const output = execFileSync(process.execPath, ["--input-type=module", "-e", script], { env: { ...process.env, PATH: root }, encoding: "utf8" });
    const [pushed, plain] = output.trim().split("\n");
    assert.ok(pushed.split(":").includes(root), "a pushing child finds gh");
    assert.ok(!plain.split(":").includes(root), "a non-pushing child is unchanged");
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("night1219: publishing without gh fails clearly instead of guessing a path", () => {
  const f = fixture();
  try {
    const empty = join(f.tmp, "empty"); mkdirSync(empty, { recursive: true });
    mkdirSync(join(f.dir, "actions"), { recursive: true });
    const script = `import {publish} from ${JSON.stringify(crewUrl)};import {loadConfig} from ${JSON.stringify(configUrl)};const c=loadConfig({NS_FAKE:'1',NS_RUN_ID:${JSON.stringify(f.run)},NS_TMP_ROOT:${JSON.stringify(f.tmp)},NS_INTEGRATE:'git',NS_INTEGRATION_REPO:${JSON.stringify(f.repo)},NS_PUSH:'1'});await publish(c);`;
    execFileSync(process.execPath, ["--input-type=module", "-e", script], { cwd: process.cwd(), env: { ...process.env, PATH: empty }, stdio: ["ignore", "pipe", "pipe"] });
    const failed = events(f.dir).filter(event => event.event === "push_failed");
    assert.equal(failed.length, 1);
    assert.match(failed[0].detail, /gh not found/);
  } finally { f.cleanup(); }
});

test("night1219: the mid-run publish inside combine pushes and opens the PR without the gate", () => {
  const f = fixture();
  try {
    mkdirSync(join(f.repo, "workload", "fd", "tests"), { recursive: true });
    writeFileSync(join(f.repo, "workload", "fd", "tests", "base.rs"), "base\n");
    git(f.repo, "init", "-q", "-b", "main"); commit(f.repo, "base");
    const bare = join(f.tmp, "remote.git");
    execFileSync("/usr/bin/git", ["init", "--bare", "-q", bare], { stdio: "ignore" });
    git(f.repo, "remote", "add", "origin", bare);
    const bin = join(f.tmp, "bin"); mkdirSync(bin);
    const calls = join(f.tmp, "calls.jsonl");
    writeFileSync(join(bin, "gh"), `#!${process.execPath}\nconst fs=require('node:fs'),a=process.argv.slice(2);fs.appendFileSync(${JSON.stringify(calls)},JSON.stringify(a)+'\\n');console.log(a[1]==='list'&&a.includes('number')?'[{"number":7}]':'[{"url":"local-pr"}]')\n`);
    chmodSync(join(bin, "gh"), 0o700);
    mkdirSync(join(f.dir, "actions"), { recursive: true });
    const ids = Array.from({ length: 10 }, (_unused, index) => `source${index}`);
    const sources = ids.map(id => {
      git(f.repo, "switch", "-q", "-c", `task-${id}`, "main");
      writeFileSync(join(f.repo, "workload", "fd", "tests", `${id}.rs`), `test ${id}\n`);
      return commit(f.repo, `Kill mutant: ${id}`);
    });
    const script = `import {combine} from ${JSON.stringify(crewUrl)};import {loadConfig} from ${JSON.stringify(configUrl)};const c=loadConfig({NS_FAKE:'1',NS_RUN_ID:${JSON.stringify(f.run)},NS_TMP_ROOT:${JSON.stringify(f.tmp)},NS_INTEGRATE:'git',NS_INTEGRATION_REPO:${JSON.stringify(f.repo)},NS_PUSH:'1',NS_SONAR_PROJECT:'night-shift',NS_SONAR_HOST:'https://127.0.0.1:9'});const sources=${JSON.stringify(sources)};for (let i=0;i<sources.length;i++) await combine(c,'source'+i,sources[i]);`;
    execFileSync(process.execPath, ["--input-type=module", "-e", script], { cwd: process.cwd(), env: { ...process.env, PATH: `${bin}:${process.env.PATH}` }, stdio: ["ignore", "pipe", "pipe"] });
    const recorded = events(f.dir);
    assert.ok(recorded.some(event => event.event === "pushed"), "the combined branch is pushed mid-run");
    assert.ok(!recorded.some(event => event.event === "sonar_gate"), "the mid-run push does not wait for the gate");
    const commands = readFileSync(calls, "utf8").trim().split("\n").map(line => JSON.parse(line) as string[]);
    assert.ok(commands.some(args => args[0] === "pr" && args[1] === "edit"), "the pull request is updated");
    assert.ok(!commands.some(args => args[1] === "merge"), "the mid-run push never merges");
    const branch = `crew/${f.run}/all-fd`;
    assert.equal(execFileSync("/usr/bin/git", ["--git-dir", bare, "rev-parse", branch], { encoding: "utf8" }).trim(), git(f.repo, "rev-parse", branch));
  } finally { f.cleanup(); }
});

test("night1219: a failed integrate restores the shared worktree and records it", async () => {
  const f = fixture();
  const id = createHash("sha256").update("mutant-worktree").digest("hex");
  try {
    mkdirSync(join(f.repo, "workload", "fd", "tests"), { recursive: true });
    writeFileSync(join(f.repo, "workload", "fd", "tests", "t.rs"), "a\nb\nc\nd\nX\n");
    git(f.repo, "init", "-q", "-b", "main"); commit(f.repo, "base");
    mkdirSync(join(f.dir, "tasks", id), { recursive: true });
    writeFileSync(join(f.dir, "tasks", id, "state.json"), JSON.stringify({ attempt1: { model: "m", session_id: "s" }, review1: "passed" }));
    // The integration base carries an extra trailing line, so the patch applies while the staged
    // diff it produces no longer equals the accepted patch.
    const copy = join(f.tmp, f.run, id, "attempt-1");
    mkdirSync(join(copy, "tests"), { recursive: true });
    writeFileSync(join(copy, "tests", "t.rs"), "a\nb\nc\nd\n");
    git(copy, "init", "-q", "-b", "main"); commit(copy, "pristine");
    writeFileSync(join(copy, "tests", "t.rs"), "a\nb\nB\nc\nd\n");
    const c = loadConfig({ NS_FAKE: "1", NS_RUN_ID: f.run, NS_TMP_ROOT: f.tmp, NS_INTEGRATE: "git", NS_INTEGRATION_REPO: f.repo });
    await assert.rejects(gitIntegrate(c, id, "mutant-worktree", 1), /Integration index does not match accepted diff/);
    assert.equal(git(f.repo, "status", "--porcelain"), "", "no staged, unstaged or untracked changes are left");
    assert.equal(git(f.repo, "branch", "--show-current"), "main", "the worktree is back on its branch");
    const restored = events(f.dir).filter(event => event.event === "restored");
    assert.equal(restored.length, 1);
    assert.ok(existsSync(join(f.dir, "actions", `${id}.patch`)), "the accepted patch stays in actions");
  } finally { f.cleanup(); }
});

test("night1219: a failed task's temporary copies are removed and recorded", async () => {
  const f = fixture();
  const name = "fake-mutant-1";
  const id = createHash("sha256").update(name).digest("hex");
  try {
    const workload = join(f.tmp, "workload");
    mkdirSync(join(workload, "tests"), { recursive: true });
    writeFileSync(join(workload, "tests", "base.rs"), "base\n");
    mkdirSync(join(f.dir, "actions"), { recursive: true });
    // A stale integration action for this task fails the integrate worker after the copies exist.
    writeFileSync(join(f.dir, "actions", `${id}-git.json`), JSON.stringify({ branch: "other", patchHash: "stale", base: "stale" }));
    const result = await exit(launch(f.run, f.tmp, {
      NS_INTEGRATE: "git", NS_INTEGRATION_REPO: f.repo, NS_MAX_TASKS: "1", NS_WORKLOAD_DIR: workload, NS_MIN_FREE_GIB: "1",
    }));
    assert.equal(result.code, 0, result.stderr);
    const recorded = events(f.dir);
    assert.ok(recorded.some(event => event.task === id && event.event === "task_failed"), "the task failed");
    assert.ok(recorded.some(event => event.task === id && event.event === "cleanup"), "the failed task is cleaned up");
    assert.equal(recorded.filter(event => event.event === "cleanup" && event.task === id).length, 1);
    assert.equal(existsSync(join(f.tmp, f.run, id)), false, "the attempt copies are gone");
    // The verified but unintegrated diff outlives the copy it was written in.
    const diff = readFileSync(join(f.dir, "tasks", id, "attempt-1.diff"), "utf8");
    assert.match(diff, new RegExp(`night_shift_fake_${id.slice(0, 8)}\\.rs`));
  } finally { f.cleanup(); }
});

test("night1219: the integration base must match the checkout's target tree", async () => {
  const f = fixture();
  try {
    mkdirSync(join(f.repo, "workload", "fd", "tests"), { recursive: true });
    writeFileSync(join(f.repo, "workload", "fd", "tests", "t.rs"), "t\n");
    git(f.repo, "init", "-q", "-b", "main"); commit(f.repo, "base");
    git(f.repo, "switch", "-q", "-c", "crew-integration");
    writeFileSync(join(f.repo, "workload", "fd", "tests", "extra.rs"), "extra\n");
    commit(f.repo, "extra tests");
    git(f.repo, "switch", "-q", "main");
    const outcomes = join(f.tmp, "outcomes.json");
    writeFileSync(outcomes, "{}");
    const targets = join(f.tmp, "targets.json");
    writeFileSync(targets, JSON.stringify([{ name: "fd", workload: join(f.repo, "workload", "fd"), path: "workload/fd", outcomes }]));
    mkdirSync(join(f.dir, "actions"), { recursive: true });
    const c = loadConfig({ NS_FAKE: "1", NS_RUN_ID: f.run, NS_TMP_ROOT: f.tmp, NS_INTEGRATE: "git", NS_INTEGRATION_REPO: f.repo, NS_BASE_BRANCH: "crew-integration", NS_TARGETS: targets });
    const checkoutTree = git(f.repo, "rev-parse", "main:workload/fd");
    const baseTree = git(f.repo, "rev-parse", "crew-integration:workload/fd");
    await assert.rejects(checkIntegrationBase(c, f.repo), (error: unknown) => {
      const message = (error as Error).message;
      assert.match(message, /target fd/);
      assert.ok(message.includes(checkoutTree), message);
      assert.ok(message.includes(baseTree), message);
      return true;
    });
    git(f.repo, "switch", "-q", "crew-integration");
    await checkIntegrationBase(c, f.repo);
  } finally { f.cleanup(); }
});
