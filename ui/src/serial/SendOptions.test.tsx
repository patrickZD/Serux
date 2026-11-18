import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { DEFAULT_SEND_OPTIONS, DELAY_MAX_MS, parseDelay } from "./api";
import { SendOptions } from "./SendOptions";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => cleanup());

describe("parseDelay", () => {
  it.each([
    ["0", 0],
    ["5", 5],
    [" 20 ", 20],
    [String(DELAY_MAX_MS), DELAY_MAX_MS],
  ])("accepts %j as %d ms", (text, ms) => {
    expect(parseDelay(text)).toBe(ms);
  });

  it.each(["", "abc", "-1", "1.5", "1e3", String(DELAY_MAX_MS + 1), "0x10"])(
    "refuses %j",
    (text) => {
      expect(parseDelay(text)).toBeNull();
    },
  );
});

describe("SendOptions", () => {
  it("defaults to CRLF, no echo, no delay", () => {
    expect(DEFAULT_SEND_OPTIONS).toEqual({
      newline: "crlf",
      localEcho: false,
      charDelayMs: 0,
      lineDelayMs: 0,
    });
  });

  it("shows the current values", () => {
    render(
      <SendOptions
        value={{ newline: "lf", localEcho: true, charDelayMs: 5, lineDelayMs: 40 }}
        onChange={vi.fn()}
      />,
    );

    expect(screen.getByRole("button", { name: "LF" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "CRLF" }).getAttribute("aria-pressed")).toBe("false");
    expect((screen.getByLabelText("Local echo") as HTMLInputElement).checked).toBe(true);
    expect((screen.getByLabelText("Char delay") as HTMLInputElement).value).toBe("5");
    expect((screen.getByLabelText("Line delay") as HTMLInputElement).value).toBe("40");
  });

  it("reports a changed line ending and keeps the other values", () => {
    const onChange = vi.fn();
    render(<SendOptions value={DEFAULT_SEND_OPTIONS} onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: "CR" }));

    expect(onChange).toHaveBeenCalledWith({ ...DEFAULT_SEND_OPTIONS, newline: "cr" });
  });

  it("reports local echo being turned on", () => {
    const onChange = vi.fn();
    render(<SendOptions value={DEFAULT_SEND_OPTIONS} onChange={onChange} />);

    fireEvent.click(screen.getByLabelText("Local echo"));

    expect(onChange).toHaveBeenCalledWith({ ...DEFAULT_SEND_OPTIONS, localEcho: true });
  });

  it("reports a valid delay", () => {
    const onChange = vi.fn();
    render(<SendOptions value={DEFAULT_SEND_OPTIONS} onChange={onChange} />);

    fireEvent.change(screen.getByLabelText("Char delay"), { target: { value: "8" } });

    expect(onChange).toHaveBeenCalledWith({ ...DEFAULT_SEND_OPTIONS, charDelayMs: 8 });
  });

  it("keeps what was typed and flags a delay that is out of range, without reporting it", () => {
    const onChange = vi.fn();
    render(<SendOptions value={DEFAULT_SEND_OPTIONS} onChange={onChange} />);

    const field = screen.getByLabelText("Line delay") as HTMLInputElement;
    fireEvent.change(field, { target: { value: "99999" } });

    expect(onChange).not.toHaveBeenCalled();
    expect(field.value).toBe("99999");
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(screen.getByRole("alert").textContent).toContain(String(DELAY_MAX_MS));
  });

  it("clears the flag once the delay is valid again", () => {
    const onChange = vi.fn();
    render(<SendOptions value={DEFAULT_SEND_OPTIONS} onChange={onChange} />);
    const field = screen.getByLabelText("Line delay") as HTMLInputElement;

    fireEvent.change(field, { target: { value: "abc" } });
    fireEvent.change(field, { target: { value: "10" } });

    expect(field.getAttribute("aria-invalid")).toBe("false");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(onChange).toHaveBeenLastCalledWith({ ...DEFAULT_SEND_OPTIONS, lineDelayMs: 10 });
  });
});
