import { useEffect, useMemo, useState } from "react";

import "../settings/settings.css";
import { DEFAULT_SETTINGS } from "../settings/api";
import { SettingsModal } from "../settings/SettingsModal";
import type {
  EndpointInput,
  EndpointList,
  EndpointsApi,
  EndpointView,
  TestEvent,
} from "../settings/endpointsApi";
import { applyTheme, type ResolvedTheme } from "../theme/useTheme";

// Development preview of the settings window with the model endpoints section
// (T52). The backend is an
// in-memory fake that streams a made-up answer, so the section can be looked at
// in a browser with no Tauri and no real endpoint. `#endpoints?theme=light`
// opens the light theme. Development builds only: main.tsx imports it in DEV.

const seed: EndpointView[] = [
  {
    id: "claude",
    name: "Claude",
    protocol: "anthropic",
    baseUrl: "https://api.anthropic.com",
    model: "claude-opus-5-5",
    location: "cloud",
    hasKey: true,
    effort: null,
    proxy: null,
    contextTokens: null,
    maxOutputTokens: null,
    tools: "yes",
    vision: false,
    isDefault: true,
  },
  {
    id: "lab-vllm",
    name: "Lab vLLM",
    protocol: "openai",
    baseUrl: "http://127.0.0.1:8000/v1",
    model: "qwen3",
    location: "private",
    hasKey: false,
    effort: null,
    proxy: null,
    contextTokens: 32768,
    maxOutputTokens: null,
    tools: "unknown",
    vision: false,
    isDefault: false,
  },
];

const pause = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

function fakeApi(): EndpointsApi {
  let items = seed.map((e) => ({ ...e }));
  const list = async (): Promise<EndpointList> => ({
    endpoints: items.map((e) => ({ ...e })),
    default: items.find((e) => e.isDefault)?.id ?? null,
    problem: null,
  });
  return {
    list,
    save: async (input: EndpointInput) => {
      const id = input.id ?? input.name.toLowerCase().replace(/[^a-z0-9]+/g, "-");
      const had = items.find((e) => e.id === id);
      const view: EndpointView = {
        ...input,
        id,
        hasKey: input.key.kind === "set" || (input.key.kind === "keep" && (had?.hasKey ?? false)),
        tools: input.protocol === "anthropic" ? "yes" : (had?.tools ?? "unknown"),
        isDefault: had?.isDefault ?? items.length === 0,
      };
      items = had ? items.map((e) => (e.id === id ? view : e)) : [...items, view];
      return view;
    },
    remove: async (id) => {
      items = items.filter((e) => e.id !== id);
    },
    setDefault: async (id) => {
      items = items.map((e) => ({ ...e, isDefault: e.id === id }));
    },
    test: async (id, onEvent: (event: TestEvent) => void) => {
      const target = items.find((e) => e.id === id);
      await pause(300);
      if (window.location.hash.includes("fail=1")) {
        throw { code: "networkDisabled", message: "preview" };
      }
      if (target?.protocol === "openai") {
        onEvent({ kind: "toolsProbed", tools: "no" });
        items = items.map((e) => (e.id === id ? { ...e, tools: "no" } : e));
      }
      for (const piece of ["po", "ng"]) {
        await pause(400);
        onEvent({ kind: "text", text: piece });
      }
      onEvent({ kind: "done", inputTokens: 12, outputTokens: 2, elapsedMs: 820 });
    },
    // A rough copy of the backend's model table, enough to see the field change.
    efforts: async (model) => {
      if (/^claude-(opus|sonnet)-4-6/.test(model)) {
        return ["low", "medium", "high", "max"];
      }
      const known = model.startsWith("claude-") && !model.startsWith("claude-haiku-4-5");
      return known ? ["low", "medium", "high", "xhigh", "max"] : [];
    },
  };
}

export function EndpointsPreview() {
  const [theme] = useState<ResolvedTheme>(window.location.hash.includes("theme=light") ? "light" : "dark");
  const api = useMemo(fakeApi, []);
  useEffect(() => {
    applyTheme(theme);
    document.body.style.background = "var(--srx-bg-base)";
    document.body.style.color = "var(--srx-fg-primary)";
    document.body.style.margin = "0";
    document.body.style.fontFamily = '"Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
  }, [theme]);
  return (
    <SettingsModal
      settings={{ ...DEFAULT_SETTINGS, language: "zh", theme }}
      problem={null}
      sessionsPath="C:\Users\you\.serux\sessions"
      sessionsDir={{ custom: false, pick: async () => null, choose: async () => {} }}
      keymap={{ bindings: [], problem: null, save: async () => {}, reset: async () => {}, pause: () => {} }}
      updates={{
        api: {
          checkManual: async () => ({ status: "upToDate" }),
          clearSkip: async () => {},
          status: async () => ({ skippedVersion: null, lastCheck: null }),
        },
        version: "0.3.1",
        onAvailable: () => {},
      }}
      availableCommands={new Set()}
      storage={{
        readUsage: async () => ({
          sessions: 3,
          bytes: 4096,
          expiredSessions: 0,
          expiredBytes: 0,
          conversations: 2,
          conversationBytes: 1024,
          expiredConversations: 0,
          expiredConversationBytes: 0,
        }),
        clean: async () => ({ removed: 0, freedBytes: 0, failed: [], removedConversations: 0, freedConversationBytes: 0 }),
      }}
      endpoints={api}
      rules={{
        list: async () => ({
          rows: [
            { id: "user-allow-ls", layer: "user", decision: "allow", console: "linux_shell", pattern: "ls *", note: null, device: null, deviceName: null },
            { id: "dev-ask-df", layer: "device", decision: "ask", console: "linux_shell", pattern: "df *", note: null, device: "thor-a", deviceName: "Thor A" },
          ],
          builtin: 112,
          problem: null,
        }),
        remove: async () => ({ rows: [], builtin: 112, problem: null }),
      }}
      search={{
        list: async () => ({ providers: [], allowedDomains: [], allowPrivateHosts: [], proxy: null, problem: null }),
        save: async () => {
          throw new Error("preview");
        },
        remove: async () => {},
        setEnabled: async () => {
          throw new Error("preview");
        },
        setDomains: async (d) => d,
        setPrivateHosts: async (h) => h,
        setProxy: async (p: string) => (p === "" ? null : p),
        test: async () => ({ status: "ok", ms: 120, count: 3 }),
      }}
      onChange={async () => {}}
      onClose={() => {}}
    />
  );
}
