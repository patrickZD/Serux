import "./export.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { asSettingsError } from "../settings/api";
import { formatBytes } from "../settings/Storage";
import { formatFull } from "../terminal/lineTimes";
import type { ExportApi, ExportSession } from "./api";
import { useDraggable } from "../theme/useDraggable";

/** Records are shown in Beijing time, as the text log is written (DESIGN.md 4.14.5). */
const BEIJING_MINUTES = 8 * 60;

const startedText = (iso: string) => {
  const ms = Date.parse(iso);
  return Number.isNaN(ms) ? iso : formatFull(ms, BEIJING_MINUTES).slice(0, 19);
};

/**
 * The export window (DESIGN.md 3.1.8, F-AUD-05). It lists the sessions that have
 * records, newest first, and exports one connection as a text log or a whole
 * session as a folder. Where a file goes is asked by a system dialog the backend
 * opens, so nothing typed here becomes a path.
 *
 * Everything shown is text, so device and connection names are never read as
 * markup (RL-15).
 */
export function ExportDialog({
  api,
  initialDeviceId,
  onClose,
}: {
  api: ExportApi;
  /** The device of the tab that was open, so its newest session is already chosen. */
  initialDeviceId?: string;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const [sessions, setSessions] = useState<ExportSession[] | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const alive = useRef(true);

  useEffect(() => {
    closeRef.current?.focus();
    alive.current = true;
    api
      .list()
      .then((list) => {
        if (!alive.current) {
          return;
        }
        setSessions(list);
        const mine = list.find((s) => s.deviceId === initialDeviceId) ?? list[0];
        setChosen(mine?.sessionName ?? null);
      })
      .catch((reason) => alive.current && setFailure(asSettingsError(reason).message));
    return () => {
      alive.current = false;
    };
    // Read once when it opens: a later list would move the choice under the person.
  }, []);

  const session = sessions?.find((s) => s.sessionName === chosen);

  const run = async (work: () => Promise<string | null>) => {
    if (busy) {
      return;
    }
    setBusy(true);
    setDone(null);
    setProblem(null);
    try {
      // `null` is the person closing the system dialog: nothing happened, nothing to say.
      const text = await work();
      if (alive.current) {
        setDone(text);
      }
    } catch (reason) {
      if (alive.current) {
        setProblem(asSettingsError(reason).message);
      }
    } finally {
      if (alive.current) {
        setBusy(false);
      }
    }
  };

  const exportLog = (s: ExportSession, connection: string, fileName: string) =>
    run(async () => {
      const out = await api.textLog(s.sessionName, connection, fileName);
      if (out === null) {
        return null;
      }
      const base = t("export.logDone", { file: out.fileName, count: out.lines });
      return out.droppedPartialTail ? `${base} ${t("export.tailDropped")}` : base;
    });

  const exportDir = (s: ExportSession) =>
    run(async () => {
      const out = await api.sessionDir(s.sessionName);
      return out === null
        ? null
        : t("export.dirDone", { folder: out.folderName, count: out.files, size: formatBytes(out.bytes) });
    });

  return (
    <div className="srx-dialog-backdrop">
      <div
        className="srx-exp"
        ref={drag.cardRef}
        style={drag.cardStyle}
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            onClose();
          }
        }}
      >
        <div className="srx-exp__hd" {...drag.handleProps}>
          <h2 id={`${ids}-title`}>{t("export.title")}</h2>
          <button type="button" className="srx-exp__x" ref={closeRef} aria-label={t("app.close")} onClick={onClose}>
            ✕
          </button>
        </div>
        <div className="srx-exp__bd">
          {failure !== null && <p className="srx-exp__err">{failure}</p>}
          {failure === null && sessions === null && <p className="srx-exp__muted">{t("export.loading")}</p>}
          {sessions !== null && sessions.length === 0 && <p className="srx-exp__muted">{t("export.none")}</p>}
          {sessions !== null && sessions.length > 0 && (
            <div className="srx-exp__cols">
              <div role="radiogroup" aria-label={t("export.sessions")} className="srx-exp__list">
                {sessions.map((s) => (
                  <label key={s.sessionName} className="srx-exp__row">
                    <input
                      type="radio"
                      name={`${ids}-session`}
                      checked={s.sessionName === chosen}
                      onChange={() => {
                        setChosen(s.sessionName);
                        setDone(null);
                        setProblem(null);
                      }}
                    />
                    <span className="srx-exp__name">{s.deviceName}</span>
                    <span className="srx-exp__when">{startedText(s.startedAt)}</span>
                  </label>
                ))}
              </div>
              {session !== undefined && (
                <div className="srx-exp__side">
                  {session.inUse && <p className="srx-exp__note">{t("export.inUse")}</p>}
                  {session.connections.length === 0 && <p className="srx-exp__muted">{t("export.noLog")}</p>}
                  {session.connections.map((c) => (
                    <button
                      key={c.id}
                      type="button"
                      className="srx-exp__btn"
                      disabled={busy}
                      onClick={() => void exportLog(session, c.id, c.defaultFileName)}
                    >
                      {t("export.textLog", { name: c.displayName })}
                    </button>
                  ))}
                  <button type="button" className="srx-exp__btn" disabled={busy} onClick={() => void exportDir(session)}>
                    {t("export.sessionFolder")}
                  </button>
                </div>
              )}
            </div>
          )}
          <div className="srx-exp__result" aria-live="polite">
            {done !== null && <p role="status">{done}</p>}
          </div>
          {problem !== null && (
            <p role="alert" className="srx-exp__err">
              {problem}
            </p>
          )}
        </div>
      </div>
    </div>
  );
}
