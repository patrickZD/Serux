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
    expect(cells).toEqual(["11-18 12:00:00.123", "", "12:00:01.123", ""]);
  });

  it("shows the date on the first row that has a time, and only the clock on the rest of the day", () => {
    render(
      <TimeGutter
        rows={3}
        firstLine={0}
        stamps={[
          { line: 0, ms: noon },
          { line: 2, ms: noon + 1000 },
        ]}
        zoneOffsetMinutes={0}
        hidden={false}
      />,
    );

    expect(screen.getAllByTestId("gutter-cell").map((c) => c.textContent)).toEqual([
      "11-18 12:00:00.123",
      "",
      "12:00:01.123",
    ]);
  });

  it("shows the date again on the row where the day changes", () => {
    const lateNight = Date.UTC(2026, 10, 18, 23, 59, 59, 900);
    const after = Date.UTC(2026, 10, 19, 0, 0, 0, 100);
    render(
      <TimeGutter
        rows={3}
        firstLine={0}
        stamps={[
          { line: 0, ms: lateNight },
          { line: 1, ms: lateNight + 50 },
          { line: 2, ms: after },
        ]}
        zoneOffsetMinutes={0}
        hidden={false}
      />,
    );

    // The third row is a new day, so it carries the date again.
    expect(screen.getAllByTestId("gutter-cell").map((c) => c.textContent)).toEqual([
      "11-18 23:59:59.900",
      "23:59:59.950",
      "11-19 00:00:00.100",
    ]);
  });

  describe("every line shows its time (DESIGN.md 3.1.10)", () => {
    const at = Date.UTC(2026, 10, 18, 12, 0, 0, 0);
    const cells = (stamps: Array<{ line: number; ms: number }>, rows = stamps.length) => {
      render(<TimeGutter rows={rows} firstLine={0} stamps={stamps} zoneOffsetMinutes={0} hidden={false} />);
      return screen.getAllByTestId("gutter-cell");
    };
    const dim = (c: HTMLElement) => c.className.includes("srx-gutter__cell--same");

    it("shows a time on every line of a burst, with the date only on the first", () => {
      const out = cells([
        { line: 0, ms: at },
        { line: 1, ms: at + 3 },
        { line: 2, ms: at + 31 },
        { line: 3, ms: at + 1500 },
      ]);

      expect(out.map((c) => c.textContent)).toEqual([
        "11-18 12:00:00.000",
        "12:00:00.003",
        "12:00:00.031",
        "12:00:01.500",
      ]);
    });

    it("never leaves a stamped line blank, even when it is the same time as the line above", () => {
      const out = cells([
        { line: 0, ms: at },
        { line: 1, ms: at },
        { line: 2, ms: at },
      ]);

      expect(out.map((c) => c.textContent)).toEqual(["11-18 12:00:00.000", "12:00:00.000", "12:00:00.000"]);
    });

    it("dims a time that is the same to the millisecond as the line above, and only then", () => {
      const out = cells([
        { line: 0, ms: at },
        { line: 1, ms: at },
        { line: 2, ms: at + 1 },
        { line: 3, ms: at + 1 },
        { line: 4, ms: at },
      ]);

      expect(out.map((c) => dim(c as HTMLElement))).toEqual([false, true, false, true, false]);
    });

    it("compares with the line above even when a wrapped row sits between", () => {
      // Line 1 is the rest of line 0 (no stamp), so line 2 is compared with line 0.
      const out = cells(
        [
          { line: 0, ms: at },
          { line: 2, ms: at },
        ],
        3,
      );

      expect(out.map((c) => dim(c as HTMLElement))).toEqual([false, false, true]);
      expect(out.map((c) => c.textContent)).toEqual(["11-18 12:00:00.000", "", "12:00:00.000"]);
    });

    it("does not dim the first row, and a new day is shown with its date and not dimmed", () => {
      const out = cells([{ line: 0, ms: at }]);

      expect(dim(out[0] as HTMLElement)).toBe(false);
    });

    it("keeps every line's own time in its hover text", () => {
      const out = cells([
        { line: 0, ms: at },
        { line: 1, ms: at + 31 },
      ]);

      expect(out[1]?.getAttribute("title")).toBe("2026-11-18 12:00:00.031");
    });
  });

  it("decides the day in the zone it was given, not in UTC", () => {
    const a = Date.UTC(2026, 10, 18, 15, 0, 0, 0);
    const b = Date.UTC(2026, 10, 18, 17, 0, 0, 0);
    render(
      <TimeGutter
        rows={2}
        firstLine={0}
        stamps={[
          { line: 0, ms: a },
          { line: 1, ms: b },
        ]}
        zoneOffsetMinutes={480}
        hidden={false}
      />,
    );

    // 23:00 on the 18th and 01:00 on the 19th, east of UTC by eight hours.
    expect(screen.getAllByTestId("gutter-cell").map((c) => c.textContent)).toEqual([
      "11-18 23:00:00.000",
      "11-19 01:00:00.000",
    ]);
  });

  it("puts the date on the top row when the row inherits a time from above the view", () => {
    render(
      <TimeGutter
        rows={2}
        firstLine={11}
        stamps={[{ line: 10, ms: noon }]}
        zoneOffsetMinutes={0}
        hidden={false}
      />,
    );

    expect(screen.getAllByTestId("gutter-cell").map((c) => c.textContent)).toEqual(["11-18 12:00:00.123", ""]);
  });

  it("gives every timed row the full date and time in its hover text, and none to empty rows", () => {
    render(
      <TimeGutter
        rows={3}
        firstLine={0}
        stamps={[
          { line: 0, ms: noon },
          { line: 2, ms: noon + 1000 },
        ]}
        zoneOffsetMinutes={0}
        hidden={false}
      />,
    );

    const titles = screen.getAllByTestId("gutter-cell").map((c) => c.getAttribute("title"));

    expect(titles).toEqual(["2026-11-18 12:00:00.123", null, "2026-11-18 12:00:01.123"]);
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
      "11-18 12:00:00.123",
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

    expect(screen.getByTestId("gutter-cell").textContent).toBe("11-18 20:00:00.123");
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
      "11-18 12:00:00.123",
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

  it("opens the inline chat's gap after the cell it sits before, and slides the cells up with the rows", () => {
    render(
      <TimeGutter
        rows={4}
        firstLine={10}
        stamps={[{ line: 10, ms: noon }]}
        zoneOffsetMinutes={0}
        hidden={false}
        rowHeightPx={20}
        gap={{ line: 12, rows: 3, slidePx: 40 }}
      />,
    );

    const column = screen.getByTestId("time-gutter");
    const slide = column.querySelector(".srx-gutter__slide") as HTMLElement;
    const kinds = Array.from(slide.children).map((k) => (k as HTMLElement).dataset.testid);
    // Two cells, then the gap of 3 rows, then the other two cells.
    expect(kinds).toEqual(["gutter-cell", "gutter-cell", "gutter-gap", "gutter-cell", "gutter-cell"]);
    expect((screen.getByTestId("gutter-gap") as HTMLElement).style.height).toBe("60px");
    expect(slide.style.marginTop).toBe("-40px");
  });

  it("opens no gap when its row is not on the screen", () => {
    render(
      <TimeGutter
        rows={4}
        firstLine={10}
        stamps={[]}
        zoneOffsetMinutes={0}
        hidden={false}
        rowHeightPx={20}
        gap={{ line: 30, rows: 3, slidePx: 40 }}
      />,
    );
    expect(screen.queryByTestId("gutter-gap")).toBeNull();
  });
});
