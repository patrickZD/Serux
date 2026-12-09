/**
 * The timeline as a panel opened on demand (DESIGN.md 3.1.21). It shows one conversation: the
 * chat that is shown for `connection`, so the title always says which one. The store is read
 * here, so switching chats changes the title and the rows without closing the panel.
 */

import { useEffect, useRef, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";

import type { ConversationStore } from "../ai/conversationStore";
import { TimelineView, type JumpResult } from "./TimelineView";

/** The first user message, or the untitled label; the same words the chat tab uses. */
function titleOf(first: string | undefined, untitled: string): string {
  const text = (first ?? "").trim();
  return text === "" ? untitled : text;
}

export interface TimelinePanelProps {
  store: ConversationStore;
  /** The connection id of the selected tab, which is also its conversation key. */
  connection: string;
  deviceName: string;
  sessionName: string | null;
  onClose: () => void;
  onJumpConversation?: (conversationId: string, connection: string) => JumpResult | Promise<JumpResult>;
  onJumpTerminal?: (connection: string, text: string) => void;
}

export function TimelinePanel(props: TimelinePanelProps) {
  const { t } = useTranslation();
  const { store, connection } = props;
  const view = useSyncExternalStore(store.subscribe, () => store.get(connection));
  const root = useRef<HTMLDivElement>(null);
  // Focus goes into the panel when it opens, so Esc reaches it and not the terminal behind.
  useEffect(() => {
    root.current?.querySelector<HTMLElement>("button")?.focus();
  }, []);
  const first = view.chat?.items.find((x) => x.kind === "user");
  const message = first !== undefined && first.kind === "user" ? first.text : undefined;
  const title = `${props.deviceName} · ${titleOf(message, t("ai.chatTabs.untitled"))}`;
  return (
    <div className="srx-shell__pane" ref={root}>
      <TimelineView
        sessionName={props.sessionName}
        connection={connection}
        conversation={view.chat?.conversation ?? null}
        title={title}
        onClose={props.onClose}
        onJumpConversation={props.onJumpConversation}
        onJumpTerminal={props.onJumpTerminal}
      />
    </div>
  );
}
