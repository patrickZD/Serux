import "./updateChip.css";

import { Fragment, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { openExternalUrl } from "../ai/externalLinkApi";
import type { UpdateController } from "./useUpdateCheck";

const MB = 1024 * 1024;
const RELEASE_TAG = "https://github.com/patrickZD/Serux/releases/tag/";

/** Release notes as plain-text lines; the body is untrusted text (RL-15). */
export function noteLines(notes: string | null): string[] {
  if (notes === null) {
    return [];
  }
  return notes
    .split(/\r?\n/)
    .map((line) => line.replace(/^\s*[-*]\s+/, "").trim())
    .filter((line) => line !== "");
}

/** The release page of this version, opened in the system browser. */
export function releaseUrl(version: string): string {
  return `${RELEASE_TAG}v${version}`;
}

/**
 * The update entry in the title bar, left of the settings button (DESIGN.md
 * 4.18.3, mockup figure 32, ADR-0073 D6, D8). Three states: an offer chip, a
 * download progress chip that is not clickable, and a ready chip whose popover
 * lists the connections a restart would close. Nothing pops up at startup.
 */
export function UpdateChip({
  update,
  connections,
  hasDraft,
}: {
  update: UpdateController;
  /** Names of the open serial and SSH connections; a restart closes them. */
  connections: readonly string[];
  /** Any message box holds an unsent draft: a restart would lose it. */
  hasDraft: boolean;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [confirmDraft, setConfirmDraft] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const phase = update.phase;

  useEffect(() => {
    if (phase === null || phase.kind === "downloading") {
      setOpen(false);
      setConfirmDraft(false);
    }
  }, [phase]);

  useEffect(() => {
    if (!open) {
      return;
    }
    const close = () => {
      setOpen(false);
      setConfirmDraft(false);
    };
    const onDown = (e: MouseEvent) => {
      if (rootRef.current !== null && !rootRef.current.contains(e.target as Node)) {
        close();
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        close();
      }
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  if (phase === null) {
    return null;
  }
  const info = phase.info;

  if (phase.kind === "downloading") {
    const { downloaded, total } = phase.progress;
    const percent = total !== null && total > 0 ? Math.min(100, Math.round((downloaded / total) * 100)) : null;
    return (
      <div className="srx-update" ref={rootRef} data-part="update">
        <span className="srx-update__chip srx-update__chip--dl" role="status" aria-live="polite">
          <span>{t("update.downloadingChip", { version: info.version })}</span>
          <span className="srx-update__bar" aria-hidden="true">
            <i style={{ width: `${percent ?? 0}%` }} />
          </span>
          <span>
            {percent !== null
              ? `${percent}%`
              : t("update.downloadingBytes", { done: (downloaded / MB).toFixed(1) })}
          </span>
        </span>
      </div>
    );
  }

  const ready = phase.kind === "ready";
  return (
    <div className="srx-update" ref={rootRef} data-part="update">
      <button
        type="button"
        className={`srx-update__chip${ready ? " srx-update__chip--ready" : ""}`}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => {
          setOpen((was) => !was);
          setConfirmDraft(false);
        }}
      >
        <span className="srx-update__dot" aria-hidden="true" />
        <span>{ready ? t("update.readyChip") : t("update.offerChip", { version: info.version })}</span>
      </button>
      {open && !ready && (
        <div className="srx-update__pop" role="dialog" aria-label={t("update.version", { version: info.version })}>
          <h4>{t("update.version", { version: info.version })}</h4>
          <div className="srx-update__meta">
            {info.date !== null
              ? t("update.releasedCurrent", { date: info.date, version: info.currentVersion })
              : t("update.current", { version: info.currentVersion })}
          </div>
          {noteLines(info.notes).length > 0 && (
            <ul>
              {noteLines(info.notes).map((line, i) => (
                <li key={i}>{line}</li>
              ))}
            </ul>
          )}
          <div className="srx-update__btns">
            <button
              type="button"
              className="srx-update__primary"
              onClick={() => {
                setOpen(false);
                update.download();
              }}
            >
              {t("update.update")}
            </button>
            <button type="button" onClick={() => setOpen(false)}>
              {t("update.later")}
            </button>
            <button
              type="button"
              onClick={() => {
                setOpen(false);
                update.skip();
              }}
            >
              {t("update.skip")}
            </button>
            <button
              type="button"
              className="srx-update__link"
              onClick={() => void openExternalUrl(releaseUrl(info.version)).catch(() => {})}
            >
              {t("update.fullNotes")}
            </button>
          </div>
        </div>
      )}
      {open && ready && (
        <div
          className="srx-update__pop"
          role="dialog"
          aria-label={t("update.downloadedTitle", { version: info.version })}
        >
          <h4>{t("update.downloadedTitle", { version: info.version })}</h4>
          {connections.length > 0 ? (
            <div className="srx-update__conns">
              <span>{t("update.restartCloses")}</span>
              <span>
                {connections.map((name, i) => (
                  <Fragment key={`${name}-${i}`}>
                    {i > 0 && ", "}
                    <b>{name}</b>
                  </Fragment>
                ))}{" "}
                {t("update.willClose")}
              </span>
            </div>
          ) : (
            <p className="srx-update__warn">{t("update.restartWarning")}</p>
          )}
          {confirmDraft ? (
            <>
              <p className="srx-update__warn" role="alert">
                {t("update.draftWarning")}
              </p>
              <div className="srx-update__btns">
                <button type="button" className="srx-update__danger" onClick={() => void update.restartNow()}>
                  {t("update.restartAnyway")}
                </button>
                <button type="button" onClick={() => setConfirmDraft(false)}>
                  {t("update.back")}
                </button>
              </div>
            </>
          ) : (
            <div className="srx-update__btns">
              <button type="button" className="srx-update__primary" onClick={() => setOpen(false)}>
                {t("update.updateOnExit")}
              </button>
              <button
                type="button"
                className="srx-update__danger"
                onClick={() => (hasDraft ? setConfirmDraft(true) : void update.restartNow())}
              >
                {t("update.restartNow")}
              </button>
              <span className="srx-update__default">{t("update.default")}</span>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
