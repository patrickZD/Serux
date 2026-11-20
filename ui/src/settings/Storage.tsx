import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { asSettingsError, type Retention } from "./api";
import type { CleanedView, UsageView } from "./storageApi";

const UNITS = ["B", "KB", "MB", "GB", "TB"] as const;

/**
 * A size for a person to read: bytes as they are, then one decimal in KB, MB, GB
 * or TB. A fraction is cut, not rounded up, so the text never claims more room
 * than there is.
 */
export function formatBytes(bytes: number): string {
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  if (unit === 0) {
    return `${Math.floor(value)} B`;
  }
  return `${(Math.floor(value * 10) / 10).toFixed(1)} ${UNITS[unit]}`;
}

/**
 * The storage part of the settings (DESIGN.md 4.13.2): what the session records
 * take, and a clean-up that asks first. The clean-up works out for itself what to
 * remove; the figures in the question are only what the person is told.
 *
 * Counting walks every file, so it happens when this opens and after a change of
 * retention or a clean-up, not on a timer.
 */
export function Storage({
  retention,
  readUsage,
  clean,
}: {
  retention: Retention;
  readUsage: () => Promise<UsageView>;
  clean: () => Promise<CleanedView>;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const [usage, setUsage] = useState<UsageView | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const readRef = useRef(readUsage);
  readRef.current = readUsage;
  const cancelRef = useRef<HTMLButtonElement>(null);
  // Only the newest count is shown: an older one that finishes late is dropped.
  const counting = useRef(0);

  const count = () => {
    const mine = (counting.current += 1);
    setFailure(null);
    readRef
      .current()
      .then((u) => {
        if (counting.current === mine) {
          setUsage(u);
        }
      })
      .catch((reason) => {
        if (counting.current === mine) {
          setUsage(null);
          setFailure(asSettingsError(reason).message);
        }
      });
  };

  useEffect(() => {
    count();
    return () => {
      // Anything still on its way is not wanted any more.
      counting.current += 1;
    };
    // The retention decides what is old, so it is counted again when it changes.
  }, [retention]);

  useEffect(() => {
    if (asking) {
      cancelRef.current?.focus();
    }
  }, [asking]);

  const sessionsText = (n: number) => (n === 1 ? t("storage.sessionsOne") : t("storage.sessions", { count: n }));
  const old = usage?.expiredSessions ?? 0;
  const canClean = usage !== null && old > 0 && retention !== "never" && !busy;

  const run = async () => {
    if (busy) {
      return;
    }
    setBusy(true);
    setAsking(false);
    setProblem(null);
    try {
      const out = await clean();
      const size = formatBytes(out.freedBytes);
      setResult(
        out.removed === 1 ? t("storage.removedOne", { size }) : t("storage.removedMany", { count: out.removed, size }),
      );
      if (out.failed.length > 0) {
        const names = out.failed.join(", ");
        setProblem(
          out.failed.length === 1
            ? t("storage.failedOne", { names })
            : t("storage.failedMany", { count: out.failed.length, names }),
        );
      }
      count();
    } catch (reason) {
      setResult(null);
      setProblem(asSettingsError(reason).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="srx-set__grid">
      <span className="srx-set__label">{t("storage.usage")}</span>
      <div>
        {failure !== null ? (
          <span className="srx-set__err">{failure}</span>
        ) : usage === null ? (
          <span className="srx-set__soon">{t("storage.counting")}</span>
        ) : (
          <>
            <b>{formatBytes(usage.bytes)}</b> <span className="srx-set__soon">{sessionsText(usage.sessions)}</span>
          </>
        )}
        {usage !== null && (
          <button type="button" className="srx-set__btn" disabled={!canClean} onClick={() => setAsking(true)}>
            {t("storage.cleanNow")}
          </button>
        )}
        {usage !== null && retention === "never" && <p className="srx-set__soon">{t("storage.keptForGood")}</p>}
        {usage !== null && retention !== "never" && old === 0 && (
          <p className="srx-set__soon">{t("storage.nothingOld")}</p>
        )}
        {result !== null && <p role="status">{result}</p>}
        {problem !== null && (
          <p role="alert" className="srx-set__err">
            {problem}
          </p>
        )}
      </div>
      {asking && usage !== null && (
        <div
          role="alertdialog"
          aria-modal="true"
          aria-labelledby={`${ids}-q`}
          className="srx-set__ask"
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              // The settings window around this closes on Escape too; this
              // question is closed first and the window stays.
              e.stopPropagation();
              setAsking(false);
            }
          }}
        >
          <h4 id={`${ids}-q`}>{t("storage.confirmTitle")}</h4>
          <p>
            {t("storage.confirmBody", {
              sessions: usage.expiredSessions === 1 ? t("storage.confirmOne") : sessionsText(usage.expiredSessions),
              size: formatBytes(usage.expiredBytes),
            })}
          </p>
          <div className="srx-set__ask-act">
            <button type="button" ref={cancelRef} onClick={() => setAsking(false)}>
              {t("storage.cancel")}
            </button>
            <button type="button" className="srx-set__danger" disabled={busy} onClick={() => void run()}>
              {usage.expiredSessions === 1
                ? t("storage.deleteOne")
                : t("storage.deleteMany", { count: usage.expiredSessions })}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
