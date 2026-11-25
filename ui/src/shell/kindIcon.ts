import type { IconName } from "../theme/Icon";
import type { ConnectionKind } from "./api";

/** The icon that marks a kind of tab or connection (DESIGN.md 3.1.14). */
export function kindIcon(kind: ConnectionKind): IconName {
  if (kind === "ssh") {
    return "ssh";
  }
  // DESIGN.md 3.1.14: figure 5 draws a local terminal tab as square-terminal in the local color.
  return kind === "local" ? "localTab" : "serial";
}
