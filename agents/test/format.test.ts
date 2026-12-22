import { after, test } from "node:test";
import assert from "node:assert/strict";
import { spawn, type ChildProcess } from "node:child_process";
import { chmodSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { randomBytes } from "node:crypto";

const executable = resolve("dist/src/crew.js");

// The crew resolves rustfmt from its own PATH, so both fakes live in one directory it sees first.
const tools = mkdtempSync(join(tmpdir(), "format-bin-"));
writeFileSync(join(tools, "rustfmt"), `#!/bin/sh
edition=""
while [ $# -gt 0 ]; do
  case "$1" in
    --edition) edition="$2"; shift 2 ;;
    *) shift ;;
  esac
done
[ -z "$RUSTFMT_EDITION_FILE" ] || printf '%s' "$edition" > "$RUSTFMT_EDITION_FILE"
if [ -n "$RUSTFMT_FAIL" ]; then cat >/dev/null; exit 1; fi
printf '// formatted\\n'
cat
`);
chmodSync(join(tools, "rustfmt"), 0o700);
// The crew only asks the suite which added test names ran.
writeFileSync(join(tools, "cargo"), "#!/bin/sh\nexit 0\n");
chmodSync(join(tools, "cargo"), 0o700);
after(() => rmSync(tools, { recursive: true, force: true }));

const NEW = "tests/formatted new.rs";
const EXISTING = "src/main.rs";

function script(file: string, body: string): void {
  writeFileSync(file, `#!${process.execPath}\n${body}\n`);
  chmodSync(file, 0o700);
}

// The fake writer leaves one unformatted file the attempt created and one it only edited.
function writerProgram(): string {
  return `
const fs = require('node:fs');
fs.mkdirSync('tests', { recursive: true });
fs.writeFileSync(${JSON.stringify(NEW)}, 'fn   spaced_new( ) {   }\\n');
fs.appendFileSync(${JSON.stringify(EXISTING)}, '\\n#[cfg(test)]\\nmod added { #[test] fn added_behavior() { } }\\n');
console.log(JSON.stringify({ session_id: 'sess-format', outcome: { status: 'completed' }, final_text: 'CHECKS: the new test checks behavior' }));
`;
}

interface Fixture {
  id: string; root: string; dir: string; edition: string; launch: (extra?: NodeJS.ProcessEnv) => ChildProcess;
  events: () => Array<Record<string, any>>; cleanup: () => void;
}

function fixture(): Fixture {
  const id = `format-test-${randomBytes(8).toString("hex")}`;
  const root = mkdtempSync(join(tmpdir(), "night-shift-format-"));
  const dir = resolve("runs", id);
  const ns = join(root, "ns");
  script(ns, "console.log(JSON.stringify({ caught: 0, missed: 0, timeout: 0, unviable: 0, total: 0 }));");
  const writer = join(root, "writer");
  script(writer, writerProgram());
  const edition = join(root, "edition");
  return {
    id, root, dir, edition,
    launch: (extra: NodeJS.ProcessEnv = {}) => spawn(process.execPath, [executable], {
      cwd: process.cwd(),
      env: { ...process.env, PATH: `${tools}:${process.env.PATH}`, NS_FAKE: "1", NS_RUN_ID: id, NS_TMP_ROOT: root, NS_FAKE_TIRION_BINARY: writer, NS_FAKE_NS_BINARY: ns, NS_MAX_TASKS: "1", RUSTFMT_EDITION_FILE: edition, ...extra },
      stdio: ["ignore", "ignore", "pipe"],
    }),
    events: () => existsSync(join(dir, "events.jsonl")) ? readFileSync(join(dir, "events.jsonl"), "utf8").trim().split("\n").filter(Boolean).map(line => JSON.parse(line) as Record<string, any>) : [],
    cleanup: () => { rmSync(root, { recursive: true, force: true }); rmSync(dir, { recursive: true, force: true }); },
  };
}

function exit(child: ChildProcess): Promise<{ code: number | null; stderr: string }> {
  let stderr = "";
  child.stderr?.on("data", data => { stderr += String(data); });
  return new Promise((resolvePromise, reject) => {
    child.once("error", reject);
    child.once("close", code => resolvePromise({ code, stderr }));
  });
}

// The attempt's own record: the saved diff once the task is terminal, the copy while it is not.
function attemptDiff(f: Fixture): string {
  const files: string[] = [];
  const stack = [f.root, f.dir];
  while (stack.length) {
    const dir = stack.pop()!;
    if (!existsSync(dir)) continue;
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) { if (entry.name !== ".git") stack.push(path); continue; }
      if (entry.name === "attempt-1.diff") files.push(path);
    }
  }
  assert.ok(files.length, "the first attempt left a diff");
  const diff = files.map(file => readFileSync(file, "utf8")).find(text => text.includes(NEW));
  assert.ok(diff, `the diff names ${NEW}`);
  return diff!;
}

function section(diff: string, path: string): string {
  return diff.split(/^diff --git /m).find(part => part.includes(path)) ?? "";
}

test("a new Rust file is formatted before its diff is taken and an existing file is left as written", async () => {
  const f = fixture();
  try {
    const result = await exit(f.launch());
    assert.equal(result.code, 0, result.stderr);
    const diff = attemptDiff(f);
    const added = section(diff, NEW);
    assert.match(added, /\+.*\/\/ formatted/, "the new file carries the formatter's output");
    assert.match(added, /spaced_new/, "the attempt's own text is kept");
    const edited = section(diff, EXISTING);
    assert.ok(edited, "the edited file is in the diff");
    assert.ok(!edited.includes("// formatted"), "an existing file is never formatted");
    assert.match(readFileSync(f.edition, "utf8"), /^\d{4}$/, "rustfmt ran with the package edition");
    assert.equal(readFileSync(f.edition, "utf8"), "2024", "the workload package's own edition");
    assert.deepEqual(f.events().filter(event => event.event === "format_skipped"), []);
  } finally { f.cleanup(); }
});

test("a formatter that fails leaves the file as written and is recorded once before the verdict", async () => {
  const f = fixture();
  try {
    const result = await exit(f.launch({ RUSTFMT_FAIL: "1" }));
    assert.equal(result.code, 0, result.stderr);
    const events = f.events();
    const skipped = events.filter(event => event.event === "format_skipped" && event.attempt === 1);
    assert.equal(skipped.length, 1, "recorded once for the attempt");
    assert.match(String(skipped[0].reason), /rustfmt failed/);
    const verdict = events.findIndex(event => event.event === "verdict");
    assert.ok(verdict > 0, "the attempt still reaches its verdict");
    assert.ok(events.indexOf(skipped[0]) < verdict, "the format is decided before the verdict");
    const added = section(attemptDiff(f), NEW);
    assert.ok(!added.includes("// formatted"), "the file is left exactly as the writer wrote it");
    assert.match(added, /spaced_new/);
  } finally { f.cleanup(); }
});
