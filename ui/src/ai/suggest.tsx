import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";

import { Markdown } from "./Markdown";
import type { ClickReply, ModeApi, ModeName, Offer } from "./modeApi";
import { OffersContext, type Offered } from "./suggestRun";

// The "run" button beside a command the model suggested (T141, ADR-0042, DESIGN.md 4.8.1). In
// `observe` mode the model sends nothing, and the person runs what it suggests. The backend cut the
// commands out of the answer and gave each an id; the window only draws a button and sends the id
// back. The text of the command is never sent (the backend keeps its own copy).

export interface SuggestHost {
  api: ModeApi;
  mode: ModeName | null;
  device: string | null;
  /** The connection the command would run on: the selected tab. */
  connection: string | null;
}

const HostContext = createContext<SuggestHost | null>(null);

export function SuggestHostProvider({ host, children }: { host: SuggestHost | null; children: ReactNode }) {
  return <HostContext.Provider value={host}>{children}</HostContext.Provider>;
}

/** An assistant answer: Markdown, with a button on each command the backend offered. */
export function AssistantText({ itemId, text, growing }: { itemId: number; text: string; growing: boolean }) {
  const host = useContext(HostContext);
  const [offers, setOffers] = useState<readonly Offer[]>([]);
  const api = host?.api;
  const device = host?.device ?? null;
  const connection = host?.connection ?? null;
  const active = api !== undefined && host?.mode === "observe" && device !== null && !growing;

  const refresh = useCallback(async () => {
    if (api === undefined || device === null) {
      return;
    }
    try {
      setOffers(await api.offers(itemId, device, connection));
    } catch {
      setOffers([]);
    }
  }, [api, device, connection, itemId]);

  useEffect(() => {
    if (!active) {
      setOffers([]);
      return;
    }
    void refresh();
  }, [active, refresh, text]);

  const run = useCallback(
    async (id: string): Promise<ClickReply> => {
      if (api === undefined || device === null || connection === null) {
        return { ok: false, code: "no_connection" };
      }
      const reply = await api.run(id, device, connection);
      await refresh();
      return reply;
    },
    [api, device, connection, refresh],
  );
  const value = useMemo<Offered | null>(() => (active ? { offers, run } : null), [active, offers, run]);
  return (
    <OffersContext.Provider value={value}>
      <Markdown text={text} growing={growing} />
    </OffersContext.Provider>
  );
}
