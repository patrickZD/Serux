import { afterEach, describe, expect, it, vi } from "vitest";

import {
  createDevice,
  createTag,
  deleteTag,
  getCatalog,
  searchTags,
  tagDeleteImpact,
  type Catalog,
} from "./api";

// The Tauri bridge is a fake that records calls and returns what the test sets.
const { calls, control } = vi.hoisted(() => ({
  calls: [] as Array<{ cmd: string; args: Record<string, unknown> | undefined }>,
  control: { reply: null as unknown, failWith: null as unknown },
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: Record<string, unknown>): Promise<unknown> => {
    calls.push({ cmd, args });
    if (control.failWith !== null) {
      const reason = control.failWith;
      control.failWith = null;
      return Promise.reject(reason);
    }
    return Promise.resolve(control.reply);
  },
}));

afterEach(() => {
  calls.length = 0;
  control.reply = null;
  control.failWith = null;
});

const empty: Catalog = {
  devices: [],
  tags: [],
  modelSuggestions: [],
  softwareVersionSuggestions: [],
};

describe("catalog api", () => {
  it("reads the whole catalog with one call", async () => {
    control.reply = empty;

    expect(await getCatalog()).toEqual(empty);
    expect(calls).toEqual([{ cmd: "catalog_get", args: undefined }]);
  });

  it("sends a device with only a name, leaving the optional fields out", async () => {
    control.reply = empty;
    await createDevice({ name: "Thor A" });

    expect(calls[0]?.cmd).toBe("device_create");
    expect(calls[0]?.args).toEqual({
      form: { name: "Thor A", modelNo: null, hardwareVersion: null, softwareVersion: null, tags: [] },
    });
  });

  it("sends the optional fields and tags when they are given", async () => {
    control.reply = empty;
    await createDevice({ name: "A", modelNo: "N60", hardwareVersion: "A1.0", softwareVersion: "JP 7.1", tags: ["acme"] });

    expect(calls[0]?.args).toEqual({
      form: { name: "A", modelNo: "N60", hardwareVersion: "A1.0", softwareVersion: "JP 7.1", tags: ["acme"] },
    });
  });

  it("creates a tag with an optional colour", async () => {
    control.reply = empty;
    await createTag("ACME");
    await createTag("Globex", 14);

    expect(calls[0]?.args).toEqual({ name: "ACME", color: null });
    expect(calls[1]?.args).toEqual({ name: "Globex", color: 14 });
  });

  it("asks for the delete impact before deleting, and deletes by id", async () => {
    control.reply = 2;
    expect(await tagDeleteImpact("acme")).toBe(2);
    control.reply = empty;
    await deleteTag("acme");

    expect(calls.map((c) => c.cmd)).toEqual(["tag_delete_impact", "tag_delete"]);
    expect(calls[1]?.args).toEqual({ id: "acme" });
  });

  it("searches tags with the raw query", async () => {
    control.reply = { tags: [], offerCreate: true };

    expect(await searchTags("星海")).toEqual({ tags: [], offerCreate: true });
    expect(calls[0]?.args).toEqual({ query: "星海" });
  });

  it("turns the backend's { message } rejection into an Error", async () => {
    control.failWith = { message: "name is required" };

    await expect(createDevice({ name: "" })).rejects.toThrow("name is required");
  });

  it("turns any other rejection into an Error without losing the text", async () => {
    control.failWith = "boom";
    await expect(getCatalog()).rejects.toThrow("boom");

    control.failWith = new Error("native");
    await expect(getCatalog()).rejects.toThrow("native");
  });
});
