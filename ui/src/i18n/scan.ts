import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import ts from "typescript";

// RL-19, DESIGN.md 4.16: every user-visible string goes through t(). These
// checks run inside `npm test` (see gate.test.ts), so CI runs them too.

export type TextProblem = { file: string; line: number; text: string };

const USER_FACING_ATTRIBUTES = new Set(["title", "aria-label", "placeholder", "alt"]);
const SKIPPED_FILE = /\.(test|fixture)\.tsx?$/;
const SKIPPED_DIRS = new Set(["node_modules", "dist"]);
const HAS_LETTER = /\p{L}/u;
const IGNORE_MARK = "i18n-ignore";

/** Find JSX text and user-facing attributes that bypass t(). */
export function hardcodedTextProblems(file: string, source: string): TextProblem[] {
  if (SKIPPED_FILE.test(file.replace(/\\/g, "/"))) return [];

  const sf = ts.createSourceFile(file, source, ts.ScriptTarget.ES2022, true, ts.ScriptKind.TSX);
  const lines = source.split(/\r?\n/);
  const problems: TextProblem[] = [];

  const report = (pos: number, text: string): void => {
    const line = sf.getLineAndCharacterOfPosition(pos).line;
    const marked = (index: number): boolean => lines[index]?.includes(IGNORE_MARK) === true;
    if (marked(line) || (line > 0 && marked(line - 1))) return;
    problems.push({ file, line: line + 1, text: text.trim() });
  };

  const visit = (node: ts.Node): void => {
    if (ts.isJsxText(node)) {
      const raw = source.slice(node.pos, node.end);
      if (HAS_LETTER.test(raw)) report(node.pos + raw.search(/\S/), raw);
    } else if (ts.isJsxAttribute(node)) {
      checkAttribute(node);
    } else if (
      ts.isJsxExpression(node) &&
      (ts.isJsxElement(node.parent) || ts.isJsxFragment(node.parent))
    ) {
      const literal = literalText(node.expression);
      if (literal !== null && HAS_LETTER.test(literal)) report(node.getStart(sf), literal);
    }
    ts.forEachChild(node, visit);
  };

  const checkAttribute = (node: ts.JsxAttribute): void => {
    if (!USER_FACING_ATTRIBUTES.has(node.name.getText(sf))) return;
    const init = node.initializer;
    if (init === undefined) return;
    const literal = ts.isJsxExpression(init) ? literalText(init.expression) : literalText(init);
    if (literal !== null && HAS_LETTER.test(literal)) report(init.getStart(sf), literal);
  };

  visit(sf);
  return problems;
}

function literalText(node: ts.Node | undefined): string | null {
  if (node === undefined) return null;
  if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return node.text;
  return null;
}

/** Scan every .tsx file under root, skipping node_modules and dist. */
export function scanSourceTree(root: string): TextProblem[] {
  const problems: TextProblem[] = [];
  const walk = (dir: string): void => {
    for (const entry of readdirSync(dir)) {
      const full = join(dir, entry);
      if (statSync(full).isDirectory()) {
        if (!SKIPPED_DIRS.has(entry)) walk(full);
      } else if (entry.endsWith(".tsx")) {
        problems.push(...hardcodedTextProblems(relative(root, full), readFileSync(full, "utf-8")));
      }
    }
  };
  walk(root);
  return problems;
}

function leaves(node: Record<string, unknown>, prefix = ""): Map<string, string> {
  const out = new Map<string, string>();
  for (const [key, value] of Object.entries(node)) {
    const path = prefix === "" ? key : `${prefix}.${key}`;
    if (typeof value === "string") {
      out.set(path, value);
    } else if (value !== null && typeof value === "object") {
      for (const [k, v] of leaves(value as Record<string, unknown>, path)) out.set(k, v);
    } else {
      out.set(path, "");
    }
  }
  return out;
}

/** AC-24: en.json and zh.json have identical key sets and no empty values. */
export function keyProblems(en: Record<string, unknown>, zh: Record<string, unknown>): string[] {
  const enLeaves = leaves(en);
  const zhLeaves = leaves(zh);
  const problems: string[] = [];
  for (const key of enLeaves.keys()) {
    if (!zhLeaves.has(key)) problems.push(`zh is missing key "${key}"`);
  }
  for (const key of zhLeaves.keys()) {
    if (!enLeaves.has(key)) problems.push(`en is missing key "${key}"`);
  }
  for (const [key, value] of enLeaves) {
    if (value.trim() === "") problems.push(`en has an empty translation for "${key}"`);
  }
  for (const [key, value] of zhLeaves) {
    if (value.trim() === "") problems.push(`zh has an empty translation for "${key}"`);
  }
  return problems;
}
