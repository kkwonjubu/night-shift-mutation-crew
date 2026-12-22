import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { randomBytes } from "node:crypto";
import { loadConfig } from "../src/config.js";
import { DRILL_MARKER, DRILL_RULE, drillCommitMessage, drillFile, drillPlant, plantDrillIssue, run, runIdentity } from "../src/crew.js";

function lines(path: string): Array<Record<string, unknown>> {
  return existsSync(path) ? readFileSync(path, "utf8").trim().split("\n").filter(Boolean).map(line => JSON.parse(line) as Record<string, unknown>) : [];
}

test("the drill plant is one appended function outside any test, and a file that has it is left alone", () => {
  const before = "fn existing() {}\n";
  const planted = plantDrillIssue(before);
  assert.equal(planted.planted, true);
  assert.equal(planted.text, `${before}\n${DRILL_MARKER}\n#[allow(dead_code)]\nfn night_shift_drill_planted_sonar_issue(drill_value: i32) -> bool {\n    drill_value == drill_value\n}\n`);
  // SonarCloud does not report inside #[test] functions, so the plant must not be one.
  assert.ok(!planted.text.includes("#[test]"));
  assert.equal(planted.line, 6);
  assert.equal(planted.text.split("\n")[planted.line - 1], "    drill_value == drill_value");
  // A file that does not end with a newline keeps its last line intact.
  assert.ok(plantDrillIssue("fn tail() {}").text.startsWith(`fn tail() {}\n\n${DRILL_MARKER}\n`));
  // Already planted: the same text, no line and nothing added.
  assert.deepEqual(plantDrillIssue(planted.text), { text: planted.text, line: 0, planted: false });
});

