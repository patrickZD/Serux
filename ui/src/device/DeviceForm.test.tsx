import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Catalog, DeviceView, TagView } from "../device/api";
import type { EndpointView } from "../settings/endpointsApi";
import { initI18n } from "../i18n";
import { DeviceForm } from "./DeviceForm";

const { api } = vi.hoisted(() => ({ api: { searchTags: vi.fn(), createTag: vi.fn() } }));

vi.mock("./api", async (importOriginal) => {
  const real = await importOriginal<typeof import("./api")>();
  return { ...real, searchTags: api.searchTags, createTag: api.createTag };
});
// The picker's own behaviour is tested in TagPicker.test.tsx. This stand-in
// keeps its contract: a pick or a create is followed by onClose.
const picker = vi.hoisted(() => ({
  anchor: undefined as { current: HTMLElement | null } | undefined,
  acme: { id: "acme", name: "ACME", color: 17, devicesUsing: 1 } as TagView,
  // Not in the catalog the form was given: the picker has just created it.
  initech: { id: "initech", name: "Initech", color: 22, devicesUsing: 0 } as TagView,
}));
vi.mock("../tags/TagPicker", () => ({
  TagPicker: (props: {
    onPick: (id: string, tag: TagView) => void;
    onClose?: () => void;
    anchor?: { current: HTMLElement | null };
  }) => {
    picker.anchor = props.anchor;
    const pick = (tag: TagView) => {
      props.onPick(tag.id, tag);
      props.onClose?.();
    };
    return (
      <>
        <button type="button" data-testid="picker-pick-acme" onClick={() => pick(picker.acme)}>
          pick acme
        </button>
        <button type="button" data-testid="picker-create" onClick={() => pick(picker.initech)}>
          create
        </button>
        <button type="button" data-testid="picker-escape" onClick={() => props.onClose?.()}>
          escape
        </button>
      </>
    );
  },
}));

