import "../shell/shell.css";
import { useState } from "react";

import type { SessionView } from "../shell/api";
import { moveTab, openTab, emptyShell, selectTab, tabsOf } from "../shell/sessions";
import { TabBar } from "../shell/TabBar";
import { Welcome, type RecentSession } from "../shell/Welcome";
import { Toolstrip } from "../shell/Toolstrip";
import { applyTheme } from "../theme/useTheme";

const views: SessionView[] = [
  { connectionId: "com:n1100", deviceId: "n1100", kind: "serial", name: "COM5", status: "connected", reason: null, target: "COM5" },
  { connectionId: "ssh:n60", deviceId: "n60", kind: "ssh", name: "n60-ssh", status: "reconnecting", reason: null, target: "10.0.0.2" },
  { connectionId: "pty:local-1", kind: "local", name: "Local powershell", status: "connected", reason: null, target: "powershell.exe" },
];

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

export function WelcomePreview() {
  applyTheme(window.location.hash.includes("theme=light") ? "light" : "dark");
  const noop = () => {};
  return (
    <div className="srx-shell">
      <Toolstrip onNew={noop} onDevices={noop} onSearch={noop} />
      <Welcome
        recent={recent}
        error={null}
        onSerial={noop}
        onSsh={noop}
        onLocal={noop}
        localAvailable
        onOpenRecent={noop}
        onAllSessions={noop}
        version="0.2.5"
      />
    </div>
  );
}
