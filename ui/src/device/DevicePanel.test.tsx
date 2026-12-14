import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { endpointList, type EndpointView } from "../settings/endpointsApi";
import type { Catalog } from "./api";
import { DevicePanel } from "./DevicePanel";

const { api } = vi.hoisted(() => ({
  api: {
    getCatalog: vi.fn(),
    createDevice: vi.fn(),
    updateDevice: vi.fn(),
    deleteDevice: vi.fn(),
    setDeviceAi: vi.fn(),
  },
}));
vi.mock("../settings/endpointsApi", () => ({
  endpointList: vi.fn().mockResolvedValue({ endpoints: [], default: null, problem: null }),
}));

vi.mock("./api", async (importOriginal) => {
  const real = await importOriginal<typeof import("./api")>();
  return { ...real, ...api };
});
vi.mock("../tags/TagPicker", () => ({ TagPicker: () => <div data-testid="picker" /> }));
vi.mock("../tags/TagManager", () => ({
  TagManager: () => <div data-testid="tag-manager" />,
}));

const empty: Catalog = { devices: [], tags: [], modelSuggestions: [], softwareVersionSuggestions: [] };
const withDevices: Catalog = {
  devices: [
    { id: "thor-a", name: "Thor A", modelNo: null, softwareVersion: null, tags: [] },
    {
      id: "orin-b",
      name: "Orin B",
      modelNo: "N60",
      hardwareVersion: "A1.1",
      softwareVersion: "JP7",
      tags: ["acme", "globex", "x", "y"],
    },
  ],
  tags: [
    { id: "acme", name: "ACME", color: 17, devicesUsing: 1 },
    { id: "globex", name: "Globex", color: 12, devicesUsing: 1 },
    { id: "x", name: "X", color: 22, devicesUsing: 1 },
    { id: "y", name: "Y", color: 2, devicesUsing: 1 },
  ],
  modelSuggestions: ["N60"],
  softwareVersionSuggestions: ["JP7"],
};

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  for (const fn of Object.values(api)) fn.mockReset();
  api.getCatalog.mockResolvedValue(withDevices);
  vi.mocked(endpointList).mockResolvedValue({ endpoints: [], default: null, problem: null });
});

afterEach(() => cleanup());

