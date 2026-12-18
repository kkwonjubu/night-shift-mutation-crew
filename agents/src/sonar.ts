// Read-only SonarQube access for the crew's gatekeeper.
//
// Everything that comes back from SonarQube is untrusted input: fields are type-checked,
// length-capped and never passed to a shell. Settings are validated once, in config.ts,
// and are part of the run identity.

export interface SonarSettings {
  project: string;
  host: string;
  waitMinutes: number;
  fixRounds: number;
  mergeOnGate: boolean;
}

/** Largest response body accepted from SonarQube; anything bigger is rejected unread. */
export const sonarBodyLimit = 512 * 1024;

const projectPattern = /^[A-Za-z0-9][A-Za-z0-9._:-]{0,199}$/u;
const shaPattern = /^[0-9a-f]{40}$/u;
const statusPattern = /^[A-Z][A-Z_]{0,31}$/u;
const datePattern = /^\d{4}-\d{2}-\d{2}T[\d:.+Z-]{1,40}$/u;
const problemPattern = /^[A-Za-z0-9_-]{1,64}$/u;
const rulePattern = /^[A-Za-z0-9:_.-]{1,64}$/u;

function integer(value: string | undefined, fallback: number, key: string, min: number, max: number): number {
  const n = value === undefined ? fallback : Number(value);
  if (!Number.isSafeInteger(n) || n < min || n > max) throw new Error(`Invalid ${key}`);
  return n;
}

function sonarHost(raw: string | undefined): string {
  const value = raw === undefined ? "https://sonarcloud.io" : raw;
  if (!value || value.length > 200) throw new Error("Invalid NS_SONAR_HOST");
  let url: URL;
  try { url = new URL(value); } catch { throw new Error("Invalid NS_SONAR_HOST"); }
  if (url.protocol !== "https:" || !url.hostname || url.username || url.password || url.search || url.hash || !["", "/"].includes(url.pathname)) throw new Error("Invalid NS_SONAR_HOST");
  return url.origin;
}

/** Parse the SonarQube settings; undefined means the feature is off. */
export function parseSonarSettings(env: NodeJS.ProcessEnv): SonarSettings | undefined {
  const project = env.NS_SONAR_PROJECT;
  const others = ["NS_SONAR_HOST", "NS_SONAR_WAIT_MINUTES", "NS_SONAR_FIX_ROUNDS", "NS_MERGE_ON_GATE"].filter(key => env[key] !== undefined && env[key] !== "");
  if (project === undefined) {
    if (others.length) throw new Error("NS_SONAR_PROJECT is required for SonarQube settings");
    return undefined;
  }
  if (!projectPattern.test(project)) throw new Error("Invalid NS_SONAR_PROJECT");
  const host = sonarHost(env.NS_SONAR_HOST);
  const waitMinutes = integer(env.NS_SONAR_WAIT_MINUTES, 30, "NS_SONAR_WAIT_MINUTES", 1, 1440);
  const fixRounds = integer(env.NS_SONAR_FIX_ROUNDS, 2, "NS_SONAR_FIX_ROUNDS", 0, 10);
  if (env.NS_MERGE_ON_GATE !== undefined && env.NS_MERGE_ON_GATE !== "1") throw new Error("Invalid NS_MERGE_ON_GATE");
  return { project, host, waitMinutes, fixRounds, mergeOnGate: env.NS_MERGE_ON_GATE === "1" };
}

export interface SonarResponse { status: number; text: string }
/** One HTTP GET; injected so tests never touch the network. */
export type SonarFetch = (url: string) => Promise<SonarResponse>;

async function cappedBody(response: Response): Promise<string> {
  if (!response.body) return "";
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let text = "";
  let bytes = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    bytes += value.byteLength;
    if (bytes > sonarBodyLimit) { await reader.cancel(); throw new Error("SonarQube response too large"); }
    text += decoder.decode(value, { stream: true });
  }
  return text + decoder.decode();
}

/** The real network fetch: https only, no redirects, a timeout, and a hard body cap. */
export const httpFetch: SonarFetch = async url => {
  const parsed = new URL(url);
  if (parsed.protocol !== "https:") throw new Error("SonarQube requests must be https");
  const response = await fetch(url, { redirect: "error", signal: AbortSignal.timeout(20000), headers: { accept: "application/json" } });
  return { status: response.status, text: await cappedBody(response) };
};

function object(value: unknown, what: string): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error(`Malformed SonarQube ${what}`);
  return value as Record<string, unknown>;
}

function token(value: unknown, what: string, max: number, pattern: RegExp): string {
  if (typeof value !== "string" || !value || value.length > max || !pattern.test(value)) throw new Error(`Malformed SonarQube ${what}`);
  return value;
}

