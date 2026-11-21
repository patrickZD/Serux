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
    setTagTerms: vi.fn(),
  },
}));

vi.mock("../device/api", async (importOriginal) => {
  const real = await importOriginal<typeof import("../device/api")>();
  return { ...real, ...api };
});

const catalog: Catalog = {
  devices: [],
  tags: [
    { id: "acme", name: "ACME", color: "violet", devicesUsing: 2, customTerms: ["falcon"] },
    { id: "globex", name: "Globex", color: "teal", devicesUsing: 0 },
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

  it("adds a custom word to a tag and saves it at once", async () => {
    const next = { ...catalog };
    api.setTagTerms.mockResolvedValue(next);
    const onChange = vi.fn();
    render(<TagManager catalog={catalog} onChange={onChange} />);

    fireEvent.click(screen.getByRole("button", { name: "Custom words of ACME" }));
    fireEvent.change(screen.getByLabelText("Add a custom word"), { target: { value: "osprey" } });
    fireEvent.click(screen.getByRole("button", { name: "Add word" }));

    await waitFor(() => expect(api.setTagTerms).toHaveBeenCalledWith("acme", ["falcon", "osprey"]));
    expect(onChange).toHaveBeenCalledWith(next);
  });

  it("removes a custom word from a tag", async () => {
    api.setTagTerms.mockResolvedValue(catalog);
    render(<TagManager catalog={catalog} onChange={() => {}} />);

    fireEvent.click(screen.getByRole("button", { name: "Custom words of ACME" }));
    fireEvent.click(screen.getByRole("button", { name: "Remove word falcon" }));

    await waitFor(() => expect(api.setTagTerms).toHaveBeenCalledWith("acme", []));
  });

  it("shows the backend's refusal of a word", async () => {
    api.setTagTerms.mockRejectedValue(new Error("a custom word is longer than 100 characters"));
    render(<TagManager catalog={catalog} onChange={() => {}} />);

    fireEvent.click(screen.getByRole("button", { name: "Custom words of Globex" }));
    fireEvent.change(screen.getByLabelText("Add a custom word"), { target: { value: "x" } });
    fireEvent.click(screen.getByRole("button", { name: "Add word" }));

    expect((await screen.findByRole("alert")).textContent).toContain("longer than 100");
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

    fireEvent.change(screen.getByRole("combobox", { name: "Colour of ACME" }), {
      target: { value: "sand" },
    });

    await waitFor(() => expect(api.setTagColor).toHaveBeenCalledWith("acme", "sand"));
  });

  it("offers exactly the six palette colours", () => {
    render(<TagManager catalog={catalog} onChange={() => {}} />);
    const select = screen.getByRole("combobox", { name: "Colour of ACME" }) as HTMLSelectElement;

    expect([...select.options].map((o) => o.value)).toEqual([
      "violet",
      "pink",
      "teal",
      "indigo",
      "sand",
      "steel",
    ]);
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
