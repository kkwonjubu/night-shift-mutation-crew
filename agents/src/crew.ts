import { createHash } from "node:crypto";
import { spawn } from "node:child_process";
import { closeSync, cpSync, existsSync, fsyncSync, mkdirSync, openSync, readFileSync, readdirSync, realpathSync, renameSync, truncateSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { AgentWorkflowRunner, defineWorkflow, inputStep, outputStep, tool, toolStep, ToolRegistry, OmegaRuntime, runAgent, createProviderFromModel, FileWorkflowRunStore, workflowRunStoreToolJournal, type AgentWorkflowCheckpoint } from "@future-agi/omega-core";
import { loadConfig, type Config } from "./config.js";
import { log } from "./log.js";

const hash = (value: string) => createHash("sha256").update(value).digest("hex");
function atomic(file: string, value: unknown): void {
  mkdirSync(dirname(file), { recursive: true });
  const temp = `${file}.tmp`;
  const fd = openSync(temp, "w", 0o600);
  try { writeFileSync(fd, JSON.stringify(value)); fsyncSync(fd); } finally { closeSync(fd); }
  renameSync(temp, file);
}
function read<T>(file: string): T | undefined {
  return existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) as T : undefined;
}
function inside(parent: string, child: string): boolean {
  const r = relative(parent, child);
  return r === "" || (r !== ".." && !r.startsWith(`..${sep}`) && !isAbsolute(r));
}
class OperationError extends Error {
  constructor(readonly reason: string) { super(reason); }
}
function reason(error: unknown): string { return error instanceof OperationError ? error.reason : "operation failed"; }
async function command(bin: string, args: string[], cwd: string, timeoutMs: number, env = process.env): Promise<string> {
  return new Promise((resolvePromise, reject) => {
    const child = spawn(bin, args, { cwd, env, stdio: ["ignore", "pipe", "pipe"] });
    let stdout = "";
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", (chunk: string) => { stdout += chunk; if (stdout.length > 4_000_000) child.kill("SIGKILL"); });
    child.stderr.resume(); // Never persist arbitrary child diagnostics or credentials.
    let timedOut = false;
    const timer = setTimeout(() => { timedOut = true; child.kill("SIGKILL"); }, timeoutMs);
    child.on("error", () => { clearTimeout(timer); reject(new OperationError("command could not start")); });
    child.on("close", (code, signal) => {
      clearTimeout(timer);
      if (code === 0 && !timedOut) resolvePromise(stdout);
      else reject(new OperationError(timedOut ? "command timed out" : code !== null ? `command exit ${code}` : `command stopped by ${signal ?? "unknown signal"}`));
    });
  });
}
function variant(value: unknown, allowed: readonly string[]): string {
  const v = typeof value === "string" ? value : value && typeof value === "object" && !Array.isArray(value)
    ? ((value as Record<string, unknown>).verdict ?? (value as Record<string, unknown>).status ?? Object.keys(value)[0]) : undefined;
  if (typeof v !== "string" || !allowed.includes(v)) throw new Error("Unexpected ns response");
  return v;
}
async function model(c: Config, role: "supervisor" | "verifier", prompt: string): Promise<string> {
  if (c.fake) return role === "supervisor" ? `Assert the observable behavior changed by ${prompt}.` : JSON.stringify({ flagged: !!c.fakeFlagMutant && prompt.startsWith(`Mutant: ${c.fakeFlagMutant}\n`) });
  const key = process.env.OMEGA_OPENROUTER_API_KEY;
  if (!key) throw new Error("Missing OMEGA_OPENROUTER_API_KEY");
  const route = `openrouter:${c.reviewModel}`;
  const provider = createProviderFromModel(route, { apiKey: key });
  const result = await runAgent({ name: role, model: provider.id, tools: [], instructions: role === "supervisor"
    ? "Write a short test brief explaining the mutation and the user-visible behavior to assert. Do not suggest checking source code."
    : "Review the test diff critically. Flag tests that inspect source, lack meaningful user-visible assertions, or are nondeterministic. Reply only as JSON: {\"flagged\":true} or {\"flagged\":false}." }, prompt,
    { providers: [provider], maxTurns: 1, autoTracing: false, run: { signal: AbortSignal.timeout(c.timeoutMs) }, spendBudget: { maxRunTokens: c.maxModelTokens, reserveOutputTokens: 1024 } });
  if (result.outputTruncation || result.truncated || typeof result.content !== "string" || !result.content.trim()) throw new Error("Incomplete model response");
  return result.content;
}
interface TaskState { brief?: string; verdict1?: string; verdict2?: string; flagged1?: boolean; flagged2?: boolean; writerFailed1?: boolean; writerFailed2?: boolean; }
function stateFile(c: Config, id: string): string { return join(c.runDir, "tasks", id, "state.json"); }
function state(c: Config, id: string): TaskState { return read<TaskState>(stateFile(c, id)) ?? {}; }
function save(c: Config, id: string, patch: Partial<TaskState>): void { atomic(stateFile(c, id), { ...state(c, id), ...patch }); }
function checkReview(text: string): boolean {
  const parsed: unknown = JSON.parse(text);
  if (!parsed || typeof parsed !== "object" || typeof (parsed as { flagged?: unknown }).flagged !== "boolean") throw new Error("Invalid review");
  return (parsed as { flagged: boolean }).flagged;
}
function accepted(c: Config, name: string): void {
  const key = `mutant:${hash(name)}`;
  const file = join(c.runDir, "accepted.jsonl");
  const action = join(c.runDir, "actions", `${hash(name)}.json`);
  if (!existsSync(action)) atomic(action, { key, mutant: name, action: "integrate" });
  let content = existsSync(file) ? readFileSync(file, "utf8") : "";
  // A killed append can leave a partial last record. Never tolerate corruption in earlier records.
  if (content && !content.endsWith("\n")) {
    const end = content.lastIndexOf("\n") + 1;
    truncateSync(file, Buffer.byteLength(content.slice(0, end)));
    content = content.slice(0, end);
  }
  const records = content.trim() ? content.trimEnd().split("\n").map(line => JSON.parse(line) as { key: string }) : [];
  if (records.some(record => record.key === key)) return;
  const fd = openSync(file, "a", 0o600);
  try { writeFileSync(fd, JSON.stringify({ key, mutant: name, action: "integrate" }) + "\n"); fsyncSync(fd); } finally { closeSync(fd); }
}
function validateLinks(root: string, dir = root): void {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isSymbolicLink()) {
      // Reject dangling links and links escaping the copy, including multi-hop links.
      if (!inside(root, realpathSync(path))) throw new Error("Work copy contains an escaping symlink");
    } else if (entry.isDirectory()) validateLinks(root, path);
  }
}
async function workdir(c: Config, id: string, attempt: number): Promise<string> {
  const dir = join(c.tmpRoot, c.runId, id, `attempt-${attempt}`);
  if (existsSync(dir)) throw new Error("Work copy already exists; refusing unsafe repetition");
  mkdirSync(dirname(dir), { recursive: true });
  if (!inside(realpathSync(c.tmpRoot), realpathSync(dirname(dir))) || inside(realpathSync(resolve("..")), realpathSync(dirname(dir)))) throw new Error("Unsafe work copy parent");
  cpSync(c.workload, dir, { recursive: true, errorOnExist: true, verbatimSymlinks: true });
  validateLinks(realpathSync(dir));
  await command("git", ["init", "-q"], dir, c.timeoutMs);
  await command("git", ["add", "-A"], dir, c.timeoutMs);
  await command("git", ["-c", "user.name=NightShift", "-c", "user.email=agent@localhost", "commit", "-qm", "pristine", "--allow-empty"], dir, c.timeoutMs);
  return dir;
}
async function writeAttempt(c: Config, id: string, name: string, attempt: number): Promise<void> {
  if (attempt === 2 && state(c, id).verdict1 === "Killed") { log(c.runDir, "writer", id, "skipped", "primary killed; no second model"); return; }
  const dir = await workdir(c, id, attempt);
  if (c.fake) {
    if (c.fakePauseMs && name === "fake-mutant-2" && attempt === 1) {
      log(c.runDir, "writer", id, "pause", "fake writer waiting before mutation");
      await new Promise(resolvePromise => setTimeout(resolvePromise, c.fakePauseMs));
    }
    writeFileSync(join(dir, "tests", "night_shift_fake.rs"), "#[test]\nfn fake_behavior() { assert_eq!(2 + 2, 4); }\n");
    return;
  }
  const brief = state(c, id).brief;
  if (!brief) throw new Error("Missing brief");
  const env: NodeJS.ProcessEnv = { ...process.env, TIRION_HOME: c.tirionHome, TIRION_CODEX_CLIENT_VERSION: "0.177.4" };
  delete env.OMEGA_OPENROUTER_API_KEY;
  JSON.parse(await command(c.tirion, ["--prompt", brief, "--format", "result-json", "--mode", "build", "--no-subagents", "--build-provider-profile", c.profile, "--build-base-model", attempt === 1 ? c.primary : c.second, "--reasoning-effort", "high", "--allow-network=deny"], dir, c.timeoutMs, env));
}
async function verify(c: Config, id: string, name: string, attempt: 1 | 2): Promise<void> {
  if (attempt === 2 && state(c, id).verdict1 === "Killed") { log(c.runDir, "verifier", id, "skipped", "primary killed; no second verdict"); return; }
  let verdict: string;
  let flagged = true;
  const writerFailed = attempt === 1 ? state(c, id).writerFailed1 : state(c, id).writerFailed2;
  if (writerFailed) verdict = "Error";
  else if (c.fake) verdict = name === "fake-mutant-2" && attempt === 1 ? "Survived" : "Killed";
  else {
    const dir = join(c.tmpRoot, c.runId, id, `attempt-${attempt}`);
    const out = join(c.tmpRoot, c.runId, id, `judge-${attempt}`);
    mkdirSync(out, { recursive: true });
    try { verdict = variant(JSON.parse(await command(c.ns, ["judge", "--workdir", dir, "--mutant", name, "--out", out], dir, c.timeoutMs)), ["Killed", "Survived", "TestsFail", "ScopeBad", "NoChange", "Timeout", "Error"]); }
    catch (error) { log(c.runDir, "verifier", id, "judge_failed", reason(error)); verdict = "Error"; }
  }
  if (verdict === "Killed") {
    let diff = "fake user-visible behavior test";
    if (!c.fake) {
      const dir = join(c.tmpRoot, c.runId, id, `attempt-${attempt}`);
      await command("git", ["add", "-N", "."], dir, c.timeoutMs);
      diff = await command("git", ["diff", "--no-ext-diff", "HEAD", "--"], dir, c.timeoutMs);
      if (!diff.trim()) throw new Error("Killed verdict without a diff");
    }
    flagged = checkReview(await model(c, "verifier", `Mutant: ${name}\nTest diff:\n${diff}`));
  }
  save(c, id, attempt === 1 ? { verdict1: verdict, flagged1: flagged } : { verdict2: verdict, flagged2: flagged });
  log(c.runDir, "verifier", id, "verdict", `${verdict}; review ${verdict === "Killed" ? (flagged ? "flagged" : "passed") : "not run"}`);
}

