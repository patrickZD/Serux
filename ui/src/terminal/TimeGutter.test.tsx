import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { TimeGutter } from "./TimeGutter";

afterEach(() => cleanup());

const noon = Date.UTC(2026, 10, 18, 12, 0, 0, 123);

describe("TimeGutter", () => {
  it("shows one cell per visible row, each with the time of its line", () => {
    render(
      <TimeGutter
        rows={4}
        firstLine={10}
        stamps={[
          { line: 10, ms: noon },
          { line: 12, ms: noon + 1000 },
        ]}
        zoneOffsetMinutes={0}
        hidden={false}
      />,
    );

    const cells = screen.getAllByTestId("gutter-cell").map((c) => c.textContent);

    // Rows 10 and 11 belong to the first stamp, rows 12 and 13 to the second.
    expect(cells).toEqual(["12:00:00.123", "", "12:00:01.123", ""]);
  });

  it("shows the time only on the first row of a stamped line, so a wrapped line is not repeated", () => {
    render(
      <TimeGutter
        rows={3}
        firstLine={0}
        stamps={[{ line: 0, ms: noon }]}
        zoneOffsetMinutes={0}
        hidden={false}
      />,
    );

    expect(screen.getAllByTestId("gutter-cell").map((c) => c.textContent)).toEqual([
      "12:00:00.123",
      "",
      "",
    ]);
  });

  it("is empty above the first stamp", () => {
    render(
      <TimeGutter
        rows={2}
        firstLine={0}
        stamps={[{ line: 5, ms: noon }]}
        zoneOffsetMinutes={0}
        hidden={false}
      />,
    );

    expect(screen.getAllByTestId("gutter-cell").map((c) => c.textContent)).toEqual(["", ""]);
  });

  it("uses the zone offset it is given", () => {
    render(
      <TimeGutter
        rows={1}
        firstLine={0}
        stamps={[{ line: 0, ms: noon }]}
        zoneOffsetMinutes={480}
        hidden={false}
      />,
    );

    expect(screen.getByTestId("gutter-cell").textContent).toBe("20:00:00.123");
  });

  it("renders nothing when hidden, such as in the alternate screen or with the setting off", () => {
    const { container } = render(
      <TimeGutter
        rows={3}
        firstLine={0}
        stamps={[{ line: 0, ms: noon }]}
        zoneOffsetMinutes={0}
        hidden
      />,
    );

    expect(container.textContent).toBe("");
    expect(screen.queryAllByTestId("gutter-cell")).toHaveLength(0);
  });

  it("is not read out by a screen reader, because the terminal text is the content", () => {
    render(
      <TimeGutter rows={1} firstLine={0} stamps={[]} zoneOffsetMinutes={0} hidden={false} />,
    );

    expect(screen.getByTestId("time-gutter").getAttribute("aria-hidden")).toBe("true");
  });
  it("keeps the time of a line that has scrolled partly out of view on the top row", () => {
    // The viewport starts at line 11, in the middle of a line stamped at line 10.
    render(
      <TimeGutter
        rows={3}
        firstLine={11}
        stamps={[
          { line: 10, ms: noon },
          { line: 13, ms: noon + 2000 },
        ]}
        zoneOffsetMinutes={0}
        hidden={false}
      />,
    );

    expect(screen.getAllByTestId("gutter-cell").map((c) => c.textContent)).toEqual([
      "12:00:00.123",
      "",
      "12:00:02.123",
    ]);
  });

  it("gives each cell the height of a terminal row, so the times stay on their rows", () => {
    render(
      <TimeGutter
        rows={3}
        firstLine={0}
        stamps={[{ line: 0, ms: noon }]}
        zoneOffsetMinutes={0}
        hidden={false}
        rowHeightPx={23.5}
      />,
    );

    const heights = screen.getAllByTestId("gutter-cell").map((c) => (c as HTMLElement).style.height);

    expect(heights).toEqual(["23.5px", "23.5px", "23.5px"]);
  });

  it("falls back to sharing the column evenly when the row height is not known yet", () => {
    render(
      <TimeGutter rows={2} firstLine={0} stamps={[]} zoneOffsetMinutes={0} hidden={false} />,
    );

    const cell = screen.getAllByTestId("gutter-cell")[0] as HTMLElement;

    expect(cell.style.height).toBe("");
  });

  it.each([0, -3, Number.NaN])("ignores a row height of %s", (bad) => {
    render(
      <TimeGutter
        rows={1}
        firstLine={0}
        stamps={[]}
        zoneOffsetMinutes={0}
        hidden={false}
        rowHeightPx={bad}
      />,
    );

    expect((screen.getByTestId("gutter-cell") as HTMLElement).style.height).toBe("");
  });
});
