import "./shell.css";

import { useTranslation } from "react-i18next";

import { AppMark } from "../theme/AppMark";
import { Icon } from "../theme/Icon";

export type RecentSession = {
  id: string;
  kind: "serial" | "ssh";
  name: string;
  /** When it was last used, as milliseconds since the epoch. */
  usedAtMs: number;
};

const MAX_RECENT = 5;

/**
 * The welcome page (DESIGN.md 3.7): quick entries on top, recent sessions below
 * beside a troubleshooting block that is not available until AI ships. The local
 * terminal entry opens the first shell on the list; with none found it is
 * disabled and says so. No other explanatory text: an entry that needs a
 * sentence to be understood should be renamed instead.
 *
 * Names come from disk and are shown as text only (RL-15).
 */
export function Welcome({
  recent,
  error,
  onSerial,
  onSsh,
  onLocal,
  localAvailable,
  onOpenRecent,
  version,
}: {
  recent: readonly RecentSession[];
  error: string | null;
  onSerial: () => void;
  onSsh: () => void;
  /** Open the first shell on the list. */
  onLocal: () => void;
  /** False when no shell was found, so the entry is disabled. */
  localAvailable: boolean;
  onOpenRecent: (id: string) => void;
  /** The app version, shown beside the name. */
  version: string;
}) {
  const { t, i18n } = useTranslation();
  const newest = [...recent].sort((a, b) => b.usedAtMs - a.usedAtMs).slice(0, MAX_RECENT);
  const last = newest[0];
  const when = (ms: number) =>
    new Intl.DateTimeFormat(i18n.language, { dateStyle: "short", timeStyle: "short" }).format(new Date(ms));

  return (
    <div className="srx-welcome">
      <div className="srx-welcome__hero">
        <div className="srx-welcome__logo">
          <AppMark size={52} />
        </div>
        <div>
          <h1 className="srx-welcome__title">
            {t("app.title")}
            <span className="srx-welcome__version">{t("shell.version", { version })}</span>
          </h1>
          <p className="srx-welcome__tagline">{t("shell.tagline")}</p>
        </div>
      </div>
      {error !== null && <p role="alert">{error}</p>}
      <div className="srx-welcome__cards">
        <button type="button" className="srx-card" onClick={onSerial}>
          <span className="srx-card__icon">
            <Icon name="serial" size={20} />
          </span>
          <span className="srx-card__title">{t("shell.newSerial")}</span>
        </button>
        <button type="button" className="srx-card" onClick={onSsh}>
          <span className="srx-card__icon">
            <Icon name="ssh" size={20} />
          </span>
          <span className="srx-card__title">{t("shell.newSsh")}</span>
        </button>
        <button type="button" className="srx-card" disabled={!localAvailable} onClick={onLocal}>
          <span className="srx-card__icon">
            <Icon name="terminal" size={20} />
          </span>
          <span className="srx-card__title">{t("shell.newLocal")}</span>
          {!localAvailable && <span className="srx-card__desc">{t("shell.localNone")}</span>}
        </button>
        <button
          type="button"
          className="srx-card"
          disabled={last === undefined}
          onClick={() => last !== undefined && onOpenRecent(last.id)}
        >
          <span className="srx-card__icon">
            <Icon name="restore" size={20} />
          </span>
          <span className="srx-card__title">{t("shell.resume")}</span>
          {last !== undefined && (
            <span className="srx-card__desc">
              {last.name} · {t(`shell.kind.${last.kind}`)} · {when(last.usedAtMs)}
            </span>
          )}
        </button>
      </div>
      <div className="srx-welcome__cols">
        <section className="srx-welcome__recent" aria-label={t("shell.recentTitle")}>
          <h2>
            <Icon name="clock" size={14} />
            {t("shell.recentTitle")}
          </h2>
          {newest.length > 0 && (
            <ul aria-label={t("shell.recentTitle")}>
              {newest.map((s) => (
                <li key={s.id}>
                  <button type="button" className="srx-recent" onClick={() => onOpenRecent(s.id)}>
                    <span className={`srx-tab__kind srx-tab__kind--${s.kind}`}>{t(`shell.kind.${s.kind}`)}</span>
                    <span className="srx-recent__name">{s.name}</span>
                    <time dateTime={new Date(s.usedAtMs).toISOString()}>{when(s.usedAtMs)}</time>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
        <section className="srx-welcome__guide" aria-label={t("shell.guideTitle")} aria-disabled="true">
          <h2>
            <Icon name="guide" size={14} />
            {t("shell.guideTitle")}
            <span className="srx-welcome__soon srx-welcome__badge">{t("shell.guideSoon")}</span>
          </h2>
          <div className="srx-welcome__find">
            <Icon name="search" size={13} />
            <span>{t("shell.guideSearch")}</span>
          </div>
        </section>
      </div>
    </div>
  );
}
