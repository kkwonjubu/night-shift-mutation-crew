import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Preserve infrastructure diagnostics in the human summary, including when ns cannot run.
export function addFailureReasons(runDir: string): void {
  const events = join(runDir, "events.jsonl");
  if (!existsSync(events)) return;
  const reasons: string[] = [];
  for (const line of readFileSync(events, "utf8").split("\n")) {
    try {
      const event = JSON.parse(line) as { event?: string; detail?: string; judge_error?: string; task?: string };
      if (event.event === "budget_stop") reasons.push(`Budget stop: ${event.detail ?? "limit reached"}`);
      if (event.event === "preflight_failed") reasons.push(`Preflight failed: ${event.detail ?? "unknown tool"}`);
      if (event.event === "target_skipped") reasons.push(`Target skipped: ${event.detail ?? "unknown reason"}`);
      if (event.event === "failed" && event.task === "discovery" && event.detail?.startsWith("workflow ")) reasons.push(`Discovery failed: ${event.detail}`);
      if (event.event === "task_failed" && event.judge_error !== undefined) reasons.push(`Judge Error: ${event.judge_error}`);
    } catch { /* Ignore incomplete event lines. */ }
  }
  if (!reasons.length) return;
  const report = join(runDir, "morning-report.md");
  let text = existsSync(report) ? readFileSync(report, "utf8") : "# Morning report\n\n## What went wrong\n\n## Cost and time\n";
  const block = `<!-- crew infrastructure failures -->\n${reasons.map(reason => `- ${reason.replace(/[\r\n]/g, " ")}\n`).join("")}<!-- end crew infrastructure failures -->\n`;
  text = text.replace(/<!-- crew infrastructure failures -->\n[\s\S]*?<!-- end crew infrastructure failures -->\n/g, "");
  const heading = /^## What went wrong[^\n]*\n/m;
  text = heading.test(text) ? text.replace(heading, match => `${match}\n${block}`) : `${text}\n## What went wrong\n\n${block}`;
  const humanBlock = `<!-- crew human reasons -->\n${[...new Set(reasons)].map(reason => `- ${reason.replace(/[\r\n]/g, " ")}\n`).join("")}<!-- end crew human reasons -->\n`;
  text = text.replace(/<!-- crew human reasons -->\n[\s\S]*?<!-- end crew human reasons -->\n/g, "");
  const humanHeading = /^## Needs a human[^\n]*\n/m;
  text = humanHeading.test(text) ? text.replace(humanHeading, match => `${match}\n${humanBlock}`) : `${text}\n## Needs a human\n\n${humanBlock}`;
  text = text.replace(/(<!-- end crew human reasons -->\n)\s*- None identified\.\n/, "$1");
  writeFileSync(report, text, { mode: 0o600 });
}

// The ns report owns the rest of the document; add our disk ledger to its appendix.
export function addDiskTotal(runDir: string): void {
  addFailureReasons(runDir);
  const report = join(runDir, "morning-report.md");
  if (!existsSync(report)) return;
  const events = join(runDir, "events.jsonl");
  const total = existsSync(events) ? readFileSync(events, "utf8").split("\n").reduce((sum, line) => {
    try {
      const event = JSON.parse(line) as { event?: string; freed_bytes?: number };
      return sum + (event.event === "cleanup" && Number.isSafeInteger(event.freed_bytes) && event.freed_bytes! >= 0 ? event.freed_bytes! : 0);
    } catch { return sum; }
  }, 0) : 0;
  const text = readFileSync(report, "utf8");
  const heading = "## Cost and time\n";
  if (!text.includes(heading)) throw new Error("Report has no cost and time appendix");
  const withoutOld = text.replace(/^- Disk freed: \d+ bytes \(volume free-space change\)\.\n/gm, "");
  writeFileSync(report, withoutOld.replace(heading, `${heading}\n- Disk freed: ${total} bytes (volume free-space change).\n`));
}
