import type { DeviceView, TagView } from "../device/api";

// T190, DESIGN.md 3.1.6: how the device bar groups its rows. Pure data; the bar
// draws it and the person's choice is kept in localStorage like the bar's width.

export type GroupMode = "none" | "tag" | "model" | "sw";

/** Never a real group name, so a model called "Other" cannot be taken for it. */
export const OTHER_GROUP = "\u0000other";
export const GROUP_MODE_KEY = "serux.layout.devbarGroup";

const MODES: readonly GroupMode[] = ["none", "tag", "model", "sw"];

export interface DeviceGroup {
  /** The label to show, `OTHER_GROUP` for the last group, `null` when not grouping. */
  key: string | null;
  devices: DeviceView[];
  /** In a customer group: the tag that is the group itself, so its rows do not repeat it. */
  hideTag?: string;
  /** In a customer group: the hue of the tag, for the swatch before the name. */
  hue?: number;
}

const clean = (value: string | null | undefined): string => value?.trim() ?? "";

/** Groups in first-seen order, compared without case; empty values go last. */
function byValue(devices: readonly DeviceView[], pick: (d: DeviceView) => string): DeviceGroup[] {
  const found = new Map<string, DeviceGroup>();
  const rest: DeviceView[] = [];
  for (const d of devices) {
    const label = pick(d);
    if (label === "") {
      rest.push(d);
      continue;
    }
    const id = label.toLowerCase();
    const group = found.get(id) ?? { key: label, devices: [] };
    group.devices.push(d);
    found.set(id, group);
  }
  const groups = [...found.values()];
  return rest.length > 0 ? [...groups, { key: OTHER_GROUP, devices: rest }] : groups;
}

/** One group per tag in use, in the order of the tag list; a device is under each of its tags. */
function byTag(devices: readonly DeviceView[], tags: readonly TagView[]): DeviceGroup[] {
  const groups: DeviceGroup[] = [];
  for (const tag of tags) {
    const mine = devices.filter((d) => d.tags.includes(tag.id));
    if (mine.length > 0) {
      groups.push({ key: tag.name, devices: mine, hideTag: tag.id, hue: tag.color });
    }
  }
  const known = new Set(tags.map((x) => x.id));
  const rest = devices.filter((d) => !d.tags.some((id) => known.has(id)));
  return rest.length > 0 ? [...groups, { key: OTHER_GROUP, devices: rest }] : groups;
}

export function groupDevices(
  devices: readonly DeviceView[],
  tags: readonly TagView[],
  mode: GroupMode,
): DeviceGroup[] {
  switch (mode) {
    case "none":
      return [{ key: null, devices: [...devices] }];
    case "tag":
      return byTag(devices, tags);
    case "model":
      return byValue(devices, (d) => clean(d.modelNo));
    case "sw":
      return byValue(devices, (d) => clean(d.softwareVersion));
  }
}

/** The software-version grouping is offered only when some device has a version. */
export function availableModes(devices: readonly DeviceView[]): GroupMode[] {
  const hasVersion = devices.some((d) => clean(d.softwareVersion) !== "");
  return hasVersion ? [...MODES] : MODES.filter((m) => m !== "sw");
}

export function readGroupMode(): GroupMode {
  try {
    const raw = localStorage.getItem(GROUP_MODE_KEY);
    return MODES.find((m) => m === raw) ?? "none";
  } catch {
    // Storage can be blocked; not grouping is fine.
    return "none";
  }
}

export function writeGroupMode(mode: GroupMode): void {
  try {
    localStorage.setItem(GROUP_MODE_KEY, mode);
  } catch {
    // Not remembering is acceptable.
  }
}
