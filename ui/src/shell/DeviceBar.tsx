import "./shell.css";

import { Fragment, useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { DeviceView, TagView } from "../device/api";
import type { ConnectionStatus } from "../ssh/api";
import { hueColor } from "../tags/hue";
import { TagPillRow, type PillTag } from "../tags/TagPill";
import { Icon } from "../theme/Icon";
import type { SessionView } from "./api";
import { kindIcon } from "./kindIcon";
import {
  OTHER_GROUP,
  availableModes,
  groupDevices,
  readGroupMode,
  writeGroupMode,
  type GroupMode,
} from "./deviceGroups";
import { connectionLabel } from "./sessions";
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
 * How long a single click on a device without a connection waits to see whether
 * a second click follows. Without the wait, the dialog the first click opens
 * would take the second click.
 */
export const DOUBLE_CLICK_MS = 250;

/**
 * The left bar: the device records, each with its customer tags and the
 * connections open on it (DESIGN.md 3.1.6). Read-only; devices are made and
 * changed in the device manager.
 *
 * Clicking a device goes to its first open connection, or starts a serial
 * session for it if it has none. Double-clicking one that has none opens its
 * last serial connection straight away (F-SER-11). Collapsed it is a 48 px rail with one dot per
 * device, coloured by the worst state of its connections.
 *
 * A terminal on this computer belongs to no device (ADR-0049 D4), so it is not
 * under one: all of them are listed in a group of their own after the devices,
 * and the collapsed rail has one dot for the group.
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
  onOpenLast,
  onConnectionSettings,
}: {
  devices: readonly DeviceView[];
  tags: readonly TagView[];
  connections: readonly SessionView[];
  selectedConnectionId: string | null;
  collapsed: boolean;
  onToggle: () => void;
  onSelectConnection: (connectionId: string) => void;
  onNewForDevice: (deviceId: string) => void;
  /** Open the device's last serial connection; the caller falls back to the dialog. */
  onOpenLast: (deviceId: string) => void;
  /** Show the settings of an open connection (right click, F-SER-12). */
  onConnectionSettings: (connectionId: string) => void;
}) {
  const { t } = useTranslation();
  const selectedDevice = connections.find((c) => c.connectionId === selectedConnectionId)?.deviceId ?? null;
  const open = (deviceId: string) => connections.filter((c) => c.deviceId === deviceId);
  const locals = connections.filter((c) => c.kind === "local");
  const pending = useRef<number | null>(null);
  const cancelPending = () => {
    if (pending.current !== null) {
      window.clearTimeout(pending.current);
      pending.current = null;
    }
  };
  useEffect(() => cancelPending, []);
  // Devices or topics; not remembered, a new bar starts on devices.
  const [pane, setPane] = useState<Pane>("devices");
  const [chosenMode, setChosenMode] = useState<GroupMode>(readGroupMode);
  // Group names the person folded; a group not seen before starts open.
  const [folded, setFolded] = useState<ReadonlySet<string>>(new Set());
  const modes = availableModes(devices);
  // A remembered grouping that is no longer offered (no device has a version) is not used.
  const mode: GroupMode = modes.includes(chosenMode) ? chosenMode : "none";
  const chooseMode = (next: GroupMode) => {
    setChosenMode(next);
    setFolded(new Set());
    writeGroupMode(next);
  };
  const toggleGroup = (key: string) =>
    setFolded((prev) => {
      const next = new Set(prev);
      if (!next.delete(key)) {
        next.add(key);
      }
      return next;
    });
  // One key folds or opens every group at once; the button shows the action it will take.
  const groups = groupDevices(devices, tags, mode);
  const groupKeys = groups.flatMap((g) => (g.key === null ? [] : [g.key]));
  const allFolded = groupKeys.length > 0 && groupKeys.every((k) => folded.has(k));
  const foldAll = () => setFolded(allFolded ? new Set() : new Set(groupKeys));
  const go = (deviceId: string) => {
    const first = open(deviceId)[0];
    if (first !== undefined) {
      onSelectConnection(first.connectionId);
      return;
    }
    // This may be the first half of a double-click: wait before the dialog.
    cancelPending();
    pending.current = window.setTimeout(() => {
      pending.current = null;
      onNewForDevice(deviceId);
    }, DOUBLE_CLICK_MS);
  };
  const goLast = (deviceId: string) => {
    cancelPending();
    if (open(deviceId).length === 0) {
      onOpenLast(deviceId);
    }
  };

  const renderDevice = (d: DeviceView, hideTag?: string) => {
      const mine = open(d.id);
      const pills: PillTag[] = d.tags
        .map((id) => tags.find((x) => x.id === id))
        .filter((x): x is TagView => x !== undefined && x.id !== hideTag);
      // modelNo tells same-name devices apart; it is not repeated when it is the name.
      // The hardware version follows it on the same line (T190).
      const model = d.modelNo?.trim() ?? "";
      const hardware = d.hardwareVersion?.trim() ?? "";
      // Grouped by model, the group header already says the model; the revision stays.
      const modelShown =
        mode !== "model" && model !== "" && model.toLowerCase() !== d.name.trim().toLowerCase();
      const modelLine = [modelShown ? model : "", hardware].filter((s) => s !== "").join(" ");
      const showModel = modelLine !== "";
      // One row per device, however many tags it has (DESIGN.md 3.1.6).
      return (
        <li
          key={d.id}
          className="srx-devbar__dev"
          aria-label={d.name}
          aria-current={selectedDevice === d.id ? "true" : undefined}
          onClick={() => go(d.id)}
          onDoubleClick={() => goLast(d.id)}
        >
          <div className="srx-devbar__title">
            <button
              type="button"
              className="srx-devbar__name"
              onClick={(e) => {
                e.stopPropagation();
                go(d.id);
              }}
              onDoubleClick={(e) => {
                e.stopPropagation();
                goLast(d.id);
              }}
            >
              {d.name}
            </button>
            <TagPillRow tags={pills} />
          </div>
          {showModel && (
            <div className="srx-devbar__model" title={modelLine}>
              {modelLine}
            </div>
          )}
          <div className="srx-devbar__conns">
            {mine.length === 0 ? (
              <span className="srx-devbar__off">
                <StatusDot status="disconnected" />
                {t("shell.offline")}
              </span>
            ) : (
              mine.map((c, i) => (
                <Fragment key={c.connectionId}>
                  {i > 0 && (
                    <span className="srx-devbar__sep" aria-hidden="true">
                      ·
                    </span>
                  )}
                  <button
                    type="button"
                    className="srx-devbar__conn"
                    aria-label={`${c.name} ${t(`shell.kind.${c.kind}`)}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onSelectConnection(c.connectionId);
                    }}
                    onDoubleClick={(e) => e.stopPropagation()}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      onConnectionSettings(c.connectionId);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "F10" && e.shiftKey) {
                        e.preventDefault();
                        e.stopPropagation();
                        onConnectionSettings(c.connectionId);
                      }
                    }}
                  >
                    <StatusDot status={c.status} />
                    <Icon name={kindIcon(c.kind)} size={12} />
                    <span className="srx-devbar__cname">{connectionLabel(c)}</span>
                    <span className="srx-vh">{t(`shell.kind.${c.kind}`)}</span>
                  </button>
                </Fragment>
              ))
            )}
          </div>
        </li>
      );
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
      <Icon name={collapsed ? "panelOpen" : "panelClose"} size={14} />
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
              onDoubleClick={() => goLast(d.id)}
            >
              {[...d.name][0]?.toUpperCase()}
            </button>
          );
        })}
        {locals.length > 0 && (
          <button
            type="button"
            data-testid="rail-local"
            data-status={worstStatus(locals.map((c) => c.status)) ?? "none"}
            className="srx-rail__dot"
            title={t("shell.localGroup")}
            aria-label={t("shell.localGroup")}
            aria-current={locals.some((c) => c.connectionId === selectedConnectionId) ? "true" : undefined}
            onClick={() => locals[0] !== undefined && onSelectConnection(locals[0].connectionId)}
          >
            <Icon name="terminal" size={14} />
          </button>
        )}
      </nav>
    );
  }

  return (
    <nav className="srx-devbar" aria-label={t("shell.deviceBar")}>
      <div className="srx-devbar__hd">
        <PaneSwitch pane={pane} onChange={setPane} />
        {toggle}
      </div>
      {pane === "topics" ? (
        <p className="srx-devbar__none">{t("shell.topicsLater")}</p>
      ) : devices.length === 0 ? (
        <p className="srx-devbar__none">{t("shell.noDevices")}</p>
      ) : (
        <>
          <div className="srx-devbar__modes">
            <div className="srx-devbar__gkeys" role="group" aria-label={t("shell.group.label")}>
              {modes.map((m) => (
                <button
                  key={m}
                  type="button"
                  className="srx-devbar__mode"
                  title={t(`shell.group.tip.${m}`)}
                  aria-pressed={mode === m}
                  onClick={() => chooseMode(m)}
                >
                  {t(`shell.group.${m}`)}
                </button>
              ))}
            </div>
            {mode !== "none" && (
              <button
                type="button"
                className="srx-devbar__gfold"
                aria-label={allFolded ? t("shell.group.unfoldAll") : t("shell.group.foldAll")}
                title={allFolded ? t("shell.group.unfoldAll") : t("shell.group.foldAll")}
                onClick={foldAll}
              >
                <Icon name={allFolded ? "chevronDown" : "chevronUp"} size={12} />
              </button>
            )}
          </div>
          {groups.map((g) =>
            g.key === null ? (
              <ul key="flat" className="srx-devbar__list" aria-label={t("shell.deviceList")}>
                {g.devices.map((d) => renderDevice(d))}
              </ul>
            ) : (
              <GroupSection
                key={g.key}
                name={g.key === OTHER_GROUP ? t("shell.group.other") : g.key}
                count={g.devices.length}
                hue={g.hue}
                open={!folded.has(g.key)}
                onToggle={() => toggleGroup(g.key ?? "")}
              >
                <ul className="srx-devbar__list" aria-label={t("shell.deviceList")}>
                  {g.devices.map((d) => renderDevice(d, g.hideTag))}
                </ul>
              </GroupSection>
            ),
          )}
        </>
      )}
      {pane === "devices" && locals.length > 0 && (
        <ul className="srx-devbar__list srx-devbar__local" aria-label={t("shell.localGroup")}>
          {locals.map((c) => (
            <li
              key={c.connectionId}
              className="srx-devbar__dev"
              aria-current={c.connectionId === selectedConnectionId ? "true" : undefined}
              onClick={() => onSelectConnection(c.connectionId)}
            >
              <button
                type="button"
                className="srx-devbar__conn"
                aria-label={`${c.name} ${t(`shell.kind.${c.kind}`)}`}
                aria-current={c.connectionId === selectedConnectionId ? "true" : undefined}
                onClick={(e) => {
                  e.stopPropagation();
                  onSelectConnection(c.connectionId);
                }}
              >
                <StatusDot status={c.status} />
                <Icon name={kindIcon(c.kind)} size={12} />
                <span className="srx-devbar__cname">{connectionLabel(c)}</span>
                <span className="srx-vh">{t(`shell.kind.${c.kind}`)}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </nav>
  );
}

type Pane = "devices" | "topics";
const PANES: readonly Pane[] = ["devices", "topics"];

/**
 * The two-cell switch of the bar's title row (mockup figure 5, `.tpx-mode`): one
 * cell selected at a time, the arrow keys move between them. Topics are not built
 * yet, so that cell only shows a line saying so.
 */
function PaneSwitch({ pane, onChange }: { pane: Pane; onChange: (next: Pane) => void }) {
  const { t } = useTranslation();
  const cells = useRef<Array<HTMLButtonElement | null>>([]);
  const move = (from: number, step: number) => {
    const to = (from + step + PANES.length) % PANES.length;
    const next = PANES[to];
    if (next !== undefined) {
      onChange(next);
      cells.current[to]?.focus();
    }
  };
  return (
    <div className="srx-devbar__panes" role="radiogroup" aria-label={t("shell.pane.label")}>
      {PANES.map((p, i) => (
        <button
          key={p}
          ref={(el) => {
            cells.current[i] = el;
          }}
          type="button"
          role="radio"
          aria-checked={pane === p}
          tabIndex={pane === p ? 0 : -1}
          className="srx-devbar__pane"
          onClick={() => onChange(p)}
          onKeyDown={(e) => {
            if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
              e.preventDefault();
              move(i, e.key === "ArrowRight" ? 1 : -1);
            }
          }}
        >
          {t(`shell.pane.${p}`)}
        </button>
      ))}
    </div>
  );
}

/**
 * One group of the bar: a header that folds it, with its device count, then the
 * rows (T190, DESIGN.md 3.1.6). The name is text (RL-15).
 */
function GroupSection({
  name,
  count,
  hue,
  open,
  onToggle,
  children,
}: {
  name: string;
  count: number;
  /** The customer tag's hue; the swatch shows only for a customer group. */
  hue?: number;
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}) {
  return (
    <section className="srx-devbar__group">
      <button type="button" className="srx-devbar__gh" aria-expanded={open} onClick={onToggle}>
        <Icon name="stepChevron" size={12} />
        {hue !== undefined && (
          <i className="srx-devbar__gsw" style={{ "--tc": hueColor(hue) } as CSSProperties} aria-hidden="true" />
        )}
        <span className="srx-devbar__gname">{name}</span>
        <span className="srx-devbar__gcount">{count}</span>
      </button>
      {open && children}
    </section>
  );
}
