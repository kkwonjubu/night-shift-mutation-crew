import { test } from "node:test";
import assert from "node:assert/strict";
import { linesWithNewlines } from "../src/crew.js";

test("lines retain newlines and any unterminated final line", () => {
  for (const [input, expected] of [
    ["", []],
    ["\n\n", ["\n", "\n"]],
    ["single", ["single"]],
    ["first\nsecond\n", ["first\n", "second\n"]],
    ["first\n\nlast", ["first\n", "\n", "last"]],
    ["first\r\nlast\r", ["first\r\n", "last\r"]],
  ] as Array<[string, string[]]>) {
    assert.deepEqual(linesWithNewlines(input), expected);
  }
});
