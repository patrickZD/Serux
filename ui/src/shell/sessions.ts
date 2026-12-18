// The tabs of the window and which one is shown (T35e, DESIGN.md 3.1).
//
// Pure functions over a plain value, outside React, so the rules are tested
// without a window. Each returns a new state and never changes the one it was
// given. Terminal bytes are not here: they go straight to xterm and never
// through state (RL, CLAUDE.md).
import type { ConnectionStatus } from "../ssh/api";
import type { SessionView } from "./api";

export interface ShellState {
  /** Open order, oldest first. */
  readonly order: readonly string[];
  readonly byId: Readonly<Record<string, SessionView>>;
  /** The connection shown, or null when there is none and the welcome page shows. */
  readonly selected: string | null;
}

export function emptyShell(): ShellState {
  return { order: [], byId: {}, selected: null };
}

/** A serial connection's name followed by its port (`n1100-com · COM5`); other kinds show the name only. */
export function connectionLabel(tab: SessionView): string {
  return tab.kind === "serial" && tab.target !== "" ? `${tab.name} · ${tab.target}` : tab.name;
}

export function tabsOf(state: ShellState): SessionView[] {
  return state.order.flatMap((id) => {
    const tab = state.byId[id];
    return tab === undefined ? [] : [tab];
  });
}

/**
 * Whether any tab has a connection that is up or coming back. A tab of an ended
 * connection stays for reading, but the device cannot be reached through it, so
 * the AI panel treats it as no connection (DESIGN.md 3.6, AC-89).
 */
export function hasOpenConnection(tabs: readonly SessionView[]): boolean {
  return tabs.some((t) => t.kind !== "local" && t.status !== "disconnected" && t.status !== "error");
}

/**
 * The device a message goes with: the device of the shown tab. A local terminal
 * has none, so a message sent while it is shown carries no device (ADR-0049 D4,
 * AC-150).
 */
export function aiDeviceOf(tab: SessionView | undefined): string | null {
  return tab?.deviceId ?? null;
}

/**
 * The key of the AI conversation a tab draws (ADR-0062 B1): a serial or SSH tab's connection id.
 * A local terminal and no tab use the general conversation, `null` (AC-89, RL-26).
 */
export function aiConversationKey(tab: SessionView | undefined): string | null {
  return tab === undefined || tab.kind === "local" ? null : tab.connectionId;
}

/**
 * Whether the AI panel may offer what touches a device (`@` references, the
 * no-connection notice). A shown local terminal is not one, even when a device
 * connection is open in another tab: the panel then works as with no device.
 */
export function aiConnectionOpen(tabs: readonly SessionView[], selected: string | null): boolean {
  const shown = tabs.find((t) => t.connectionId === selected);
  return shown?.kind !== "local" && hasOpenConnection(tabs);
}

/**
 * Open a tab for a connection and show it. An existing tab is shown, not
 * duplicated; it keeps its place and takes the new view, because the same
 * connection id opened again is a fresh connection (a reconnect, DESIGN.md 3.1.18).
 */
export function openTab(state: ShellState, view: SessionView): ShellState {
  const selected = view.kind === "local" ? state.selected : view.connectionId;
  if (state.byId[view.connectionId] !== undefined) {
    return { ...state, byId: { ...state.byId, [view.connectionId]: view }, selected };
  }
  return {
    order: [...state.order, view.connectionId],
    byId: { ...state.byId, [view.connectionId]: view },
    selected,
  };
}

/** Show a tab. A connection with no tab changes nothing. */
export function selectTab(state: ShellState, connectionId: string): ShellState {
  return state.byId[connectionId] === undefined ? state : { ...state, selected: connectionId };
}

/**
 * Remove a tab. If it was the one shown, the neighbour to its left is shown, or
 * the next one when it was first. With none left nothing is selected, which is
 * the welcome page (DESIGN.md 3.7).
 */
