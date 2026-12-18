import { beforeEach, describe, expect, it } from "vitest";

import type { DeviceView, TagView } from "../device/api";
import {
  GROUP_MODE_KEY,
  OTHER_GROUP,
  availableModes,
  groupDevices,
  readGroupMode,
  writeGroupMode,
} from "./deviceGroups";

const dev = (id: string, over: Partial<DeviceView> = {}): DeviceView => ({
  id,
  name: id.toUpperCase(),
  modelNo: null,
  softwareVersion: null,
  tags: [],
  ...over,
});

const tag = (id: string, name: string): TagView => ({ id, name, color: 0, devicesUsing: 0 });

const TAGS = [tag("t1", "Alpha"), tag("t2", "Beta"), tag("t3", "Gamma")];

describe("groupDevices", () => {
  it("lists every device in one flat group with no header when not grouping", () => {
    const groups = groupDevices([dev("a"), dev("b")], TAGS, "none");

    expect(groups).toHaveLength(1);
    expect(groups[0]?.key).toBeNull();
    expect(groups[0]?.devices.map((d) => d.id)).toEqual(["a", "b"]);
  });

  it("groups by customer tag in the order of the tag list and puts a device under each of its tags", () => {
    const devices = [dev("a", { tags: ["t2"] }), dev("b", { tags: ["t1", "t2"] }), dev("c", { tags: ["t1"] })];

    const groups = groupDevices(devices, TAGS, "tag");

    expect(groups.map((g) => g.key)).toEqual(["Alpha", "Beta"]);
    expect(groups[0]?.devices.map((d) => d.id)).toEqual(["b", "c"]);
    expect(groups[1]?.devices.map((d) => d.id)).toEqual(["a", "b"]);
    // The group is the tag, so the tag is not repeated on its rows.
    expect(groups[0]?.hideTag).toBe("t1");
  });

  it("puts a device with no customer tag in the last group", () => {
    const groups = groupDevices([dev("a", { tags: ["t1"] }), dev("b")], TAGS, "tag");

    expect(groups.map((g) => g.key)).toEqual(["Alpha", OTHER_GROUP]);
    expect(groups[1]?.devices.map((d) => d.id)).toEqual(["b"]);
  });

  it("ignores a tag id the catalog does not know", () => {
    const groups = groupDevices([dev("a", { tags: ["gone"] })], TAGS, "tag");

    expect(groups.map((g) => g.key)).toEqual([OTHER_GROUP]);
  });

  it("groups by model name in first-seen order, trimmed and compared without case", () => {
    const devices = [
      dev("a", { modelNo: "N1100" }),
      dev("b", { modelNo: "  n1100 " }),
      dev("c", { modelNo: "AGX Orin" }),
      dev("d", { modelNo: "   " }),
    ];

    const groups = groupDevices(devices, TAGS, "model");

    expect(groups.map((g) => g.key)).toEqual(["N1100", "AGX Orin", OTHER_GROUP]);
    expect(groups[0]?.devices.map((d) => d.id)).toEqual(["a", "b"]);
    expect(groups[2]?.devices.map((d) => d.id)).toEqual(["d"]);
  });

  it("groups by software version and puts devices without one last", () => {
    const devices = [
      dev("a", { softwareVersion: "Jetpack 7.1" }),
      dev("b"),
      dev("c", { softwareVersion: "Jetpack 6.2.1" }),
    ];

    const groups = groupDevices(devices, TAGS, "sw");

    expect(groups.map((g) => g.key)).toEqual(["Jetpack 7.1", "Jetpack 6.2.1", OTHER_GROUP]);
  });

  it("drops no device and shows none twice within one group", () => {
    const devices = [dev("a", { modelNo: "X" }), dev("b", { modelNo: "Y" }), dev("c")];

    for (const mode of ["none", "model", "sw"] as const) {
      const ids = groupDevices(devices, TAGS, mode).flatMap((g) => g.devices.map((d) => d.id));
      expect([...ids].sort()).toEqual(["a", "b", "c"]);
    }
  });
});

describe("availableModes", () => {
  it("offers the software-version grouping only when a device has a version", () => {
    expect(availableModes([dev("a")])).toEqual(["none", "tag", "model"]);
    expect(availableModes([dev("a"), dev("b", { softwareVersion: "Jetpack 6" })])).toEqual([
      "none",
      "tag",
      "model",
      "sw",
    ]);
    expect(availableModes([dev("a", { softwareVersion: "  " })])).toEqual(["none", "tag", "model"]);
  });
});

describe("the remembered grouping", () => {
  beforeEach(() => localStorage.clear());

  it("defaults to no grouping", () => {
    expect(readGroupMode()).toBe("none");
  });

  it("returns what was written", () => {
    writeGroupMode("model");

    expect(readGroupMode()).toBe("model");
  });

  it("falls back to no grouping for a stored value that is not a mode", () => {
    localStorage.setItem(GROUP_MODE_KEY, "hardware");

    expect(readGroupMode()).toBe("none");
  });
});
