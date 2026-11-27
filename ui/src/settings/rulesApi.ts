// Permission rules in the settings (T143, DESIGN.md 4.8.3, F-PERM-07). Types
// mirror `src-tauri/src/rules_commands.rs`. The window can list and delete; there
// is no command to add a rule here (rules come from "don't ask again" on a card).
import { invoke } from "@tauri-apps/api/core";

export type RuleLayer = "user" | "device" | "session";

export interface RuleRow {
  id: string;
  layer: RuleLayer;
  decision: "allow" | "ask" | "deny";
  console: string | null;
  pattern: string;
  note: string | null;
  /** The device a device rule belongs to, and its name. */
  device: string | null;
  deviceName: string | null;
}

export interface RulesView {
  rows: RuleRow[];
  /** How many entries the built-in table has. Counted, never listed. */
  builtin: number;
  /** Why `rules.toml` was not used, when it was not. */
  problem: string | null;
}

export type RuleErrorKind = "not_removable" | "not_found" | "audit" | "store" | "unknown";

export interface RulesApi {
  list: () => Promise<RulesView>;
  /** Deletes one rule; resolves to the list after. Rejects with `{ kind }`. */
  remove: (layer: RuleLayer, device: string | null, id: string) => Promise<RulesView>;
}

const KINDS: readonly RuleErrorKind[] = ["not_removable", "not_found", "audit", "store"];

/** The kind of a failure; anything the window does not know is `unknown`. */
export function asRuleError(reason: unknown): RuleErrorKind {
  const kind = typeof reason === "object" && reason !== null ? (reason as { kind?: unknown }).kind : undefined;
  return KINDS.find((k) => k === kind) ?? "unknown";
}

export const liveRulesApi: RulesApi = {
  list: () => invoke<RulesView>("rules_list"),
  remove: (layer, device, id) => invoke<RulesView>("rules_remove", { layer, device, id }),
};
