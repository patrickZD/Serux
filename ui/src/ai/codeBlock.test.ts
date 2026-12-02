import { describe, expect, it } from "vitest";

import { fileNameFor, pasteCommand } from "./codeBlock";

// DESIGN.md 3.6.6: "paste into terminal" takes a single-line command with no control
// character at all (tab included); the person presses Enter themselves.
describe("pasteCommand", () => {
  it.each([
    ["ip addr show", { command: "ip addr show" }],
    ["$ ip addr show", { command: "ip addr show" }],
    ["ls -la\n", { command: "ls -la" }],
    ["  uname -a  ", { command: "uname -a" }],
    ["echo '中文 ok'", { command: "echo '中文 ok'" }],
  ])("accepts %j", (text, expected) => {
    expect(pasteCommand(text)).toEqual(expected);
  });

  it.each([
    ["", "empty"],
    ["\n", "empty"],
    ["   ", "empty"],
    ["$ ", "empty"],
    ["ls\nls", "multiline"],
    ["ls\n\n", "multiline"],
    ["cd /tmp\nls", "multiline"],
    ["ls\tfoo", "control"],
    ["ls\u0003", "control"],
    ["ls\u001b[31m", "control"],
    ["ls\u007f", "control"],
    ["ls\r\nls", "multiline"],
    ["ls\r", "control"],
    ["\tls", "control"],
    ["ls\u0000", "control"],
  ])("refuses %j as %s", (text, why) => {
    expect(pasteCommand(text)).toEqual({ blocked: why });
  });
});

describe("fileNameFor", () => {
  it.each([
    ["bash", "code.sh"],
    ["sh", "code.sh"],
    ["Bash", "code.sh"],
    ["json", "code.json"],
    ["yaml", "code.yaml"],
    ["toml", "code.toml"],
    ["py", "code.py"],
    ["c", "code.c"],
    ["h", "code.h"],
    ["", "code.txt"],
    ["klingon", "code.txt"],
    ["../../x", "code.txt"],
    ["bash extra words", "code.sh"],
  ])("names a %j block %s", (lang, name) => {
    expect(fileNameFor(lang)).toBe(name);
  });
});