function text(value: unknown, what: string, max: number, allowEmpty = true): string {
  if (typeof value !== "string" || value.length > max || /[\u0000-\u001f\u007f]/.test(value) || (!allowEmpty && !value)) throw new Error(`Malformed SonarQube ${what}`);
  return value;
}

function json(body: string): unknown {
  let value: unknown;
  try { value = JSON.parse(body); } catch { throw new Error("Malformed SonarQube response"); }
  return value;
}

export interface SonarPullRequest { number: number; branch: string; sha: string; analyzed: boolean; gate: string }

/** `GET /api/project_pull_requests/list` */
export function parsePullRequests(body: string): SonarPullRequest[] {
  const root = object(json(body), "pull request list");
  const items = root.pullRequests;
  if (!Array.isArray(items) || items.length > 200) throw new Error("Malformed SonarQube pull request list");
  return items.map(item => {
    const pr = object(item, "pull request");
    const number = Number(token(pr.key, "pull request key", 10, /^[1-9][0-9]{0,9}$/u));
    const branch = text(pr.branch, "pull request branch", 200);
    let sha = "";
    if (pr.commit !== undefined) sha = token(object(pr.commit, "pull request commit").sha, "pull request commit sha", 40, shaPattern);
    let analyzed = false;
    for (const date of [pr.analysisDate, pr.commit === undefined ? undefined : object(pr.commit, "pull request commit").analysisDate]) {
      if (date === undefined) continue;
      token(date, "pull request analysis date", 40, datePattern);
      analyzed = analyzed || !!sha;
    }
    let gate = "";
    if (pr.status !== undefined) {
      const status = object(pr.status, "pull request status");
      if (status.qualityGateStatus !== undefined) gate = token(status.qualityGateStatus, "quality gate status", 32, statusPattern);
    }
    return { number, branch, sha, analyzed, gate };
  });
}

/** `GET /api/qualitygates/project_status`; only failing conditions are kept, as short text. */
export function parseGateStatus(body: string): { status: string; conditions: string[] } {
  const root = object(json(body), "quality gate");
  const project = object(root.projectStatus, "quality gate status");
  const status = token(project.status, "quality gate status", 32, statusPattern);
  const conditions: string[] = [];
  if (project.conditions !== undefined) {
    if (!Array.isArray(project.conditions) || project.conditions.length > 200) throw new Error("Malformed SonarQube quality gate conditions");
    for (const item of project.conditions) {
      const condition = object(item, "quality gate condition");
      const metric = token(condition.metricKey, "quality gate metric", 64, rulePattern);
      const state = count(condition.status);
      if (!["ERROR", "WARN"].includes(state)) continue;
      const comparator = value(condition.comparator, 8);
      const threshold = value(condition.errorThreshold ?? condition.warningThreshold, 40);
      const actual = value(condition.actualValue, 40);
      conditions.push(`${metric}: ${actual} ${comparator} ${threshold} (${state})`.slice(0, 200));
    }
  }
  return { status, conditions };
}

function count(value: unknown): string {
  return typeof value === "string" ? value.slice(0, 32) : "";
}

function value(input: unknown, max: number): string {
  if (typeof input === "number" && Number.isFinite(input)) return String(input).slice(0, max);
  if (typeof input !== "string" || !input) return "?";
  return input.replace(/[\u0000-\u001f\u007f]/g, " ").slice(0, max);
}

export interface SonarIssue { key: string; rule: string; severity: string; message: string; path: string; line: number }

/** `GET /api/issues/search`; component keys are `project:repo/path`. */
export function parseIssues(body: string): { total: number; list: SonarIssue[] } {
  const root = object(json(body), "issue list");
  const items = root.issues;
  if (!Array.isArray(items) || items.length > 500) throw new Error("Malformed SonarQube issue list");
  const total = typeof root.total === "number" && Number.isSafeInteger(root.total) && root.total >= 0 && root.total <= 1000000 ? root.total : items.length;
  const list = items.map(item => {
    const issue = object(item, "issue");
    const component = text(issue.component, "issue component", 600, false);
    const separator = component.indexOf(":");
    if (separator <= 0) throw new Error("Malformed SonarQube issue component");
    const path = component.slice(separator + 1);
    if (!path || path.length > 400 || path.includes("\\") || path.startsWith("/") || path.split("/").some(part => !part || part === "." || part === "..") || /[\u0000-\u001f\u007f]/.test(path)) throw new Error("Malformed SonarQube issue component");
    const line = issue.line === undefined ? 0 : issue.line;
    if (typeof line !== "number" || !Number.isSafeInteger(line) || line < 0 || line > 10000000) throw new Error("Malformed SonarQube issue line");
    return {
      key: token(issue.key, "issue key", 64, problemPattern),
      rule: token(issue.rule ?? issue.ruleKey, "issue rule", 64, rulePattern),
      severity: token(issue.severity ?? "MAJOR", "issue severity", 16, statusPattern),
      message: value(issue.message, 200),
      path,
      line,
    };
  });
  return { total, list };
}

