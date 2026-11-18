import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { ViewSwitch, viewRequest, type ViewChoice } from "./ViewSwitch";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => cleanup());

const utf8Text: ViewChoice = { mode: "text", charset: "utf8" };

describe("viewRequest", () => {
  it("maps text and a charset to the shape the backend reads", () => {
    expect(viewRequest({ mode: "text", charset: "utf8" })).toEqual({ kind: "text", charset: "utf8" });
    expect(viewRequest({ mode: "text", charset: "gbk" })).toEqual({ kind: "text", charset: "gbk" });
  });

  it("maps hex without a charset", () => {
    expect(viewRequest({ mode: "hex", charset: "gbk" })).toEqual({ kind: "hex" });
  });
});

describe("ViewSwitch", () => {
  it("marks the current mode and charset", () => {
    render(<ViewSwitch value={{ mode: "text", charset: "gbk" }} onChange={vi.fn()} />);

    expect(screen.getByRole("button", { name: "Text" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "HEX" }).getAttribute("aria-pressed")).toBe("false");
    expect((screen.getByLabelText("Encoding") as HTMLSelectElement).value).toBe("gbk");
  });

  it("switches to hex and keeps the charset for when the user comes back", () => {
    const onChange = vi.fn();
    render(<ViewSwitch value={{ mode: "text", charset: "gbk" }} onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: "HEX" }));

    expect(onChange).toHaveBeenCalledWith({ mode: "hex", charset: "gbk" });
  });

  it("switches back to text", () => {
    const onChange = vi.fn();
    render(<ViewSwitch value={{ mode: "hex", charset: "utf8" }} onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: "Text" }));

    expect(onChange).toHaveBeenCalledWith({ mode: "text", charset: "utf8" });
  });

  it("changes the charset", () => {
    const onChange = vi.fn();
    render(<ViewSwitch value={utf8Text} onChange={onChange} />);

    fireEvent.change(screen.getByLabelText("Encoding"), { target: { value: "gbk" } });

    expect(onChange).toHaveBeenCalledWith({ mode: "text", charset: "gbk" });
  });

  it("disables the encoding choice in hex, where it has no effect", () => {
    render(<ViewSwitch value={{ mode: "hex", charset: "utf8" }} onChange={vi.fn()} />);

    expect((screen.getByLabelText("Encoding") as HTMLSelectElement).disabled).toBe(true);
  });
});