test("the planted function compiles with no new warning and is already formatted", () => {
  const dir = mkdtempSync(join(tmpdir(), "drill-rs-"));
  try {
    const file = join(dir, "planted.rs");
    // The plant always follows existing text, as it does in a file the crew wrote.
    writeFileSync(file, plantDrillIssue("fn main() {}\n").text);
    // No test function: the planted issue is ordinary code, so compile it as one and let
    // -D warnings prove the plant adds nothing rustc complains about. Each command's success
    // is the assertion: silence under -D warnings, and no rustfmt diff.
    assert.doesNotThrow(() => execFileSync("rustc", ["--edition", "2021", "-D", "warnings", "-o", join(dir, "planted"), file], { stdio: ["ignore", "pipe", "pipe"], timeout: 120000 }));
    assert.ok(existsSync(join(dir, "planted")));
    // rustfmt must leave the appended block exactly as written.
    assert.doesNotThrow(() => execFileSync("rustfmt", ["--edition", "2021", "--check", file], { stdio: ["ignore", "pipe", "pipe"], timeout: 60000 }));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("the planted file is the first accepted Rust file of the target, in ordinal order", () => {
  const target = "workload/fd";
  const accepted = ["tests/B.rs", "tests/a.rs", "tests/b.rs", "tests/c.txt"];
  // Ordinal, not locale, order: the upper-case name sorts first, as in the crew's other lists.
  assert.equal(drillFile(["workload/fd/tests/a.rs", "workload/fd/tests/b.rs", "workload/fd/tests/B.rs", "workload/fd/tests/c.txt", "workload/fd/Cargo.toml"], accepted, target), "workload/fd/tests/B.rs");
  assert.equal(drillFile(["workload/fd/tests/b.rs", "workload/fd/tests/a.rs"], accepted, target), "workload/fd/tests/a.rs");
  // Only a Rust file the crew itself wrote is eligible.
  assert.equal(drillFile(["workload/fd/Cargo.toml", "workload/fd/tests/c.txt"], accepted, target), undefined);
  assert.equal(drillFile(["other/tests/a.rs"], accepted, target), undefined);
});

test("the drill switch is off unless exactly 1 and needs the push and the gatekeeper", () => {
  const base = { NS_FAKE: "1", NS_RUN_ID: "drill-switch", NS_TMP_ROOT: tmpdir() };
  const pushed = { ...base, NS_PUSH: "1", NS_INTEGRATE: "git", NS_INTEGRATION_REPO: resolve(tmpdir()), NS_SONAR_PROJECT: "example" };
  for (const off of [undefined, "0", "true", "yes"]) {
    const env = off === undefined ? pushed : { ...pushed, NS_DRILL_SONAR_ISSUE: off };
    assert.equal(loadConfig(env).drill, undefined);
  }
  // Without the push, and without a SonarQube project, the drill refuses to start.
  assert.throws(() => loadConfig({ ...base, NS_DRILL_SONAR_ISSUE: "1" }), /NS_DRILL_SONAR_ISSUE requires NS_PUSH=1 and NS_SONAR_PROJECT/);
  assert.throws(() => loadConfig({ ...pushed, NS_SONAR_PROJECT: undefined, NS_DRILL_SONAR_ISSUE: "1" }), /NS_DRILL_SONAR_ISSUE requires NS_PUSH=1 and NS_SONAR_PROJECT/);
  // It is part of the run configuration, so it is part of the configuration hash.
  const drill = loadConfig({ ...pushed, NS_DRILL_SONAR_ISSUE: "1" });
  assert.equal(drill.drill, "sonar_issue");
  assert.notEqual(runIdentity(drill), runIdentity(loadConfig(pushed)));
});

test("the start event of a drill names it", async () => {
  const id = `test-${randomBytes(8).toString("hex")}`;
  const root = mkdtempSync(join(tmpdir(), "night-shift-drill-"));
  const dir = resolve("runs", id);
  try {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "survivors.json"), JSON.stringify({ compiled: [] }));
    const config = loadConfig({ NS_FAKE: "1", NS_RUN_ID: id, NS_TMP_ROOT: root, NS_PUSH: "1", NS_INTEGRATE: "git", NS_INTEGRATION_REPO: root, NS_SONAR_PROJECT: "example", NS_DRILL_SONAR_ISSUE: "1" });
    await run(config, () => 100);
    const start = lines(join(dir, "events.jsonl")).find(event => event.event === "start" && event.task === "shift");
    assert.equal(start?.drill, "sonar_issue");
  } finally { rmSync(root, { recursive: true, force: true }); rmSync(dir, { recursive: true, force: true }); }
});

interface Fixture {
  root: string; repo: string; run: string; runDir: string; branch: string; commit: string;
  git: (...args: string[]) => string; events: () => Array<Record<string, unknown>>; cleanup: () => void;
}

// A combined branch with two accepted Rust files the crew changed, and nothing else.
function fixture(): Fixture {
  const root = mkdtempSync(join(tmpdir(), "drill-run-"));
  const repo = join(root, "repo");
  const run = `drill-${process.pid}-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  const runDir = resolve("runs", run);
  const target = join(repo, "workload", "fd");
  mkdirSync(join(target, "tests"), { recursive: true });
  writeFileSync(join(target, "tests", "aaaaaaaa.rs"), "#[test]\nfn aaaaaaaaaaaa_first() {}\n");
  writeFileSync(join(target, "tests", "bbbbbbbb.rs"), "#[test]\nfn bbbbbbbbbbbb_second() {}\n");
  const git = (...args: string[]) => execFileSync("/usr/bin/git", args, { cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  git("init", "-q", "-b", "main"); git("add", ".");
  git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "base");
  const branch = `crew/${run}/all-fd`;
  git("switch", "-q", "-c", branch);
  writeFileSync(join(target, "tests", "aaaaaaaa.rs"), "#[test]\nfn aaaaaaaaaaaa_first() {}\n#[test]\nfn aaaaaaaaaaaa_killed() {}\n");
  writeFileSync(join(target, "tests", "bbbbbbbb.rs"), "#[test]\nfn bbbbbbbbbb_second() {}\n#[test]\nfn bbbbbbbbbb_killed() {}\n");
  git("add", "."); git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "Kill mutant: mutant-one");
  const commit = git("rev-parse", "HEAD");
  mkdirSync(join(runDir, "actions"), { recursive: true });
  writeFileSync(join(runDir, "actions", "one-combine.json"), JSON.stringify({ branch, source: commit, parent: git("rev-parse", "HEAD^"), result: commit }));
  writeFileSync(join(runDir, "actions", "two-combine.json"), JSON.stringify({ branch, source: commit, parent: git("rev-parse", "HEAD^"), result: commit }));
  writeFileSync(join(runDir, "accepted.jsonl"), [
    JSON.stringify({ key: "mutant:one", mutant: "mutant-one", test_names: ["aaaaaaaaaaaa_killed"], test_files: ["tests/aaaaaaaa.rs"] }),
    JSON.stringify({ key: "mutant:two", mutant: "mutant-two", test_names: ["bbbbbbbbbbbb_killed"], test_files: ["tests/bbbbbbbb.rs"] }),
  ].join("\n") + "\n");
  const events = () => lines(join(runDir, "events.jsonl"));
  return { root, repo, run, runDir, branch, commit, git, events, cleanup: () => { rmSync(root, { recursive: true, force: true }); rmSync(runDir, { recursive: true, force: true }); } };
}

function config(f: Fixture) {
  return loadConfig({ NS_FAKE: "1", NS_RUN_ID: f.run, NS_TMP_ROOT: f.root, NS_PUSH: "1", NS_INTEGRATE: "git", NS_INTEGRATION_REPO: f.repo, NS_SONAR_PROJECT: "example", NS_DRILL_SONAR_ISSUE: "1" });
}

test("the plant adds exactly one commit, in the first accepted Rust file, and a resume never adds another", async () => {
  const f = fixture();
  try {
    const file = "workload/fd/tests/aaaaaaaa.rs";
    const message = drillCommitMessage(file);
    assert.equal(message, `drill: plant one SonarQube issue (${DRILL_RULE}) in ${file}`);
    await drillPlant(config(f));
    assert.equal(f.git("log", "-1", "--format=%s"), message);
    assert.equal(f.git("log", "-1", "--format=%an <%ae>"), "NightShift <agent@localhost>");
    assert.equal(f.git("rev-list", "--count", `main..${f.branch}`), "2");
    const planted = readFileSync(join(f.repo, file), "utf8");
    assert.ok(planted.includes(DRILL_MARKER));
    assert.equal(planted.split(DRILL_MARKER).length - 1, 1);
    assert.equal(f.git("diff", "--name-only", `${f.commit}..HEAD`), file);
    const [event] = f.events().filter(item => item.event === "drill_planted");
    assert.equal(event?.target, "fd");
    assert.equal(event?.file, file);
    assert.equal(event?.rule, DRILL_RULE);
    assert.equal(event?.line, planted.split("\n").findIndex(line => line.includes("drill_value == drill_value")) + 1);
    assert.equal(event?.commit, f.git("rev-parse", "HEAD"));

    // A resume finds the event and plants nothing.
    await drillPlant(config(f));
    assert.equal(f.git("rev-list", "--count", `main..${f.branch}`), "2");
    assert.equal(f.events().filter(item => item.event === "drill_planted").length, 1);

    // A kill between the commit and the event: the commit is adopted, never duplicated.
    writeFileSync(join(f.runDir, "events.jsonl"), "");
    await drillPlant(config(f));
    assert.equal(f.git("rev-list", "--count", `main..${f.branch}`), "2");
    assert.equal(f.git("rev-list", "--count", `${f.commit}..HEAD`), "1");
    const adopted = f.events().filter(item => item.event === "drill_planted");
    assert.equal(adopted.length, 1);
    assert.equal(adopted[0]?.commit, f.git("rev-parse", "HEAD"));
  } finally { f.cleanup(); }
});

test("a branch whose planted commit was moved is refused instead of planted twice", async () => {
  const f = fixture();
  try {
    await drillPlant(config(f));
    // Someone else's commit now sits on top of the plant's parent.
    writeFileSync(join(f.repo, "workload", "fd", "tests", "aaaaaaaa.rs"), "// rewritten\n");
    f.git("add", ".");
    f.git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "not the drill");
    writeFileSync(join(f.runDir, "events.jsonl"), "");
    await assert.rejects(drillPlant(config(f)), /Combined branch changed/);
    assert.equal(f.events().filter(item => item.event === "drill_planted").length, 0);
  } finally { f.cleanup(); }
});
