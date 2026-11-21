import { useEffect, useState } from "react";

import type { Catalog } from "../device/api";
import { NewSerialDialog } from "../serial/NewSerialDialog";
import type { PortView } from "../serial/api";
import type { SavedConnection } from "../serial/rules";
import { applyTheme, type ResolvedTheme } from "../theme/useTheme";

// Development preview of the new serial session dialog (mockup figure 7). It
// uses fixed data so the dialog can be looked at in a browser, with no Tauri
// backend. Removed from release bundles: main.tsx only imports it in DEV.

const catalog: Catalog = {
  devices: [
    { id: "n60-a1d1", name: "N60-A1D1", modelNo: "N60", softwareVersion: null, tags: ["acme"] },
    { id: "n1100-a2d1", name: "N1100-A2D1", modelNo: "N1100", softwareVersion: null, tags: [] },
    { id: "t80-a3d1", name: "T80-A3D1", modelNo: "T80", softwareVersion: null, tags: [] },
  ],
  tags: [{ id: "acme", name: "ACME", color: "violet", devicesUsing: 1 }],
  modelSuggestions: [],
  softwareVersionSuggestions: [],
};

// What this machine lists: a CH340 without a serial number and two Bluetooth ports.
const ports: PortView[] = [
  { name: "COM21", kind: "usb", description: "USB-SERIAL CH340", vidPid: "1A86:7523", serialNumber: "4" },
  { name: "COM16", kind: "other", description: "", vidPid: null, serialNumber: null },
  { name: "COM3", kind: "other", description: "", vidPid: null, serialNumber: null },
];

const connections: Record<string, SavedConnection[]> = {
  "n1100-a2d1": [{ name: "n1100-a2d1-com", state: "connected" }],
};

export function SerialDialogPreview() {
  // `#serial-dialog?theme=light` opens the preview in the light theme.
  const [theme, setTheme] = useState<ResolvedTheme>(
    window.location.hash.includes("theme=light") ? "light" : "dark",
  );
  useEffect(() => {
    applyTheme(theme);
    document.body.style.background = "var(--srx-bg-base)";
    document.body.style.color = "var(--srx-fg-primary)";
    document.body.style.margin = "0";
    document.body.style.minHeight = "100vh";
    document.body.style.fontFamily = '"Segoe UI", "Microsoft YaHei", system-ui, sans-serif';
  }, [theme]);

  return (
    <>
      <div style={{ position: "fixed", top: 8, right: 8, zIndex: 200, display: "flex", gap: 6 }}>
        {(["dark", "light"] as const).map((name) => (
          <button
            key={name}
            type="button"
            onClick={() => setTheme(name)}
            style={{
              padding: "4px 10px",
              background: theme === name ? "var(--srx-accent-primary)" : "var(--srx-bg-raised)",
              color: theme === name ? "var(--srx-accent-on)" : "var(--srx-fg-primary)",
              border: "1px solid var(--srx-line)",
              borderRadius: 4,
              font: "inherit",
            }}
          >
            {name}
          </button>
        ))}
      </div>
      <NewSerialDialog
        catalog={catalog}
        connections={connections}
        loadPorts={() => Promise.resolve(ports)}
        onSubmit={() => Promise.resolve()}
        onCancel={() => {}}
      />
    </>
  );
}
