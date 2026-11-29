import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Catalog } from "../device/api";
import { initI18n } from "../i18n";
import { TagManager } from "./TagManager";

const { api } = vi.hoisted(() => ({
  api: {
    tagDeleteImpact: vi.fn(),
    deleteTag: vi.fn(),
    renameTag: vi.fn(),
    setTagColor: vi.fn(),
  },
}));

vi.mock("../device/api", async (importOriginal) => {
  const real = await importOriginal<typeof import("../device/api")>();
  return { ...real, ...api };
});

const catalog: Catalog = {
  devices: [],
  tags: [
    { id: "acme", name: "ACME", color: 255, devicesUsing: 2, customTerms: ["falcon"] },
    { id: "globex", name: "Globex", color: 100, devicesUsing: 0 },
  ],
  modelSuggestions: [],
  softwareVersionSuggestions: [],
};

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  for (const fn of Object.values(api)) fn.mockReset();
});

afterEach(() => cleanup());

describe("TagManager", () => {
  it("lists every tag with how many devices use it", () => {
    render(<TagManager catalog={catalog} onChange={() => {}} />);

    expect(screen.getByText("ACME")).toBeTruthy();
    expect(screen.getByText("2 device(s)")).toBeTruthy();
    expect(screen.getByText("Globex")).toBeTruthy();
  });

  // DESIGN.md 4.11 (2026-11-24): a tag's custom words are no longer applied,
  // so the library offers no way to edit them. Stored words stay on disk.
  it("offers no custom words for a tag, even one that has some stored", () => {
    render(<TagManager catalog={catalog} onChange={() => {}} />);

    expect(screen.queryByText("falcon")).toBeNull();
    expect(screen.queryByRole("button", { name: /falcon|words/i })).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("marks Escape in the rename field as used, so the page around it stays open", () => {
    const outer = vi.fn();
    render(
      <div onKeyDown={(e) => outer(e.defaultPrevented)}>
        <TagManager catalog={catalog} onChange={() => {}} />
      </div>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Rename tag ACME" }));

    fireEvent.keyDown(screen.getByRole("textbox", { name: "Rename tag ACME" }), { key: "Escape" });

    expect(outer).toHaveBeenCalledWith(true);
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("says so when the library is empty", () => {
    render(<TagManager catalog={{ ...catalog, tags: [] }} onChange={() => {}} />);

    expect(screen.getByText("No tags yet")).toBeTruthy();
  });

  it("deletes an unused tag straight away", async () => {
    api.tagDeleteImpact.mockResolvedValue(0);
    api.deleteTag.mockResolvedValue({ ...catalog, tags: [catalog.tags[0]!] });
    const onChange = vi.fn();
    render(<TagManager catalog={catalog} onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: "Delete tag Globex" }));

    await waitFor(() => expect(api.deleteTag).toHaveBeenCalledWith("globex"));
    expect(onChange).toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("asks first when devices use the tag, and deletes nothing yet (AC-54)", async () => {
    api.tagDeleteImpact.mockResolvedValue(2);
    render(<TagManager catalog={catalog} onChange={() => {}} />);

    fireEvent.click(screen.getByRole("button", { name: "Delete tag ACME" }));

    const warning = await screen.findByRole("alertdialog");
    expect(warning.textContent).toContain("2 device(s) use this tag");
    expect(api.deleteTag).not.toHaveBeenCalled();
  });

  it("deletes after the warning is confirmed", async () => {
    api.tagDeleteImpact.mockResolvedValue(2);
    api.deleteTag.mockResolvedValue({ ...catalog, tags: [] });
    const onChange = vi.fn();
    render(<TagManager catalog={catalog} onChange={onChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Delete tag ACME" }));
    await screen.findByRole("alertdialog");

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));

    await waitFor(() => expect(api.deleteTag).toHaveBeenCalledWith("acme"));
    expect(onChange).toHaveBeenCalled();
  });

  it("keeps the tag when the warning is cancelled", async () => {
    api.tagDeleteImpact.mockResolvedValue(2);
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Delete tag ACME" }));
    await screen.findByRole("alertdialog");

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(api.deleteTag).not.toHaveBeenCalled();
  });

  it("renames a tag from its row", async () => {
    api.renameTag.mockResolvedValue(catalog);
    const onChange = vi.fn();
    render(<TagManager catalog={catalog} onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: "Rename tag ACME" }));
    const input = screen.getByRole("textbox", { name: "Rename tag ACME" });
    fireEvent.change(input, { target: { value: "ACME Holdings" } });
    fireEvent.keyDown(input, { key: "Enter" });

    await waitFor(() => expect(api.renameTag).toHaveBeenCalledWith("acme", "ACME Holdings"));
    expect(onChange).toHaveBeenCalled();
  });

  it("changes a tag's colour from the palette", async () => {
    api.setTagColor.mockResolvedValue(catalog);
    render(<TagManager catalog={catalog} onChange={() => {}} />);

    fireEvent.click(screen.getByRole("button", { name: "Colour of ACME" }));
    fireEvent.click(screen.getByRole("radio", { name: "Hue 30°" }));

    await waitFor(() => expect(api.setTagColor).toHaveBeenCalledWith("acme", 30));
    // Choosing a swatch closes the palette.
    expect(screen.queryByRole("radiogroup")).toBeNull();
  });

  it("offers all 24 swatches, with the current one checked", () => {
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Colour of ACME" }));

    const radios = screen.getAllByRole("radio");
    expect(radios).toHaveLength(24);
    expect(radios.map((r) => r.getAttribute("aria-label"))).toEqual(
      Array.from({ length: 24 }, (_, n) => `Hue ${n * 15}°`),
    );
    expect(radios.filter((r) => r.getAttribute("aria-checked") === "true").map((r) => r.getAttribute("aria-label"))).toEqual([
      "Hue 255°",
    ]);
  });

  it("is chosen from the keyboard: arrows move, Enter picks, Escape closes", async () => {
    api.setTagColor.mockResolvedValue(catalog);
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Colour of ACME" }));
    const group = screen.getByRole("radiogroup");

    // The checked swatch (255 degrees) has the focus; Right goes to 270, Left twice to 240.
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Hue 255°");
    fireEvent.keyDown(group, { key: "ArrowRight" });
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Hue 270°");
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Hue 240°");
    fireEvent.keyDown(group, { key: "Enter" });

    await waitFor(() => expect(api.setTagColor).toHaveBeenCalledWith("acme", 240));

    fireEvent.click(screen.getByRole("button", { name: "Colour of ACME" }));
    fireEvent.keyDown(screen.getByRole("radiogroup"), { key: "Escape" });
    expect(screen.queryByRole("radiogroup")).toBeNull();
    expect(api.setTagColor).toHaveBeenCalledTimes(1);
  });

  // ADR-0054 A1: under the 24 swatches there is a slider over 0 to 359 degrees.
  it("has a slider at the current hue, over the whole wheel", () => {
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Colour of ACME" }));

    const slider = screen.getByRole("slider", { name: "Hue" }) as HTMLInputElement;
    expect(slider.min).toBe("0");
    expect(slider.max).toBe("359");
    expect(slider.step).toBe("1");
    expect(slider.value).toBe("255");
  });

  it("saves the hue the slider is left on, once, and keeps the palette open", async () => {
    api.setTagColor.mockResolvedValue(catalog);
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Colour of ACME" }));

    fireEvent.change(screen.getByRole("slider", { name: "Hue" }), { target: { value: "123" } });

    await waitFor(() => expect(api.setTagColor).toHaveBeenCalledTimes(1));
    expect(api.setTagColor).toHaveBeenCalledWith("acme", 123);
    expect(screen.queryByRole("radiogroup")).not.toBeNull();
  });

  it("checks no swatch for a hue between swatches, and the slider shows it", () => {
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Colour of Globex" }));

    const checked = screen.getAllByRole("radio").filter((r) => r.getAttribute("aria-checked") === "true");
    expect(checked).toHaveLength(0);
    expect((screen.getByRole("slider", { name: "Hue" }) as HTMLInputElement).value).toBe("100");
  });

  it("starts the arrow keys at the swatch nearest to a hue between swatches", () => {
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Colour of Globex" }));

    // 100 degrees is nearest to the 105 swatch.
    fireEvent.keyDown(screen.getByRole("radiogroup"), { key: "ArrowRight" });
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Hue 120°");
  });

  it("wraps from the last swatch to the first", () => {
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Colour of ACME" }));
    const group = screen.getByRole("radiogroup");

    // From 255 degrees (swatch 17), seven steps reach swatch 24, which is swatch 0.
    for (let i = 0; i < 7; i += 1) {
      fireEvent.keyDown(group, { key: "ArrowRight" });
    }
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Hue 0°");
  });

  it("shows the backend's message when a change is refused", async () => {
    api.renameTag.mockRejectedValue(new Error('a tag named "Globex" already exists'));
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Rename tag ACME" }));
    const input = screen.getByRole("textbox", { name: "Rename tag ACME" });
    fireEvent.change(input, { target: { value: "Globex" } });
    fireEvent.keyDown(input, { key: "Enter" });

    expect((await screen.findByRole("alert")).textContent).toContain("already exists");
  });
});
