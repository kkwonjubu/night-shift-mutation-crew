import { appendFileSync, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { safePath } from "./config.js";

export function registerMutant(dir: string, task: string, mutant: string): void {
  const path = safePath(dir, "tasks", task);
  mkdirSync(path, { recursive: true });
  const file = join(path, "mutant.json");
  if (!existsSync(file)) {
    const temp = `${file}.tmp`;
    writeFileSync(temp, JSON.stringify(mutant), { mode: 0o600 });
    renameSync(temp, file);
  }
}

export function redact(s: string): string {
    const home = process.env.HOME;
    if (home && home !== "/") s = s.split(home).join("~");
    s = s.replace(/\/Users\/[^/\s"'\\]+|\/home\/[^/\s"'\\]+|[A-Za-z]:\\Users\\[^\\\s"']+/gi, "~");
    // The macOS per-user temporary root, including the cut forms a 48-character shape leaves.
    s = s.replace(/(?:\/private)?\/var\/folders(?:\/[^/\s"']*)?(?:\/[^\s"'/]*)?/g, "<tmp>");
    for (const name of [process.env.USER, process.env.LOGNAME]) {
      if (name) {
        const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
        s = s.replace(new RegExp(`\\b${escaped}\\b`, "g"), "<user>");
      }
    }
    return s;
}

export function log(dir: string, agent: string, task: string, event: string, detail: string, evidence: Record<string, unknown> = {}): void {
  mkdirSync(dir, { recursive: true });
  const clean = (s: string) => redact(s).replace(/[\r\n\t]/g, " ").slice(0, 240);
  const mutantFile = safePath(dir, "tasks", task, "mutant.json");
  const mutant = existsSync(mutantFile) ? JSON.parse(readFileSync(mutantFile, "utf8")) as string : undefined;
  const sanitize = (value: unknown): unknown => {
    if (typeof value === "string") return redact(value);
    if (Array.isArray(value)) return value.map(sanitize);
    if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([key, item]) => [redact(key), sanitize(item)]));
    return value;
  };
  const entry = sanitize({ time: new Date().toISOString(), agent: clean(agent), task: clean(task), event: clean(event), detail: clean(detail), ...(mutant === undefined ? {} : { mutant }), ...evidence }) as { time: string; agent: string; task: string; event: string; detail: string };
  appendFileSync(join(dir, "events.jsonl"), JSON.stringify(entry) + "\n", { mode: 0o600 });
  appendFileSync(join(dir, "night-shift.log"), `${entry.time} ${entry.agent} ${entry.task} ${entry.event} ${entry.detail}\n`, { mode: 0o600 });
}
