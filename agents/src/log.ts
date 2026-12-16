import { appendFileSync, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export function registerMutant(dir: string, task: string, mutant: string): void {
  const path = join(dir, "tasks", task);
  mkdirSync(path, { recursive: true });
  const file = join(path, "mutant.json");
  if (!existsSync(file)) {
    const temp = `${file}.tmp`;
    writeFileSync(temp, JSON.stringify(mutant), { mode: 0o600 });
    renameSync(temp, file);
  }
}

export function log(dir: string, agent: string, task: string, event: string, detail: string, evidence: Record<string, unknown> = {}): void {
  mkdirSync(dir, { recursive: true });
  const clean = (s: string) => s.replace(/[\r\n\t]/g, " ").slice(0, 240);
  const mutantFile = join(dir, "tasks", task, "mutant.json");
  const mutant = existsSync(mutantFile) ? JSON.parse(readFileSync(mutantFile, "utf8")) as string : undefined;
  const entry = { time: new Date().toISOString(), agent: clean(agent), task: clean(task), event: clean(event), detail: clean(detail), ...(mutant === undefined ? {} : { mutant }), ...evidence };
  appendFileSync(join(dir, "events.jsonl"), JSON.stringify(entry) + "\n", { mode: 0o600 });
  appendFileSync(join(dir, "night-shift.log"), `${entry.time} ${entry.agent} ${entry.task} ${entry.event} ${entry.detail}\n`, { mode: 0o600 });
}
