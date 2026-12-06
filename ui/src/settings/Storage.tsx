import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { TFunction } from "i18next";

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

/** What a clean-up removed, one sentence per kind; a kind with nothing removed is left out. */
function removedText(t: TFunction, out: CleanedView): string {
  const sessions = t(out.removed === 1 ? "storage.removedOne" : "storage.removedMany", {
    count: out.removed,
    size: formatBytes(out.freedBytes),
  });
  if (out.removedConversations === 0) {
    return sessions;
  }
  const conversations = t(
    out.removedConversations === 1 ? "storage.removedConversationOne" : "storage.removedConversationMany",
    { count: out.removedConversations, size: formatBytes(out.freedConversationBytes) },
  );
  return out.removed === 0 ? conversations : `${sessions} ${conversations}`;
}

/**
 * The storage part of the settings (DESIGN.md 4.13.2, 4.9.13): what the session
 * records and the conversation history take, and a clean-up that asks first. The
 * clean-up works out for itself what to remove; the figures in the question are
 * only what the person is told. A kind with nothing to remove is left out of the
 * question and of the result.
 *
 * Counting walks every file, so it happens when this opens and after a change of
 * either retention or a clean-up, not on a timer.
 */
export function Storage({
  retention,
  conversationRetention,
  readUsage,
  clean,
}: {
  retention: Retention;
  conversationRetention: Retention;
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
    // The retentions decide what is old, so it is counted again when one changes.
  }, [retention, conversationRetention]);

  useEffect(() => {
    if (asking) {
      cancelRef.current?.focus();
    }
  }, [asking]);

  const sessionsText = (n: number) => (n === 1 ? t("storage.sessionsOne") : t("storage.sessions", { count: n }));
  const conversationsText = (n: number) =>
    n === 1 ? t("storage.conversationsOne") : t("storage.conversations", { count: n });
  const oldSessions = retention === "never" ? 0 : (usage?.expiredSessions ?? 0);
  const oldConversations = conversationRetention === "never" ? 0 : (usage?.expiredConversations ?? 0);
  const canCleanIgnoringBusy = usage !== null && oldSessions + oldConversations > 0;
  const keptForGood = retention === "never" && conversationRetention === "never";
  const canClean = usage !== null && !busy;

  const run = async () => {
    if (busy) {
      return;
    }
    setBusy(true);
    setAsking(false);
    setProblem(null);
    try {
      const out = await clean();
      setResult(removedText(t, out));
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
            <div>
              <span className="srx-set__soon">{t("storage.kindSessions")}</span> <b>{formatBytes(usage.bytes)}</b>{" "}
              <span className="srx-set__soon">{sessionsText(usage.sessions)}</span>
            </div>
            <div>
              <span className="srx-set__soon">{t("storage.kindConversations")}</span>{" "}
              <b>{formatBytes(usage.conversationBytes)}</b>{" "}
              <span className="srx-set__soon">{conversationsText(usage.conversations)}</span>
            </div>
          </>
        )}
        {usage !== null && (
          <button
            type="button"
            className="srx-set__btn srx-set__btn--below"
            disabled={!canClean}
            onClick={() => setAsking(true)}
          >
            {t("storage.cleanNow")}
          </button>
        )}
        {usage !== null && retention === "never" && conversationRetention === "never" && (
          <p className="srx-set__soon">{t("storage.keptForGood")}</p>
        )}
        {usage !== null && !(retention === "never" && conversationRetention === "never") && !canCleanIgnoringBusy && (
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
          <p>{t("storage.confirmBody")}</p>
          <ul>
            {oldSessions > 0 && (
              <li>{`${sessionsText(oldSessions)}, ${formatBytes(usage.expiredBytes)}`}</li>
            )}
            {oldConversations > 0 && (
              <li>{`${conversationsText(oldConversations)}, ${formatBytes(usage.expiredConversationBytes)}`}</li>
            )}
          </ul>
          <div className="srx-set__ask-act">
            <button type="button" ref={cancelRef} onClick={() => setAsking(false)}>
              {t("storage.cancel")}
            </button>
            <button type="button" className="srx-set__danger" disabled={busy} onClick={() => void run()}>
              {t("storage.delete")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
