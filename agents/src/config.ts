import { isAbsolute, resolve, relative, sep } from "node:path";

export interface Config {
  fake: boolean; runId: string; runDir: string; tmpRoot: string;
  workload: string; outcomes: string; ns: string; tirion: string; tirionHome: string;
  primaryProfile: string; secondProfile: string; primary: string; second: string; reviewModel: string;
  cargoTarget: string; omegaBudget: number; integrate: string; integrationRepo: string; baseBranch: string; push: boolean;
  maxTasks: number; timeoutMs: number; maxModelTokens: number; fakePauseMs: number; fakeFlagMutant: string;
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
  if (!/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,79}$/.test(runId)) throw new Error("Invalid NS_RUN_ID");
  const tmpRoot = required(env, "NS_TMP_ROOT");
  if (!isAbsolute(tmpRoot)) throw new Error("NS_TMP_ROOT must be absolute");
  const repo = resolve("..");
  const rel = relative(repo, resolve(tmpRoot));
  if (!rel || (rel !== ".." && !rel.startsWith(`..${sep}`) && !isAbsolute(rel))) throw new Error("NS_TMP_ROOT must be outside the repository");
  const cargoTarget = env.NS_CARGO_TARGET_DIR || "";
  if (cargoTarget && (!isAbsolute(cargoTarget) || !relative(repo, resolve(cargoTarget)).startsWith(`..${sep}`))) throw new Error("NS_CARGO_TARGET_DIR must be absolute and outside the repository");
  const omegaBudget = env.NS_OMEGA_BUDGET_USD === undefined ? 6.5 : Number(env.NS_OMEGA_BUDGET_USD);
  if (!Number.isFinite(omegaBudget) || omegaBudget <= 0) throw new Error("Invalid NS_OMEGA_BUDGET_USD");
  const integrate = env.NS_INTEGRATE || "";
  if (integrate && integrate !== "git") throw new Error("Invalid NS_INTEGRATE");
  const primary = fake ? (env.NS_PRIMARY_MODEL || "fake-primary") : required(env, "NS_PRIMARY_MODEL");
  const second = fake ? (env.NS_SECOND_MODEL || "fake-second") : required(env, "NS_SECOND_MODEL");
  if (primary === second) throw new Error("Writer models must differ");
  return {
    fake, runId, runDir: resolve("runs", runId), tmpRoot: resolve(tmpRoot),
    workload: fake ? resolve(env.NS_WORKLOAD_DIR || "../workload/fd") : resolve(required(env, "NS_WORKLOAD_DIR")),
    outcomes: fake ? "" : resolve(required(env, "NS_OUTCOMES")),
    ns: fake ? "" : resolve(required(env, "NS_BINARY")), tirion: fake ? "" : resolve(required(env, "NS_TIRION_BINARY")),
    tirionHome: fake ? "" : resolve(required(env, "TIRION_HOME")),
    primaryProfile: env.NS_PRIMARY_PROFILE || env.NS_BUILD_PROFILE || (fake ? "fake" : required(env, "NS_PRIMARY_PROFILE")),
    secondProfile: env.NS_SECOND_PROFILE || env.NS_BUILD_PROFILE || (fake ? "fake" : required(env, "NS_SECOND_PROFILE")), primary, second,
    cargoTarget: cargoTarget ? resolve(cargoTarget) : "", omegaBudget, integrate,
    integrationRepo: integrate ? resolve(required(env, "NS_INTEGRATION_REPO")) : "",
    baseBranch: env.NS_BASE_BRANCH || "main", push: env.NS_PUSH === "1",
    reviewModel: fake ? "fake-review" : required(env, "NS_OMEGA_MODEL"),
    maxTasks: positive(env.NS_MAX_TASKS, 100, "NS_MAX_TASKS"),
    timeoutMs: positive(env.NS_TIMEOUT_MS, 3600000, "NS_TIMEOUT_MS"),
    maxModelTokens: positive(env.NS_MAX_MODEL_TOKENS, 50000, "NS_MAX_MODEL_TOKENS"),
    fakePauseMs: env.NS_FAKE_PAUSE_MS ? positive(env.NS_FAKE_PAUSE_MS, 1, "NS_FAKE_PAUSE_MS") : 0,
    fakeFlagMutant: fake ? (env.NS_FAKE_FLAG_MUTANT || "") : "",
  };
}
