// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const css = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), "shell.css"), "utf-8");

// Prove-It: while one bar was dragged, every splitter in the window was lit,
// because the highlight was keyed on the class the drag puts on the whole page.
describe("splitter highlight", () => {
  it("is not keyed on the page-wide drag class", () => {
    expect(css).not.toMatch(/\.srx-resizing\s+\.srx-splitter::after/);
  });

  it("lights the splitter that is being dragged", () => {
    expect(css).toMatch(/\.srx-splitter\[data-dragging="true"\]::after/);
  });
});
