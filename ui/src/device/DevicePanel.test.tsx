import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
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
    { id: "orin-b", name: "Orin B", modelNo: "N60", softwareVersion: "JP7", tags: ["acme", "globex", "x", "y"] },
  ],
  tags: [
    { id: "acme", name: "ACME", color: "violet", devicesUsing: 1 },
    { id: "globex", name: "Globex", color: "teal", devicesUsing: 1 },
    { id: "x", name: "X", color: "pink", devicesUsing: 1 },
    { id: "y", name: "Y", color: "sand", devicesUsing: 1 },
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
    expect((screen.getByLabelText(/^Model/) as HTMLInputElement).value).toBe("N60");
  });

  it("saves changed AI settings after the device, and skips them when unchanged", async () => {
    api.updateDevice.mockResolvedValue(withDevices);
    api.setDeviceAi.mockResolvedValue(withDevices);
    render(<DevicePanel />);
    await screen.findByText("Orin B");
    fireEvent.click(screen.getByRole("button", { name: "Edit device Orin B" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.updateDevice).toHaveBeenCalledTimes(1));
    expect(api.setDeviceAi).not.toHaveBeenCalled();

    await screen.findByText("Orin B");
    fireEvent.click(screen.getByRole("button", { name: "Edit device Orin B" }));
    fireEvent.change(screen.getByLabelText("Add a custom word"), { target: { value: "falcon" } });
    fireEvent.click(screen.getByRole("button", { name: "Add word" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(api.setDeviceAi).toHaveBeenCalledTimes(1));
    expect(api.setDeviceAi).toHaveBeenCalledWith("orin-b", {
      endpoint: null,
      redactionOff: [],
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