export function closeTab(state: ShellState, connectionId: string): ShellState {
  const at = state.order.indexOf(connectionId);
  if (at < 0) {
    return state;
  }
  const order = state.order.filter((id) => id !== connectionId);
  const { [connectionId]: _gone, ...byId } = state.byId;
  void _gone;
  let selected = state.selected;
  if (selected === connectionId) {
    selected = neighbourOf(order, byId, at);
  }
  return { order, byId, selected };
}

/** The tab to show after closing the one at `at`: left first, then right, skipping local terminals. */
function neighbourOf(
  order: readonly string[],
  byId: Readonly<Record<string, SessionView>>,
  at: number,
): string | null {
  const shown = (id: string | undefined): id is string => id !== undefined && byId[id]?.kind !== "local";
  for (let i = Math.max(0, at - 1); i >= 0; i -= 1) {
    const id = order[i];
    if (shown(id)) {
      return id;
    }
  }
  for (let i = at; i < order.length; i += 1) {
    const id = order[i];
    if (shown(id)) {
      return id;
    }
  }
  return null;
}

/**
 * Apply a `connection-state` event. An event for a connection with no tab is
 * ignored: a late event must not bring a closed tab back. `exitCode` is only
 * for a local terminal that ended by itself: an event without one leaves the
 * tab's as it is, and `null` says the system gave none.
 */
export function setStatus(
  state: ShellState,
  connectionId: string,
  status: ConnectionStatus,
  reason: string | null,
  exitCode?: number | null,
): ShellState {
  const tab = state.byId[connectionId];
  if (tab === undefined) {
    return state;
  }
  const next = { ...tab, status, reason, ...(exitCode === undefined ? {} : { exitCode }) };
  return { ...state, byId: { ...state.byId, [connectionId]: next } };
}

/**
 * Put `view` where the tab `oldId` is, and show it: a local terminal started
 * again takes the place of the one that ended. With no such tab it is added at
 * the end, like a new one.
 */
/**
 * Move a tab to `toIndex`, clamped to the ends; the others shift to make room.
 * Only the window's order changes: nothing is sent to the backend, and a reload
 * gets the backend's order back (DESIGN.md 3.1.19).
 */
export function moveTab(state: ShellState, connectionId: string, toIndex: number): ShellState {
  const from = state.order.indexOf(connectionId);
  if (from < 0) {
    return state;
  }
  const to = Math.min(Math.max(0, toIndex), state.order.length - 1);
  if (to === from) {
    return state;
  }
  const order = state.order.filter((id) => id !== connectionId);
  order.splice(to, 0, connectionId);
  return { ...state, order };
}

export function replaceTab(state: ShellState, oldId: string, view: SessionView): ShellState {
  const at = state.order.indexOf(oldId);
  if (at < 0) {
    return openTab(state, view);
  }
  const order = state.order.map((id) => (id === oldId ? view.connectionId : id));
  const { [oldId]: _gone, ...rest } = state.byId;
  void _gone;
  const selected =
    view.kind === "local" ? (state.selected === oldId ? null : state.selected) : view.connectionId;
  return { order, byId: { ...rest, [view.connectionId]: view }, selected };
}

/**
 * Rebuild from what the backend holds, for a window that has just loaded. The
 * backend is the truth: a tab it no longer has is dropped, and status and reason
 * come from it, not from what this window remembered. The selection is kept if
 * its connection is still open, else the first tab is shown.
 */
export function syncFrom(state: ShellState, views: readonly SessionView[]): ShellState {
  const byId: Record<string, SessionView> = {};
  for (const v of views) {
    byId[v.connectionId] = v;
  }
  const order = views.map((v) => v.connectionId);
  const kept =
    state.selected !== null && byId[state.selected] !== undefined && byId[state.selected]?.kind !== "local"
      ? state.selected
      : undefined;
  const selected =
    kept ?? order.find((id) => byId[id]?.kind !== "local") ?? null;
  return { order, byId, selected };
}
