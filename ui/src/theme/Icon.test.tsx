import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { ICON_NAMES, Icon } from "./Icon";
import { LUCIDE_NAMES, SHAPES } from "./lucide";

afterEach(cleanup);

describe("Icon (DESIGN.md 3.1.14)", () => {
  it.each(ICON_NAMES)("draws %s as a Lucide line icon: 24 px grid, 1.75 px round stroke", (name) => {
    const { container } = render(<Icon name={name} />);
    const svg = container.querySelector("svg");

    expect(svg?.getAttribute("viewBox")).toBe("0 0 24 24");
    expect(svg?.getAttribute("stroke-width")).toBe("1.75");
    expect(svg?.getAttribute("stroke-linecap")).toBe("round");
    expect(svg?.getAttribute("fill")).toBe("none");
    expect(svg?.childElementCount).toBeGreaterThan(0);
  });

  it("takes the text colour, so the theme sets it (RL-19)", () => {
    const { container } = render(<Icon name="serial" />);

    expect(container.querySelector("svg")?.getAttribute("stroke")).toBe("currentColor");
  });

  it("is hidden from screen readers: the control around it is named instead", () => {
    const { container } = render(<Icon name="close" />);

    expect(container.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
  });

  it("has shapes for every name and a Lucide source for every shape", () => {
    expect(Object.keys(SHAPES).sort()).toEqual(Object.keys(LUCIDE_NAMES).sort());
  });

  it("holds only geometry: no script, link, style or colour can come in with an icon", () => {
    const allowed = new Set(["path", "circle", "rect", "line", "polyline", "polygon", "ellipse"]);
    for (const shapes of Object.values(SHAPES)) {
      for (const [tag, attrs] of shapes) {
        expect(allowed.has(tag)).toBe(true);
        for (const [key, value] of Object.entries(attrs)) {
          expect(key).toMatch(/^(d|cx|cy|r|rx|ry|x|y|width|height|x1|y1|x2|y2|points)$/);
          expect(value).toMatch(/^[-0-9a-zA-Z.,\s]*$/);
        }
      }
    }
  });

  it("keeps the Lucide licence in a comment the build does not strip (ISC needs it in every copy)", () => {
    const source = readFileSync(resolve(__dirname, "lucide.ts"), "utf8");

    // esbuild keeps /*! ... */ and @license comments when it minifies.
    expect(source.startsWith("/*!")).toBe(true);
    expect(source).toContain("@license");
    expect(source).toContain("Copyright (c) 2026 Lucide Icons and Contributors");
    expect(source).toContain("Copyright (c) 2013-present Cole Bemis");
  });

  it("draws the timeline as staggered bars, unlike the clock and the history arrow", () => {
    const shapes = SHAPES.timeline;

    expect(shapes.length).toBeGreaterThan(1);
    expect(shapes.some(([tag]) => tag === "circle")).toBe(false);
    expect(JSON.stringify(shapes)).not.toBe(JSON.stringify(SHAPES.clock));
    expect(JSON.stringify(shapes)).not.toBe(JSON.stringify(SHAPES.history));
  });

  it("uses the timeline icon for the timeline entry points, not the clock", () => {
    for (const file of ["../ai/AiPanel.tsx", "../timeline/TimelineView.tsx"]) {
      const source = readFileSync(resolve(__dirname, file), "utf8");
      expect(source, file).toContain('name="timeline"');
      expect(source, file).not.toContain('name="clock"');
    }
  });

  it("is the only place that draws a UI icon: no component keeps hand-drawn paths of its own", () => {
    for (const file of ["../shell/TitleBar.tsx", "../shell/Toolstrip.tsx", "../shell/TabBar.tsx", "../shell/DeviceBar.tsx"]) {
      const source = readFileSync(resolve(__dirname, file), "utf8");
      expect(source, file).not.toMatch(/<svg|<path/);
    }
  });
});