const catalog: Catalog = {
  devices: [],
  tags: [
    { id: "acme", name: "ACME", color: 17, devicesUsing: 1 },
    { id: "globex", name: "Globex", color: 12, devicesUsing: 0 },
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
const version = () => screen.getByLabelText(/^Software/) as HTMLInputElement;
const hardware = () => screen.getByLabelText(/^Hardware/) as HTMLInputElement;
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
      hardwareVersion: null,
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
    expect(hardware().required).toBe(false);
    expect(version().required).toBe(false);
    expect(screen.getAllByText("Optional")).toHaveLength(3);
  });

  it("sends the hardware version, and null when it is left empty (T190)", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={{ ...catalog, hardwareVersionSuggestions: ["A1.0"] }} onSubmit={onSubmit} onCancel={() => {}} />);

    fireEvent.change(name(), { target: { value: "Orin B" } });
    fireEvent.click(save());
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({ hardwareVersion: null });

    fireEvent.change(hardware(), { target: { value: "A1.1" } });
    fireEvent.click(save());
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(2));
    expect(onSubmit.mock.calls[1]?.[0]).toMatchObject({ hardwareVersion: "A1.1" });
  });

  it("lists earlier hardware versions in the same drop-down as the other two fields (T190)", () => {
    render(<DeviceForm catalog={{ ...catalog, hardwareVersionSuggestions: ["A1.0", "A1.1"] }} onSubmit={vi.fn()} onCancel={() => {}} />);

    fireEvent.click(hardware());

    expect(screen.queryAllByRole("option").map((o) => o.textContent)).toEqual(["A1.0", "A1.1", "+ New hardware version"]);
  });

  it("shows the stored hardware version when a device is edited (T190)", () => {
    render(<DeviceForm catalog={catalog} initial={{ ...thor, hardwareVersion: "A1.0" }} onSubmit={vi.fn()} onCancel={() => {}} />);

    expect(hardware().value).toBe("A1.0");
  });

  it("sends the optional fields when they are filled in", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);

    fireEvent.change(name(), { target: { value: "N1100" } });
    fireEvent.change(version(), { target: { value: "JetPack 7.1" } });
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({ name: "N1100", softwareVersion: "JetPack 7.1" });
  });

  it("has no separate model field: the name is the model (T190)", () => {
    render(<DeviceForm catalog={catalog} onSubmit={vi.fn()} onCancel={() => {}} />);

    expect(screen.queryByLabelText(/^Model/)).toBeNull();
  });

  it("sends a stored model number back unchanged, so a save does not wipe it (T190)", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={catalog} initial={thor} onSubmit={onSubmit} onCancel={() => {}} />);

    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({ modelNo: "N60" });
  });

  it("offers earlier hardware and software values in the app's own list, not the engine's", () => {
    const { container } = render(
      <DeviceForm catalog={{ ...catalog, hardwareVersionSuggestions: ["A1.0"] }} onSubmit={vi.fn()} onCancel={() => {}} />,
    );
    const options = () => screen.queryAllByRole("option").map((o) => o.textContent);
    expect(container.querySelector("datalist")).toBeNull();

    fireEvent.click(hardware());
    expect(options()).toEqual(["A1.0", "+ New hardware version"]);
    fireEvent.blur(hardware());
    fireEvent.click(version());
    expect(options()).toEqual(["JetPack 7.1", "+ New software version"]);
  });

  it("adds a tag through the picker and shows it as a pill with a remove button", () => {
    render(<DeviceForm catalog={catalog} onSubmit={vi.fn()} onCancel={() => {}} />);

    fireEvent.click(screen.getByRole("button", { name: "+ Add" }));
    fireEvent.click(screen.getByTestId("picker-pick-acme"));

    expect(screen.getByText("ACME")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Remove tag ACME" })).toBeTruthy();
    expect(screen.queryByTestId("picker-pick-acme")).toBeNull();
  });

  it("gives the picker its + Add button, so the focus can go back there", () => {
    render(<DeviceForm catalog={catalog} onSubmit={vi.fn()} onCancel={() => {}} />);
    const add = screen.getByRole("button", { name: "+ Add" });

    fireEvent.click(add);

    expect(picker.anchor?.current).toBe(add);
  });

  it("closes the picker when it asks to, on Escape or a press outside it", () => {
    render(<DeviceForm catalog={catalog} onSubmit={vi.fn()} onCancel={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "+ Add" }));

    fireEvent.click(screen.getByTestId("picker-escape"));

    expect(screen.queryByTestId("picker-escape")).toBeNull();
  });

  it("shows a tag the picker has just created, though the catalog it was given is older", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={catalog} onSubmit={onSubmit} onCancel={() => {}} />);
    fireEvent.change(name(), { target: { value: "A" } });
    fireEvent.click(screen.getByRole("button", { name: "+ Add" }));

    fireEvent.click(screen.getByTestId("picker-create"));

    expect(screen.getByRole("button", { name: "Remove tag Initech" })).toBeTruthy();
    expect(screen.queryByTestId("picker-create")).toBeNull();
    fireEvent.click(save());
    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]?.[0].tags).toEqual(["initech"]);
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
    fireEvent.change(hardware(), { target: { value: "   " } });
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    // A blank optional field is sent as null so "left empty" means the same everywhere.
    expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({ name: "  Thor A  ", hardwareVersion: null });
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

  // DESIGN.md F-DEV-07 (2026-11-24): the window sets only the endpoint. The
  // stored redaction fields go back as they came, so a save neither wipes them
  // nor reports a redaction change.
  const lab = { id: "lab", name: "Lab", location: "private", isDefault: false } as EndpointView;
  const stored = { ...thor, customTerms: ["falcon"], redactionOff: ["auth_header"] };

  it("sends the stored redaction fields back untouched with the chosen endpoint", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(
      <DeviceForm catalog={catalog} initial={stored} endpoints={[lab]} onSubmit={onSubmit} onCancel={() => {}} />,
    );

    expect(screen.getByRole("group", { name: "AI egress" })).toBeTruthy();
    fireEvent.click(screen.getByLabelText("Endpoint"));
    fireEvent.mouseDown(screen.getByRole("option", { name: "Lab" }));
    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(onSubmit.mock.calls[0]?.[0].ai).toEqual({
      endpoint: "lab",
      redactionOff: ["auth_header"],
      customTerms: ["falcon"],
    });
  });

  it("offers no redaction switches and no custom words when editing", () => {
    render(<DeviceForm catalog={catalog} initial={stored} onSubmit={vi.fn()} onCancel={() => {}} />);

    expect(screen.queryAllByRole("checkbox")).toHaveLength(0);
    expect(screen.queryByText("falcon")).toBeNull();
  });
});