describe("DevicePanel", () => {
  it("loads the catalog and lists every device", async () => {
    render(<DevicePanel />);

    expect(await screen.findByText("Thor A")).toBeTruthy();
    expect(screen.getByText("Orin B")).toBeTruthy();
  });

  it("shows an empty state with a way to add the first device", async () => {
    api.getCatalog.mockResolvedValue(empty);
    render(<DevicePanel />);

    expect(await screen.findByText("No devices yet")).toBeTruthy();
    expect(screen.getByRole("button", { name: "New device" })).toBeTruthy();
  });

  it("shows at most three tags on a device and folds the rest (F-DEV-06)", async () => {
    render(<DevicePanel />);
    await screen.findByText("Orin B");

    expect(screen.getByText("+1")).toBeTruthy();
    expect(screen.queryByText("Y")).toBeNull();
  });

  it("shows the model and software version when the device has them", async () => {
    render(<DevicePanel />);
    await screen.findByText("Orin B");

    expect(screen.getByText(/N60/)).toBeTruthy();
    expect(screen.getByText(/JP7/)).toBeTruthy();
  });

  it("saves a new device with only a name and then lists it (AC-60)", async () => {
    api.getCatalog.mockResolvedValue(empty);
    api.createDevice.mockResolvedValue({
      ...empty,
      devices: [{ id: "thor-a", name: "Thor A", modelNo: null, softwareVersion: null, tags: [] }],
    });
    render(<DevicePanel />);
    await screen.findByText("No devices yet");

    fireEvent.click(screen.getByRole("button", { name: "New device" }));
    fireEvent.change(screen.getByLabelText(/^Name/), { target: { value: "Thor A" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(api.createDevice).toHaveBeenCalled());
    expect(api.createDevice.mock.calls[0]?.[0]).toMatchObject({ name: "Thor A", modelNo: null });
    expect(await screen.findByText("Thor A")).toBeTruthy();
    expect(screen.queryByLabelText(/^Name/)).toBeNull();
  });

  it("opens a device for editing with its values filled in", async () => {
    render(<DevicePanel />);
    await screen.findByText("Orin B");

    fireEvent.click(screen.getByRole("button", { name: "Edit device Orin B" }));

    expect((screen.getByLabelText(/^Name/) as HTMLInputElement).value).toBe("Orin B");
    expect((screen.getByLabelText(/^Hardware/) as HTMLInputElement).value).toBe("A1.1");
    expect((screen.getByLabelText(/^Software/) as HTMLInputElement).value).toBe("JP7");
    expect(screen.queryByLabelText(/^Model/)).toBeNull();
  });

  // DESIGN.md F-DEV-07 (2026-11-24): only the endpoint is edited; the stored
  // redaction fields go back as they are, so nothing about them changes.
  it("saves a changed endpoint after the device with the stored redaction fields untouched", async () => {
    const orin = { ...withDevices.devices[1]!, endpoint: null, redactionOff: ["auth_header"], customTerms: ["falcon"] };
    const stored: Catalog = { ...withDevices, devices: [withDevices.devices[0]!, orin] };
    const lab = { id: "lab", name: "Lab", location: "private", isDefault: false } as EndpointView;
    vi.mocked(endpointList).mockResolvedValue({ endpoints: [lab], default: null, problem: null });
    api.getCatalog.mockResolvedValue(stored);
    api.updateDevice.mockResolvedValue(stored);
    api.setDeviceAi.mockResolvedValue(stored);
    render(<DevicePanel />);
    await screen.findByText("Orin B");
    fireEvent.click(screen.getByRole("button", { name: "Edit device Orin B" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.updateDevice).toHaveBeenCalledTimes(1));
    expect(api.setDeviceAi).not.toHaveBeenCalled();

    fireEvent.click(await screen.findByRole("button", { name: "Edit device Orin B" }));
    fireEvent.click(await screen.findByLabelText("Endpoint"));
    fireEvent.mouseDown(screen.getByRole("option", { name: "Lab" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(api.setDeviceAi).toHaveBeenCalledTimes(1));
    expect(api.setDeviceAi).toHaveBeenCalledWith("orin-b", {
      endpoint: "lab",
      redactionOff: ["auth_header"],
      customTerms: ["falcon"],
    });
  });

  it("updates by id, so a rename does not create a second device", async () => {
    api.updateDevice.mockResolvedValue(withDevices);
    render(<DevicePanel />);
    await screen.findByText("Orin B");
    fireEvent.click(screen.getByRole("button", { name: "Edit device Orin B" }));
    fireEvent.change(screen.getByLabelText(/^Name/), { target: { value: "Orin C" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(api.updateDevice).toHaveBeenCalled());
    expect(api.updateDevice.mock.calls[0]?.[0]).toBe("orin-b");
    expect(api.createDevice).not.toHaveBeenCalled();
  });

  it("cancelling the form changes nothing", async () => {
    render(<DevicePanel />);
    await screen.findByText("Orin B");
    fireEvent.click(screen.getByRole("button", { name: "New device" }));

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(screen.queryByLabelText(/^Name/)).toBeNull();
    expect(api.createDevice).not.toHaveBeenCalled();
  });

  it("asks before deleting a device and deletes only after the answer", async () => {
    api.deleteDevice.mockResolvedValue({ ...withDevices, devices: withDevices.devices.slice(1) });
    render(<DevicePanel />);
    await screen.findByText("Thor A");

    fireEvent.click(screen.getByRole("button", { name: "Delete device Thor A" }));
    expect(api.deleteDevice).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole("button", { name: "Delete" }));

    await waitFor(() => expect(api.deleteDevice).toHaveBeenCalledWith("thor-a"));
    await waitFor(() => expect(screen.queryByText("Thor A")).toBeNull());
  });

  it("keeps the device when the delete question is cancelled", async () => {
    render(<DevicePanel />);
    await screen.findByText("Thor A");
    fireEvent.click(screen.getByRole("button", { name: "Delete device Thor A" }));

    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));

    expect(api.deleteDevice).not.toHaveBeenCalled();
    expect(screen.getByText("Thor A")).toBeTruthy();
  });

  it("shows the tag library on its own tab", async () => {
    render(<DevicePanel />);
    await screen.findByText("Thor A");

    fireEvent.click(screen.getByRole("tab", { name: "Tags" }));

    expect(screen.getByTestId("tag-manager")).toBeTruthy();
  });

  it("reports a load failure instead of showing an empty list that looks real", async () => {
    api.getCatalog.mockRejectedValue(new Error("could not read or save the device list"));
    render(<DevicePanel />);

    expect((await screen.findByRole("alert")).textContent).toContain("could not read");
    expect(screen.queryByText("No devices yet")).toBeNull();
  });
});

describe("DevicePanel header (DESIGN.md 3.7, 2026-11-24)", () => {
  const page = () => screen.getByRole("region", { name: "Devices" });

  it("is one row: the title, the switch, New device, and a close button at the end", async () => {
    const onClose = vi.fn();
    render(<DevicePanel onClose={onClose} />);
    await screen.findByText("Thor A");
    const header = page().querySelector("header") as HTMLElement;

    const parts = [...header.querySelectorAll("h2, button")].map((el) => el.getAttribute("aria-label") ?? el.textContent);
    expect(parts).toEqual(["Devices", "Devices", "Tags", "New device", "Close"]);
    fireEvent.click(within(header).getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("keeps the close button on the tag tab, where there is no New device", async () => {
    render(<DevicePanel onClose={() => {}} />);
    await screen.findByText("Thor A");

    fireEvent.click(screen.getByRole("tab", { name: "Tags" }));

    expect(screen.queryByRole("button", { name: "New device" })).toBeNull();
    expect(screen.getByRole("button", { name: "Close" })).toBeTruthy();
  });

  it("takes the focus when it opens, so Escape closes it at once", async () => {
    const onClose = vi.fn();
    render(<DevicePanel onClose={onClose} />);
    await screen.findByText("Thor A");

    expect(document.activeElement).toBe(page());
    fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("takes the focus back when the device form closes", async () => {
    render(<DevicePanel onClose={() => {}} />);
    await screen.findByText("Thor A");
    fireEvent.click(screen.getByRole("button", { name: "New device" }));

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(document.activeElement).toBe(page());
  });

  // AC-183: the form is portaled out of the window; its keys must not close the window.
  it("keeps the list behind the device form, and an Escape in the form does not close the window", async () => {
    const onClose = vi.fn();
    render(<DevicePanel onClose={onClose} />);
    await screen.findByText("Thor A");
    fireEvent.click(screen.getByRole("button", { name: "New device" }));

    expect(screen.getByText("Thor A")).toBeTruthy();
    fireEvent.keyDown(screen.getByRole("textbox", { name: /name/i }), { key: "Escape" });

    expect(onClose).not.toHaveBeenCalled();
  });

  it("puts the window's drag handle props on the header", async () => {
    render(<DevicePanel onClose={() => {}} handleProps={{ "data-drag-handle": "" } as never} />);
    await screen.findByText("Thor A");

    expect(document.querySelector("header.srx-panel__hd")?.hasAttribute("data-drag-handle")).toBe(true);
  });

  it("lets Escape only cancel the delete question while it is open", async () => {
    const onClose = vi.fn();
    render(<DevicePanel onClose={onClose} />);
    await screen.findByText("Thor A");
    fireEvent.click(screen.getByRole("button", { name: "Delete device Thor A" }));

    fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
    expect(api.deleteDevice).not.toHaveBeenCalled();
  });

  it("leaves an Escape that a field inside already used", async () => {
    const onClose = vi.fn();
    render(<DevicePanel onClose={onClose} />);
    await screen.findByText("Thor A");
    fireEvent.click(screen.getByRole("tab", { name: "Tags" }));
    const library = screen.getByTestId("tag-manager");
    library.addEventListener("keydown", (e) => e.preventDefault());

    fireEvent.keyDown(library, { key: "Escape" });

    expect(onClose).not.toHaveBeenCalled();
  });

  it("can be closed while the list is loading and after it failed to load", async () => {
    const onClose = vi.fn();
    api.getCatalog.mockRejectedValue(new Error("could not read or save the device list"));
    render(<DevicePanel onClose={onClose} />);
    expect(screen.getByRole("button", { name: "Close" })).toBeTruthy();

    await screen.findByRole("alert");
    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
