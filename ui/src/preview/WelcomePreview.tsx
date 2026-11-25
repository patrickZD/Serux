import "../shell/shell.css";
import { Welcome, type RecentSession } from "../shell/Welcome";
import { Toolstrip } from "../shell/Toolstrip";
import { applyTheme } from "../theme/useTheme";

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
