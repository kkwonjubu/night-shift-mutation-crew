// Test-only preload for platforms that cannot execute the system ps binary.
import childProcess from "node:child_process";
import { syncBuiltinESMExports } from "node:module";

const original = childProcess.execFileSync;
childProcess.execFileSync = ((file: string, ...args: unknown[]) => {
  if (file === "/bin/ps") return process.env.TEST_PS_OUTPUT ?? "";
  return (original as (...parameters: unknown[]) => unknown)(file, ...args);
}) as typeof childProcess.execFileSync;
syncBuiltinESMExports();
