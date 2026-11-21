import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { TerminalFont, fontInstalled, validFontName } from "./TerminalFont";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

function setup(over: Partial<Parameters<typeof TerminalFont>[0]> = {}) {
  const props = {
    family: "",
    size: 13,
    sizeMin: 12,
    sizeMax: 18,
    onFamily: vi.fn(),
    onSize: vi.fn().mockResolvedValue(true),
    installed: (name: string) => name !== "Fira Code",
    ...over,
  };
  render(<TerminalFont {...props} />);
  return props;
}

const fontSelect = () => screen.getByLabelText("Font") as HTMLSelectElement;

describe("TerminalFont (DESIGN.md 3.1.10)", () => {
  it("starts on the default list when no font is chosen", () => {
    setup();

    expect(fontSelect().value).toBe("");
  });

  it("saves a font picked from the list", () => {
    const p = setup();

    fireEvent.change(fontSelect(), { target: { value: "Consolas" } });

    expect(p.onFamily).toHaveBeenCalledWith("Consolas");
  });

  it("marks a listed font that is not installed, and still lets it be chosen", () => {
    const p = setup();

    expect(screen.getByRole("option", { name: "Fira Code (not installed)" })).toBeTruthy();
    fireEvent.change(fontSelect(), { target: { value: "Fira Code" } });

    expect(p.onFamily).toHaveBeenCalledWith("Fira Code");
  });

  it("says when the chosen font is missing, and the terminal falls back", () => {
    setup({ family: "Fira Code" });

    expect(screen.getByRole("status").textContent).toContain("Fira Code is not installed");
  });

  it("takes a typed font name on Enter, and refuses one that would break the CSS", () => {
    const p = setup();
    fireEvent.change(fontSelect(), { target: { value: "__other__" } });
    const name = screen.getByLabelText("Font name");

    fireEvent.change(name, { target: { value: "x; color: red" } });
    fireEvent.keyDown(name, { key: "Enter" });
    expect(p.onFamily).not.toHaveBeenCalled();
    expect(name.getAttribute("aria-invalid")).toBe("true");

    fireEvent.change(name, { target: { value: "  Iosevka  " } });
    fireEvent.keyDown(name, { key: "Enter" });
    expect(p.onFamily).toHaveBeenCalledWith("Iosevka");
  });

  it("opens on the typed field when the saved font is not in the list", () => {
    setup({ family: "Iosevka" });

    expect(fontSelect().value).toBe("__other__");
    expect((screen.getByLabelText("Font name") as HTMLInputElement).value).toBe("Iosevka");
  });

  it("saves the size when the slider is let go, and puts it back when the save fails", async () => {
    const onSize = vi.fn().mockResolvedValue(false);
    setup({ onSize });
    const slider = screen.getByLabelText("Font size") as HTMLInputElement;

    fireEvent.change(slider, { target: { value: "16" } });
    fireEvent.pointerUp(slider);

    expect(onSize).toHaveBeenCalledWith(16);
    await waitFor(() => expect(slider.value).toBe("13"));
  });

  it("draws the preview in the chosen font and size", () => {
    setup({ family: "Consolas", size: 15 });

    const preview = screen.getByRole("img", { name: "Preview of the terminal font" });
    // jsdom may drop the quotes around a one-word name.
    expect(preview.style.fontFamily).toMatch(/^"?Consolas"?,/);
    expect(preview.style.fontSize).toBe("15px");
  });
});

describe("validFontName", () => {
  it.each(["Consolas", "Source Code Pro", "Sarasa Mono SC, monospace", "'Iosevka'", "等距更纱黑体 SC"])(
    "takes %s",
    (name) => {
      expect(validFontName(name)).toBe(true);
    },
  );

  it.each(["a;b", "a{b", "a}b", "a<b", "a>b", "a\\b", "a\nb", "a\u0000b", "x".repeat(201)])(
    "refuses %j",
    (name) => {
      expect(validFontName(name)).toBe(false);
    },
  );
});

describe("fontInstalled", () => {
  it("cannot tell without a canvas, and says so instead of guessing", () => {
    const doc = { createElement: () => ({ getContext: () => null }) } as unknown as Document;

    expect(fontInstalled("Consolas", doc)).toBeUndefined();
  });

  it("finds a font installed when its width differs from a fallback's", () => {
    const ctx = { font: "", measureText: () => ({ width: ctx.font.includes("Real") ? 120 : 100 }) };
    const doc = { createElement: () => ({ getContext: () => ctx }) } as unknown as Document;

    expect(fontInstalled("Real Font", doc)).toBe(true);
    expect(fontInstalled("Missing Font", doc)).toBe(false);
  });
});
