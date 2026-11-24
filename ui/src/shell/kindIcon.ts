import type { IconName } from "../theme/Icon";
import type { ConnectionKind } from "./api";

/** The icon that marks a kind of tab or connection (DESIGN.md 3.1.14). */
export function kindIcon(kind: ConnectionKind): IconName {
  if (kind === "ssh") {
    return "ssh";
  }
  return kind === "local" ? "terminal" : "serial";
}
