import "./shell.css";

import { useTranslation } from "react-i18next";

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
 * beside a troubleshooting block that is not available until AI ships. No local
 * terminal entry (not in v0.1) and no explanatory text: an entry that needs a
 * sentence to be understood should be renamed instead.
 *
 * Names come from disk and are shown as text only (RL-15).
 */
export function Welcome({
  recent,
  error,
  onSerial,
  onSsh,
  onOpenRecent,
}: {
  recent: readonly RecentSession[];
  error: string | null;
  onSerial: () => void;
  onSsh: () => void;
  onOpenRecent: (id: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const newest = [...recent].sort((a, b) => b.usedAtMs - a.usedAtMs).slice(0, MAX_RECENT);
  const last = newest[0];
  const when = (ms: number) =>
    new Intl.DateTimeFormat(i18n.language, { dateStyle: "short", timeStyle: "short" }).format(new Date(ms));

  return (
    <div className="srx-welcome">
      <h1 className="srx-welcome__title">{t("app.title")}</h1>
      {error !== null && <p role="alert">{error}</p>}
      <div className="srx-welcome__cards">
        <button type="button" className="srx-card" onClick={onSerial}>
          {t("shell.newSerial")}
        </button>
        <button type="button" className="srx-card" onClick={onSsh}>
          {t("shell.newSsh")}
        </button>
        <button
          type="button"
          className="srx-card"
          disabled={last === undefined}
          onClick={() => last !== undefined && onOpenRecent(last.id)}
        >
          {last === undefined ? t("shell.resume") : `${t("shell.resume")} · ${last.name}`}
        </button>
      </div>
      <div className="srx-welcome__cols">
        <section className="srx-welcome__recent" aria-label={t("shell.recentTitle")}>
          <h2>{t("shell.recentTitle")}</h2>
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
        <section className="srx-welcome__guide" aria-label={t("shell.guideTitle")}>
          <h2>{t("shell.guideTitle")}</h2>
          <p className="srx-welcome__soon">{t("shell.guideSoon")}</p>
        </section>
      </div>
    </div>
  );
}
