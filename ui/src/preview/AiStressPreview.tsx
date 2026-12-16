import { useEffect, useState } from "react";

import { AiPanel } from "../ai/AiPanel";
import type { AiEventBody, Item } from "../ai/api";
import type { OpenCard } from "../ai/approval";
import { createConversationStore } from "../ai/conversationStore";
import { blankSnapshot, createFakeAi } from "../ai/fakeApi";
import { applyTheme } from "../theme/useTheme";

// `#ai-stress`: the real side panel on the real store, fed the way the backend feeds it: a
// stream of deltas on two tabs, approval cards opening and closing, and the sidebar folding and
// unfolding. jsdom has no layout, no scroll and no animation frames, so a loop that needs them
// cannot show there. The errors React raises are collected in `window.__stress` for a test run
// in a browser. Development builds only.

const KEYS = ["A", "B"] as const;
const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number): Item => ({ kind: "assistant", itemId, text: "", interrupted: false });

const card = (key: string, actionId: string): OpenCard => ({
  key,
  actionId,
  nonce: `n-${actionId}`,
  callId: `call-${actionId}`,
  connection: key,
  channel: "serial",
  risk: "R2",
  strong: true,
  command: `sudo mkdir -p /var/log/${actionId}`,
  purpose: "p",
  expectedEffect: "e",
  rollback: null,
  dirty: false,
  canRemember: false,
  chat: null,
});

interface Stress {
  errors: string[];
  deltas: number;
  done: boolean;
}

declare global {
  interface Window {
    __stress?: Stress;
  }
}

export function AiStressPreview() {
  applyTheme("dark");
  const [world] = useState(() => {
    const api = createFakeAi();
    for (const key of KEYS) {
      api.setSnapshot(blankSnapshot({ conversation: `c${key}`, seq: 1, items: [user(1, `go ${key}`)] }), key);
    }
    return { api, store: createConversationStore(api) };
  });
  const [shown, setShown] = useState<(typeof KEYS)[number]>("A");
  const [collapsed, setCollapsed] = useState(false);

  useEffect(() => {
    const stress: Stress = { errors: [], deltas: 0, done: false };
    window.__stress = stress;
    const original = console.error;
    console.error = (...args: unknown[]) => {
      stress.errors.push(args.map(String).join(" ").slice(0, 300));
      original(...args);
    };
    const onError = (e: ErrorEvent) => stress.errors.push(`uncaught: ${e.message}`.slice(0, 300));
    window.addEventListener("error", onError);
    const body = (key: string, b: AiEventBody) => world.api.emit(b, key);
    for (const key of KEYS) {
      body(key, { type: "turn_started", turn: 1, endpoint: "e", model: "m" });
      body(key, { type: "item_started", item: assistant(2) });
    }
    let n = 0;
    const timer = window.setInterval(() => {
      // Several frames at once, as the channel hands over what queued while the window was busy.
      for (let burst = 0; burst < 6; burst += 1) {
        const key = KEYS[n % 2] ?? "A";
        body(key, { type: "item_delta", itemId: 2, delta: `word${n} ` });
        n += 1;
        stress.deltas = n;
      }
      if (n % 60 === 0) {
        world.api.emitApproval({ kind: "open", ...card(KEYS[(n / 60) % 2] ?? "A", `a${n}`) });
      }
      if (n % 60 === 30 && n >= 90) {
        world.api.emitApproval({ kind: "closed", actionId: `a${n - 30}`, key: KEYS[(n / 60) % 2] ?? "A" });
      }
      if (n % 120 === 0) {
        setShown((s) => (s === "A" ? "B" : "A"));
      }
      if (n % 240 === 0) {
        setCollapsed((c) => !c);
      }
      if (n >= 3000) {
        stress.done = true;
        window.clearInterval(timer);
      }
    }, 16);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("error", onError);
      console.error = original;
    };
  }, [world]);

  return (
    <div style={{ display: "flex", height: "100vh", justifyContent: "flex-end" }}>
      <AiPanel
        api={world.api}
        store={world.store}
        convKey={shown}
        device="thor"
        connectionOpen
        endpointsVersion={0}
        collapsed={collapsed}
        onToggle={() => setCollapsed((c) => !c)}
        onOpenSettings={() => undefined}
      />
    </div>
  );
}
