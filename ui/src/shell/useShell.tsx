import { useCallback, useEffect, useRef, useState } from "react";

import type { StateEvent } from "../ssh/api";
import type { SessionView } from "./api";
import {
  closeTab,
  emptyShell,
  moveTab,
  openTab,
  replaceTab,
  selectTab,
  setStatus,
  syncFrom,
  tabsOf,
  type ShellState,
} from "./sessions";

/** What the shell needs from the outside, so a test can replace all of it. */
export interface ShellDeps {
  listSessions: () => Promise<SessionView[]>;
  /** Close a connection in the backend, which also writes the end of the record. */
  closeSession: (connectionId: string) => Promise<void>;
  onConnectionState: (handler: (event: StateEvent) => void) => Promise<() => void>;
}

function messageOf(reason: unknown): string {
  if (reason instanceof Error) {
    return reason.message;
  }
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    return String((reason as { message: unknown }).message);
  }
  return String(reason);
}

/**
 * The window's open connections: what the tabs show, which is selected, and how
 * they change (DESIGN.md 3.1, 4.14.3). On start it asks the backend what is
 * open, so a window that reloaded finds its connections again; after that it
 * follows `connection-state` events.
 *
 * Closing goes to the backend first and the tab goes only if that worked. A tab
 * removed while the connection stays open would leave a serial port held with
 * nothing on screen to release it.
 */
export function useShell(deps: ShellDeps) {
  const [state, setState] = useState<ShellState>(emptyShell);
  const [loaded, setLoaded] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [closeError, setCloseError] = useState<string | null>(null);
  // State is async, so two clicks in one tick would both pass a state check.
  const closing = useRef(new Set<string>());
  const depsRef = useRef(deps);
  depsRef.current = deps;

  useEffect(() => {
    let alive = true;
    let stop: (() => void) | null = null;

    // Listen first, then ask: an event that lands between the two is applied to
    // the tab the list then creates, not lost.
    void depsRef.current
      .onConnectionState((e) => {
        setState((s) => setStatus(s, e.connectionId, e.status, e.reason, e.exitCode));
      })
      .then((unlisten) => {
        if (alive) {
          stop = unlisten;
        } else {
          unlisten();
        }
      });

    depsRef.current
      .listSessions()
      .then((views) => {
        if (alive) {
          setState((s) => syncFrom(s, views));
        }
      })
      .catch((reason: unknown) => {
        if (alive) {
          setLoadError(messageOf(reason));
        }
      })
      .finally(() => {
        if (alive) {
          setLoaded(true);
        }
      });

    return () => {
      alive = false;
      stop?.();
    };
  }, []);

  const open = useCallback((view: SessionView) => {
    setState((s) => openTab(s, view));
  }, []);

  /** Put a new tab in the place of `oldId`: a local terminal started again. */
  const replace = useCallback((oldId: string, view: SessionView) => {
    setState((s) => replaceTab(s, oldId, view));
  }, []);

  const select = useCallback((connectionId: string) => {
    setState((s) => selectTab(s, connectionId));
  }, []);

  const move = useCallback((connectionId: string, toIndex: number) => {
    setState((s) => moveTab(s, connectionId, toIndex));
  }, []);

  const close = useCallback(async (connectionId: string) => {
    if (closing.current.has(connectionId)) {
      return;
    }
    closing.current.add(connectionId);
    try {
      await depsRef.current.closeSession(connectionId);
      setCloseError(null);
      setState((s) => closeTab(s, connectionId));
    } catch (reason) {
      setCloseError(messageOf(reason));
    } finally {
      closing.current.delete(connectionId);
    }
  }, []);

  return {
    tabs: tabsOf(state),
    selected: state.selected,
    loaded,
    loadError,
    closeError,
    open,
    replace,
    select,
    move,
    close,
  };
}
