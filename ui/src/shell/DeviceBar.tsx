import "./shell.css";

import { useTranslation } from "react-i18next";

import type { DeviceView, TagView } from "../device/api";
import type { ConnectionStatus } from "../ssh/api";
import { TagPillRow, type PillTag } from "../tags/TagPill";
import { Icon } from "../theme/Icon";
import type { SessionView } from "./api";
import { StatusDot } from "./StatusDot";

// Worst first (DESIGN.md 3.1.6).
const WORST_FIRST: readonly ConnectionStatus[] = [
  "error",
  "reconnecting",
  "connecting",
  "disconnected",
  "connected",
];

/** The worst state among the given ones, or `null` when there are none. */
export function worstStatus(states: readonly ConnectionStatus[]): ConnectionStatus | null {
  return WORST_FIRST.find((s) => states.includes(s)) ?? null;
}

/**
 * The left bar: the device records, each with its customer tags and the
 * connections open on it (DESIGN.md 3.1.6). Read-only; devices are made and
 * changed in the device manager.
 *
 * Clicking a device goes to its first open connection, or starts a serial
 * session for it if it has none. Collapsed it is a 48 px rail with one dot per
 * device, coloured by the worst state of its connections.
 *
 * Names are text in text nodes (RL-15).
 */
export function DeviceBar({
  devices,
  tags,
  connections,
  selectedConnectionId,
  collapsed,
  onToggle,
  onSelectConnection,
  onNewForDevice,
}: {
  devices: readonly DeviceView[];
  tags: readonly TagView[];
  connections: readonly SessionView[];
  selectedConnectionId: string | null;
  collapsed: boolean;
  onToggle: () => void;
  onSelectConnection: (connectionId: string) => void;
  onNewForDevice: (deviceId: string) => void;
}) {
  const { t } = useTranslation();
  const selectedDevice = connections.find((c) => c.connectionId === selectedConnectionId)?.deviceId ?? null;
  const open = (deviceId: string) => connections.filter((c) => c.deviceId === deviceId);
  const go = (deviceId: string) => {
    const first = open(deviceId)[0];
    if (first !== undefined) {
      onSelectConnection(first.connectionId);
    } else {
      onNewForDevice(deviceId);
    }
  };

  const toggle = (
    <button
      type="button"
      className="srx-devbar__toggle"
      aria-expanded={!collapsed}
      aria-label={collapsed ? t("shell.expand") : t("shell.collapse")}
      title={collapsed ? t("shell.expand") : t("shell.collapse")}
      onClick={onToggle}
    >
      <Icon name={collapsed ? "panelOpen" : "panelClose"} size={18} />
    </button>
  );

  if (collapsed) {
    return (
      <nav className="srx-devbar srx-devbar--collapsed" aria-label={t("shell.deviceBar")}>
        {toggle}
        {devices.map((d) => {
          const status = worstStatus(open(d.id).map((c) => c.status));
          return (
            <button
              key={d.id}
              type="button"
              data-testid="rail-device"
              data-status={status ?? "none"}
              className="srx-rail__dot"
              title={d.name}
              aria-label={d.name}
              aria-current={selectedDevice === d.id ? "true" : undefined}
              onClick={() => go(d.id)}
            >
              {[...d.name][0]?.toUpperCase()}
            </button>
          );
        })}
      </nav>
    );
  }

  return (
    <nav className="srx-devbar" aria-label={t("shell.deviceBar")}>
      <div className="srx-devbar__hd">
        <span>{t("app.devices")}</span>
        {toggle}
      </div>
      {devices.length === 0 ? (
        <p className="srx-devbar__none">{t("shell.noDevices")}</p>
      ) : (
        <ul className="srx-devbar__list" aria-label={t("shell.deviceList")}>
          {devices.map((d) => {
            const mine = open(d.id);
            const pills: PillTag[] = d.tags
              .map((id) => tags.find((x) => x.id === id))
              .filter((x): x is TagView => x !== undefined);
            return (
              <li
                key={d.id}
                className="srx-devbar__dev"
                aria-label={d.name}
                aria-current={selectedDevice === d.id ? "true" : undefined}
              >
                <button type="button" className="srx-devbar__name" onClick={() => go(d.id)}>
                  {d.name}
                </button>
                <TagPillRow tags={pills} />
                <div className="srx-devbar__conns">
                  {mine.length === 0 ? (
                    <span className="srx-devbar__off">{t("shell.notConnected")}</span>
                  ) : (
                    mine.map((c) => (
                      <button
                        key={c.connectionId}
                        type="button"
                        className="srx-devbar__conn"
                        aria-label={`${c.name} ${t(`shell.kind.${c.kind}`)}`}
                        onClick={() => onSelectConnection(c.connectionId)}
                      >
                        <StatusDot status={c.status} />
                        <Icon name={c.kind === "ssh" ? "ssh" : "serial"} size={13} />
                        <span className="srx-devbar__cname">{c.name}</span>
                        <span className="srx-vh">{t(`shell.kind.${c.kind}`)}</span>
                      </button>
                    ))
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </nav>
  );
}
