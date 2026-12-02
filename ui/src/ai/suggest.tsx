import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";

import { CodeActionsProvider, liveCodeApi, type CodeActions } from "./codeActions";
import { Markdown } from "./Markdown";
import type { ClickReply, ModeApi, ModeName, Offer } from "./modeApi";
import { OffersContext, type Offered } from "./suggestRun";

// The "run" button beside a command the model suggested (T141, ADR-0042, DESIGN.md 4.8.1). In
// `observe` mode the model sends nothing, and the person runs what it suggests. The backend cut the
// commands out of the answer and gave each an id; the window only draws a button and sends the id
// back with the tab's key. The text of the command is never sent (the backend keeps its own copy).

export interface SuggestHost {
  api: ModeApi;
  mode: ModeName | null;
  /**
   * The tab of the conversation (ADR-0062). The backend finds the device and the connection
   * from it; `null` is the general conversation, which has no device and is offered nothing.
   */
  key: string | null;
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
  const key = host?.key ?? null;
  const active = api !== undefined && host?.mode === "observe" && key !== null && !growing;

  const refresh = useCallback(async () => {
    if (api === undefined || key === null) {
      return;
    }
    try {
      setOffers(await api.offers(key, itemId));
    } catch {
      setOffers([]);
    }
  }, [api, key, itemId]);

  useEffect(() => {
    if (!active) {
      setOffers([]);
      return;
    }
    void refresh();
  }, [active, refresh, text]);

  const run = useCallback(
    async (id: string): Promise<ClickReply> => {
      if (api === undefined || key === null) {
        return { ok: false, code: "no_connection" };
      }
      const reply = await api.run(key, id);
      await refresh();
      return reply;
    },
    [api, key, refresh],
  );
  const value = useMemo<Offered | null>(() => (active ? { offers, run } : null), [active, offers, run]);
  // The paste button of a code block writes to this tab's own connection, as the person's typing.
  const code = useMemo<CodeActions>(() => ({ connectionId: key, api: liveCodeApi }), [key]);
  return (
    <CodeActionsProvider value={code}>
      <OffersContext.Provider value={value}>
        <Markdown text={text} growing={growing} />
      </OffersContext.Provider>
    </CodeActionsProvider>
  );
}
