import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { appendFileSync, chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { loadConfig } from "../src/config.js";
import { classifyIssues, parseGateStatus, parseIssues, parsePullRequests, parseScript, scriptedFetch, sonarClient } from "../src/sonar.js";

const crewUrl = new URL("../src/crew.js", import.meta.url).href;
const configUrl = new URL("../src/config.js", import.meta.url).href;

// A fake toolchain on PATH: the suite, the judge and the writer are scripts.
const binRoot = mkdtempSync(join(tmpdir(), "sonar-bin-"));
writeFileSync(join(binRoot, "cargo"), `#!/bin/sh
for f in tests/* src/*; do
  [ -f "$f" ] || continue
  while read -r name rest; do case "$name" in test_*) echo "test $name ... ok";; esac; done < "$f"
  # every line "test_<name> ok" in the tree names a passing test
done
if [ -n "$SUITE_FAIL_FLAG" ] && [ -f "$SUITE_FAIL_FLAG" ]; then
  rm -f "$SUITE_FAIL_FLAG"
  echo "test suite_failure ... FAILED"
  echo "error[E0308]: mismatched types" >&2
  exit 101
fi
exit 0
`);
writeFileSync(join(binRoot, "ns"), `#!${process.execPath}
const fs = require('node:fs');
const { execFileSync } = require('node:child_process');
const path = require('node:path');
const a = process.argv.slice(2);
if (a[0] === 'judge') {
  if (process.env.JUDGE_ERROR) { process.stderr.write(process.env.JUDGE_ERROR); process.exit(1); }
  const workdir = a[a.indexOf('--workdir') + 1];
  const run = args => execFileSync('/usr/bin/git', args, { cwd: workdir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
  const reject = why => { process.stderr.write('fatal: ' + why + '\\n'); process.exit(1); };
  try { run(['rev-parse', '--verify', 'HEAD']); } catch { reject('the workdir has no committed HEAD'); }
  let changed = [], diff = '';
  try { changed = run(['diff', 'HEAD', '--name-only']).trim().split('\\n').filter(Boolean); diff = run(['diff', '-U0', 'HEAD']); } catch { reject('the workdir is not its own repository'); }
  const expected = (process.env.JUDGE_TESTS || '').split(',').filter(Boolean).sort().join('\\n');
  if ([...changed].sort().join('\\n') !== expected) reject('the change under judgment is ' + changed.join(', '));
  for (const name of changed) if (!fs.existsSync(path.join(workdir, name))) reject(name + ' is missing from the worktree');
  const removed = diff.split('\\n').filter(line => line.startsWith('-') && !line.startsWith('---'));
  if (removed.length) reject('the change under judgment removes ' + removed[0]);
  const heads = changed.map(name => { try { return run(['show', 'HEAD:' + name]); } catch { return ''; } });
  if (process.env.JUDGE_CALLS) fs.appendFileSync(process.env.JUDGE_CALLS, JSON.stringify({ workdir, changed, heads }) + '\\n');
  console.log(JSON.stringify({ verdict: process.env.JUDGE_RESULT || 'Killed' }));
}
else console.log(JSON.stringify({ caught: 0, missed: 0, timeout: 0, unviable: 0, total: 0 }));
`);
writeFileSync(join(binRoot, "gh"), `#!${process.execPath}
const fs = require('node:fs');
const a = process.argv.slice(2);
fs.appendFileSync(process.env.GH_CALLS, JSON.stringify(a) + '\\n');
if (process.env.STOP_ON_GH) fs.writeFileSync(process.env.STOP_ON_GH, 'a person stopped the shift\\n');
if (a[0] !== 'pr') console.log('{}');
else if (a[1] === 'list' && a.includes('number')) console.log(JSON.stringify(fs.existsSync(process.env.GH_PR) ? [{ number: 12 }] : []));
else if (a[1] === 'list') console.log(JSON.stringify(fs.existsSync(process.env.GH_PR) ? [{ url: 'local-pr' }] : []));
else if (a[1] === 'create') { fs.writeFileSync(process.env.GH_PR, '1'); console.log('local-pr'); }
else if (a[1] === 'edit') console.log('edited');
else if (a[1] === 'merge') console.log('merged');
else console.log('{}');
`);
writeFileSync(join(binRoot, "tirion"), `#!${process.execPath}
const fs = require('node:fs');
fs.appendFileSync(process.env.TIRION_CALLS, JSON.stringify(process.argv.slice(2)) + '\\n');
if (process.env.FIX_PLANTED === '1') fs.writeFileSync('src/main.rs', fs.readFileSync('src/main.rs', 'utf8').replace(/^fn planted[^\\n]*\\n/m, ''));
if (process.env.FIX_REPLACE) { const change = JSON.parse(process.env.FIX_REPLACE); const target = process.env.FIX_TARGET; fs.writeFileSync(target, fs.readFileSync(target, 'utf8').split(change.from).join(change.to)); }
if (process.env.SUITE_FAIL_FLAG) fs.writeFileSync(process.env.SUITE_FAIL_FLAG, 'fail');
if (process.env.STOP_DURING_FIX) fs.writeFileSync(process.env.STOP_DURING_FIX, 'a person stopped the shift\\n');
if (process.env.FIX_NOTHING !== '1') fs.appendFileSync(process.env.FIX_TARGET || 'tests/bbbbbbbb.txt', '// sonar fix\\n');
console.log(JSON.stringify({ session_id: 'session-sonar', outcome: { status: 'completed' }, final_text: 'CHECKS: fixed the reported issue' }));
`);
for (const name of ["cargo", "ns", "gh", "tirion"]) chmodSync(join(binRoot, name), 0o700);
after(() => rmSync(binRoot, { recursive: true, force: true }));

const issue = (path: string, key = "ISSUE1") => ({ key, rule: "typescript:S1234", severity: "MAJOR", message: "Fix this assertion", component: `example:${path}`, line: 7 });
const prEntry = (sha: string, analyzed = true) => ({ key: "12", branch: "placeholder", commit: { sha }, ...(analyzed ? { analysisDate: "2026-01-01T00:00:00+0000" } : {}), status: { qualityGateStatus: "OK" } });
const gate = (status: string) => ({ projectStatus: { status, conditions: status === "OK" ? [] : [{ metricKey: "new_coverage", status: "ERROR", comparator: "<", errorThreshold: "80", actualValue: "40" }] } });
const problems = (list: unknown[]) => ({ total: list.length, issues: list });

interface Options { pull?: unknown[]; gates?: unknown[]; issues?: unknown[]; judge?: string; fixRounds?: number; merge?: string; fixNothing?: boolean; planted?: boolean; judgeError?: string; items?: number; replace?: { from: string; to: string }; suiteFail?: boolean; drill?: { file: string; line?: number } }

function fixture(options: Options = {}) {
  const root = mkdtempSync(join(tmpdir(), "sonar-run-"));
  const repo = join(root, "repo");
  const run = `sonar-${process.pid}-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  const runDir = resolve("runs", run);
  const target = join(repo, "workload", "fd");
  mkdirSync(join(target, "tests"), { recursive: true });
  writeFileSync(join(target, "tests", "aaaaaaaa.txt"), "test_aaaaaaaa ok\n");
  const git = (...args: string[]) => execFileSync("/usr/bin/git", args, { cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  git("init", "-q", "-b", "main"); git("add", ".");
  git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "base");
  // A machine-written file holds both the accepted test and the code a later fix removes.
  if (options.planted && !options.items) {
    mkdirSync(join(target, "src"), { recursive: true });
    writeFileSync(join(target, "src", "main.rs"), "fn planted() -> u8 { 1 * 2 }\n\nfn keep() -> u8 { 3 }\n");
    git("add", "."); git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "plant a finding");
  }
  const branch = `crew/${run}/all-fd`;
  git("switch", "-q", "-c", branch);
  const items: Array<{ id: string; commit: string }> = [];
  const commitOne = (message: string) => git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", message);
  const wanted = options.items ?? 0;
  if (wanted) {
    // One machine-written file: every accepted item appends its own block after the last one's,
    // and the drill appends the planted function after them all.
    mkdirSync(join(target, "src"), { recursive: true });
    writeFileSync(join(target, "src", "main.rs"), "fn keep() -> u8 { 3 }\n");
    git("add", "."); commitOne("write the machine-written file");
    for (let index = 1; index <= wanted; index++) {
      appendFileSync(join(target, "src", "main.rs"), `test_item_${index} ok\n`);
      git("add", "."); commitOne(`Kill mutant: mutant-${index}`);
      items.push({ id: `item_${index}`, commit: git("rev-parse", "HEAD") });
    }
    appendFileSync(join(target, "src", "main.rs"), "\nfn planted() -> u8 { 1 * 2 }\n");
    git("add", "."); commitOne("plant a finding");
  }
  else if (options.planted) writeFileSync(join(target, "src", "main.rs"), "fn planted() -> u8 { 1 * 2 }\n\nfn keep() -> u8 { 3 }\n\ntest_main_test ok\n");
  else writeFileSync(join(target, "tests", "bbbbbbbb.txt"), "test_bbbbbbbb ok\n");
  if (!wanted) { git("add", "."); commitOne("Kill mutant: mutant-one"); }
  const commit = git("rev-parse", "HEAD");
  const bare = join(root, "remote.git");
  execFileSync("/usr/bin/git", ["init", "--bare", "-q", bare]);
  git("remote", "add", "origin", bare);
  mkdirSync(join(runDir, "actions"), { recursive: true });
  // A drill's planted commit, as drillPlant leaves it: the gatekeeper reads only these fields.
  if (options.drill) writeFileSync(join(runDir, "drill-fd.json"), JSON.stringify({ branch, parent: git("rev-parse", "HEAD^"), file: options.drill.file, line: options.drill.line ?? 1, commit }));
  const testFile = options.planted || options.items ? "src/main.rs" : "tests/bbbbbbbb.txt";
  const testName = options.planted ? "test_main_test" : "test_bbbbbbbb";
  if (wanted) {
    for (const [index, item] of items.entries()) {
      writeFileSync(join(runDir, "actions", `${item.id}-combine.json`), JSON.stringify({ branch, source: item.commit, parent: git("rev-parse", `${item.commit}^`), result: item.commit }));
      appendFileSync(join(runDir, "accepted.jsonl"), JSON.stringify({ key: `mutant:${item.id}`, mutant: `mutant-${index + 1}`, test_names: [`test_${item.id}`], test_files: [testFile] }) + "\n");
    }
  } else {
    writeFileSync(join(runDir, "actions", "one-combine.json"), JSON.stringify({ branch, source: commit, parent: git("rev-parse", "HEAD^"), result: commit }));
    writeFileSync(join(runDir, "accepted.jsonl"), JSON.stringify({ key: "mutant:one", mutant: "mutant-one", test_names: [testName], test_files: [testFile] }) + "\n");
  }
  const sonarFile = join(root, "sonar.json");
  const pull = (options.pull ?? [prEntry("@head"), prEntry("@head")]).map(entry => {
    const item = entry && typeof entry === "object" ? entry as Record<string, unknown> : undefined;
    const one = item && "commit" in item ? { ...item, branch } : entry;
    return { pullRequests: [one] };
  });
  writeFileSync(sonarFile, JSON.stringify({ pull_requests: pull, project_status: options.gates ?? [gate("OK")], issues: options.issues ?? [problems([])] }));
  const ghCalls = join(root, "gh.jsonl"), pr = join(root, "pr"), tirionCalls = join(root, "tirion.jsonl"), judgeCalls = join(root, "judge.jsonl");
  const env: NodeJS.ProcessEnv = {
    ...process.env,
    PATH: `${binRoot}:${process.env.PATH}`,
    NS_FAKE: "1", NS_RUN_ID: run, NS_TMP_ROOT: root,
    NS_INTEGRATE: "git", NS_INTEGRATION_REPO: repo, NS_PUSH: "1",
    NS_SONAR_PROJECT: "example", NS_SONAR_HOST: "https://sonar.example",
    NS_SONAR_WAIT_MINUTES: "1", NS_SONAR_FIX_ROUNDS: String(options.fixRounds ?? 0),
    NS_FAKE_SONAR: sonarFile, NS_FAKE_SONAR_WAIT_MS: "400",
    NS_FAKE_NS_BINARY: join(binRoot, "ns"), NS_FAKE_TIRION_BINARY: join(binRoot, "tirion"),
    JUDGE_RESULT: options.judge ?? "Killed", JUDGE_TESTS: testFile, JUDGE_CALLS: judgeCalls, GH_CALLS: ghCalls, GH_PR: pr, TIRION_CALLS: tirionCalls, FIX_TARGET: testFile,
    ...(options.judgeError === undefined ? {} : { JUDGE_ERROR: options.judgeError }),
  };
  if (options.merge !== undefined) env.NS_MERGE_ON_GATE = options.merge;
  if (options.drill) env.NS_DRILL_SONAR_ISSUE = "1";
  if (options.fixNothing) env.FIX_NOTHING = "1";
  if (options.planted) env.FIX_PLANTED = "1";
  if (options.replace) env.FIX_REPLACE = JSON.stringify(options.replace);
  if (options.suiteFail) env.SUITE_FAIL_FLAG = join(root, "suite-fail");
  const lines = (file: string) => existsSync(file) ? readFileSync(file, "utf8").trim().split("\n").filter(Boolean).map(line => JSON.parse(line) as Record<string, unknown>) : [];
  const events = () => existsSync(join(runDir, "events.jsonl")) ? readFileSync(join(runDir, "events.jsonl"), "utf8").trim().split("\n").filter(Boolean).map(line => JSON.parse(line) as Record<string, unknown>) : [];
  const gh = () => lines(ghCalls).map(item => item as unknown as string[]);
  const tirion = () => lines(tirionCalls).map(item => item as unknown as string[]);
  const state = () => existsSync(join(runDir, "sonar-fd.json")) ? JSON.parse(readFileSync(join(runDir, "sonar-fd.json"), "utf8")) as Record<string, unknown> : undefined;
  const program = (body: string) => `import { publish } from ${JSON.stringify(crewUrl)}; import { loadConfig } from ${JSON.stringify(configUrl)}; const c = loadConfig(process.env); ${body}`;
  return {
    root, repo, run, runDir, branch, commit, bare, sonarFile, env, git, events, gh, tirion, judge: () => lines(judgeCalls), state, program,
    run_script: (body: string, extra: NodeJS.ProcessEnv = {}) => execFileSync(process.execPath, ["--input-type=module", "-e", program(body)], { cwd: process.cwd(), env: { ...env, ...extra }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 120000 }),
    start: (body: string, extra: NodeJS.ProcessEnv = {}) => spawn(process.execPath, ["--input-type=module", "-e", program(body)], { cwd: process.cwd(), env: { ...env, ...extra }, stdio: "ignore" }),
    cleanup: () => { rmSync(root, { recursive: true, force: true }); rmSync(runDir, { recursive: true, force: true }); },
  };
}

test("a gate that passes on the pushed commit records a ready line", async () => {
  const f = fixture();
  try {
    f.run_script("await publish(c);");
    const gates = f.events().filter(e => e.event === "sonar_gate");
    assert.equal(gates.length, 1);
    assert.equal(gates[0].result, "ready", String(gates[0].detail));
    assert.equal(gates[0].sha, f.commit);
    assert.equal(gates[0].pr, 12);
    assert.equal(gates[0].gate_status, "OK");
    assert.deepEqual(gates[0].crew_issues, []);
    assert.deepEqual(gates[0].other_issues, []);
    assert.ok(!f.gh().some(a => a[1] === "merge"));
  } finally { f.cleanup(); }
});

test("an analysis of an older commit is ignored until the pushed one appears", async () => {
  const f = fixture({ pull: [prEntry("0".repeat(40)), prEntry("@head")] });
  try {
    f.run_script("await publish(c);");
    const gates = f.events().filter(e => e.event === "sonar_gate");
    assert.equal(gates.length, 1);
    assert.equal(gates[0].result, "ready");
    assert.equal(gates[0].sha, f.commit);
  } finally { f.cleanup(); }
});

test("a matching commit without an analysis is not enough", async () => {
  const f = fixture({ pull: [prEntry("@head", false)] });
  try {
    f.run_script("await publish(c);");
    assert.equal(f.events().find(e => e.event === "sonar_gate")?.result, "not_analyzed");
  } finally { f.cleanup(); }
});

test("the wait running out records not_analyzed and guesses nothing", async () => {
  const f = fixture({ pull: [prEntry("1".repeat(40))] });
  try {
    f.run_script("await publish(c);");
    const gates = f.events().filter(e => e.event === "sonar_gate");
    assert.equal(gates.length, 1);
    assert.equal(gates[0].result, "not_analyzed");
    assert.equal(gates[0].gate_status, "");
    assert.equal(f.state()?.result, "not_analyzed");
  } finally { f.cleanup(); }
});

test("issues in the crew's files get one fix round and then a passing gate", async () => {
  const f = fixture({
    gates: [gate("ERROR"), gate("OK")],
    issues: [problems([issue("workload/fd/tests/bbbbbbbb.txt")]), problems([])],
    fixRounds: 2,
  });
  try {
    f.run_script("await publish(c);");
    const events = f.events();
    const gates = events.filter(e => e.event === "sonar_gate");
    assert.equal(gates[0].result, "fixing");
    assert.deepEqual(gates[0].crew_issues, ["ISSUE1"]);
    assert.deepEqual(gates[0].conditions, ["new_coverage: 40 < 80 (ERROR)"]);
    const fixes = events.filter(e => e.event === "sonar_fix");
    assert.equal(fixes.length, 1);
    assert.equal(fixes[0].result, "committed");
    assert.match(String(fixes[0].commit), /^[0-9a-f]{40}$/);
    assert.equal(gates.at(-1)?.result, "ready");
    assert.equal(gates.at(-1)?.sha, fixes[0].commit);
    assert.equal(gates.at(-1)?.rounds, 1);
    assert.equal(f.tirion().length, 1);
    assert.match(f.tirion()[0].join(" "), /--prompt-permission-mode allow-and-record/);
    assert.equal(f.git("log", "-1", "--format=%s"), "Fix SonarQube issues ISSUE1 in machine-written tests");
    assert.match(readFileSync(join(f.repo, "workload", "fd", "tests", "bbbbbbbb.txt"), "utf8"), /sonar fix/);
  } finally { f.cleanup(); }
});

test("a fix that makes an accepted test stop killing its mutant is dropped", async () => {
  const f = fixture({
    gates: [gate("ERROR"), gate("OK")],
    issues: [problems([issue("workload/fd/tests/bbbbbbbb.txt")]), problems([])],
    fixRounds: 1,
    judge: "Survived",
  });
  try {
    f.run_script("await publish(c);");
    const events = f.events();
    const fixes = events.filter(e => e.event === "sonar_fix");
    assert.equal(fixes.length, 1);
    assert.equal(fixes[0].result, "dropped");
    assert.match(String(fixes[0].reason), /no longer kills/);
    assert.equal(f.git("rev-parse", f.branch), f.commit);
    assert.equal(events.filter(e => e.event === "sonar_gate").at(-1)?.result, "needs_human");
  } finally { f.cleanup(); }
});

test("a fix that only removes the planted function passes its re-check and is committed", async () => {
  const f = fixture({
    gates: [gate("ERROR"), gate("OK")],
    issues: [problems([issue("workload/fd/src/main.rs")]), problems([])],
    fixRounds: 1,
    planted: true,
    // The fix only removes the planted function; it leaves the accepted test alone.
    fixNothing: true,
  });
  try {
    f.run_script("await publish(c);");
    const events = f.events();
    const fixes = events.filter(e => e.event === "sonar_fix");
    assert.equal(fixes.length, 1);
    assert.equal(fixes[0].result, "committed", String(fixes[0].reason));
    assert.equal(fixes[0].judged_mutants, 1);
    // The judge sees the accepted test as the change under judgment, never the removed function.
    assert.deepEqual(f.judge().map(call => call.changed), [["src/main.rs"]]);
    assert.equal(events.filter(e => e.event === "sonar_gate").at(-1)?.result, "ready");
    assert.equal(f.git("log", "-1", "--format=%s"), "Fix SonarQube issues ISSUE1 in machine-written tests");
    assert.equal(f.git("diff", "--name-only", `${f.commit}..HEAD`), "workload/fd/src/main.rs");
    assert.doesNotMatch(readFileSync(join(f.repo, "workload", "fd", "src", "main.rs"), "utf8"), /fn planted/);
    assert.match(readFileSync(join(f.repo, "workload", "fd", "src", "main.rs"), "utf8"), /test_main_test ok/);
  } finally { f.cleanup(); }
});

test("three items appended to one file are re-checked one at a time", async () => {
  const f = fixture({
    gates: [gate("ERROR"), gate("OK")],
    issues: [problems([issue("workload/fd/src/main.rs")]), problems([])],
    fixRounds: 1,
    items: 3,
    planted: true,
    // The fix only removes the planted function from after the three items' tests.
    fixNothing: true,
  });
  try {
    f.run_script("await publish(c);");
    const events = f.events();
    const fixes = events.filter(e => e.event === "sonar_fix");
    assert.equal(fixes.length, 1);
    assert.equal(fixes[0].result, "committed", String(fixes[0].reason));
    assert.equal(fixes[0].judged_mutants, 3);
    // Each re-check had HEAD at the fixed file with only that item's own lines taken out.
    const fixed = readFileSync(join(f.repo, "workload", "fd", "src", "main.rs"), "utf8");
    const calls = f.judge();
    assert.equal(calls.length, 3);
    assert.deepEqual(calls.map(call => call.changed), [["src/main.rs"], ["src/main.rs"], ["src/main.rs"]]);
    for (const [index, call] of calls.entries()) assert.equal((call.heads as string[])[0], fixed.replace(`test_item_${index + 1} ok\n`, ""));
    assert.equal(events.filter(e => e.event === "sonar_gate").at(-1)?.result, "ready");
  } finally { f.cleanup(); }
});

test("a fix that rewrites an item's own test lines still drops with that reason", async () => {
  const f = fixture({
    gates: [gate("ERROR")],
    issues: [problems([issue("workload/fd/src/main.rs")])],
    fixRounds: 1,
    planted: true,
    fixNothing: true,
    replace: { from: "test_main_test ok", to: "test_main_test fixed ok" },
  });
  try {
    f.run_script("await publish(c);");
    const fixes = f.events().filter(e => e.event === "sonar_fix");
    assert.equal(fixes.length, 1);
    assert.equal(fixes[0].result, "dropped");
    // The item's lines are no longer there unchanged, so the change under judgment is unknown.
    assert.match(String(fixes[0].reason), /touch the same lines of src\/main\.rs/);
    assert.equal(f.judge().length, 0);
    assert.equal(f.git("rev-parse", f.branch), f.commit);
  } finally { f.cleanup(); }
});

test("a suite failure keeps the writer's diff and the suite output tail", async () => {
  const f = fixture({
    gates: [gate("ERROR")],
    issues: [problems([issue("workload/fd/tests/bbbbbbbb.txt")])],
    fixRounds: 1,
    suiteFail: true,
  });
  try {
    f.run_script("await publish(c);");
    const fixes = f.events().filter(e => e.event === "sonar_fix");
    assert.equal(fixes.length, 1);
    assert.equal(fixes[0].result, "dropped");
    assert.match(String(fixes[0].reason), /suite failed or did not compile/);
    // The cause is in the event and in the run folder, not only in a worker's memory.
    assert.match(String(fixes[0].reason_full), /mismatched types/);
    assert.ok(String(fixes[0].reason_full).length <= 4000);
    assert.match(readFileSync(join(f.runDir, "actions", "sonar-fd-1.patch"), "utf8"), /sonar fix/);
    assert.match(readFileSync(join(f.runDir, "actions", "sonar-fd-1-suite.log"), "utf8"), /mismatched types/);
    assert.equal(f.tirion().length, 1);
    assert.equal(f.git("rev-parse", f.branch), f.commit);
  } finally { f.cleanup(); }
});

test("a re-check the judge could not run records the whole reason", async () => {
  const fatal = "fatal: ambiguous argument 'HEAD': unknown revision or path not in the working tree. ";
  const f = fixture({
    gates: [gate("ERROR")],
    issues: [problems([issue("workload/fd/tests/bbbbbbbb.txt")])],
    fixRounds: 1,
    judgeError: fatal.repeat(10),
  });
  try {
    f.run_script("await publish(c);");
    const events = f.events();
    const fixes = events.filter(e => e.event === "sonar_fix");
    assert.equal(fixes.length, 1);
    assert.equal(fixes[0].result, "dropped");
    assert.match(String(fixes[0].reason), /the judge could not re-check/);
    assert.ok(String(fixes[0].reason).length <= 200);
    // The whole stderr belongs in the event, not just the short detail and reason.
    const full = String(fixes[0].reason_full);
    assert.ok(full.length > 500, full.slice(0, 80));
    assert.equal(full.split("unknown revision").length - 1, 10);
    assert.equal(events.filter(e => e.event === "sonar_gate").at(-1)?.result, "needs_human");
  } finally { f.cleanup(); }
});

test("a writer that changes nothing uses up a round and leaves the rest to a person", async () => {
  const f = fixture({
    gates: [gate("ERROR")],
    issues: [problems([issue("workload/fd/tests/bbbbbbbb.txt")])],
    fixRounds: 2,
    fixNothing: true,
  });
  try {
    f.run_script("await publish(c);");
    const events = f.events();
    const fixes = events.filter(e => e.event === "sonar_fix");
    assert.equal(fixes.length, 2);
    assert.ok(fixes.every(e => e.result === "no_change"));
    const last = events.filter(e => e.event === "sonar_gate").at(-1);
    assert.equal(last?.result, "needs_human");
    assert.equal(last?.rounds, 2);
    assert.deepEqual(last?.crew_issues, ["ISSUE1"]);
  } finally { f.cleanup(); }
});

test("no fix rounds left leaves the issues to a person", async () => {
  const f = fixture({
    gates: [gate("ERROR")],
    issues: [problems([issue("workload/fd/tests/bbbbbbbb.txt")])],
    fixRounds: 0,
  });
  try {
    f.run_script("await publish(c);");
    assert.equal(f.events().filter(e => e.event === "sonar_fix").length, 0);
    assert.equal(f.tirion().length, 0);
    const last = f.events().filter(e => e.event === "sonar_gate").at(-1);
    assert.equal(last?.result, "needs_human");
    assert.deepEqual(last?.crew_issues, ["ISSUE1"]);
  } finally { f.cleanup(); }
});

test("issues only outside the crew's files need a person and no fix", async () => {
  const f = fixture({
    gates: [gate("ERROR")],
    issues: [problems([issue("workload/fd/tests/zzzzzzzz.txt"), issue("crates/ns-core/src/lib.rs", "ISSUE2")])],
    fixRounds: 2,
  });
  try {
    f.run_script("await publish(c);");
    const events = f.events();
    assert.equal(events.filter(e => e.event === "sonar_fix").length, 0);
    assert.equal(f.tirion().length, 0);
    const last = events.filter(e => e.event === "sonar_gate").at(-1);
    assert.equal(last?.result, "needs_human");
    assert.deepEqual(last?.crew_issues, []);
    assert.deepEqual(last?.other_issues, ["ISSUE1", "ISSUE2"]);
  } finally { f.cleanup(); }
});

test("the crew merges only the passing commit and only when asked", async () => {
  const f = fixture({ merge: "1" });
  try {
    f.run_script("await publish(c);");
    const merges = f.gh().filter(a => a[1] === "merge");
    assert.equal(merges.length, 1);
    assert.deepEqual(merges[0], ["pr", "merge", "12", "--merge", "--match-head-commit", f.commit]);
    assert.equal(f.events().filter(e => e.event === "sonar_merged").length, 1);
    assert.equal(f.state()?.result, "merged");
  } finally { f.cleanup(); }
});

// A failed combined check leaves the branch and its pull request for a person, whatever the gate says.
test("a failed combined check publishes and never merges, while a passing check still merges", async () => {
  const failed = fixture({ merge: "1" });
  try {
    failed.run_script("await publish(c, true);");
    const gates = failed.events().filter(e => e.event === "sonar_gate");
    assert.equal(gates.length, 1);
    assert.equal(gates[0].result, "needs_human");
    assert.match(String(gates[0].detail), /combined check did not pass/);
    assert.equal(remoteHead(failed.bare, failed.branch), failed.commit, "the branch is pushed");
    assert.ok(failed.gh().some(a => a[1] === "create"), "the pull request is opened");
    assert.deepEqual(failed.gh().filter(a => a[1] === "merge"), [], "no merge");
    assert.equal(failed.state()?.result, "needs_human");
    assert.equal(failed.tirion().length, 0, "no fix round runs");
    // The same rule holds on a resume of the same publication.
    failed.run_script("await publish(c, true);");
    assert.deepEqual(failed.gh().filter(a => a[1] === "merge"), []);
    assert.equal(failed.state()?.result, "needs_human");
  } finally { failed.cleanup(); }
  const passed = fixture({ merge: "1" });
  try {
    passed.run_script("await publish(c);");
    assert.equal(passed.state()?.result, "merged");
    assert.equal(passed.gh().filter(a => a[1] === "merge").length, 1);
  } finally { passed.cleanup(); }
});

// A ready gate recorded by an earlier run is not merged once the combined check has not passed.
test("a ready gate from an earlier run is not merged without a passing combined check", async () => {
  const f = fixture({ merge: "1" });
  try {
    writeFileSync(join(f.runDir, "sonar-fd.json"), JSON.stringify({ branch: f.branch, pr: 12, sha: f.commit, rounds: 0, phase: "done", result: "ready", gate: { sha: f.commit, status: "OK", conditions: [], crew: [], other: [] } }));
    f.run_script("await publish(c, true);");
    assert.deepEqual(f.gh().filter(a => a[1] === "merge"), []);
    assert.equal(f.state()?.result, "needs_human");
    assert.match(String(f.events().filter(e => e.event === "sonar_gate").at(-1)?.detail), /combined check did not pass/);
  } finally { f.cleanup(); }
});

test("a STOP written while the remote is read prevents the push and the merge", async () => {
  const f = fixture({ merge: "1" });
  let child: ChildProcess | undefined;
  try {
    child = f.start("await publish(c);", { NS_FAKE_REMOTE_READ_PAUSE_MS: "3000" });
    await waitFor(() => f.events().some(e => e.event === "pause"));
    writeFileSync(join(f.runDir, "STOP"), "a person stopped the shift\n");
    assert.equal(await exited(child), 0);
    child = undefined;
    assert.throws(() => remoteHead(f.bare, f.branch), "nothing was pushed after the stop");
    assert.deepEqual(f.gh(), [], "no pull request and no merge");
    assert.deepEqual(f.events().filter(e => e.event === "sonar_gate"), []);
  } finally {
    if (child && child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
    f.cleanup();
  }
});

test("a STOP written while the pull request is read prevents the pull request write and the merge", async () => {
  const f = fixture({ merge: "1" });
  try {
    f.run_script("await publish(c);", { STOP_ON_GH: join(f.runDir, "STOP") });
    assert.equal(remoteHead(f.bare, f.branch), f.commit, "the branch is pushed before the read");
    assert.deepEqual(f.gh().filter(a => a[1] === "create" || a[1] === "edit"), []);
    assert.deepEqual(f.gh().filter(a => a[1] === "merge"), []);
    assert.deepEqual(f.events().filter(e => e.event === "sonar_gate"), []);
  } finally { f.cleanup(); }
});

test("a drill the gate did not catch is recorded as missed and never merged", async () => {
  const file = "workload/fd/tests/bbbbbbbb.txt";
  // The gate is OK and reports nothing: the planted issue was not found, so the pull request
  // stays open even under NS_MERGE_ON_GATE=1.
  const f = fixture({ merge: "1", drill: { file, line: 2 } });
  try {
    f.run_script("await publish(c);");
    const missed = f.events().filter(e => e.event === "drill_missed");
    assert.equal(missed.length, 1);
    assert.equal(missed[0].target, "fd");
    assert.equal(missed[0].file, file);
    assert.equal(missed[0].line, 2);
    assert.equal(missed[0].rule, "rust:S1764");
    assert.equal(missed[0].gate_status, "OK");
    assert.equal(f.events().filter(e => e.event === "sonar_gate").at(-1)?.result, "drill_missed");
    assert.equal(f.state()?.result, "drill_missed");
    assert.equal(f.gh().filter(a => a[1] === "merge").length, 0);
    // A resume neither merges it nor reads the gate again.
    f.run_script("await publish(c);");
    assert.equal(f.gh().filter(a => a[1] === "merge").length, 0);
    assert.equal(f.events().filter(e => e.event === "sonar_gate").length, 1);
    assert.equal(f.events().filter(e => e.event === "drill_missed").length, 1);
  } finally { f.cleanup(); }
});

test("a drill the gate reported and a fix round corrected is merged", async () => {
  const file = "workload/fd/tests/bbbbbbbb.txt";
  const f = fixture({
    gates: [gate("ERROR"), gate("OK")],
    issues: [problems([issue(file)]), problems([])],
    fixRounds: 2,
    merge: "1",
    drill: { file, line: 2 },
  });
  try {
    f.run_script("await publish(c);");
    const events = f.events();
    assert.equal(events.filter(e => e.event === "drill_missed").length, 0);
    assert.equal(events.filter(e => e.event === "sonar_gate")[0]?.result, "fixing");
    assert.equal(events.filter(e => e.event === "sonar_fix").length, 1);
    assert.equal(events.filter(e => e.event === "sonar_gate").at(-1)?.result, "ready");
    assert.equal(f.gh().filter(a => a[1] === "merge").length, 1);
    assert.equal(f.state()?.result, "merged");
  } finally { f.cleanup(); }
});

test("a second publication does not repeat the gate, the fix or the merge", async () => {
  const f = fixture({ merge: "1" });
  try {
    f.run_script("await publish(c); await publish(c);");
    assert.equal(f.events().filter(e => e.event === "sonar_gate").length, 1);
    assert.equal(f.gh().filter(a => a[1] === "merge").length, 1);
  } finally { f.cleanup(); }
});

test("a kill after the fix round resumes without running the writer again", async () => {
  const f = fixture({
    gates: [gate("ERROR"), gate("OK")],
    issues: [problems([issue("workload/fd/tests/bbbbbbbb.txt")]), problems([])],
    fixRounds: 2,
  });
  let child: ReturnType<typeof spawn> | undefined;
  try {
    writeFileSync(join(f.root, "slow.json"), JSON.stringify({ pull_requests: [{ pullRequests: [{ ...prEntry("@head"), branch: f.branch }] }], project_status: [gate("ERROR")], issues: [problems([issue("workload/fd/tests/bbbbbbbb.txt")])] }));
    child = f.start("await publish(c);", { NS_FAKE_SONAR: join(f.root, "slow.json"), NS_FAKE_SONAR_FIX_PAUSE_MS: "30000" });
    const deadline = Date.now() + 60000;
    while (!f.events().some(e => e.event === "pause")) {
      if (Date.now() > deadline) throw new Error("timed out waiting for the fix round");
      await new Promise(resolvePromise => setTimeout(resolvePromise, 20));
    }
    child.kill("SIGKILL");
    await new Promise(resolvePromise => child!.once("close", resolvePromise));
    assert.equal(f.tirion().length, 1);
    // The fix commit is recorded and pushed, so the restarted gate reads it again.
    writeFileSync(f.sonarFile, JSON.stringify({ pull_requests: [{ pullRequests: [{ ...prEntry("@head"), branch: f.branch }] }], project_status: [gate("OK")], issues: [problems([])] }));
    f.run_script("await publish(c);");
    assert.equal(f.tirion().length, 1);
    assert.equal(f.events().filter(e => e.event === "sonar_fix").length, 1);
    assert.equal(f.events().filter(e => e.event === "sonar_gate").at(-1)?.result, "ready");
  } finally {
    if (child && child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
    f.cleanup();
  }
});

test("a malformed or oversized SonarQube response fails safely", async () => {
  for (const response of [{ status: 500, body: "boom" }, "<html>not json</html>", { status: 200, body: `{"pullRequests": "${"x".repeat(1000)}"}` }]) {
    const f = fixture({ pull: [response] });
    try {
      f.run_script("await publish(c);");
      const gate = f.events().find(e => e.event === "sonar_gate");
      assert.equal(gate?.result, "unavailable");
      assert.match(String(gate?.detail), /could not be read/);
      assert.equal(f.tirion().length, 0);
    } finally { f.cleanup(); }
  }
});

test("SonarQube settings are validated and belong to the run identity", () => {
  const root = mkdtempSync(join(tmpdir(), "sonar-config-"));
  try {
    const base = { NS_FAKE: "1", NS_RUN_ID: "sonar-config", NS_TMP_ROOT: root, NS_PUSH: "1", NS_INTEGRATE: "git", NS_INTEGRATION_REPO: root };
    const defaults = loadConfig({ ...base, NS_SONAR_PROJECT: "example" });
    assert.deepEqual(defaults.sonar, { project: "example", host: "https://sonarcloud.io", waitMinutes: 30, fixRounds: 2, mergeOnGate: false });
    assert.equal(loadConfig(base).sonar, undefined);
    assert.equal(loadConfig({ ...base, NS_SONAR_PROJECT: "example", NS_MERGE_ON_GATE: "1" }).sonar?.mergeOnGate, true);
    for (const bad of ["", "bad key", "x".repeat(201), "-x"]) assert.throws(() => loadConfig({ ...base, NS_SONAR_PROJECT: bad }), /NS_SONAR_PROJECT/);
    for (const bad of ["http://sonar.example", "https://sonar.example/path", "https://user:pw@sonar.example", "https://", "not a url", ""]) assert.throws(() => loadConfig({ ...base, NS_SONAR_PROJECT: "example", NS_SONAR_HOST: bad }), /NS_SONAR_HOST/);
    for (const bad of ["0", "-1", "1.5", "many", "1441"]) assert.throws(() => loadConfig({ ...base, NS_SONAR_PROJECT: "example", NS_SONAR_WAIT_MINUTES: bad }), /NS_SONAR_WAIT_MINUTES/);
    for (const bad of ["-1", "1.5", "many", "11"]) assert.throws(() => loadConfig({ ...base, NS_SONAR_PROJECT: "example", NS_SONAR_FIX_ROUNDS: bad }), /NS_SONAR_FIX_ROUNDS/);
    for (const bad of ["0", "true", "yes", ""]) assert.throws(() => loadConfig({ ...base, NS_SONAR_PROJECT: "example", NS_MERGE_ON_GATE: bad }), /NS_MERGE_ON_GATE/);
    assert.throws(() => loadConfig({ ...base, NS_PUSH: "0", NS_SONAR_PROJECT: "example" }), /requires NS_PUSH=1 and NS_INTEGRATE=git/);
    assert.throws(() => loadConfig({ ...base, NS_INTEGRATE: "", NS_SONAR_PROJECT: "example" }), /requires NS_PUSH=1 and NS_INTEGRATE=git/);
    assert.throws(() => loadConfig({ ...base, NS_SONAR_HOST: "https://sonar.example" }), /NS_SONAR_PROJECT is required/);
    const later = loadConfig({ ...base, NS_SONAR_PROJECT: "example", NS_SONAR_FIX_ROUNDS: "3" });
    assert.notDeepEqual(defaults.sonar, later.sonar);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test("SonarQube responses are parsed as data with caps", () => {
  const list = parsePullRequests(JSON.stringify({ pullRequests: [{ key: "7", branch: "crew/x", commit: { sha: "a".repeat(40) }, analysisDate: "2026-01-01T00:00:00+0000", status: { qualityGateStatus: "OK" } }] }));
  assert.deepEqual(list, [{ number: 7, branch: "crew/x", sha: "a".repeat(40), analyzed: true, gate: "OK" }]);
  assert.throws(() => parsePullRequests("not json"), /Malformed SonarQube response/);
  assert.throws(() => parsePullRequests(JSON.stringify({ pullRequests: [{ key: "abc", branch: "b" }] })), /Malformed SonarQube pull request key/);
  assert.throws(() => parsePullRequests(JSON.stringify({ pullRequests: [{ key: "1", branch: "b", commit: { sha: "zzz" } }] })), /commit sha/);
  const status = parseGateStatus(JSON.stringify({ projectStatus: { status: "ERROR", conditions: [{ metricKey: "new_coverage", status: "ERROR", comparator: "<", errorThreshold: "80", actualValue: "41.5" }, { metricKey: "bugs", status: "OK" }] } }));
  assert.deepEqual(status, { status: "ERROR", conditions: ["new_coverage: 41.5 < 80 (ERROR)"] });
  assert.throws(() => parseGateStatus(JSON.stringify({ projectStatus: { status: "lowercase" } })), /quality gate status/);
  const found = parseIssues(JSON.stringify({ total: 1, issues: [issue("workload/fd/tests/a.rs")] }));
  assert.equal(found.total, 1);
  assert.equal(found.list[0].path, "workload/fd/tests/a.rs");
  for (const component of ["nopath", "example:", "example:/abs", "example:../up", "example:a/../b"]) {
    assert.throws(() => parseIssues(JSON.stringify({ issues: [{ ...issue("x"), key: "K1", component }] })), /issue component/);
  }
  assert.throws(() => parseIssues(JSON.stringify({ issues: [{ ...issue("x"), key: "bad key!" }] })), /issue key/);
  assert.throws(() => parseIssues(JSON.stringify({ issues: [{ ...issue("x"), key: "K1", line: -2 }] })), /issue line/);
  assert.equal(classifyIssues(found.list, new Set(["workload/fd/tests/a.rs"]), "workload/fd").crew.length, 1);
  assert.equal(classifyIssues(found.list, new Set(["workload/fd/tests/b.rs"]), "workload/fd").other.length, 1);
});

function exited(child: ChildProcess): Promise<number | null> {
  return new Promise((resolvePromise, reject) => { child.once("error", reject); child.once("close", (code: number | null) => resolvePromise(code)); });
}

async function waitFor(predicate: () => boolean, ms = 20000): Promise<void> {
  const deadline = Date.now() + ms;
  while (Date.now() < deadline) {
    if (predicate()) return;
    await new Promise(resolvePromise => setTimeout(resolvePromise, 50));
  }
  throw new Error("timed out waiting for the crew");
}

function remoteHead(bare: string, branch: string): string {
  return execFileSync("/usr/bin/git", ["rev-parse", "--verify", `refs/heads/${branch}`], { cwd: bare, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
}

// A STOP written while a fix round runs must reach no commit, no push and no merge.
test("a STOP written during a fix round prevents the fix commit, the push and the merge", async () => {
  const f = fixture({
    gates: [gate("ERROR"), gate("OK")],
    issues: [problems([issue("workload/fd/tests/bbbbbbbb.txt")]), problems([])],
    fixRounds: 2, merge: "1",
  });
  try {
    assert.equal(await exited(f.start("await publish(c);", { STOP_DURING_FIX: join(f.runDir, "STOP") })), 0);
    const events = f.events();
    assert.ok(!f.git("log", "--format=%s").includes("Fix SonarQube issues"), "no fix commit");
    assert.deepEqual(events.filter(e => e.event === "sonar_fix" && e.result === "committed"), []);
    assert.equal(remoteHead(f.bare, f.branch), f.commit, "nothing was pushed after the stop");
    assert.ok(!f.gh().some(a => a[1] === "merge"), "no merge");
    assert.notEqual(f.state()?.result, "merged");
  } finally { f.cleanup(); }
});

// A STOP written during the gate wait ends the wait and merges nothing.
test("a STOP written during the gate wait prevents the merge", async () => {
  const f = fixture({ pull: [prEntry("0".repeat(40))], merge: "1" });
  try {
    const started = Date.now();
    const child = f.start("await publish(c);", { NS_FAKE_SONAR_WAIT_MS: "10000" });
    await waitFor(() => f.events().some(e => e.event === "pushed"));
    await new Promise(resolvePromise => setTimeout(resolvePromise, 300));
    writeFileSync(join(f.runDir, "STOP"), "a person stopped the shift\n");
    assert.equal(await exited(child), 0);
    assert.ok(Date.now() - started < 8000, "the wait ends at the stop, not at its deadline");
    assert.deepEqual(f.events().filter(e => e.event === "sonar_gate"), [], "nothing is recorded after the stop");
    assert.ok(!f.gh().some(a => a[1] === "merge"), "no merge");
    assert.equal(remoteHead(f.bare, f.branch), f.commit);
    assert.notEqual(f.state()?.result, "merged");
  } finally { f.cleanup(); }
});

test("the scripted SonarQube server rejects unknown endpoints and placeholders", async () => {
  const body = (sha: string) => JSON.stringify({ pull_requests: [{ pullRequests: [{ key: "1", branch: "b", commit: { sha } }] }] });
  const settings = { project: "example", host: "https://sonar.example", waitMinutes: 1, fixRounds: 0, mergeOnGate: false };
  const client = sonarClient(settings, scriptedFetch(parseScript(body("b".repeat(40)))));
  assert.deepEqual(await client.pullRequest(1), { number: 1, branch: "b", sha: "b".repeat(40), analyzed: false, gate: "" });
  await assert.rejects(() => client.qualityGate(1), /no project_status response/);
  await assert.rejects(() => scriptedFetch(parseScript("{}"))("https://sonar.example/api/other"), /Unknown SonarQube endpoint/);
  const placeholder = scriptedFetch(parseScript(body("@head")));
  await assert.rejects(() => placeholder("https://sonar.example/api/project_pull_requests/list"), /unknown placeholder/);
  const injected = scriptedFetch(parseScript(body("@head")), () => "b".repeat(40));
  assert.equal(parsePullRequests((await injected("https://sonar.example/api/project_pull_requests/list")).text)[0].sha, "b".repeat(40));
  assert.throws(() => parseScript("[]"), /fake script/);
});
