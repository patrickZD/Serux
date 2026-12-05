import { useState } from "react";

import { applyTheme } from "../theme/useTheme";
import type { TodoItem } from "../ai/api";
import { SuggestionBar } from "../ai/SuggestionBar";
import { TodoList } from "../ai/TodoList";
import type { Conversation } from "../ai/useConversation";
import "../ai/ai.css";

// Development only (`#todo-preview`): the task list and the suggested follow-ups as styles D+A and B
// draw them, with a button that moves the list one step, so the transitions can be watched.

const STEPS = ["Check the link and the ARP cache", "Confirm the gateway answers ping", "Capture ARP requests", "Check the VLAN config on the switch port", "Give the conclusion"];

function listAt(step: number): TodoItem[] {
  return STEPS.map((content, i) => ({
    id: `t${i}`,
    content,
    status: i < step ? "completed" : i === step ? "in_progress" : "pending",
  }));
}

const FAKE_CONV = {
  running: false,
  send: () => Promise.resolve(),
  chat: { suggestions: ["Check the switch port config", "Capture ARP packets", "Check VLAN tags"] },
} as unknown as Conversation;

export function TodoPreview() {
  applyTheme(window.location.hash.includes("theme=light") ? "light" : "dark");
  const [step, setStep] = useState(2);
  return (
    <div style={{ width: 340, margin: "24px auto", background: "var(--srx-bg-panel)", border: "1px solid var(--srx-line)" }}>
      <TodoList todos={listAt(step)} />
      <button type="button" onClick={() => setStep((s) => (s + 1) % (STEPS.length + 1))} style={{ margin: 8 }}>
        {/* i18n-ignore */}
        Next step
      </button>
      <SuggestionBar conv={FAKE_CONV} />
    </div>
  );
}
