// What counts as a running session, and the line that says where it goes
// (DESIGN.md 3.1.16). Pure, so the close confirmation is tested without a window.
import type { ConnectionStatus } from "../ssh/api";
import type { ConnectionKind } from "./api";

/**
 * A session that is up or on its way: closing it ends a live connection. A
 * disconnected or failed one has nothing running, so it closes without a question.
 */
export function isRunning(status: ConnectionStatus): boolean {
  return status === "connected" || status === "connecting" || status === "reconnecting";
}

/**
 * The line under a tab's name in the confirmation: `COM9 (USB-SERIAL CH340)`
 * for a serial port whose description is known, the bare port name otherwise,
 * and `user@host:port` for SSH.
 */
export function targetLine(
  kind: ConnectionKind,
  target: string,
  ports: readonly { name: string; description: string }[],
): string {
  // An SSH target and a local terminal's program are shown as they are: neither is a port.
  if (kind === "ssh" || kind === "local") {
    return target;
  }
  const description = ports.find((p) => p.name.toLowerCase() === target.toLowerCase())?.description ?? "";
  return description === "" ? target : `${target} (${description})`;
}
