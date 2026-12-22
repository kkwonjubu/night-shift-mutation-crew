import { isAbsolute, resolve, relative, sep, dirname, join } from "node:path";
import { lstatSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { parseSonarSettings, type SonarSettings } from "./sonar.js";

export function validId(id: unknown): id is string {
  return typeof id === "string" && /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(id) && !id.includes("..");
}
export function safePath(base: string, ...parts: string[]): string {
  if (!parts.length || parts.some(part => !validId(part))) throw new Error("Invalid path component");
  const root = resolve(base);
  const target = resolve(root, ...parts);
  const rel = relative(root, target);
  if (!rel || rel === ".." || rel.startsWith(`..${sep}`) || isAbsolute(rel)) throw new Error("Path escapes base directory");
  let current = root;
  for (const part of parts) {
    current = resolve(current, part);
    try { if (lstatSync(current).isSymbolicLink()) throw new Error("Symlink in protected path"); }
    catch (error) { if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error; }
  }
  try { if (lstatSync(root).isSymbolicLink()) throw new Error("Symlink in base directory"); }
  catch (error) { if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error; }
  return target;
}
export function safeFile(base: string, file: string): string {
  if (file.split(sep).some(part => part === "." || part === "..")) throw new Error("Invalid path component");
  const root = resolve(base);
  const rel = relative(root, resolve(file));
  if (!rel || rel === ".." || rel.startsWith(`..${sep}`) || isAbsolute(rel)) throw new Error("Path escapes base directory");
  return safePath(root, ...rel.split(sep));
}

export interface Target {
  name: string; workload: string; path: string; outcomes: string; seedTarget: string;
  features?: { default: boolean; list: string[] }; writerNotes?: string;
}

export interface Config {
  fake: boolean; runId: string; runDir: string; tmpRoot: string;
  workload: string; outcomes: string; ns: string; tirion: string; tirionHome: string;
  primaryProfile: string; secondProfile: string; primary: string; second: string; reviewModel: string;
  seedTarget: string; omegaBudget: number; tirionBudget?: number; primaryPlanLimit?: number; writerNotes?: string; integrate: string; integrationRepo: string; baseBranch: string; push: boolean;
  maxTasks: number; timeoutMs: number; writerTimeoutMs: number; maxModelTokens: number; fakePauseMs: number; fakeFlagMutant: string; minFreeGiB: number; workMinutes?: number;
  verifyOnly: boolean;
  permissionMode: "allow-expected" | "allow-and-record" | "fail-on-ask"; shellSandbox?: "best-effort" | "required";
  // `required` sends every command that runs the crew's own test code through the test sandbox
  // script; unset or `off` leaves those commands as they were.
  testSandbox?: "required"; testSandboxScript?: string;
  // How many mutants the end-of-shift measurement tests at once; unset keeps ns's own default of 4.
  measureJobs?: number;
  sonar?: SonarSettings;
  // A drill plants one known SonarQube issue on purpose; it is configuration, not a mode switch.
  drill?: "sonar_issue";
  targets?: Target[]; targetContent?: unknown; activeTarget?: Target;

}

function required(env: NodeJS.ProcessEnv, key: string): string {
  const v = env[key];
  if (!v) throw new Error(`Missing ${key}`);
  return v;
}
function positive(value: string | undefined, fallback: number, key: string): number {
  const n = value === undefined ? fallback : Number(value);
  if (!Number.isSafeInteger(n) || n < 1) throw new Error(`Invalid ${key}`);
  return n;
}
function oneOf<T extends string>(value: string | undefined, allowed: readonly T[], key: string): T | undefined {
  if (value === undefined) return undefined;
  if (!(allowed as readonly string[]).includes(value)) throw new Error(`Invalid ${key}`);
  return value as T;
}
// Optional, so unset or empty keeps the measurement's own default; a set value must be a whole
// number from 1 to 16, which changes only how many mutants are tested at the same time.
function parseMeasureJobs(value: string | undefined): number | undefined {
  if (value === undefined || value === "") return undefined;
  if (!/^[0-9]+$/.test(value)) throw new Error("Invalid NS_MEASURE_JOBS");
  const n = Number(value);
  if (n < 1 || n > 16) throw new Error("Invalid NS_MEASURE_JOBS");
  return n;
}
function notesFile(file: string, label: string): string {
  if (!isAbsolute(file) || !lstatSync(file).isFile()) throw new Error(`${label} must be an absolute path to a regular file, not a symlink`);
  const notes = readFileSync(file, "utf8");
  if (Array.from(notes).length > 4000) throw new Error(`${label} exceeds 4000 characters`);
  return notes;
}
function regularFile(file: string): boolean {
  try { return lstatSync(file).isFile(); } catch { return false; }
}
// The crew's own test runs. Unset or `off` runs them as ordinary programs; `required` sends each
// one through scripts/test-sandbox.sh, found from the compiled file's place in the repository
// (agents/dist/src -> scripts) unless NS_TEST_SANDBOX_SCRIPT names another file. That repository
// script needs /usr/bin/sandbox-exec, while a script the operator names brings its own sandbox; the
// script itself must exist either way, so a shift cannot start believing it is sandboxed when it
// is not. Returns the script to use, or undefined when the setting is off.
function parseTestSandbox(env: NodeJS.ProcessEnv): string | undefined {
  if (oneOf(env.NS_TEST_SANDBOX, ["off", "required"] as const, "NS_TEST_SANDBOX") !== "required") return undefined;
  const own = !env.NS_TEST_SANDBOX_SCRIPT;
  const script = resolve(env.NS_TEST_SANDBOX_SCRIPT || join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "scripts", "test-sandbox.sh"));
  if (!regularFile(script)) throw new Error("NS_TEST_SANDBOX=required needs the test sandbox script");
  if (own && !regularFile("/usr/bin/sandbox-exec")) throw new Error("NS_TEST_SANDBOX=required needs /usr/bin/sandbox-exec");
  return script;
}
function loadTargets(file: string): { targets: Target[]; content: unknown } {
  if (!isAbsolute(file)) throw new Error("NS_TARGETS must be absolute");
  const raw: unknown = JSON.parse(readFileSync(file, "utf8"));
  if (!Array.isArray(raw) || raw.length === 0) throw new Error("NS_TARGETS must be a nonempty list");
  const names = new Set<string>();
  const targets = raw.map((item: unknown) => {
    if (!item || typeof item !== "object" || Array.isArray(item)) throw new Error("Invalid target");
    const t = item as Record<string, unknown>;
    if (typeof t.name !== "string" || !/^[A-Za-z0-9-]{1,128}$/.test(t.name) || names.has(t.name)) throw new Error("Invalid or duplicate target name");
    names.add(t.name);
    if (typeof t.workload !== "string" || !isAbsolute(t.workload)) throw new Error("Invalid target workload");
    if (typeof t.path !== "string" || !t.path || isAbsolute(t.path) || t.path.split(/[\\/]/).some(part => !part || part === "." || part === "..") || t.path.includes("\\")) throw new Error("Invalid target path");
    if (typeof t.outcomes !== "string" || !t.outcomes) throw new Error("Invalid target outcomes");
    if (t.seed_target !== undefined && (typeof t.seed_target !== "string" || !isAbsolute(t.seed_target))) throw new Error("Invalid target seed_target");
    if (t.writer_notes !== undefined && typeof t.writer_notes !== "string") throw new Error("Invalid target writer_notes");
    let features: Target["features"];
    if (t.features !== undefined) {
      if (!t.features || typeof t.features !== "object" || Array.isArray(t.features)) throw new Error("Invalid target features");
      const f = t.features as Record<string, unknown>;
      if (typeof f.default !== "boolean" || !Array.isArray(f.list) || f.list.some(x => typeof x !== "string" || !/^[A-Za-z0-9][A-Za-z0-9_+.-]*$/.test(x))) throw new Error("Invalid target features");
      features = { default: f.default, list: f.list as string[] };
    }
    return { name: t.name, workload: resolve(t.workload), path: t.path, outcomes: resolve(t.outcomes), seedTarget: t.seed_target ? resolve(t.seed_target as string) : "", ...(features ? { features } : {}), ...(t.writer_notes === undefined ? {} : { writerNotes: notesFile(t.writer_notes as string, "writer_notes") }) };
  });
  return { targets, content: raw };
}
export function loadConfig(env: NodeJS.ProcessEnv = process.env): Config {
  const fake = env.NS_FAKE === "1";
  const runId = required(env, "NS_RUN_ID");
  if (!validId(runId)) throw new Error("Invalid NS_RUN_ID");
  const tmpRoot = required(env, "NS_TMP_ROOT");
  if (!isAbsolute(tmpRoot)) throw new Error("NS_TMP_ROOT must be absolute");
  const repo = resolve("..");
  const rel = relative(repo, resolve(tmpRoot));
  if (!rel || (rel !== ".." && !rel.startsWith(`..${sep}`) && !isAbsolute(rel))) throw new Error("NS_TMP_ROOT must be outside the repository");
  const targetFile = env.NS_TARGETS === undefined ? undefined : loadTargets(env.NS_TARGETS);
  const targets = targetFile?.targets;
  const seedTarget = targets ? "" : env.NS_SEED_TARGET_DIR || "";
  if (seedTarget && !isAbsolute(seedTarget)) throw new Error("NS_SEED_TARGET_DIR must be absolute");
  const omegaBudget = env.NS_OMEGA_BUDGET_USD === undefined ? 6.5 : Number(env.NS_OMEGA_BUDGET_USD);
  if (!Number.isFinite(omegaBudget) || omegaBudget <= 0) throw new Error("Invalid NS_OMEGA_BUDGET_USD");
  const tirionBudget = env.NS_TIRION_BUDGET_USD === undefined ? undefined : Number(env.NS_TIRION_BUDGET_USD);
  if (tirionBudget !== undefined && (!Number.isFinite(tirionBudget) || tirionBudget <= 0)) throw new Error("Invalid NS_TIRION_BUDGET_USD");
  const primaryPlanLimit = env.NS_PRIMARY_PLAN_LIMIT_USD === undefined ? undefined : Number(env.NS_PRIMARY_PLAN_LIMIT_USD);
  if (primaryPlanLimit !== undefined && (!Number.isFinite(primaryPlanLimit) || primaryPlanLimit <= 0)) throw new Error("Invalid NS_PRIMARY_PLAN_LIMIT_USD");
  const workMinutes = env.NS_WORK_MINUTES === undefined ? undefined : Number(env.NS_WORK_MINUTES);
  if (workMinutes !== undefined && (!Number.isFinite(workMinutes) || workMinutes <= 0 || workMinutes > (Number.MAX_SAFE_INTEGER - Date.now()) / 60000)) throw new Error("Invalid NS_WORK_MINUTES");
  const writerNotes = targets || env.NS_WRITER_NOTES === undefined ? undefined : notesFile(env.NS_WRITER_NOTES, "NS_WRITER_NOTES");
  const integrate = env.NS_INTEGRATE || "";
  if (integrate && integrate !== "git") throw new Error("Invalid NS_INTEGRATE");
  // The gatekeeper reads SonarQube for a pushed pull request, so it needs both.
  const sonar = parseSonarSettings(env);
  if (sonar && (env.NS_PUSH !== "1" || integrate !== "git")) throw new Error("NS_SONAR_PROJECT requires NS_PUSH=1 and NS_INTEGRATE=git");
  // A drill plants one known issue, so it needs the push and the gatekeeper that would find it.
  const drill = env.NS_DRILL_SONAR_ISSUE === "1";
  if (drill && (!sonar || env.NS_PUSH !== "1")) throw new Error("NS_DRILL_SONAR_ISSUE requires NS_PUSH=1 and NS_SONAR_PROJECT");
  // The default leaves Tirion's own answers as they were: a request that would ask a person is
  // allowed once and recorded, and the OS sandbox is best effort. `allow-expected` adds a launch
  // hook that refuses the requests the morning report would call unexpected in the destructive
  // or network kinds, so an unattended night cannot remove or copy a path outside the attempt.
  const permissionMode = oneOf(env.NS_TIRION_PERMISSION_MODE, ["allow-expected", "allow-and-record", "fail-on-ask"] as const, "NS_TIRION_PERMISSION_MODE") ?? "allow-expected";
  const shellSandbox = oneOf(env.NS_TIRION_SHELL_SANDBOX, ["best-effort", "required"] as const, "NS_TIRION_SHELL_SANDBOX");
  const testSandbox = parseTestSandbox(env);
  const measureJobs = parseMeasureJobs(env.NS_MEASURE_JOBS);
  const primary = fake ? (env.NS_PRIMARY_MODEL || "fake-primary") : required(env, "NS_PRIMARY_MODEL");
  const second = fake ? (env.NS_SECOND_MODEL || "fake-second") : required(env, "NS_SECOND_MODEL");
  if (primary === second) throw new Error("Writer models must differ");
  return {
    fake, runId, runDir: safePath(resolve("runs"), runId), tmpRoot: resolve(tmpRoot),
    workload: targets ? targets[0].workload : fake ? resolve(env.NS_WORKLOAD_DIR || "../workload/fd") : resolve(required(env, "NS_WORKLOAD_DIR")),
    outcomes: targets ? targets[0].outcomes : fake ? "" : resolve(required(env, "NS_OUTCOMES")),
    ...(targets ? { targets, targetContent: targetFile!.content } : {}),
    ns: fake ? (env.NS_FAKE_NS_BINARY ? resolve(env.NS_FAKE_NS_BINARY) : "") : resolve(required(env, "NS_BINARY")), tirion: fake ? (env.NS_FAKE_TIRION_BINARY ? resolve(env.NS_FAKE_TIRION_BINARY) : "") : resolve(required(env, "NS_TIRION_BINARY")),
    tirionHome: fake ? (env.TIRION_HOME ? resolve(env.TIRION_HOME) : "") : resolve(required(env, "TIRION_HOME")),
    primaryProfile: env.NS_PRIMARY_PROFILE || env.NS_BUILD_PROFILE || (fake ? "fake" : required(env, "NS_PRIMARY_PROFILE")),
    secondProfile: env.NS_SECOND_PROFILE || env.NS_BUILD_PROFILE || (fake ? "fake" : required(env, "NS_SECOND_PROFILE")), primary, second,
    seedTarget: seedTarget ? resolve(seedTarget) : "", omegaBudget, ...(tirionBudget === undefined ? {} : { tirionBudget }), ...(primaryPlanLimit === undefined ? {} : { primaryPlanLimit }), ...(writerNotes === undefined ? {} : { writerNotes }), integrate,
    integrationRepo: integrate ? resolve(required(env, "NS_INTEGRATION_REPO")) : "",
    baseBranch: env.NS_BASE_BRANCH || "main", push: env.NS_PUSH === "1", permissionMode, ...(shellSandbox === undefined ? {} : { shellSandbox }), ...(testSandbox === undefined ? {} : { testSandbox: "required" as const, testSandboxScript: testSandbox }),
    ...(measureJobs === undefined ? {} : { measureJobs }),
    reviewModel: fake ? "fake-review" : required(env, "NS_OMEGA_MODEL"),
    ...(sonar === undefined ? {} : { sonar }),
    ...(drill ? { drill: "sonar_issue" as const } : {}),
    ...(workMinutes === undefined ? {} : { workMinutes }),
    minFreeGiB: positive(env.NS_MIN_FREE_GIB, 40, "NS_MIN_FREE_GIB"),
    maxTasks: positive(env.NS_MAX_TASKS, 100, "NS_MAX_TASKS"),
    timeoutMs: positive(env.NS_TIMEOUT_MS, 3600000, "NS_TIMEOUT_MS"),
    // One writer attempt has its own limit; a lingering session must not consume a whole task.
    writerTimeoutMs: positive(env.NS_WRITER_TIMEOUT_MS, 1500000, "NS_WRITER_TIMEOUT_MS"),
    verifyOnly: env.NS_VERIFY_ONLY === "1",
    maxModelTokens: positive(env.NS_MAX_MODEL_TOKENS, 50000, "NS_MAX_MODEL_TOKENS"),
    fakePauseMs: env.NS_FAKE_PAUSE_MS ? positive(env.NS_FAKE_PAUSE_MS, 1, "NS_FAKE_PAUSE_MS") : 0,
    fakeFlagMutant: fake ? (env.NS_FAKE_FLAG_MUTANT || "") : "",
  };
}
