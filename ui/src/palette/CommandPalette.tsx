import "./palette.css";

import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { search, type Entry } from "./search";

export interface PaletteDevice {
  id: string;
  name: string;
  modelNo: string | null;
  tags: readonly string[];
}

export interface PaletteConnection {
  connectionId: string;
  deviceId: string;
  name: string;
  kind: "serial" | "ssh";
  deviceName: string;
}

/** A recently used device and kind of session, from the session records. */
export interface PaletteRecent {
  /** The session folder name: unique, so it serves as an id. */
  id: string;
  deviceName: string;
  kind: "serial" | "ssh";
}

/** The commands the palette can run, by the id the app's menu uses. */
const COMMANDS = [
  "session.new-serial",
  "session.new-ssh",
  "session.new-local",
  "file.export",
  "file.settings",
  "device.manager",
  "view.ai-sidebar",
  "view.timeline",
  "ai.ask-selection",
  "ai.send-to-chat",
  "ai.stop",
  "help.whats-new",
] as const;

/**
 * The command palette (DESIGN.md 3.1.5, ADR-0027). It lists app commands, the
 * connections that are open and the device records, matched by the characters
 * typed. It only picks: running a command, switching to a tab and opening the
 * device manager are done by the callbacks, and each is followed by closing.
 *
 * Everything shown is text, so a device or tag name is never read as markup
 * (RL-15). Nothing is written or requested here.
 */
export function CommandPalette({
  devices,
  connections,
  recent,
  onCommand,
  onSelectConnection,
  onOpenRecent,
  onOpenDevice,
  onClose,
}: {
  devices: readonly PaletteDevice[];
  connections: readonly PaletteConnection[];
  recent: readonly PaletteRecent[];
  onOpenRecent: (sessionName: string) => void;
  onCommand: (id: string) => void;
  onSelectConnection: (connectionId: string) => void;
  onOpenDevice: (deviceId: string) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const activeRef = useRef<HTMLLIElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const entries = useMemo<Entry[]>(
    () => [
      ...COMMANDS.map((id) => ({
        id: `command:${id}`,
        kind: "command" as const,
        label: t(`palette.commands.${id}`),
        detail: "",
        tags: [],
      })),
      ...connections.map((c) => ({
        id: `connection:${c.connectionId}`,
        kind: "connection" as const,
        label: c.name,
        detail: `${c.deviceName} ${t(`shell.kind.${c.kind}`)}`,
        tags: [],
      })),
      ...recent.map((r) => ({
        id: `recent:${r.id}`,
        kind: "recent" as const,
        label: r.deviceName,
        detail: t(`shell.kind.${r.kind}`),
        tags: [],
      })),
      ...devices.map((d) => ({
        id: `device:${d.id}`,
        kind: "device" as const,
        label: d.name,
        detail: d.modelNo ?? "",
        tags: d.tags,
      })),
    ],
    [devices, connections, recent, t],
  );
  const results = useMemo(() => search(entries, query), [entries, query]);
  const shown = results[Math.min(active, Math.max(results.length - 1, 0))];

  useEffect(() => {
    activeRef.current?.scrollIntoView({ block: "nearest" });
  }, [active, results]);

  const run = (entry: Entry | undefined) => {
    if (entry === undefined) {
      return;
    }
    const [kind, ...rest] = entry.id.split(":");
    const id = rest.join(":");
    if (kind === "command") {
      onCommand(id);
    } else if (kind === "connection") {
      onSelectConnection(id);
    } else if (kind === "recent") {
      onOpenRecent(id);
    } else {
      const open = connections.find((c) => c.deviceId === id);
      if (open !== undefined) {
        onSelectConnection(open.connectionId);
      } else {
        onOpenDevice(id);
      }
    }
    onClose();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (results.length > 0) {
        const step = e.key === "ArrowDown" ? 1 : -1;
        setActive((a) => (a + step + results.length) % results.length);
      }
    } else if (e.key === "Enter") {
      // Enter that ends an input method's composition is not a choice.
      if (!e.nativeEvent.isComposing) {
        e.preventDefault();
        run(shown);
      }
    } else if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    } else if (e.key === "Tab") {
      // There is nothing else in the palette to reach.
      e.preventDefault();
    }
  };

  const optionId = (index: number) => `${ids}-o${index}`;
  const current = results.length === 0 ? 0 : Math.min(active, results.length - 1);

  return (
    <div
      className="srx-pal__backdrop"
      data-testid="palette-backdrop"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          onClose();
        }
      }}
    >
      <div className="srx-pal" role="dialog" aria-modal="true" aria-label={t("palette.title")}>
        <input
          ref={inputRef}
          className="srx-pal__input"
          role="combobox"
          aria-expanded="true"
          aria-controls={`${ids}-list`}
          aria-activedescendant={results.length === 0 ? undefined : optionId(current)}
          aria-autocomplete="list"
          placeholder={t("palette.placeholder")}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setActive(0);
          }}
          onKeyDown={onKeyDown}
        />
        <ul id={`${ids}-list`} role="listbox" className="srx-pal__list" aria-label={t("palette.title")}>
          {results.map((entry, index) => (
            <li
              key={`${entry.id}#${index}`}
              id={optionId(index)}
              ref={index === current ? activeRef : undefined}
              role="option"
              aria-selected={index === current}
              data-entry={entry.id}
              className="srx-pal__item"
              onMouseMove={() => setActive(index)}
              onClick={() => run(entry)}
            >
              <span className="srx-pal__label">{entry.label}</span>
              {entry.detail !== "" && <span className="srx-pal__detail">{entry.detail}</span>}
              {entry.tags.map((tag) => (
                <span key={tag} className="srx-pal__tag">
                  {tag}
                </span>
              ))}
              <span className="srx-pal__kind">{t(`palette.kind.${entry.kind}`)}</span>
            </li>
          ))}
        </ul>
        {results.length === 0 && <p className="srx-pal__none">{t("palette.none")}</p>}
      </div>
    </div>
  );
}
