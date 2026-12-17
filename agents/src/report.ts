import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// The ns report owns the rest of the document; add our disk ledger to its appendix.
export function addDiskTotal(runDir: string): void {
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
