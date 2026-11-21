import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Catalog, DeviceView } from "../device/api";
import { initI18n } from "../i18n";
import { DeviceForm } from "./DeviceForm";

const { api } = vi.hoisted(() => ({ api: { searchTags: vi.fn(), createTag: vi.fn() } }));

vi.mock("./api", async (importOriginal) => {
  const real = await importOriginal<typeof import("./api")>();
  return { ...real, searchTags: api.searchTags, createTag: api.createTag };
});
vi.mock("../tags/TagPicker", () => ({
  TagPicker: ({ onPick }: { onPick: (id: string) => void }) => (
    <button type="button" data-testid="picker-pick-acme" onClick={() => onPick("acme")}>
      pick acme
    </button>
  ),
}));

const catalog: Catalog = {
  devices: [],
  tags: [
    { id: "acme", name: "ACME", color: "violet", devicesUsing: 1 },
    { id: "globex", name: "Globex", color: "teal", devicesUsing: 0 },
  ],
  modelSuggestions: ["N60", "N1100"],
  softwareVersionSuggestions: ["JetPack 7.1"],
};

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => cleanup());

const thor: DeviceView = {
  id: "thor-a",
  name: "Thor A",
  modelNo: "N60",
  softwareVersion: null,
  tags: [],
};

const name = () => screen.getByLabelText(/^Name/) as HTMLInputElement;
const model = () => screen.getByLabelText(/^Model/) as HTMLInputElement;
const version = () => screen.getByLabelText(/^Software/) as HTMLInputElement;
const save = () => screen.getByRole("button", { name: "Save" });

describe("DeviceForm", () => {
  it("can be submitted with only a name (AC-60)", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);

    fireEvent.change(name(), { target: { value: "Thor A" } });
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit).toHaveBeenCalledWith({
      name: "Thor A",
      modelNo: null,
      softwareVersion: null,
      tags: [],
    });
  });

  it("does not submit while the name is blank, and says why", () => {
    const onSubmit = vi.fn();
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);

    fireEvent.click(save());
    fireEvent.change(name(), { target: { value: "   " } });
    fireEvent.click(save());

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toMatch(/name/i);
  });

  it("marks model, software version and tags as optional, and name as required", () => {
    render(<DeviceForm catalog={catalog} onSubmit={vi.fn()} onCancel={() => {}} />);

    expect(name().required).toBe(true);
    expect(model().required).toBe(false);
    expect(version().required).toBe(false);
    expect(screen.getAllByText("Optional")).toHaveLength(3);
  });

  it("sends the optional fields when they are filled in", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);

    fireEvent.change(name(), { target: { value: "Orin B" } });
    fireEvent.change(model(), { target: { value: "N1100" } });
    fireEvent.change(version(), { target: { value: "JetPack 7.1" } });
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({ modelNo: "N1100", softwareVersion: "JetPack 7.1" });
  });

  it("offers earlier model and software values as suggestions", () => {
    const { container } = render(<DeviceForm catalog={catalog} onSubmit={vi.fn()} onCancel={() => {}} />);
    const options = [...container.querySelectorAll("datalist option")].map((o) => o.getAttribute("value"));

    expect(options).toEqual(["N60", "N1100", "JetPack 7.1"]);
    expect(model().getAttribute("list")).not.toBeNull();
  });

  it("adds a tag through the picker and shows it as a pill with a remove button", () => {
    render(<DeviceForm catalog={catalog} onSubmit={vi.fn()} onCancel={() => {}} />);

    fireEvent.click(screen.getByRole("button", { name: "+ Add" }));
    fireEvent.click(screen.getByTestId("picker-pick-acme"));

    expect(screen.getByText("ACME")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Remove tag ACME" })).toBeTruthy();
    expect(screen.queryByTestId("picker-pick-acme")).toBeNull();
  });

  it("removes a tag again and submits without it", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);
    fireEvent.change(name(), { target: { value: "A" } });
    fireEvent.click(screen.getByRole("button", { name: "+ Add" }));
    fireEvent.click(screen.getByTestId("picker-pick-acme"));
    fireEvent.click(screen.getByRole("button", { name: "Remove tag ACME" }));
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]?.[0].tags).toEqual([]);
  });

  it("submits the picked tag ids", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);
    fireEvent.change(name(), { target: { value: "A" } });
    fireEvent.click(screen.getByRole("button", { name: "+ Add" }));
    fireEvent.click(screen.getByTestId("picker-pick-acme"));
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]?.[0].tags).toEqual(["acme"]);
  });

  it("starts from an existing device when editing", () => {
    render(
      <DeviceForm
        catalog={catalog}
        initial={{ ...thor, tags: ["globex"] }}
        onSubmit={vi.fn()}
        onCancel={() => {}}
      />,
    );

    expect(name().value).toBe("Thor A");
    expect(model().value).toBe("N60");
    expect(version().value).toBe("");
    expect(screen.getByText("Globex")).toBeTruthy();
  });

  it("shows the backend's refusal and stays open so nothing typed is lost", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new Error("name is required"));
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);
    fireEvent.change(name(), { target: { value: "A" } });
    fireEvent.click(save());

    expect((await screen.findByRole("alert")).textContent).toContain("name is required");
    expect(name().value).toBe("A");
  });

  it("cannot be submitted twice while a save is running", async () => {
    let finish: () => void = () => {};
    const onSubmit = vi.fn().mockImplementation(() => new Promise<void>((r) => (finish = r)));
    const { container } = render(
      <DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />,
    );
    fireEvent.change(name(), { target: { value: "A" } });
    const form = container.querySelector("form") as HTMLFormElement;

    // Pressing Enter in a field submits the form without going through the
    // Save button, so the disabled button alone does not stop a second save.
    fireEvent.submit(form);
    fireEvent.submit(form);

    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect((save() as HTMLButtonElement).disabled).toBe(true);
    finish();
    await waitFor(() => expect((save() as HTMLButtonElement).disabled).toBe(false));
  });

  it("calls onCancel and submits nothing when cancelled", () => {
    const onSubmit = vi.fn();
    const onCancel = vi.fn();
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={onCancel} />);

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onCancel).toHaveBeenCalled();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("trims nothing itself: the backend owns the cleaning rules", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);
    fireEvent.change(name(), { target: { value: "  Thor A  " } });
    fireEvent.change(model(), { target: { value: "   " } });
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    // Blank model is sent as null so "left empty" means the same everywhere.
    expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({ name: "  Thor A  ", modelNo: null });
  });
});

describe("DeviceForm header (figure 8)", () => {
  it("has a close button that cancels, beside the title", () => {
    const onCancel = vi.fn();
    render(<DeviceForm catalog={catalog} onSubmit={vi.fn()} onCancel={onCancel} />);

    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(onCancel).toHaveBeenCalled();
  });

  it("has no AI egress section for a new device, and sends no ai settings", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);

    expect(screen.queryByRole("group", { name: "AI egress" })).toBeNull();
    fireEvent.change(name(), { target: { value: "A" } });
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]?.[0]).not.toHaveProperty("ai");
  });

  it("shows the AI egress section when editing and submits the changes with the device", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(
      <DeviceForm
        catalog={catalog}
        initial={{ ...thor, customTerms: ["falcon"], redactionOff: ["auth_header"] }}
        onSubmit={onSubmit}
        onCancel={() => {}}
      />,
    );

    expect(screen.getByRole("group", { name: "AI egress" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Remove word falcon" }));
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]?.[0].ai).toEqual({
      endpoint: null,
      redactionOff: ["auth_header"],
      customTerms: [],
    });
  });
});