interface Stage { id: string; agent: string; repeatable: boolean; run: () => Promise<void>; }
// A worker owns each non-repeatable operation independently of the workflow process. Its
// exclusive claim is never stolen: an independently killed worker is an uncertain result.
async function detached(c: Config, id: string, name: string, stage: string): Promise<void> {
  const dir = join(c.runDir, "workers", id, stage);
  const claim = join(dir, "claim.json");
  const result = join(dir, "result.json");
  mkdirSync(dir, { recursive: true });
  if (!existsSync(result) && !existsSync(claim)) {
    const child = spawn(process.execPath, [fileURLToPath(import.meta.url), "--worker", id, name, stage], { detached: true, stdio: "ignore", env: process.env });
    child.unref();
  }
  const deadline = Date.now() + c.timeoutMs * 4;
  while (Date.now() < deadline) {
    const done = read<{ ok: boolean }>(result);
    if (done) { if (!done.ok) throw new Error("Worker failed"); return; }
    let owner: { pid: number } | undefined;
    try { owner = read<{ pid: number }>(claim); } catch { /* claim creation may still be in progress */ }
    if (owner?.pid) {
      try { process.kill(owner.pid, 0); } catch {
        if (existsSync(result)) continue;
        throw new Error("Worker stopped with an uncertain outcome");
      }
    }
    await new Promise(resolvePromise => setTimeout(resolvePromise, 50));
  }
  throw new Error("Worker did not finish in time");
}
async function worker(c: Config, id: string, name: string, stageId: string): Promise<void> {
  if (id !== hash(name)) throw new Error("Invalid worker task");
  const stage = taskStages(c, id, name).find(s => s.id === stageId && !s.repeatable);
  if (!stage) throw new Error("Invalid worker stage");
  const dir = join(c.runDir, "workers", id, stageId);
  mkdirSync(dir, { recursive: true });
  let fd: number;
  try { fd = openSync(join(dir, "claim.json"), "wx", 0o600); }
  catch (error) { if ((error as NodeJS.ErrnoException).code === "EEXIST") return; throw error; }
  try { writeFileSync(fd, JSON.stringify({ pid: process.pid })); fsyncSync(fd); } finally { closeSync(fd); }
  try { await stage.run(); atomic(join(dir, "result.json"), { ok: true }); }
  catch (error) { log(c.runDir, stage.agent, id, "failed", `${stageId}: ${reason(error)}`); atomic(join(dir, "result.json"), { ok: false }); }
}
async function flow(c: Config, id: string, stages: Stage[], name?: string): Promise<void> {
  const dir = join(c.runDir, "flows", id);
  mkdirSync(dir, { recursive: true });
  const checkpointFile = join(dir, "checkpoint.json");
  const checkpoint = read<AgentWorkflowCheckpoint>(checkpointFile);
  if (checkpoint?.phase === "finished") return;
  if (checkpoint) log(c.runDir, "supervisor", id, "resume", `checkpoint ${checkpoint.phase}; ${checkpoint.completedNodeIds.length} completed nodes retained`);
  const tools = stages.map(stage => tool({
    name: stage.id, description: `Night shift ${stage.agent} step`, inputSchema: {},
    annotations: { idempotent: true },
    execute: async () => {
      log(c.runDir, stage.agent, id, "started", stage.id);
      try {
        if (!stage.repeatable && name) await detached(c, id, name, stage.id);
        else await stage.run();
        log(c.runDir, stage.agent, id, "finished", stage.id);
      }
      catch { log(c.runDir, stage.agent, id, "failed", stage.id); throw new Error("Stage failed"); }
      return { completed: true };
    },
  }));
  const graph = defineWorkflow({ name: `night-${id}`, steps: [inputStep("input"), ...tools.map((t, index) => toolStep(stages[index].id, t, { arguments: {} })), outputStep("output")] }).workflow;
  const registry = new ToolRegistry();
  for (const t of tools) registry.register(t);
  const store = new FileWorkflowRunStore(join(dir, "store.json"));
  const runner = new AgentWorkflowRunner({ runtime: new OmegaRuntime({ tools: registry, autoTracing: false }),
    journal: workflowRunStoreToolJournal(store, `${c.runId}-${id}`), durability: "sync",
    onCheckpoint: cp => atomic(checkpointFile, cp) });
  const input = { input: {} };
  const result = checkpoint ? await runner.resume(graph, input, { checkpoint }) : await runner.run(graph, input);
  if (result.status !== "succeeded") {
    log(c.runDir, "supervisor", id, "failed", `workflow ${result.status}; inspect journal before recovery`);
    throw new Error(`Workflow ${id} ${result.status}`);
  }
}
interface SurvivorList { compiled: string[]; }
async function discover(c: Config): Promise<void> {
  const file = join(c.runDir, "survivors.json");
  if (existsSync(file)) return;
  const raw: unknown = c.fake ? ["fake-mutant-1", "fake-mutant-2", "fake-mutant-3", "fake-not-compiled", "fake-suspect-cfg", "fake-unknown"] : JSON.parse(await command(c.ns, ["survivors", "--outcomes", c.outcomes], process.cwd(), c.timeoutMs));
  if (!Array.isArray(raw)) throw new Error("Survivors must be a JSON list");
  const names = raw.map(item => typeof item === "string" ? item : item && typeof item === "object" ? (item as { name?: unknown }).name : undefined);
  if (names.some(name => typeof name !== "string" || !name)) throw new Error("Survivor has no name");
  const compiled: string[] = [];
  for (const name of [...new Set(names as string[])]) {
    const result = c.fake ? ({ "fake-not-compiled": "NotCompiled", "fake-suspect-cfg": "SuspectCfg", "fake-unknown": "Unknown" } as Record<string, string>)[name] ?? "Compiled" : variant(JSON.parse(await command(c.ns, ["probe", "--workdir", c.workload, "--outcomes", c.outcomes, "--mutant", name], process.cwd(), c.timeoutMs)), ["Compiled", "NotCompiled", "SuspectCfg", "Unknown"]);
    const id = hash(name);
    log(c.runDir, "supervisor", id, "probe", result === "NotCompiled" || result === "SuspectCfg" ? `${result}: cannot be verified on this platform` : result);
    if (result === "Compiled") compiled.push(name);
  }
  atomic(file, { compiled } satisfies SurvivorList);
}
async function safeWrite(c: Config, id: string, name: string, attempt: 1 | 2): Promise<void> {
  try { await writeAttempt(c, id, name, attempt); }
  catch (error) {
    save(c, id, attempt === 1 ? { writerFailed1: true } : { writerFailed2: true });
    log(c.runDir, "writer", id, "failed", `attempt ${attempt}: ${reason(error)}; verifier will record Error`);
  }
}
async function writerAgent(c: Config, id: string, name: string, attempt: 1 | 2): Promise<void> {
  // Routing is deterministic: Tirion, rather than this local provider, writes the test.
  const writerTool = tool({ name: "write_test", description: "Create the task copy and run the configured test writer", inputSchema: {},
    execute: async () => { await safeWrite(c, id, name, attempt); return { completed: true }; } });
  const provider = { id: "writer-dispatch", supports: ["text" as const],
    generate: async () => ({ content: "", toolCalls: [{ id: "write", name: "write_test", arguments: {} }] }) };
  const result = await runAgent({ name: "writer", model: provider.id, instructions: "Call the test writer once.", tools: [writerTool], toolUseBehavior: "stop_on_first_tool" },
    "Write the test for this attempt.", { providers: [provider], autoTracing: false, maxTurns: 1 });
  if (!result.toolResults.some(item => item.name === "write_test" && item.ok)) throw new Error("Writer agent failed");
}
function taskStages(c: Config, id: string, name: string): Stage[] {
  return [
    { id: "brief", agent: "supervisor", repeatable: false, run: async () => { if (!state(c, id).brief) save(c, id, { brief: await model(c, "supervisor", name) }); } },
    { id: "write_primary", agent: "writer", repeatable: false, run: () => writerAgent(c, id, name, 1) },
    { id: "verify_primary", agent: "verifier", repeatable: false, run: async () => { if (!state(c, id).verdict1) await verify(c, id, name, 1); } },
    { id: "write_second", agent: "writer", repeatable: false, run: () => writerAgent(c, id, name, 2) },
    { id: "verify_second", agent: "verifier", repeatable: false, run: async () => { if (!state(c, id).verdict2) await verify(c, id, name, 2); } },
    { id: "integrate", agent: "integrator", repeatable: true, run: async () => {
      const s = state(c, id);
      if ((s.verdict1 === "Killed" && s.flagged1 === false) || (s.verdict2 === "Killed" && s.flagged2 === false)) {
        accepted(c, name);
        log(c.runDir, "integrator", id, "accepted", "idempotent integrate action recorded");
        if (c.fake && name === "fake-mutant-2" && process.env.NS_FAKE_INTEGRATE_PAUSE === "1") {
          log(c.runDir, "integrator", id, "pause", "fake pause after accepted append");
          await new Promise(resolvePromise => setTimeout(resolvePromise, 30000));
        }
      } else log(c.runDir, "integrator", id, "rejected", "no verified, unflagged kill");
    } },
  ];
}
async function task(c: Config, name: string): Promise<void> {
  const id = hash(name);
  await flow(c, id, taskStages(c, id, name), name);
}
export async function run(c: Config): Promise<void> {
  mkdirSync(c.tmpRoot, { recursive: true });
  if (inside(realpathSync(resolve("..")), realpathSync(c.tmpRoot))) throw new Error("NS_TMP_ROOT resolves inside repository");
  mkdirSync(c.runDir, { recursive: true });
  const identity = hash(JSON.stringify({ ...c, fakePauseMs: 0 }));
  const identityFile = join(c.runDir, "config-hash.json");
  const old = read<string>(identityFile);
  if (old && old !== identity) throw new Error("Run configuration changed");
  if (!old) atomic(identityFile, identity);
  log(c.runDir, "supervisor", "shift", "start", old ? "continuing existing run" : "new run");
  await flow(c, "discovery", [{ id: "discover", agent: "supervisor", repeatable: true, run: () => discover(c) }]);
  const list = read<SurvivorList>(join(c.runDir, "survivors.json"));
  if (!list) throw new Error("Missing survivor list");
  for (const name of list.compiled.slice(0, c.maxTasks)) {
    log(c.runDir, "supervisor", hash(name), "selected", "compiled survivor considered");
    await task(c, name);
  }
  log(c.runDir, "supervisor", "shift", "finished", `processed ${Math.min(list.compiled.length, c.maxTasks)} compiled tasks`);
}
if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    const c = loadConfig();
    if (process.argv[2] === "--worker") await worker(c, process.argv[3], process.argv[4], process.argv[5]);
    else await run(c);
  } catch { console.error("Night shift failed; see run log and journal."); process.exitCode = 1; }
}
