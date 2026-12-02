import { invoke } from "@tauri-apps/api/core";
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";

import { leaseApi, type LeaseView } from "../terminal/lease";

// What the buttons of a code block reach outside the page (T158, DESIGN.md 3.6.6). Pasting is the
// person's own input: it goes through `terminal_input`, the command that carries their keystrokes,
// so the backend refuses it while the AI holds the connection (RL-01 limits what the AI sends; this
// is sent only when the person clicks, after the text was shown to them). Nothing is sent for
// Enter: the person presses it.

export type Holder = LeaseView["holder"];

export interface CodeApi {
  /** Put `text` on the input line of the connection, as typed by the person. */
  paste: (connectionId: string, text: string) => Promise<void>;
  /** Ask where to save `text`, then write it. `false` when the person closed the dialog. */
  save: (text: string, suggestedName: string) => Promise<boolean>;
  /** Who may write to the connection now; `null` when it is not open. */
  holder: (connectionId: string) => Promise<Holder | null>;
  /** Calls `handler` when the holder of `connectionId` changes. */
  onHolder: (connectionId: string, handler: (holder: Holder) => void) => Promise<() => void>;
}

export const liveCodeApi: CodeApi = {
  paste: (connectionId, text) =>
    invoke<void>("terminal_input", { connectionId, bytes: Array.from(new TextEncoder().encode(text)) }),
  save: (text, suggestedName) => invoke<boolean>("code_save", { text, suggestedName }),
  holder: async (connectionId) => (await leaseApi.get(connectionId))?.holder ?? null,
  onHolder: (connectionId, handler) =>
    leaseApi.onChanged((e) => {
      if (e.connectionId === connectionId) {
        handler(e.lease.holder);
      }
    }),
};

export interface CodeActions {
  /** The serial or SSH tab the conversation belongs to; `null` for the general conversation. */
  connectionId: string | null;
  api: CodeApi;
}

const CodeActionsContext = createContext<CodeActions>({ connectionId: null, api: liveCodeApi });

export function CodeActionsProvider({ value, children }: { value: CodeActions; children: ReactNode }) {
  return <CodeActionsContext.Provider value={value}>{children}</CodeActionsContext.Provider>;
}

export function useCodeActions(): CodeActions {
  return useContext(CodeActionsContext);
}

/** Who holds the connection, kept current; `null` while unknown or without a connection. */
export function useHolder(connectionId: string | null, api: CodeApi): Holder | null {
  const [holder, setHolder] = useState<Holder | null>(null);
  useEffect(() => {
    setHolder(null);
    if (connectionId === null) {
      return undefined;
    }
    let gone = false;
    let stop: (() => void) | null = null;
    void api.holder(connectionId).then(
      (h) => !gone && setHolder(h),
      () => undefined,
    );
    void api.onHolder(connectionId, (h) => !gone && setHolder(h)).then(
      (un) => (gone ? un() : (stop = un)),
      () => undefined,
    );
    return () => {
      gone = true;
      stop?.();
    };
  }, [connectionId, api]);
  return holder;
}
