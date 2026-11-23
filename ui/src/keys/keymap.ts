import type { Binding, Scope } from "./api";

export type { Scope } from "./api";

/**
 * Where the focus is. The AI input box is a place of its own for dispatch only:
 * no binding is registered in it, a few commands from other scopes also run there.
 */
export type Focus = Scope | "focus:composer";

/** Commands registered in the terminal scope that also run in the AI input box (mirrors the backend doc). */
export const ALSO_IN_COMPOSER: ReadonlySet<string> = new Set(["ai.send_to_chat"]);

const MODIFIER_ORDER = ["Ctrl", "Alt", "Shift", "Meta"] as const;
const NAMED = [
  "Tab",
  "Enter",
  "Escape",
  "Space",
  "Up",
  "Down",
  "Left",
  "Right",
  "Home",
  "End",
  "PageUp",
  "PageDown",
  "Insert",
  "Delete",
  "Backspace",
] as const;

// How the browser names the keys that the file spells differently.
const FROM_EVENT: Record<string, string> = {
  Tab: "Tab",
  Enter: "Enter",
  Escape: "Escape",
  " ": "Space",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Insert: "Insert",
  Delete: "Delete",
  Backspace: "Backspace",
};

const isFunctionKey = (key: string) => /^F([1-9]|1[0-2])$/.test(key);

/** `Ctrl+T` and the like, from a key press. `null` for a modifier alone or a key with no name. */
export function keysOfEvent(e: KeyboardEvent): string | null {
  if (e.isComposing) {
    return null;
  }
  let key: string;
  const mapped = FROM_EVENT[e.key];
  if (mapped !== undefined) {
    key = mapped;
  } else if (isFunctionKey(e.key)) {
    key = e.key;
  } else if ([...e.key].length === 1) {
    key = e.key.toUpperCase();
  } else {
    return null;
  }
  const on = [e.ctrlKey, e.altKey, e.shiftKey, e.metaKey];
  const mods = MODIFIER_ORDER.filter((_, i) => on[i]);
  return [...mods, key].join("+");
}

/**
 * The one spelling of a key combination, or `null` if it is not accepted. The
 * same rules as the backend (DESIGN.md 4.19.1): a key needs Ctrl, Alt or Meta,
 * or must be F1 to F12, because anything else takes ordinary typing away from
 * the terminal. The backend decides; this is for showing the problem early.
 */
export function normalizeKeys(text: string, scope?: Scope): string | null {
  // A bare Esc belongs to the device everywhere except the AI panel (RL-27).
  if (scope === "focus:ai" && text.toLowerCase() === "escape") {
    return "Escape";
  }
  const plusKey = text.endsWith("++") || text === "+";
  const head = text === "+" ? "" : plusKey ? text.slice(0, -2) : text;
  const parts = plusKey && head === "" ? [] : head.split("+");
  let key: string | undefined = plusKey ? "+" : parts.pop();
  const mods = new Set<string>();
  for (const part of parts) {
    const mod = MODIFIER_ORDER.find((m) => m.toLowerCase() === part.toLowerCase());
    if (mod === undefined || mods.has(mod)) {
      return null;
    }
    mods.add(mod);
  }
  if (key === undefined || key === "") {
    return null;
  }
  const named = NAMED.find((n) => n.toLowerCase() === key?.toLowerCase());
  if (named !== undefined) {
    key = named;
  } else if ([...key].length === 1 || isFunctionKey(key.toUpperCase())) {
    key = key.toUpperCase();
  } else {
    return null;
  }
  if (!(mods.has("Ctrl") || mods.has("Alt") || mods.has("Meta")) && !isFunctionKey(key)) {
    return null;
  }
  return [...MODIFIER_ORDER.filter((m) => mods.has(m)), key].join("+");
}

/**
 * The binding to run for a key press, or `null`. From the most specific scope to
 * the app scope, the first that matches (DESIGN.md 4.19.1). A command with no
 * handler yet is passed over, so its key still reaches the terminal.
 */
export function chooseBinding(
  bindings: readonly Binding[],
  keys: string,
  focus: Focus,
  handled: ReadonlySet<string>,
): Binding | null {
  const order: Array<(b: Binding) => boolean> = [];
  const in_ = (when: Scope) => (b: Binding) => b.when === when;
  if (focus === "focus:terminal") {
    order.push(in_("focus:terminal"));
  } else if (focus === "focus:composer") {
    order.push((b) => b.when === "focus:terminal" && ALSO_IN_COMPOSER.has(b.command), in_("focus:ai"));
  } else if (focus === "focus:ai") {
    order.push(in_("focus:ai"));
  }
  order.push(in_("focus:app"));
  for (const matches of order) {
    const hit = bindings.find((b) => matches(b) && b.keys === keys && handled.has(b.command));
    if (hit !== undefined) {
      return hit;
    }
  }
  return null;
}

/** Two commands on one key in one scope, if any. Different scopes may share a key. */
export function findConflict(bindings: readonly Binding[]): { keys: string; commands: string[] } | null {
  const seen = new Map<string, string>();
  for (const b of bindings) {
    const keys = normalizeKeys(b.keys, b.when) ?? b.keys;
    const id = `${b.when}\u0000${keys}`;
    const other = seen.get(id);
    if (other !== undefined) {
      return { keys, commands: [other, b.command].sort() };
    }
    seen.set(id, b.command);
  }
  return null;
}
