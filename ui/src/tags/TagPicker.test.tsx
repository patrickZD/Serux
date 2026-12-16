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

const acme: TagView = { id: "acme", name: "ACME", color: 17, devicesUsing: 3 };
const globex: TagView = { id: "globex", name: "Globex", color: 12, devicesUsing: 0 };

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

    expect(onPick).toHaveBeenCalledWith("globex", globex);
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

    expect(await screen.findByText('+ Create "Initech"')).toBeTruthy();
  });

  // Without a way in, a person who sees only existing tags may not know a new one can be made
  // (maintainer 2026-11-28, as for the model and software lists of the device form).
  it("shows a New tag row before anything is typed, and taking it asks for the name in the search field", async () => {
    render(<TagPicker onPick={() => {}} />);
    const row = await screen.findByText("+ New tag");
    const field = screen.getByRole("searchbox") as HTMLInputElement;
    expect(field.getAttribute("placeholder")).toBe("Search or create a tag");

    fireEvent.click(row);

    expect(field.getAttribute("placeholder")).toBe("Type the name of the new tag");
    expect(document.activeElement).toBe(field);
    expect(api.createTag).not.toHaveBeenCalled();
  });

  it("swaps the New tag row for the named one as soon as there is text", async () => {
    api.searchTags.mockResolvedValue(reply([], true));
    render(<TagPicker onPick={() => {}} />);
    await screen.findByText("+ New tag");
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "Initech" } });

    expect(await screen.findByText('+ Create "Initech"')).toBeTruthy();
    expect(screen.queryByText("+ New tag")).toBeNull();
  });

  it("does not offer Create when the backend says the name already exists", async () => {
    api.searchTags.mockResolvedValue(reply([acme], false));
    render(<TagPicker onPick={() => {}} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "acme" } });

    await screen.findByText("ACME");
    expect(screen.queryByText(/\+ Create/)).toBeNull();
  });

  it("creates the tag, then picks it using the id the backend gave it", async () => {
    api.searchTags.mockResolvedValue(reply([], true));
    api.createTag.mockResolvedValue({
      devices: [],
      tags: [{ id: "initech", name: "Initech", color: 22, devicesUsing: 0 }],
      modelSuggestions: [],
      softwareVersionSuggestions: [],
    });
    const onPick = vi.fn();
    render(<TagPicker onPick={onPick} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "Initech" } });

    fireEvent.click(await screen.findByText('+ Create "Initech"'));

    // The tag comes along, so a form whose tag list is older can still show it.
    await waitFor(() =>
      expect(onPick).toHaveBeenCalledWith("initech", expect.objectContaining({ name: "Initech" })),
    );
    expect(api.createTag).toHaveBeenCalledWith("Initech");
  });

  it("shows the backend's message when creating fails and does not pick anything", async () => {
    api.searchTags.mockResolvedValue(reply([], true));
    api.createTag.mockRejectedValue(new Error("a tag named \"x\" already exists"));
    const onPick = vi.fn();
    render(<TagPicker onPick={onPick} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "x" } });

    fireEvent.click(await screen.findByText('+ Create "x"'));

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

    expect(onPick).toHaveBeenCalledWith("acme", acme);
  });
});

/** The picker as a form shows it: under a "+ Add" button, with other content around. */
function inForm(props: { onPick?: () => void; onClose?: () => void } = {}) {
  const anchor: { current: HTMLButtonElement | null } = { current: null };
  render(
    <form>
      <button type="button" ref={(el) => void (anchor.current = el)}>
        + Add
      </button>
      <p>Somewhere else</p>
      <TagPicker onPick={props.onPick ?? (() => {})} onClose={props.onClose ?? (() => {})} anchor={anchor} />
    </form>,
  );
  return anchor;
}

describe("TagPicker closing (DESIGN.md 3.7, 2026-11-24)", () => {
  it("closes after a tag is picked and gives the focus back to the button that opened it", async () => {
    const onClose = vi.fn();
    const anchor = inForm({ onClose });

    fireEvent.click(await screen.findByText("Globex"));

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(anchor.current);
  });

  it("closes after a tag is created and gives the focus back", async () => {
    api.searchTags.mockResolvedValue(reply([], true));
    api.createTag.mockResolvedValue({
      devices: [],
      tags: [{ id: "initech", name: "Initech", color: 22, devicesUsing: 0 }],
      modelSuggestions: [],
      softwareVersionSuggestions: [],
    });
    const onPick = vi.fn();
    const onClose = vi.fn();
    const anchor = inForm({ onPick, onClose });
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "Initech" } });

    fireEvent.click(await screen.findByText('+ Create "Initech"'));

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(onPick).toHaveBeenCalledWith("initech", expect.objectContaining({ name: "Initech" }));
    expect(document.activeElement).toBe(anchor.current);
  });

  it("closes on Escape from a row as well as from the search, and gives the focus back", async () => {
    const onClose = vi.fn();
    const anchor = inForm({ onClose });
    const row = await screen.findByText("ACME");

    fireEvent.keyDown(row, { key: "Escape" });

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(anchor.current);
  });

  it("marks Escape as used, so the page around it does not close as well", async () => {
    const outer = vi.fn();
    render(
      <div onKeyDown={(e) => outer(e.defaultPrevented)}>
        <TagPicker onPick={() => {}} onClose={() => {}} />
      </div>,
    );
    await screen.findByText("ACME");

    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Escape" });

    expect(outer).toHaveBeenCalledWith(true);
  });

  it("closes on a press outside it and leaves the focus where the press put it", async () => {
    const onClose = vi.fn();
    const anchor = inForm({ onClose });
    await screen.findByText("ACME");

    fireEvent.mouseDown(screen.getByText("Somewhere else"));

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(document.activeElement).not.toBe(anchor.current);
  });

  it("leaves a press on its own button to that button, which opens and closes it", async () => {
    const onClose = vi.fn();
    const anchor = inForm({ onClose });
    await screen.findByText("ACME");

    fireEvent.mouseDown(anchor.current as HTMLButtonElement);
    fireEvent.mouseDown(screen.getByRole("searchbox"));

    expect(onClose).not.toHaveBeenCalled();
  });

  it("does not submit the form around it when Enter picks the first row", async () => {
    const onPick = vi.fn();
    inForm({ onPick });
    await screen.findByText("ACME");

    // fireEvent returns false when the handler cancelled the key's default action.
    const enter = fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Enter" });

    expect(onPick).toHaveBeenCalledWith("acme", acme);
    expect(enter).toBe(false);
  });
});

describe("TagPicker labels", () => {
  it("uses the query as a label for screen readers, not only a placeholder", async () => {
    render(<TagPicker onPick={() => {}} />);
    await screen.findByText("ACME");

    expect(screen.getByRole("searchbox").getAttribute("aria-label")).toBe("Search tags");
  });

  // One lit row at a time (user feedback 2026-12-10); Enter picks the lit row.
  it("lights only the row under the pointer, and Enter picks it", async () => {
    const onPick = vi.fn();
    render(<TagPicker onPick={onPick} />);
    await screen.findByText("ACME");
    const lit = () => screen.getAllByRole("option").filter((o) => o.hasAttribute("data-lit"));
    expect(lit().map((o) => o.textContent)).toEqual(["ACME3 device(s)"]);
    fireEvent.mouseEnter(screen.getByText("Globex").closest("button") as HTMLElement);
    expect(lit().map((o) => o.textContent)).toEqual(["Globex0 device(s)"]);
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Enter" });
    expect(onPick).toHaveBeenCalledWith("globex", globex);
  });
});
