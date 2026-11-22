// What a disconnected tab says and which keys act on it (DESIGN.md 3.1.18).
// Pure, so the wording rules and the key rules are tested without a window.

type Translate = (key: string) => string;

// The backend's reason is English text for logs. It is matched here and worded
// in the user's language; it is never shown (RL-15, DESIGN.md 3.1.18).
const SERIAL_REASONS: ReadonlyArray<readonly [needle: string, key: string]> = [
  ["cannot be opened", "serial.failure.portUnavailable"],
  // After the line above: its text also says "in use by another program".
  ["in use by another program", "shell.ended.reason.portInUse"],
  ["unplugged", "shell.ended.reason.unplugged"],
  ["more than one port", "shell.ended.reason.ambiguous"],
  ["access to the port was denied", "serial.failure.accessDenied"],
  ["does not exist or was disconnected", "serial.failure.portGone"],
];

const SSH_REASONS: ReadonlyArray<readonly [needle: string, key: string]> = [
  ["did not answer", "shell.ended.reason.timeout"],
  ["connection was closed", "shell.ended.reason.closed"],
  ["cannot reach", "shell.ended.reason.unreachable"],
];

/** The reason a tab ended, in the user's language. Unknown or missing gives the plain line for the kind. */
export function endedReason(kind: "serial" | "ssh", reason: string | null, t: Translate): string {
  const table = kind === "serial" ? SERIAL_REASONS : SSH_REASONS;
  const text = (reason ?? "").toLowerCase();
  const hit = table.find(([needle]) => text.includes(needle));
  return t(hit?.[1] ?? (kind === "serial" ? "shell.ended.reason.serialDefault" : "shell.ended.reason.sshDefault"));
}

export type EndedAction = "reconnect" | "close" | "save";

/**
 * The action a key stands for on a disconnected tab, or null to leave the key to
 * the terminal. R, Enter and S without Ctrl, Alt or Meta; Shift only makes the
 * capital letter. A key inside an IME composition is not ours.
 */
export function endedKeyAction(
  e: Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "metaKey" | "isComposing">,
): EndedAction | null {
  if (e.ctrlKey || e.altKey || e.metaKey || e.isComposing) {
    return null;
  }
  switch (e.key) {
    case "r":
    case "R":
      return "reconnect";
    case "Enter":
      return "close";
    case "s":
    case "S":
      return "save";
    default:
      return null;
  }
}
