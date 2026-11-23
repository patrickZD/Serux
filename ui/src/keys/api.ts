// Key binding commands (T39, DESIGN.md 4.19.1). Types mirror
// `src-tauri/src/keymap_commands.rs`.
import { invoke } from "@tauri-apps/api/core";

export type Scope = "focus:terminal" | "focus:app" | "focus:ai";

export interface Binding {
  command: string;
  keys: string;
  when: Scope;
  /** The key this command has out of the box. Filled by the backend. */
  defaultKeys: string;
}

export interface KeymapState {
  bindings: Binding[];
  /** Why the file was not used, when it was not. */
  problem: string | null;
}

export const getKeymap = (): Promise<KeymapState> => invoke<KeymapState>("keymap_get");

export const setKeymap = (bindings: Binding[]): Promise<Binding[]> =>
  invoke<Binding[]>("keymap_set", { bindings });
