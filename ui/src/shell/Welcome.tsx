import "./shell.css";

import type { PointerEvent } from "react";
import { useTranslation } from "react-i18next";

import { AppMark } from "../theme/AppMark";
import { Icon, type IconName } from "../theme/Icon";

export type RecentSession = {
  id: string;
  kind: "serial" | "ssh";
  name: string;
  /** When it was last used, as milliseconds since the epoch. */
  usedAtMs: number;
};

/** A conversation shown on the welcome page (Plan B, DESIGN.md 3.7). */
export type RecentConversation = {
  id: string;
  title: string;
  /** Short model label shown as a tag, e.g. "Opus", "GPT", "DS". */
  modelLabel: string | null;
  /** Device name, if any. */
  device: string | null;
  /** Relative time text, already formatted by the caller. */
  timeText: string;
};

const MAX_RECENT = 5;

/** Moves a card's glow to the pointer, as figure 2 does (.qcard::before). */
function followPointer(e: PointerEvent<HTMLButtonElement>) {
  const box = e.currentTarget.getBoundingClientRect();
  e.currentTarget.style.setProperty("--srx-mx", `${e.clientX - box.left}px`);
  e.currentTarget.style.setProperty("--srx-my", `${e.clientY - box.top}px`);
}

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
  conversations,
  error,
  onSerial,
  onSsh,
  onLocal,
  localAvailable,
  onOpenRecent,
  onAllSessions,
  onOpenConversation,
  onAllConversations,
  skipWelcome,
  onSkipWelcomeChange,
  version,
}: {
  recent: readonly RecentSession[];
  /** The most recent AI conversations, shown below the two columns (Plan B). */
  conversations?: readonly RecentConversation[];
  error: string | null;
  onSerial: () => void;
  onSsh: () => void;
  /** Open the first shell on the list. */
  onLocal: () => void;
  /** False when no shell was found, so the entry is disabled. */
  localAvailable: boolean;
  onOpenRecent: (id: string) => void;
  /** "All sessions": the command palette, the same palette the title bar search opens. Absent, the link is not drawn. */
  onAllSessions?: () => void;
  /** Open a conversation from the recent list. */
  onOpenConversation?: (id: string) => void;
  /** "查看全部 →": open the full conversation history panel. */
  onAllConversations?: () => void;
  /** "Skip this page at start-up" (AC-180). The footer is drawn only when something can store the choice. */
  skipWelcome?: boolean;
  onSkipWelcomeChange?: (skip: boolean) => void;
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
      {/* DESIGN.md 3.7: the four quick entries share one row; icons as figure 2 draws them. */}
      <div className="srx-welcome__cards">
        <Card icon="deviceHost" title={t("shell.newSerial")} onClick={onSerial} />
        <Card icon="sshLock" title={t("shell.newSsh")} onClick={onSsh} />
        <Card
          icon="terminal"
          title={t("shell.newLocal")}
          desc={localAvailable ? undefined : t("shell.localNone")}
          disabled={!localAvailable}
          onClick={onLocal}
        />
        <Card
          icon="restore"
          title={t("shell.resume")}
          desc={last === undefined ? undefined : `${last.name} · ${t(`shell.kind.${last.kind}`)} · ${when(last.usedAtMs)}`}
          disabled={last === undefined}
          onClick={() => last !== undefined && onOpenRecent(last.id)}
        />
      </div>
      <div className="srx-welcome__cols">
        <section className="srx-welcome__recent" aria-label={t("shell.recentTitle")}>
          <h2>
            <Icon name="clock" size={14} />
            {t("shell.recentTitle")}
            {onAllSessions !== undefined && (
              <button type="button" className="srx-welcome__more" onClick={onAllSessions}>
                {t("shell.allSessions")} →
              </button>
            )}
          </h2>
          {newest.length > 0 && (
            <ul aria-label={t("shell.recentTitle")}>
              {newest.map((s) => (
                <li key={`${s.id}:${s.kind}`}>
                  <button type="button" className="srx-recent" onClick={() => onOpenRecent(s.id)}>
                    <span className={`srx-recent__kind srx-recent__kind--${s.kind}`}>{t(`shell.kind.${s.kind}`)}</span>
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
      {/* Plan B (DESIGN.md 3.7): embed the 5 most recent conversations below the
          two columns, with "查看全部 →" opening the full history panel. */}
      {conversations !== undefined && conversations.length > 0 && onOpenConversation !== undefined && (
        <section className="srx-welcome__convs" aria-label={t("shell.recentConvs")}>
          <h2>
            <Icon name="toChat" size={14} />
            {t("shell.recentConvs")}
            {onAllConversations !== undefined && (
              <button type="button" className="srx-welcome__more" onClick={onAllConversations}>
                {t("shell.allConvs")} →
              </button>
            )}
          </h2>
          <ul>
            {conversations.map((c) => (
              <li key={c.id}>
                <button type="button" className="srx-conv" onClick={() => onOpenConversation(c.id)}>
                  {c.modelLabel !== null && <span className="srx-conv__model">{c.modelLabel}</span>}
                  <span className="srx-conv__title">{c.title || t("history.untitled")}</span>
                  {c.device !== null && <span className="srx-conv__device">{c.device}</span>}
                  <span className="srx-conv__time">{c.timeText}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      {onSkipWelcomeChange !== undefined && (
        <div className="srx-welcome__foot">
          <label className="srx-welcome__skip">
            <input
              type="checkbox"
              checked={skipWelcome === true}
              onChange={(e) => onSkipWelcomeChange(e.target.checked)}
            />
            {t("shell.skipWelcome")}
          </label>
        </div>
      )}
    </div>
  );
}

/** One quick entry: an icon, a name and, for some, one line under it. */
function Card({
  icon,
  title,
  desc,
  disabled = false,
  onClick,
}: {
  icon: IconName;
  title: string;
  desc?: string;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button type="button" className="srx-card" disabled={disabled} onClick={onClick} onPointerMove={followPointer}>
      <span className="srx-card__icon">
        <Icon name={icon} size={20} />
      </span>
      <span className="srx-card__title">{title}</span>
      {desc !== undefined && <span className="srx-card__desc">{desc}</span>}
    </button>
  );
}
