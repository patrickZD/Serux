import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";

import { describe, expect, it } from "vitest";

// DESIGN.md 3.1.12: every dialog can be moved, and the window itself never
// scrolls. These read the source, so a new dialog that forgets either fails here.

const SRC = resolve(__dirname, "..");

/** Modal surfaces that are not moved, each with the reason. */
const NOT_MOVED: Record<string, string> = {
  // First start: the prompt is the whole window, not a card over it.
  "i18n/LanguagePrompt.tsx": "full window",
  "theme/ThemePrompt.tsx": "full window",
  // A question drawn inside the settings card; it moves with that card.
  "settings/Storage.tsx": "inside the settings card",
  // A launcher pinned under the title bar that closes on the first pick or click outside.
  "palette/CommandPalette.tsx": "launcher",
  // The what's-new carousel is fixed in the middle (DESIGN.md 3.1.13).
  "shell/WhatsNew.tsx": "fixed carousel",
  // Help, About is fixed in the middle like the carousel (DESIGN.md 3.1.13).
  "shell/AboutDialog.tsx": "fixed in the middle",
  // Compact prompts fixed in the centre: they block everything else and close quickly.
  "terminal/PasteGuard.tsx": "compact fixed prompt",
  "ssh/SecureInput.tsx": "compact fixed prompt",
  "ssh/LoginInput.tsx": "compact fixed prompt",
};

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      return name === "preview" || name === "test" ? [] : sources(path);
    }
    return /\.tsx$/.test(name) && !/\.test\.tsx$/.test(name) ? [path] : [];
  });
}

const dialogs = sources(SRC)
  .map((path) => ({ file: relative(SRC, path).replace(/\\/g, "/"), text: readFileSync(path, "utf8") }))
  .filter(({ text }) => text.includes('aria-modal="true"') || text.includes("srx-dialog-backdrop"));

describe("dialogs (DESIGN.md 3.1.12)", () => {
  it("finds the dialogs it checks", () => {
    expect(dialogs.length).toBeGreaterThanOrEqual(12);
  });

  it.each(dialogs.filter((d) => !(d.file in NOT_MOVED)).map((d) => [d.file, d.text]))(
    "%s can be moved",
    (_file, text) => {
      expect(text).toMatch(/useDraggable|DraggableCard/);
    },
  );

  it("lists as not moved only files that are dialogs", () => {
    const found = new Set(dialogs.map((d) => d.file));
    for (const file of Object.keys(NOT_MOVED)) {
      expect(found.has(file), file).toBe(true);
    }
  });
});

describe("no window scrollbars (DESIGN.md 3.1.12)", () => {
  it("never lets the page itself scroll", () => {
    // The rule lives in a stylesheet and not in index.html: an inline <style> there is
    // hashed into the CSP of a release build, which makes the browser ignore 'unsafe-inline'
    // and blocks the styles xterm.js adds at run time (tools/test_tauri_config.py).
    const css = readFileSync(resolve(__dirname, "page.css"), "utf8");
    const html = readFileSync(resolve(SRC, "..", "index.html"), "utf8");

    expect(css).toMatch(/#root\s*\{[^}]*overflow:\s*hidden/);
    expect(html).not.toMatch(/<style[\s>]/i);
  });

  it("never lets a dialog backdrop scroll: the card scrolls inside", () => {
    const css = readFileSync(resolve(__dirname, "dialog.css"), "utf8");
    const backdrop = /\.srx-dialog-backdrop\s*\{([^}]*)\}/.exec(css)?.[1] ?? "";

    expect(backdrop).toMatch(/overflow:\s*hidden/);
    expect(backdrop).not.toMatch(/overflow(-y|-x)?:\s*(auto|scroll)/);
    expect(css).toMatch(/max-height:\s*calc\(100vh - 56px\)/);
  });
});
