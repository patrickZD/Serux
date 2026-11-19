// Rules for a new serial session that need no backend (F-SER-10, F-SER-11,
// F-DEV-04, T25). Pure functions, so they are tested without a window.

/** Same limit as `SLUG_MAX_LEN` in `crates/serux-types/src/ids.rs`. */
export const SLUG_MAX_LEN = 32;

const SUFFIX = "com";

/** What one saved connection of a device looks like to these rules. */
export type ConnectionState =
  | "disconnected"
  | "connecting"
  | "connected"
  | "reconnecting"
  | "error";

export interface SavedConnection {
  name: string;
  state: ConnectionState;
}

/**
 * The name offered for a new serial connection of a device: `<device>-com`,
 * then `<device>-com-2`, `-com-3` and so on, filling the lowest free number.
 * The result is a valid connection slug: lowercase letters, digits and single
 * hyphens, at most `SLUG_MAX_LEN` characters. When it would be longer, the
 * device part is shortened, never the `-com-<n>` ending, so two names cannot
 * collapse into one.
 */
export function defaultConnectionName(
  deviceSlug: string,
  taken: readonly string[],
  suffix: string = SUFFIX,
): string {
  const used = new Set(taken);
  for (let n = 1; ; n += 1) {
    const ending = n === 1 ? suffix : `${suffix}-${n}`;
    const candidate = join(deviceSlug, ending);
    if (!used.has(candidate)) {
      return candidate;
    }
  }
}

function join(deviceSlug: string, ending: string): string {
  if (deviceSlug === "") {
    return ending;
  }
  const room = SLUG_MAX_LEN - ending.length - 1;
  // A cut can land just after a hyphen, which would leave "--" in the name.
  const device = deviceSlug.slice(0, Math.max(room, 0)).replace(/-+$/, "");
  return device === "" ? ending : `${device}-${ending}`;
}

export type OpenCheck = { ok: true } | { ok: false; blockedBy: string };

/**
 * One device keeps at most one serial connection that is up (F-SER-10). Opening
 * another is refused, and the name of the one in the way is returned so the
 * message can say which to disconnect. Nothing is disconnected automatically:
 * that could cut off work the user is in the middle of.
 */
export function checkCanOpen(connections: readonly SavedConnection[]): OpenCheck {
  const busy = connections.find((c) => c.state !== "disconnected" && c.state !== "error");
  return busy === undefined ? { ok: true } : { ok: false, blockedBy: busy.name };
}

/**
 * Whether a port can be found again after it is unplugged (F-DEV-04). Mirrors
 * `Fingerprint::from_identity`: a USB id is needed, and the serial number must
 * be at least two characters and not all zeros. A CH340 usually fails this.
 */
export function hasFingerprint(port: {
  vidPid: string | null;
  serialNumber: string | null;
}): boolean {
  if (port.vidPid === null || port.serialNumber === null) {
    return false;
  }
  const serial = port.serialNumber.trim();
  return serial.length >= 2 && !/^0+$/.test(serial);
}

export type NameProblem = "required" | "invalid" | "taken";

/**
 * Checks a connection name against the slug rule of ADR-0038: lowercase
 * letters, digits and single hyphens, at most `SLUG_MAX_LEN` characters, and
 * unique inside the device. Spaces around the name are ignored. The backend
 * checks again, so this only gives a fast message.
 */
export function validateConnectionName(name: string, taken: readonly string[]): NameProblem | null {
  const slug = name.trim();
  if (slug === "") {
    return "required";
  }
  if (slug.length > SLUG_MAX_LEN || !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(slug)) {
    return "invalid";
  }
  return taken.includes(slug) ? "taken" : null;
}