describe("DeviceForm placement", () => {
  it("opens in the middle of the window, like the other dialogs", () => {
    const { container } = render(<DeviceForm catalog={catalog} onSubmit={vi.fn()} onCancel={() => {}} />);
    expect(container.querySelector(".srx-dialog-backdrop--center")).not.toBeNull();
  });
});

// DESIGN.md 3.7 (2026-12-09): a light, non-blocking hint for a repeated name.
describe("DeviceForm duplicate-name hint", () => {
  const withDevices: Catalog = {
    ...catalog,
    devices: [
      { id: "a", name: "N100", modelNo: "N100 A1.2", softwareVersion: null, tags: [] },
      { id: "b", name: "N100-2", modelNo: null, softwareVersion: null, tags: [] },
      { id: "c", name: "Other", modelNo: null, softwareVersion: null, tags: [] },
    ],
  };
  const hint = () => screen.queryByTestId("name-dup-hint");

  it("stays quiet for the same name when the hardware version differs (T190)", () => {
    const sameName: Catalog = {
      ...catalog,
      devices: [{ id: "a", name: "N100", hardwareVersion: "A1.2", modelNo: null, softwareVersion: null, tags: [] }],
    };
    render(<DeviceForm catalog={sameName} onSubmit={vi.fn()} onCancel={() => {}} />);

    fireEvent.change(name(), { target: { value: "N100" } });
    fireEvent.change(hardware(), { target: { value: "A2.0" } });
    expect(hint()).toBeNull();

    fireEvent.change(hardware(), { target: { value: " a1.2 " } });
    expect(hint()).not.toBeNull();
  });

  it("appears for a repeated name (case and spaces ignored) and offers the next free number", () => {
    render(<DeviceForm catalog={withDevices} onSubmit={vi.fn()} onCancel={() => {}} />);

    expect(hint()).toBeNull();
    fireEvent.change(name(), { target: { value: "  n100 " } });

    expect(hint()).not.toBeNull();
    expect(screen.getByRole("button", { name: "N100-3" })).toBeTruthy();
  });

  it("fills the name with the suggestion, and the hint goes away", () => {
    render(<DeviceForm catalog={withDevices} onSubmit={vi.fn()} onCancel={() => {}} />);
    fireEvent.change(name(), { target: { value: "N100" } });

    fireEvent.click(screen.getByRole("button", { name: "N100-3" }));

    expect(name().value).toBe("N100-3");
    expect(hint()).toBeNull();
  });

  it("disappears when the name is no longer taken", () => {
    render(<DeviceForm catalog={withDevices} onSubmit={vi.fn()} onCancel={() => {}} />);
    fireEvent.change(name(), { target: { value: "N100" } });
    fireEvent.change(name(), { target: { value: "N100 bench" } });

    expect(hint()).toBeNull();
  });

  it("does not compare an edited device with itself", () => {
    const initial = withDevices.devices[0] as DeviceView;
    render(<DeviceForm catalog={withDevices} initial={initial} onSubmit={vi.fn()} onCancel={() => {}} />);

    expect(hint()).toBeNull();
  });

  it("does not block saving", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(<DeviceForm catalog={withDevices} onSubmit={onSubmit} onCancel={() => {}} />);
    fireEvent.change(name(), { target: { value: "N100" } });

    fireEvent.click(save());

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0]?.[0].name).toBe("N100");
  });
});
