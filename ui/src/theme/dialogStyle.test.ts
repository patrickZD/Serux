// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "dialog.css"), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");

/** The declarations of every rule whose selector list names `selector` exactly. */
const rules = (selector: string): string => {
  const out: string[] = [];
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (m[1]?.split(",").some((s) => s.trim() === selector)) {
      out.push(m[2] ?? "");
    }
  }
  return out.join("\n");
};

describe("dialog backdrop centering", () => {
  const backdrop = rules(".srx-dialog-backdrop");

  it("uses fixed positioning to cover the viewport", () => {
    expect(backdrop).toMatch(/position:\s*fixed/);
    expect(backdrop).toMatch(/inset:\s*0/);
  });

  it("uses flex to center children horizontally", () => {
    expect(backdrop).toMatch(/display:\s*flex/);
    expect(backdrop).toMatch(/justify-content:\s*center/);
  });

  it("--center modifier centers vertically", () => {
    const center = rules(".srx-dialog-backdrop.srx-dialog-backdrop--center");
    expect(center).toMatch(/align-items:\s*center/);
  });
});

describe("notice box styling (external link warning)", () => {
  const notice = rules(".srx-nf__notice");

  it("uses theme variables for colours, not hard-coded values", () => {
    expect(notice).not.toMatch(/#[0-9a-f]{3,8}\b/i);
  });

  it("has a subtle border instead of a heavy warn border", () => {
    // The border should not be a thick left accent bar
    expect(notice).not.toMatch(/border-left:\s*3px/);
  });
});

describe("fingerprint monospace styling", () => {
  const sshCss = readFileSync(resolve(here, "../serial/serial.css"), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");
  const monoRules = (sel: string): string => {
    const out: string[] = [];
    for (const m of sshCss.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
      if (m[1]?.split(",").some((s) => s.trim() === sel)) {
        out.push(m[2] ?? "");
      }
    }
    return out.join("\n");
  };

  it("uses a monospace font family", () => {
    const mono = monoRules(".srx-nf__mono");
    expect(mono).toMatch(/font-family:.*monospace/);
  });
});
