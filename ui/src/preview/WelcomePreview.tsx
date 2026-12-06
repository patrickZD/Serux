import "../shell/shell.css";
import { useState } from "react";

import "../settings/settings.css";
import { Search } from "../settings/Search";
import type { ProviderView, SearchApi, SearchList } from "../settings/searchApi";
import type { SessionView } from "../shell/api";
import { moveTab, openTab, emptyShell, selectTab, tabsOf } from "../shell/sessions";
import { TabBar } from "../shell/TabBar";
import { Welcome, type RecentSession, type RecentConversation } from "../shell/Welcome";
import { Toolstrip } from "../shell/Toolstrip";
import { applyTheme } from "../theme/useTheme";

const views: SessionView[] = [
  { connectionId: "com:n1100", deviceId: "n1100", kind: "serial", name: "COM5", status: "connected", reason: null, target: "COM5" },
  { connectionId: "ssh:n60", deviceId: "n60", kind: "ssh", name: "n60-ssh", status: "reconnecting", reason: null, target: "10.0.0.2" },
  { connectionId: "pty:local-1", kind: "local", name: "Local powershell", status: "connected", reason: null, target: "powershell.exe" },
];

const providers: ProviderView[] = [
  { id: "lab", name: "SearXNG", kind: "searxng", baseUrl: "http://127.0.0.1:8080", hasKey: false, enabled: true },
  { id: "ds", name: "DeepSeek", kind: "deepseek", baseUrl: null, hasKey: true, enabled: true },
  { id: "brave", name: "Brave", kind: "brave", baseUrl: null, hasKey: false, enabled: false },
];

/** `#search`: the web search page with fixed services, to compare with figure 14. */
export function SearchPreview() {
  applyTheme(window.location.hash.includes("theme=light") ? "light" : "dark");
  const [list, setList] = useState<SearchList>({
    providers,
    allowedDomains: ["docs.nvidia.com", "developer.nvidia.com", "man7.org"],
    allowPrivateHosts: [], proxy: null,
    problem: null,
  });
  const api: SearchApi = {
    list: async () => list,
    save: async () => providers[0] as ProviderView,
    remove: async () => undefined,
    setEnabled: async (id, enabled) => {
      setList((l) => ({ ...l, providers: l.providers.map((p) => (p.id === id ? { ...p, enabled } : p)) }));
      return { ...(providers.find((p) => p.id === id) as ProviderView), enabled };
    },
    setDomains: async (d) => {
      setList((l) => ({ ...l, allowedDomains: d }));
      return d;
    },
    setPrivateHosts: async (h) => h,
    setProxy: async (p: string) => (p === "" ? null : p),
    test: async () => ({ status: "ok", ms: 420 }),
  };
  return (
    <div className="srx-set" style={{ width: 560, padding: 16 }}>
      <Search api={api} />
    </div>
  );
}

/** `#tabs`: the tab bar alone, to try dragging a tab. */
export function TabsPreview() {
  applyTheme("dark");
  const [state, setState] = useState(() => views.reduce(openTab, emptyShell()));
  return (
    <div className="srx-shell">
      <TabBar
        tabs={tabsOf(state)}
        selected={state.selected}
        onSelect={(id) => setState((s) => selectTab(s, id))}
        onMove={(id, to) => setState((s) => moveTab(s, id, to))}
        onClose={() => {}}
        onNew={() => {}}
      />
    </div>
  );
}

// Development preview of the welcome page (mockup figure 2) with fixed recent
// sessions, so it can be compared with the figure in a browser. `#welcome?theme=light`
// opens the light theme. Development builds only: main.tsx imports it in DEV.

const minute = 60_000;
const now = Date.UTC(2026, 10, 25, 7, 44);

const recent: RecentSession[] = [
  { id: "a", kind: "serial", name: "N1100", usedAtMs: now },
  { id: "b", kind: "ssh", name: "n60-ssh", usedAtMs: now - 23 * minute },
  { id: "c", kind: "serial", name: "N210", usedAtMs: now - 2 * 24 * 60 * minute },
];

const conversations: RecentConversation[] = [
  { id: "c1", title: "查下这块板子当前的系统状态是否正常", modelLabel: "Opus", device: "N210", timeText: "1 天前" },
  { id: "c2", title: "查下这块板子接显示器为什么黑屏", modelLabel: "Haiku", device: "N210", timeText: "1 天前" },
  { id: "c3", title: "检查下这块板子的系统环境是否正常", modelLabel: "GPT", device: "N100", timeText: "2 天前" },
  { id: "c4", title: "查下这台设备的网卡型号", modelLabel: "DS", device: "T40", timeText: "3 天前" },
  { id: "c5", title: "帮我查下这台机器的网络是怎么配置的", modelLabel: "GPT", device: "N1100", timeText: "3 天前" },
];

export function WelcomePreview() {
  applyTheme(window.location.hash.includes("theme=light") ? "light" : "dark");
  const noop = () => {};
  return (
    <div className="srx-shell">
      <Toolstrip onNew={noop} onDevices={noop} />
      <Welcome
        recent={recent}
        conversations={conversations}
        error={null}
        onSerial={noop}
        onSsh={noop}
        onLocal={noop}
        localAvailable
        onOpenRecent={noop}
        onAllSessions={noop}
        onOpenConversation={noop}
        onAllConversations={noop}
        version="0.3.1"
      />
    </div>
  );
}
