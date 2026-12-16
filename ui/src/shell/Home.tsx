import "./shell.css";

import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { matchScore } from "../palette/search";
import { Icon } from "../theme/Icon";
import type { RecentSession } from "./Welcome";

export interface HomeDevice {
  id: string;
  name: string;
}

/** Most results shown under the search box. */
const MAX_RESULTS = 8;

type Result =
  | { kind: "device"; id: string; name: string; score: number }
  | { kind: "recent"; id: string; name: string; session: RecentSession["kind"]; score: number };

/**
 * The page shown once every session is closed (DESIGN.md 3.1.11). The first start
 * shows the welcome page; after that the person knows the app, so this one is
 * quieter: the mark, the ways to start (serial, SSH, a local terminal), a search
 * over devices and recent sessions, and the recent sessions themselves.
 *
 * Names come from disk and are shown as text only (RL-15).
 */
export function Home({
  version,
  recent,
  devices,
  keys,
  onSerial,
  onSsh,
  onLocal,
  localAvailable,
  onOpenRecent,
  onOpenDevice,
}: {
  version: string;
  recent: readonly RecentSession[];
  devices: readonly HomeDevice[];
  /** Key bindings to mention at the bottom, by what they do. Missing ones are left out. */
  keys: { palette?: string; newSession?: string; settings?: string };
  onSerial: () => void;
  onSsh: () => void;
  /** Open the first shell on the list. */
  onLocal: () => void;
  /** False when no shell was found, so the button is disabled and says why. */
  localAvailable: boolean;
  onOpenRecent: (id: string) => void;
  onOpenDevice: (deviceId: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const [query, setQuery] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const newest = useMemo(() => [...recent].sort((a, b) => b.usedAtMs - a.usedAtMs), [recent]);

  const results = useMemo<Result[]>(() => {
    const words = query.trim();
    if (words === "") {
      return [];
    }
    const found: Result[] = [];
    for (const d of devices) {
      const score = matchScore(words, d.name);
      if (score !== null) {
        found.push({ kind: "device", id: d.id, name: d.name, score });
      }
    }
    for (const r of newest) {
      const score = matchScore(words, r.name);
      if (score !== null) {
        found.push({ kind: "recent", id: r.id, name: r.name, session: r.kind, score });
      }
    }
    return found.sort((a, b) => b.score - a.score).slice(0, MAX_RESULTS);
  }, [query, devices, newest]);

  const open = (r: Result) => (r.kind === "device" ? onOpenDevice(r.id) : onOpenRecent(r.id));

  const when = (ms: number) =>
    new Intl.DateTimeFormat(i18n.language, { dateStyle: "short", timeStyle: "short" }).format(new Date(ms));

  const hints = [
    keys.palette === undefined ? null : { keys: keys.palette, what: t("home.hintPalette") },
    keys.newSession === undefined ? null : { keys: keys.newSession, what: t("home.hintNew") },
    keys.settings === undefined ? null : { keys: keys.settings, what: t("home.hintSettings") },
  ].filter((h): h is { keys: string; what: string } => h !== null);

  return (
    <div className="srx-home">
      <div className="srx-home__inner">
        <div className="srx-home__brand">
          <svg className="srx-home__mark" width="64" height="64" viewBox="0 0 64 64" aria-hidden="true">
            <rect className="srx-home__frame" x="1.5" y="1.5" width="61" height="61" rx="17" />
            <rect className="srx-home__inner-frame" x="9" y="9" width="46" height="46" rx="11" />
            <path className="srx-home__prompt" d="M20 23l11 9-11 9" />
            <rect className="srx-home__cursor" x="35" y="38" width="11" height="4.5" rx="1.5" />
          </svg>
          <div>
            <h1 className="srx-home__title">{t("app.title")}</h1>
            <p className="srx-home__sub">{t("home.subtitle", { version })}</p>
          </div>
        </div>

        <div className="srx-home__actions">
          <button type="button" className="srx-home__btn srx-home__btn--primary" onClick={onSerial}>
            <Icon name="serial" size={18} />
            {t("shell.newSerial")}
          </button>
          <button type="button" className="srx-home__btn" onClick={onSsh}>
            <Icon name="ssh" size={18} />
            {t("shell.newSsh")}
          </button>
          <button
            type="button"
            className="srx-home__btn"
            disabled={!localAvailable}
            title={localAvailable ? undefined : t("shell.localNone")}
            onClick={onLocal}
          >
            <Icon name="terminal" size={18} />
            {t("shell.newLocal")}
          </button>
        </div>

        <div className="srx-home__search">
          <Icon name="search" size={16} />
          <input
            ref={searchRef}
            type="search"
            value={query}
            placeholder={t("home.search")}
            aria-label={t("home.search")}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              const first = results[0];
              if (e.key === "Enter" && first !== undefined) {
                e.preventDefault();
                open(first);
              } else if (e.key === "Escape") {
                setQuery("");
              }
            }}
          />
        </div>

        {query.trim() !== "" ? (
          <section aria-label={t("home.results")}>
            {results.length === 0 ? (
              <p className="srx-home__empty">{t("home.noMatch")}</p>
            ) : (
              <ul className="srx-home__list">
                {results.map((r) => (
                  <li key={`${r.kind}:${r.id}:${r.kind === "recent" ? r.session : ""}`}>
                    <button type="button" className="srx-home__item" onClick={() => open(r)}>
                      <Icon name={r.kind === "device" ? "serial" : r.session === "ssh" ? "ssh" : "serial"} size={16} />
                      <span className="srx-home__name">{r.name}</span>
                      <span className="srx-home__meta">
                        {r.kind === "device" ? t("home.device") : t(`shell.kind.${r.session}`)}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        ) : (
          <section aria-labelledby="srx-home-recent">
            <h2 id="srx-home-recent" className="srx-home__h">
              {t("shell.recentTitle")}
            </h2>
            {newest.length === 0 ? (
              <p className="srx-home__empty">{t("home.noRecent")}</p>
            ) : (
              <ul className="srx-home__grid">
                {newest.map((s) => (
                  <li key={`${s.id}:${s.kind}`}>
                    <button type="button" className="srx-home__item" onClick={() => onOpenRecent(s.id)}>
                      <Icon name={s.kind === "ssh" ? "ssh" : "serial"} size={16} />
                      <span className="srx-home__name">{s.name}</span>
                      <span className="srx-home__meta">
                        {t(`shell.kind.${s.kind}`)} · <time dateTime={new Date(s.usedAtMs).toISOString()}>{when(s.usedAtMs)}</time>
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        )}

        {hints.length > 0 && (
          <p className="srx-home__hints">
            {hints.map((h) => (
              <span key={h.keys}>
                <kbd>{h.keys}</kbd> {h.what}
              </span>
            ))}
          </p>
        )}
      </div>
    </div>
  );
}
