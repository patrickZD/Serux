import type { Catalog, TagColor } from "../device/api";

// Development-only stand-in for the Tauri backend, so device screens can be
// looked at in a browser. It answers the catalog commands from memory. It is
// only imported by the preview pages, which main.tsx loads in DEV builds.

const seed: Catalog = {
  devices: [
    {
      id: "t80-a3d2",
      name: "T80-A3D2",
      modelNo: "T80",
      softwareVersion: "JetPack 7.1",
      tags: ["acme", "globex", "initech", "umbrella"],
    },
    {
      id: "n60-a1d1",
      name: "N60-A1D1",
      modelNo: "N60",
      softwareVersion: null,
      tags: ["acme"],
    },
    {
      id: "n1100-a2d1",
      name: "N1100-A2D1",
      modelNo: null,
      softwareVersion: null,
      tags: [],
    },
  ],
  tags: [
    { id: "acme", name: "ACME", color: "violet", devicesUsing: 2 },
    { id: "globex", name: "Globex", color: "teal", devicesUsing: 1 },
    { id: "initech", name: "Initech", color: "sand", devicesUsing: 1 },
    { id: "umbrella", name: "Umbrella", color: "indigo", devicesUsing: 1 },
  ],
  modelSuggestions: ["N60", "N1100", "T80"],
  softwareVersionSuggestions: ["JetPack 7.1"],
};

type Args = Record<string, unknown>;

export function installFakeBackend(): void {
  const state: Catalog = structuredClone(seed);
  const colors: TagColor[] = [
    "violet",
    "pink",
    "teal",
    "indigo",
    "sand",
    "steel",
  ];
  const reply = (): Catalog => structuredClone(state);

  const commands: Record<string, (args: Args) => unknown> = {
    catalog_get: reply,
    tag_search: (args) => {
      const query = String(args.query ?? "").toLowerCase();
      const tags = state.tags.filter((t) =>
        t.name.toLowerCase().includes(query),
      );
      const exact = state.tags.some((t) => t.name.toLowerCase() === query);
      return { tags, offerCreate: query !== "" && !exact };
    },
    tag_create: (args) => {
      const name = String(args.name);
      state.tags.push({
        id: name.toLowerCase(),
        name,
        color: colors[state.tags.length % colors.length] ?? "steel",
        devicesUsing: 0,
      });
      return reply();
    },
    device_delete: (args) => {
      state.devices = state.devices.filter((d) => d.id !== args.id);
      return reply();
    },
    tag_delete_impact: (args) =>
      state.tags.find((t) => t.id === args.id)?.devicesUsing ?? 0,
  };

  const internals = {
    transformCallback: () => 0,
    unregisterCallback: () => {},
    convertFileSrc: (path: string) => path,
    invoke: (cmd: string, args: Args = {}) => {
      const handler = commands[cmd];
      return handler === undefined
        ? Promise.reject({ message: `preview backend has no command ${cmd}` })
        : Promise.resolve(handler(args));
    },
  };
  (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ =
    internals;
}
