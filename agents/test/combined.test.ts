import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { loadConfig } from "../src/config.js";
import { combine } from "../src/crew.js";

function fixture() {
  const root = mkdtempSync(join(tmpdir(), "crew-combine-"));
  const repo = join(root, "repo"); const run = `combine-${process.pid}-${Date.now()}`;
  const dir = resolve("runs", run);
  mkdirSync(join(repo, "workload", "fd"), { recursive: true });
  const git = (...args: string[]) => execFileSync("git", args, { cwd: repo, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  writeFileSync(join(repo, "workload", "fd", "tests.rs"), "base\n");
  git("init", "-q", "-b", "main"); git("add", ".");
  git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", "base");
  const config = loadConfig({ NS_FAKE: "1", NS_RUN_ID: run, NS_TMP_ROOT: root, NS_INTEGRATE: "git", NS_INTEGRATION_REPO: repo });
  mkdirSync(join(dir, "actions"), { recursive: true });
  function source(id: string, content: string): string {
    git("switch", "-q", "-c", `task-${id}`, "main");
    writeFileSync(join(repo, "workload", "fd", "tests.rs"), content);
    git("add", "."); git("-c", "user.name=Test", "-c", "user.email=test@localhost", "commit", "-qm", `Kill mutant: ${id}\n\nVerdict: Killed\nreview: passed\nModel: fake\nTirion-Session: session\nMutant: ${id}`);
    return git("rev-parse", "HEAD");
  }
  return { root, repo, run, dir, git, config, source, cleanup: () => { rmSync(root, { recursive: true, force: true }); rmSync(dir, { recursive: true, force: true }); } };
}

test("combined branch keeps simultaneous appended blocks whole and rejects modifications", async () => {
  const f = fixture();
  try {
    const one = f.source("one", "base\n#[test]\nfn one() {\n  first();\n}\n");
    await combine(f.config, "one", one);
    const two = f.source("two", "base\n#[test]\nfn two() {\n  second();\n}\n");
    await combine(f.config, "two", two);
    assert.equal(readFileSync(join(f.repo, "workload", "fd", "tests.rs"), "utf8"), "base\n#[test]\nfn one() {\n  first();\n}\n#[test]\nfn two() {\n  second();\n}\n");
    const bad = f.source("bad", "changed\n");
    await combine(f.config, "bad", bad);
    assert.equal(f.git("rev-list", "--count", "main..HEAD"), "2");
    const events = readFileSync(join(f.dir, "events.jsonl"), "utf8");
    assert.match(events, /combine_conflict/); assert.match(events, /tests.rs/);
    await combine(f.config, "two", two);
    assert.equal(f.git("rev-list", "--count", `main..crew/${f.run}/all-fd`), "2");
  } finally { f.cleanup(); }
});

test("combined branches are isolated by target without pushing", async () => {
  const f = fixture();
  try {
    const target = (name: string) => ({ name, workload: f.repo, path: "workload/fd", outcomes: "", seedTarget: "" });
    const first = f.source("alpha", "base\nalpha\n");
    await combine({ ...f.config, activeTarget: target("alpha") }, "alpha", first);
    const second = f.source("beta", "base\nbeta\n");
    await combine({ ...f.config, activeTarget: target("beta") }, "beta", second);
    assert.match(f.git("show", `crew/${f.run}/all-alpha:workload/fd/tests.rs`), /alpha/);
    assert.match(f.git("show", `crew/${f.run}/all-beta:workload/fd/tests.rs`), /beta/);
    assert.equal(f.git("remote"), "");
  } finally { f.cleanup(); }
});

test("combined publication recovers SIGKILL before push and before PR creation", async () => {
  const f = fixture();
  const children: Array<ReturnType<typeof spawn>> = [];
  try {
    const bare = join(f.root, "remote.git"); execFileSync("git", ["init", "--bare", "-q", bare]); f.git("remote", "add", "origin", bare);
    const source = f.source("crash", "base\nnew test\n");
    const bin = join(f.root, "bin"); mkdirSync(bin);
    const calls = join(f.root, "calls"); const gate = join(f.root, "gate"); const pid = join(f.root, "gh-pid"); const pr = join(f.root, "pr");
    const gh = join(bin, "gh");
    writeFileSync(gh, `#!${process.execPath}\nconst fs=require('node:fs'),a=process.argv.slice(2);fs.appendFileSync(${JSON.stringify(calls)},JSON.stringify(a)+'\\n');if(a[1]==='list'&&!fs.existsSync(${JSON.stringify(gate)})){fs.writeFileSync(${JSON.stringify(gate)},'1');fs.writeFileSync(${JSON.stringify(pid)},String(process.pid));setTimeout(()=>console.log('[]'),30000)}else if(a[1]==='list')console.log(fs.existsSync(${JSON.stringify(pr)})?'[{"url":"local-pr"}]':'[]');else if(a[1]==='create'){fs.writeFileSync(${JSON.stringify(pr)},'1');console.log('local-pr')}\n`); chmodSync(gh, 0o700);
    const imports = `import {combine,publish} from ${JSON.stringify(new URL("../src/crew.js", import.meta.url).href)};import {loadConfig} from ${JSON.stringify(new URL("../src/config.js", import.meta.url).href)};const c=loadConfig({NS_FAKE:'1',NS_RUN_ID:${JSON.stringify(f.run)},NS_TMP_ROOT:${JSON.stringify(f.root)},NS_INTEGRATE:'git',NS_INTEGRATION_REPO:${JSON.stringify(f.repo)},NS_PUSH:'1'});`;
    const env = { ...process.env, PATH: `${bin}:${process.env.PATH}` };
    const start = (script: string) => { const child = spawn(process.execPath, ["--input-type=module", "-e", imports + script], { cwd: process.cwd(), env, stdio: "ignore" }); children.push(child); return child; };
    const waitFor = async (predicate: () => boolean) => { const deadline = Date.now() + 20000; while (!predicate()) { if (Date.now() > deadline) throw new Error("timeout waiting for crash point"); await new Promise(r => setTimeout(r, 20)); } };
    const first = start(`await combine({...c,push:false},'crash',${JSON.stringify(source)});setInterval(()=>{},1000);`);
    const action = join(f.dir, "actions", "crash-combine.json");
    await waitFor(() => existsSync(action) && !!JSON.parse(readFileSync(action, "utf8")).result);
    first.kill("SIGKILL"); await new Promise(r => first.once("close", r));
    const branch = `crew/${f.run}/all-fd`; const commit = f.git("rev-parse", branch);
    const second = start("await publish(c);");
    await waitFor(() => existsSync(pid));
    assert.equal(execFileSync("git", ["--git-dir", bare, "rev-parse", branch], { encoding: "utf8" }).trim(), commit);
    second.kill("SIGKILL"); process.kill(Number(readFileSync(pid, "utf8")), "SIGKILL"); await new Promise(r => second.once("close", r));
    execFileSync(process.execPath, ["--input-type=module", "-e", imports + "await publish(c);"], { cwd: process.cwd(), env, stdio: "pipe" });
    assert.equal(f.git("rev-parse", branch), commit);
    assert.equal(f.git("rev-list", "--count", `main..${branch}`), "1");
    const commands = readFileSync(calls, "utf8").trim().split("\n").map(line => JSON.parse(line) as string[]);
    assert.equal(commands.filter(a => a[1] === "create").length, 1);
    assert.equal(readFileSync(join(f.dir, "events.jsonl"), "utf8").split('"event":"pushed"').length - 1, 1);
  } finally { for (const child of children) if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL"); f.cleanup(); }
});

test("combined publication batches, retries and uses one PR", () => {
  const f = fixture();
  try {
    const bare = join(f.root, "remote.git");
    execFileSync("git", ["init", "--bare", "-q", bare]);
    const bin = join(f.root, "bin"); mkdirSync(bin);
    const calls = join(f.root, "calls.jsonl"); const pr = join(f.root, "pr");
    const gh = join(bin, "gh");
    writeFileSync(gh, `#!${process.execPath}\nconst fs=require('node:fs');const a=process.argv.slice(2);fs.appendFileSync(${JSON.stringify(calls)},JSON.stringify(a)+'\\n');if(a[1]==='list') console.log(fs.existsSync(${JSON.stringify(pr)})?'[{"url":"local-pr"}]':'[]');if(a[1]==='create'){fs.writeFileSync(${JSON.stringify(pr)},'1');console.log('local-pr')}\n`); chmodSync(gh, 0o700);
    const script = `import {combine,publish} from ${JSON.stringify(new URL("../src/crew.js", import.meta.url).href)};\nimport {loadConfig} from ${JSON.stringify(new URL("../src/config.js", import.meta.url).href)};\nimport {execFileSync} from 'node:child_process';\nimport {writeFileSync} from 'node:fs';\nconst repo=${JSON.stringify(f.repo)},run=${JSON.stringify(f.run)},root=${JSON.stringify(f.root)};\nconst c=loadConfig({NS_FAKE:'1',NS_RUN_ID:run,NS_TMP_ROOT:root,NS_INTEGRATE:'git',NS_INTEGRATION_REPO:repo,NS_PUSH:'1'});\nconst g=(...a)=>execFileSync('git',a,{cwd:repo,stdio:'ignore'});\nfor(let i=1;i<=20;i++){g('switch','-q','-c','source-'+i,'main');writeFileSync(repo+'/workload/fd/test'+i+'.rs','test '+i+'\\n');g('add','.');g('-c','user.name=Test','-c','user.email=test@localhost','commit','-qm','Kill mutant: m'+i);const source=execFileSync('git',['rev-parse','HEAD'],{cwd:repo,encoding:'utf8'}).trim();await combine(c,'p'+i,source);if(i===10){g('remote','add','origin',${JSON.stringify(bare)});await publish(c);}}\ng('switch','-q','-c','source-21','main');writeFileSync(repo+'/workload/fd/test21.rs','test 21\\n');g('add','.');g('-c','user.name=Test','-c','user.email=test@localhost','commit','-qm','Kill mutant: m21');const last=execFileSync('git',['rev-parse','HEAD'],{cwd:repo,encoding:'utf8'}).trim();await combine(c,'p21',last);await publish(c);`;
    execFileSync(process.execPath, ["--input-type=module", "-e", script], { cwd: process.cwd(), env: { ...process.env, PATH: `${bin}:${process.env.PATH}` }, stdio: "pipe", timeout: 120000 });
    const branch = `crew/${f.run}/all-fd`;
    assert.equal(f.git("rev-list", "--count", `main..${branch}`), "21");
    assert.equal(execFileSync("git", ["--git-dir", bare, "rev-parse", branch], { encoding: "utf8" }).trim(), f.git("rev-parse", branch));
    const commands = readFileSync(calls, "utf8").trim().split("\n").map(line => JSON.parse(line) as string[]);
    assert.equal(commands.filter(a => a[1] === "create").length, 1);
    assert.match(commands.find(a => a[1] === "create")!.join(" "), /10 tests written by a machine/);
    const edits = commands.filter(a => a[1] === "edit");
    assert.equal(edits.length, 2);
    assert.match(edits[0].join(" "), /20 tests written by a machine/);
    assert.match(edits[1].join(" "), /21 tests written by a machine/);
    assert.match(readFileSync(join(f.dir, "events.jsonl"), "utf8"), /push_failed/);
    assert.ok(existsSync(pr));
  } finally { f.cleanup(); }
});
