import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

// RL-19: colors come from --srx-* variables. tokens.css is the only place for
// color values, so any hex or color function in .ts and .tsx is a violation.

export type ColorProblem = { file: string; line: number; text: string };

const SKIPPED_FILE = /\.(test|fixture)\.tsx?$/;
const SKIPPED_DIRS = new Set(["node_modules", "dist"]);
const IGNORE_MARK = "color-ignore";
// #rgb, #rgba, #rrggbb, #rrggbbaa inside a string, and the CSS color functions.
const COLOR = /(["'`(\s:,])#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})(?![0-9a-zA-Z_-])|\b(?:rgba?|hsla?)\(/g;

/** Find hardcoded color values in one source file. */
export function hardcodedColorProblems(file: string, source: string): ColorProblem[] {
  if (SKIPPED_FILE.test(file.replace(/\\/g, "/"))) return [];

  const lines = source.split(/\r?\n/);
  const problems: ColorProblem[] = [];
  lines.forEach((text, index) => {
    const marked = text.includes(IGNORE_MARK) || (lines[index - 1]?.includes(IGNORE_MARK) ?? false);
    if (marked) return;
    // Drop line comments so "see #123" or a commented-out color does not count.
    const code = text.replace(/\/\/.*$/, "");
    for (const match of code.matchAll(COLOR)) {
      const hex = /#[0-9a-fA-F]+/.exec(match[0]);
      // A short all-digit value such as "#123" reads as an issue number, not a color.
      if (hex !== null && !isLikelyColor(hex[0].slice(1))) continue;
      problems.push({ file, line: index + 1, text: text.trim() });
    }
  });
  return problems;
}

function isLikelyColor(digits: string): boolean {
  if (digits.length === 6 || digits.length === 8) return true;
  // 3 and 4 digit hex: an all-digit value such as "#123" reads as an issue number.
  return /[a-fA-F]/.test(digits);
}

/** Scan every .ts and .tsx file under root, skipping node_modules and dist. */
export function scanColorTree(root: string): ColorProblem[] {
  const problems: ColorProblem[] = [];
  const walk = (dir: string): void => {
    for (const entry of readdirSync(dir)) {
      const full = join(dir, entry);
      if (statSync(full).isDirectory()) {
        if (!SKIPPED_DIRS.has(entry)) walk(full);
      } else if (/\.tsx?$/.test(entry)) {
        problems.push(...hardcodedColorProblems(relative(root, full), readFileSync(full, "utf-8")));
      }
    }
  };
  walk(root);
  return problems;
}
