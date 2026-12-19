import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Preserve infrastructure diagnostics in the human summary, including when ns cannot run.
function failureReasons(runDir: string): string[] {
  const events = join(runDir, "events.jsonl");
  if (!existsSync(events)) return [];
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
  return reasons;
}

function updateReasonFile(path: string, reasons: string[], summary: boolean): void {
  if (!existsSync(path)) {
    writeFileSync(path, summary
      ? "# Morning report\n\n## What went wrong\n\n## Needs you\n"
      : "# Morning report details\n\n## What went wrong (and what the crew did about it)\n\n## Needs a human\n", { mode: 0o600 });
  }
  let text = readFileSync(path, "utf8");
  const block = `<!-- crew infrastructure failures -->\n${reasons.map(reason => `- ${reason.replace(/[\r\n]/g, " ")}\n`).join("")}<!-- end crew infrastructure failures -->\n`;
  text = text.replace(/<!-- crew infrastructure failures -->\n[\s\S]*?<!-- end crew infrastructure failures -->\n/g, "");
  const wrong = summary ? /^## What went wrong[^\n]*\n/m : /^## What went wrong \(and what the crew did about it\)[^\n]*\n/m;
  text = wrong.test(text) ? text.replace(wrong, match => `${match}\n${block}`) : `${text}\n## What went wrong\n\n${block}`;
  const unique = [...new Set(reasons)];
  const humanBlock = `<!-- crew human reasons -->\n${unique.map(reason => `- ${reason.replace(/[\r\n]/g, " ")}\n`).join("")}<!-- end crew human reasons -->\n`;
  text = text.replace(/<!-- crew human reasons -->\n[\s\S]*?<!-- end crew human reasons -->\n/g, "");
  const human = summary ? /^## Needs you[^\n]*\n/m : /^## Needs a human[^\n]*\n/m;
  text = human.test(text) ? text.replace(human, match => `${match}\n${humanBlock}`) : `${text}\n## Needs a human\n\n${humanBlock}`;
  text = text.replace(/(<!-- end crew human reasons -->\n)\s*- None identified\.\n/, "$1");
  writeFileSync(path, text, { mode: 0o600 });
}

export function addFailureReasons(runDir: string): void {
  const reasons = failureReasons(runDir);
  if (!reasons.length) return;
  updateReasonFile(join(runDir, "morning-report.md"), reasons, true);
  updateReasonFile(join(runDir, "morning-report-details.md"), reasons, false);
}

function addDiskTo(path: string, heading: RegExp): void {
  if (!existsSync(path)) return;
  const events = join(path, "..", "events.jsonl");
  let removed = 0, volume = 0;
  if (existsSync(events)) for (const line of readFileSync(events, "utf8").split("\n")) {
    try {
      const event = JSON.parse(line) as { event?: string; freed_bytes?: number; removed_bytes?: number };
      if (event.event !== "cleanup") continue;
      if (Number.isSafeInteger(event.removed_bytes) && event.removed_bytes! >= 0) removed += event.removed_bytes!;
      if (Number.isSafeInteger(event.freed_bytes) && event.freed_bytes! >= 0) volume += event.freed_bytes!;
    } catch { /* Ignore incomplete event lines. */ }
  }
  const text = readFileSync(path, "utf8");
  const withoutOld = text.replace(/^- Disk freed: .*\n/gm, "");
  // Only the bytes the crew deleted are its own; a run recorded before that was measured
  // carries the whole volume's free-space change, which other programs also cause.
  const line = removed > 0
    ? `- Disk freed: ${removed} bytes (removed by the crew).\n`
    : volume > 0
      ? `- Disk freed: ${volume} bytes (not recorded for the crew's own deletions; this is the whole volume's free-space change, which other programs on this machine also cause).\n`
      : "";
  if (!line) { writeFileSync(path, withoutOld); return; }
  const match = heading.exec(withoutOld);
  writeFileSync(path, match ? withoutOld.replace(heading, `${match[0]}\n${line}`) : withoutOld);
}

// The ns report owns the rest of the document; add our disk ledger to both files.
export function addDiskTotal(runDir: string): void {
  addFailureReasons(runDir);
  const summary = join(runDir, "morning-report.md");
  const details = join(runDir, "morning-report-details.md");
  if (existsSync(summary)) {
    const text = readFileSync(summary, "utf8");
    addDiskTo(summary, text.includes("## Money\n") ? /^## Money[^\n]*\n/m : /^## Cost and time[^\n]*\n/m);
  }
  if (existsSync(details)) addDiskTo(details, /^## Cost and time[^\n]*\n/m);
}
