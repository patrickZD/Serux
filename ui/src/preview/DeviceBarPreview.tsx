import "../shell/shell.css";
import { useState } from "react";

import type { DeviceView, TagView } from "../device/api";
import type { SessionView } from "../shell/api";
import { DeviceBar } from "../shell/DeviceBar";
import { applyTheme } from "../theme/useTheme";

// The tag hues of mockup figure 5 (cursor-inspired-proposals figure 4).
const TAGS: TagView[] = [
  { id: "zpf", name: "智平方", color: 250, devicesUsing: 1 },
  { id: "pxn", name: "帕西尼", color: 150, devicesUsing: 2 },
  { id: "tj", name: "天机", color: 190, devicesUsing: 1 },
  { id: "xh", name: "星海图", color: 295, devicesUsing: 2 },
  { id: "kw", name: "跨维", color: 350, devicesUsing: 1 },
];

const dev = (id: string, name: string, tags: string[], modelNo: string | null, softwareVersion: string | null): DeviceView => ({
  id,
  name,
  modelNo,
  softwareVersion,
  tags,
});

const DEVICES: DeviceView[] = [
  dev("n60", "N60-A1D1", ["pxn"], "N60", null),
  dev("n1100a", "N1100-A2D1", ["tj", "xh"], "N1100", "Jetpack 6.2.1"),
  dev("t80", "T80-A3D1", ["xh"], "T80", null),
  dev("n1100b", "N1100-B1C2", ["zpf"], "N1100", "Jetpack 6.2.1"),
  dev("agx", "AGX Orin 套件", ["pxn"], "AGX Orin", "Jetpack 7.1"),
  dev("n210", "N210-C4D4", ["kw"], null, null),
];

const CONNECTIONS: SessionView[] = [
  { connectionId: "com:n1100a", deviceId: "n1100a", kind: "serial", name: "n1100a-com", status: "connected", reason: null, target: "COM7" },
  { connectionId: "com:n1100b", deviceId: "n1100b", kind: "serial", name: "n1100b-com", status: "connected", reason: null, target: "COM3" },
];

/** `#device-bar`: the device bar with fixed devices, to compare with mockup figure 5. */
export function DeviceBarPreview() {
  applyTheme(window.location.hash.includes("theme=light") ? "light" : "dark");
  const [selected, setSelected] = useState<string | null>("com:n1100a");
  return (
    <div style={{ display: "flex", height: "100vh", background: "var(--srx-bg-app)" }}>
      <DeviceBar
        devices={DEVICES}
        tags={TAGS}
        connections={CONNECTIONS}
        selectedConnectionId={selected}
        collapsed={false}
        onToggle={() => undefined}
        onSelectConnection={setSelected}
        onNewForDevice={() => undefined}
        onOpenLast={() => undefined}
        onConnectionSettings={() => undefined}
      />
    </div>
  );
}
