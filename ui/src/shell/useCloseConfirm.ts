import { useCallback, useEffect, useRef, useState } from "react";

import { listPorts } from "../serial/api";
import type { SessionView } from "./api";
import { isRunning, targetLine } from "./closeRules";
import type { CloseItem } from "./CloseConfirm";
import type { CloseGuardApi, WindowApi } from "./windowApi";

type Pending = { scope: "tab"; connectionId: string; items: CloseItem[] } | { scope: "exit"; items: CloseItem[] };

/**
 * The question before a running session goes away (DESIGN.md 3.1.16): one tab,
 * or the whole window. A session that is not running, or the setting being
 * off, passes straight through. The window close is held with the window's own
 * `prevent`; after a yes it is let through once.
 */
export function useCloseConfirm({
  tabs,
  confirmClose,
  closeTab,
  turnOff,
  windowApi,
}: {
  tabs: readonly SessionView[];
  confirmClose: boolean;
  closeTab: (connectionId: string) => Promise<void>;
  /** Stores "do not ask again". A failure is not shown: the close goes on. */
  turnOff: () => Promise<void>;
  windowApi: CloseGuardApi & Pick<WindowApi, "close">;
}) {
  const [pending, setPending] = useState<Pending | null>(null);
  // The window's close handler is registered once, so it reads the latest values here.
  const live = useRef({ tabs, confirmClose });
  live.current = { tabs, confirmClose };
  const exitConfirmed = useRef(false);

  useEffect(() => {
    let alive = true;
    let stop: (() => void) | null = null;
    windowApi
      .onCloseRequested((prevent) => {
        const { tabs: open, confirmClose: ask } = live.current;
        const running = open.filter((t) => isRunning(t.status));
        if (exitConfirmed.current || !ask || running.length === 0) {
          return;
        }
        prevent();
        setPending({ scope: "exit", items: running.map((t) => ({ name: t.name, detail: t.target })) });
      })
      .then((unlisten) => {
        if (alive) {
          stop = unlisten;
        } else {
          unlisten();
        }
      })
      // No window to ask outside the real app (a test, the browser preview).
      .catch(() => {});
    return () => {
      alive = false;
      stop?.();
    };
  }, [windowApi]);

  const request = useCallback(
    async (connectionId: string) => {
      const { tabs: open, confirmClose: ask } = live.current;
      const tab = open.find((t) => t.connectionId === connectionId);
      if (tab === undefined || !ask || !isRunning(tab.status)) {
        await closeTab(connectionId);
        return;
      }
      const ports = tab.kind === "serial" ? await listPorts().catch(() => []) : [];
      setPending({
        scope: "tab",
        connectionId,
        items: [{ name: tab.name, detail: targetLine(tab.kind, tab.target, ports) }],
      });
    },
    [closeTab],
  );

  const confirm = useCallback(
    async (dontAsk: boolean) => {
      const asked = pending;
      setPending(null);
      if (asked === null) {
        return;
      }
      if (dontAsk) {
        await turnOff().catch(() => {});
      }
      if (asked.scope === "tab") {
        await closeTab(asked.connectionId);
        return;
      }
      exitConfirmed.current = true;
      await windowApi.close().catch(() => {
        exitConfirmed.current = false;
      });
    },
    [pending, turnOff, closeTab, windowApi],
  );

  const cancel = useCallback(() => setPending(null), []);

  return { pending, request, confirm, cancel };
}