/**
 * Split open issues into the crew's own (a changed file on this branch, under the target
 * path) and everything else.
 */
export function classifyIssues(list: SonarIssue[], changed: ReadonlySet<string>, targetPath: string): { crew: SonarIssue[]; other: SonarIssue[] } {
  const prefix = `${targetPath}/`;
  const crew: SonarIssue[] = [];
  const other: SonarIssue[] = [];
  for (const issue of list) (issue.path.startsWith(prefix) && changed.has(issue.path) ? crew : other).push(issue);
  return { crew, other };
}

export interface SonarClient {
  pullRequest(number: number): Promise<SonarPullRequest | undefined>;
  qualityGate(number: number): Promise<{ status: string; conditions: string[] }>;
  issues(number: number): Promise<{ total: number; list: SonarIssue[] }>;
}

/** A read-only client for one project; every request is built from validated values. */
export function sonarClient(settings: SonarSettings, get: SonarFetch): SonarClient {
  const project = encodeURIComponent(settings.project);
  const fetchText = async (url: string): Promise<string> => {
    const response = await get(url);
    const status = typeof response?.status === "number" ? Math.trunc(response.status) : 0;
    if (status !== 200) throw new Error(`SonarQube request failed with status ${status}`);
    if (typeof response.text !== "string" || response.text.length > sonarBodyLimit * 4) throw new Error("SonarQube response too large");
    return response.text;
  };
  return {
    async pullRequest(pr) {
      const list = parsePullRequests(await fetchText(`${settings.host}/api/project_pull_requests/list?project=${project}`));
      return list.find(item => item.number === pr);
    },
    async qualityGate(pr) {
      return parseGateStatus(await fetchText(`${settings.host}/api/qualitygates/project_status?projectKey=${project}&pullRequest=${pr}`));
    },
    async issues(pr) {
      return parseIssues(await fetchText(`${settings.host}/api/issues/search?componentKeys=${project}&pullRequest=${pr}&resolved=false&ps=100`));
    },
  };
}

export interface SonarScript {
  pull_requests?: unknown[];
  project_status?: unknown[];
  issues?: unknown[];
}

/**
 * The fake server used under `NS_FAKE=1`. Each endpoint answers from its own list, one
 * entry per call, repeating the last entry. An entry may be a JSON value, a raw body
 * string, or `{ "status": n, "body": "..." }` for an error or malformed response.
 * The literal `"@head"` in a response stands for the current combined-branch head.
 */
export function parseScript(body: string): SonarScript {
  const root = object(json(body), "fake script");
  const script: SonarScript = {};
  for (const key of ["pull_requests", "project_status", "issues"] as const) {
    const list = root[key];
    if (list === undefined) continue;
    if (!Array.isArray(list) || list.length > 100) throw new Error(`Malformed fake SonarQube script (${key})`);
    script[key] = list;
  }
  return script;
}

export function scriptedFetch(script: SonarScript, resolve?: (placeholder: string) => string | undefined): SonarFetch {
  const used = { pull_requests: 0, project_status: 0, issues: 0 };
  return async url => {
    const path = new URL(url).pathname;
    const key = path === "/api/project_pull_requests/list" ? "pull_requests" : path === "/api/qualitygates/project_status" ? "project_status" : path === "/api/issues/search" ? "issues" : undefined;
    if (!key) throw new Error("Unknown SonarQube endpoint");
    const list = script[key] ?? [];
    if (!list.length) throw new Error(`Fake SonarQube script has no ${key} response`);
    const entry = list[Math.min(used[key], list.length - 1)];
    used[key]++;
    if (typeof entry === "string") return { status: 200, text: head(entry, resolve) };
    const item = object(entry, "fake response");
    if (typeof item.status === "number" || typeof item.body === "string") {
      const status = item.status === undefined ? 200 : item.status;
      if (typeof status !== "number" || !Number.isSafeInteger(status) || status < 100 || status > 599) throw new Error("Malformed fake SonarQube status");
      const textBody = typeof item.body === "string" ? item.body : "";
      if (textBody.length > sonarBodyLimit * 4) throw new Error("Fake SonarQube response too large");
      return { status, text: head(textBody, resolve) };
    }
    return { status: 200, text: head(JSON.stringify(item), resolve) };
  };
}

function head(body: string, resolve?: (placeholder: string) => string | undefined): string {
  if (!body.includes('"@head"')) return body;
  const sha = resolve?.("@head");
  if (!sha || !shaPattern.test(sha)) throw new Error("Fake SonarQube script names an unknown placeholder");
  return body.split('"@head"').join(JSON.stringify(sha));
}
