import { appendFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";

export function log(dir: string, agent: string, task: string, event: string, detail: string, evidence: Record<string, unknown> = {}): void {
  mkdirSync(dir, { recursive: true });
  const clean = (s: string) => s.replace(/[\r\n\t]/g, " ").slice(0, 240);
  const entry = { time: new Date().toISOString(), agent: clean(agent), task: clean(task), event: clean(event), detail: clean(detail), ...evidence };
  appendFileSync(join(dir, "events.jsonl"), JSON.stringify(entry) + "\n", { mode: 0o600 });
  appendFileSync(join(dir, "night-shift.log"), `${entry.time} ${entry.agent} ${entry.task} ${entry.event} ${entry.detail}\n`, { mode: 0o600 });
}
