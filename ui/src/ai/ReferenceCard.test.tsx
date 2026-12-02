import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { ReferenceCard } from "./ReferenceCard";
import type { ReferenceCard as Card } from "./references";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const CARD: Card = {
  id: "k1",
  deviceName: "Thor",
  connection: "serial:COM5",
  fromLine: 12,
  count: 2,
  fromTime: "2026-11-23T10:00:01.250+08:00",
  toTime: "2026-11-23T10:00:02.500+08:00",
  bytes: 33,
  lines: ["Error: timeout", "retry 2"],
  firstRow: "Error: timeout",
};

function setup(card: Card = CARD) {
  const on = { onRemove: vi.fn(), onJump: vi.fn() };
  render(<ul><ReferenceCard card={card} {...on} /></ul>);
  return on;
}

describe("ReferenceCard (F-CTX-03)", () => {
  it("shows device, connection, time range from the record, lines and bytes", () => {
    setup();
    const text = screen.getByRole("listitem").textContent ?? "";
    expect(text).toContain("Thor");
    expect(text).toContain("serial:COM5");
    expect(text).toContain("2026-11-23 10:00:01.250");
    expect(text).toContain("10:00:02.500");
    expect(text).toContain("Lines 2");
    expect(text).toContain("Bytes 33");
  });

  it("writes the date of the last line only when it differs", () => {
    setup({ ...CARD, toTime: "2026-11-24T00:00:01.000+08:00" });
    expect(screen.getByRole("listitem").textContent).toContain("2026-11-24 00:00:01.000");
  });

  it("keeps the text hidden until Show text, then hides it again", () => {
    setup();
    expect(screen.queryByText(/Error: timeout/)).toBeNull();
    const toggle = screen.getByRole("button", { name: "Show text" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggle);
    expect(screen.getByText(/Error: timeout/).textContent).toBe("Error: timeout\nretry 2");
    expect(screen.getByRole("button", { name: "Hide text" }).getAttribute("aria-expanded")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "Hide text" }));
    expect(screen.queryByText(/Error: timeout/)).toBeNull();
  });

  it("shows device text as text, never as markup (RL-15)", () => {
    setup({ ...CARD, lines: ['<img src=x onerror="alert(1)">'] });
    fireEvent.click(screen.getByRole("button", { name: "Show text" }));
    expect(document.querySelector("img")).toBeNull();
    expect(screen.getByText('<img src=x onerror="alert(1)">')).toBeTruthy();
  });

  it("removes and jumps through buttons", () => {
    const on = setup();
    fireEvent.click(screen.getByRole("button", { name: "Go to terminal" }));
    fireEvent.click(screen.getByRole("button", { name: "Remove reference" }));
    expect(on.onJump).toHaveBeenCalledWith(CARD);
    expect(on.onRemove).toHaveBeenCalledWith("k1");
  });
});

// DESIGN.md 4.17.4 (v0.2.5): a local terminal quote has no record, no device and no time.
describe("ReferenceCard for a local terminal quote", () => {
  const quote = (): Card => ({
    id: "q1",
    deviceName: "Local pwsh",
    connection: "pty:pwsh-1",
    fromLine: 0,
    count: 2,
    fromTime: "",
    toTime: "",
    bytes: 46,
    lines: ["TcpTestSucceeded : False", "PingSucceeded : True"],
    firstRow: "TcpTestSucceeded : False",
    quote: { label: "Local pwsh", text: "TcpTestSucceeded : False\nPingSucceeded : True" },
  });

  it("names the tab and the number of lines, and no device or connection id", () => {
    setup(quote());

    expect(screen.getByText("Local pwsh · 2 lines")).toBeTruthy();
    expect(screen.queryByText(/pty:pwsh-1/)).toBeNull();
  });

  it("shows no time, because the text has none", () => {
    setup(quote());

    const text = screen.getByRole("listitem").textContent ?? "";
    expect(text).not.toMatch(/\d{4}-\d{2}-\d{2}/);
    expect(text).not.toContain("Lines 2");
  });

  it("still shows the text and the size, and can go back to the terminal", () => {
    const on = setup(quote());

    fireEvent.click(screen.getByRole("button", { name: "Show text" }));
    expect(screen.getByLabelText("Quoted text").textContent).toBe("TcpTestSucceeded : False\nPingSucceeded : True");
    expect(screen.getByRole("listitem").textContent).toContain("Bytes 46");
    fireEvent.click(screen.getByRole("button", { name: "Go to terminal" }));
    expect(on.onJump).toHaveBeenCalledTimes(1);
  });

  it("words the line count in Chinese", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    setup(quote());

    expect(screen.getByText("Local pwsh · 2 行")).toBeTruthy();
  });
});

// DESIGN.md 3.6 (2026-12-02): an attached file card shows the name, the lines, the preview and Remove, no size.
describe("ReferenceCard for an attached file", () => {
  const file = (): Card => ({
    id: "f1",
    deviceName: "thor-boot.log",
    connection: "",
    fromLine: 0,
    count: 412908,
    fromTime: "",
    toTime: "",
    bytes: 39845888,
    lines: ["[    0.000000] Booting Linux"],
    firstRow: "[    0.000000] Booting Linux",
    file: { id: "tok1" },
  });

  it("writes the name and the lines, and no byte size", () => {
    setup(file());

    const text = screen.getByRole("listitem").textContent ?? "";
    expect(text).toContain("thor-boot.log");
    expect(text).toContain("412908 lines");
    expect(text).not.toMatch(/Bytes|39845888|39,845,888/);
  });
});
