import { isAbsolute, resolve, relative, sep } from "node:path";
import { lstatSync, readFileSync } from "node:fs";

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

export interface Config {
  fake: boolean; runId: string; runDir: string; tmpRoot: string;
  workload: string; outcomes: string; ns: string; tirion: string; tirionHome: string;
  primaryProfile: string; secondProfile: string; primary: string; second: string; reviewModel: string;
  seedTarget: string; omegaBudget: number; tirionBudget?: number; writerNotes?: string; integrate: string; integrationRepo: string; baseBranch: string; push: boolean;
  maxTasks: number; timeoutMs: number; maxModelTokens: number; fakePauseMs: number; fakeFlagMutant: string; minFreeGiB: number; workMinutes?: number;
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
export function loadConfig(env: NodeJS.ProcessEnv = process.env): Config {
  const fake = env.NS_FAKE === "1";
  const runId = required(env, "NS_RUN_ID");
  if (!validId(runId)) throw new Error("Invalid NS_RUN_ID");
  const tmpRoot = required(env, "NS_TMP_ROOT");
  if (!isAbsolute(tmpRoot)) throw new Error("NS_TMP_ROOT must be absolute");
  const repo = resolve("..");
  const rel = relative(repo, resolve(tmpRoot));
  if (!rel || (rel !== ".." && !rel.startsWith(`..${sep}`) && !isAbsolute(rel))) throw new Error("NS_TMP_ROOT must be outside the repository");
  const seedTarget = env.NS_SEED_TARGET_DIR || "";
  if (seedTarget && !isAbsolute(seedTarget)) throw new Error("NS_SEED_TARGET_DIR must be absolute");
  const omegaBudget = env.NS_OMEGA_BUDGET_USD === undefined ? 6.5 : Number(env.NS_OMEGA_BUDGET_USD);
  if (!Number.isFinite(omegaBudget) || omegaBudget <= 0) throw new Error("Invalid NS_OMEGA_BUDGET_USD");
  const tirionBudget = env.NS_TIRION_BUDGET_USD === undefined ? undefined : Number(env.NS_TIRION_BUDGET_USD);
  if (tirionBudget !== undefined && (!Number.isFinite(tirionBudget) || tirionBudget <= 0)) throw new Error("Invalid NS_TIRION_BUDGET_USD");
  const workMinutes = env.NS_WORK_MINUTES === undefined ? undefined : Number(env.NS_WORK_MINUTES);
  if (workMinutes !== undefined && (!Number.isFinite(workMinutes) || workMinutes <= 0 || workMinutes > (Number.MAX_SAFE_INTEGER - Date.now()) / 60000)) throw new Error("Invalid NS_WORK_MINUTES");
  let writerNotes: string | undefined;
  if (env.NS_WRITER_NOTES !== undefined) {
    const file = env.NS_WRITER_NOTES;
    if (!isAbsolute(file) || !lstatSync(file).isFile()) throw new Error("NS_WRITER_NOTES must be an absolute path to a regular file, not a symlink");
    writerNotes = readFileSync(file, "utf8");
    if (Array.from(writerNotes).length > 4000) throw new Error("NS_WRITER_NOTES exceeds 4000 characters");
  }
  const integrate = env.NS_INTEGRATE || "";
  if (integrate && integrate !== "git") throw new Error("Invalid NS_INTEGRATE");
  const primary = fake ? (env.NS_PRIMARY_MODEL || "fake-primary") : required(env, "NS_PRIMARY_MODEL");
  const second = fake ? (env.NS_SECOND_MODEL || "fake-second") : required(env, "NS_SECOND_MODEL");
  if (primary === second) throw new Error("Writer models must differ");
  return {
    fake, runId, runDir: safePath(resolve("runs"), runId), tmpRoot: resolve(tmpRoot),
    workload: fake ? resolve(env.NS_WORKLOAD_DIR || "../workload/fd") : resolve(required(env, "NS_WORKLOAD_DIR")),
    outcomes: fake ? "" : resolve(required(env, "NS_OUTCOMES")),
    ns: fake ? "" : resolve(required(env, "NS_BINARY")), tirion: fake ? (env.NS_FAKE_TIRION_BINARY ? resolve(env.NS_FAKE_TIRION_BINARY) : "") : resolve(required(env, "NS_TIRION_BINARY")),
    tirionHome: fake ? "" : resolve(required(env, "TIRION_HOME")),
    primaryProfile: env.NS_PRIMARY_PROFILE || env.NS_BUILD_PROFILE || (fake ? "fake" : required(env, "NS_PRIMARY_PROFILE")),
    secondProfile: env.NS_SECOND_PROFILE || env.NS_BUILD_PROFILE || (fake ? "fake" : required(env, "NS_SECOND_PROFILE")), primary, second,
    seedTarget: seedTarget ? resolve(seedTarget) : "", omegaBudget, ...(tirionBudget === undefined ? {} : { tirionBudget }), ...(writerNotes === undefined ? {} : { writerNotes }), integrate,
    integrationRepo: integrate ? resolve(required(env, "NS_INTEGRATION_REPO")) : "",
    baseBranch: env.NS_BASE_BRANCH || "main", push: env.NS_PUSH === "1",
    reviewModel: fake ? "fake-review" : required(env, "NS_OMEGA_MODEL"),
    ...(workMinutes === undefined ? {} : { workMinutes }),
    minFreeGiB: positive(env.NS_MIN_FREE_GIB, 40, "NS_MIN_FREE_GIB"),
    maxTasks: positive(env.NS_MAX_TASKS, 100, "NS_MAX_TASKS"),
    timeoutMs: positive(env.NS_TIMEOUT_MS, 3600000, "NS_TIMEOUT_MS"),
    maxModelTokens: positive(env.NS_MAX_MODEL_TOKENS, 50000, "NS_MAX_MODEL_TOKENS"),
    fakePauseMs: env.NS_FAKE_PAUSE_MS ? positive(env.NS_FAKE_PAUSE_MS, 1, "NS_FAKE_PAUSE_MS") : 0,
    fakeFlagMutant: fake ? (env.NS_FAKE_FLAG_MUTANT || "") : "",
  };
}
