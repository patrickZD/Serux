import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { TagSearch, TagView } from "../device/api";
import { initI18n } from "../i18n";
import { TagPicker } from "./TagPicker";

const { api } = vi.hoisted(() => ({
  api: {
    searchTags: vi.fn(),
    createTag: vi.fn(),
  },
}));

vi.mock("../device/api", async (importOriginal) => {
  const real = await importOriginal<typeof import("../device/api")>();
  return { ...real, searchTags: api.searchTags, createTag: api.createTag };
});

const acme: TagView = { id: "acme", name: "ACME", color: "violet", devicesUsing: 3 };
const globex: TagView = { id: "globex", name: "Globex", color: "teal", devicesUsing: 0 };

function reply(tags: TagView[], offerCreate = false): TagSearch {
  return { tags, offerCreate };
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  api.searchTags.mockReset();
  api.createTag.mockReset();
  api.searchTags.mockResolvedValue(reply([acme, globex]));
});

afterEach(() => cleanup());

describe("TagPicker", () => {
  it("lists the tags the search returns, with how many devices use each", async () => {
    render(<TagPicker onPick={() => {}} />);

    expect(await screen.findByText("ACME")).toBeTruthy();
    expect(screen.getByText("Globex")).toBeTruthy();
    expect(screen.getByText("3 device(s)")).toBeTruthy();
  });

  it("searches with an empty query on open so recent tags show first", async () => {
    render(<TagPicker onPick={() => {}} />);

    await waitFor(() => expect(api.searchTags).toHaveBeenCalledWith(""));
  });

  it("searches again as the user types", async () => {
    render(<TagPicker onPick={() => {}} />);
    await screen.findByText("ACME");

    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "glo" } });

    await waitFor(() => expect(api.searchTags).toHaveBeenLastCalledWith("glo"));
  });

  it("picks a tag when its row is clicked", async () => {
    const onPick = vi.fn();
    render(<TagPicker onPick={onPick} />);

    fireEvent.click(await screen.findByText("Globex"));

    expect(onPick).toHaveBeenCalledWith("globex");
  });

  it("hides tags the device already has", async () => {
    render(<TagPicker onPick={() => {}} exclude={["acme"]} />);

    expect(await screen.findByText("Globex")).toBeTruthy();
    expect(screen.queryByText("ACME")).toBeNull();
  });

  it("offers Create only when the search says there is no exact match", async () => {
    api.searchTags.mockResolvedValue(reply([], true));
    render(<TagPicker onPick={() => {}} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "Initech" } });

    expect(await screen.findByText('Create tag "Initech"')).toBeTruthy();
  });

  it("does not offer Create when the backend says the name already exists", async () => {
    api.searchTags.mockResolvedValue(reply([acme], false));
    render(<TagPicker onPick={() => {}} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "acme" } });

    await screen.findByText("ACME");
    expect(screen.queryByText(/Create tag/)).toBeNull();
  });

  it("creates the tag, then picks it using the id the backend gave it", async () => {
    api.searchTags.mockResolvedValue(reply([], true));
    api.createTag.mockResolvedValue({
      devices: [],
      tags: [{ id: "initech", name: "Initech", color: "pink", devicesUsing: 0 }],
      modelSuggestions: [],
      softwareVersionSuggestions: [],
    });
    const onPick = vi.fn();
    render(<TagPicker onPick={onPick} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "Initech" } });

    fireEvent.click(await screen.findByText('Create tag "Initech"'));

    await waitFor(() => expect(onPick).toHaveBeenCalledWith("initech"));
    expect(api.createTag).toHaveBeenCalledWith("Initech");
  });

  it("shows the backend's message when creating fails and does not pick anything", async () => {
    api.searchTags.mockResolvedValue(reply([], true));
    api.createTag.mockRejectedValue(new Error("a tag named \"x\" already exists"));
    const onPick = vi.fn();
    render(<TagPicker onPick={onPick} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "x" } });

    fireEvent.click(await screen.findByText('Create tag "x"'));

    expect((await screen.findByRole("alert")).textContent).toContain("already exists");
    expect(onPick).not.toHaveBeenCalled();
  });

  it("ignores a slow answer to an old query once a newer one was asked", async () => {
    let releaseFirst: (v: TagSearch) => void = () => {};
    api.searchTags
      .mockImplementationOnce(() => new Promise<TagSearch>((r) => (releaseFirst = r)))
      .mockResolvedValue(reply([globex]));
    render(<TagPicker onPick={() => {}} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "g" } });
    await screen.findByText("Globex");

    releaseFirst(reply([acme]));
    await new Promise((r) => setTimeout(r, 10));

    expect(screen.queryByText("ACME")).toBeNull();
    expect(screen.getByText("Globex")).toBeTruthy();
  });

  it("closes on Escape", async () => {
    const onClose = vi.fn();
    render(<TagPicker onPick={() => {}} onClose={onClose} />);
    await screen.findByText("ACME");

    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Escape" });

    expect(onClose).toHaveBeenCalled();
  });

  it("picks the first row with Enter", async () => {
    const onPick = vi.fn();
    render(<TagPicker onPick={onPick} />);
    await screen.findByText("ACME");

    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Enter" });

    expect(onPick).toHaveBeenCalledWith("acme");
  });

  it("uses the query as a label for screen readers, not only a placeholder", async () => {
    render(<TagPicker onPick={() => {}} />);
    await screen.findByText("ACME");

    expect(screen.getByRole("searchbox").getAttribute("aria-label")).toBe("Search tags");
  });
});
