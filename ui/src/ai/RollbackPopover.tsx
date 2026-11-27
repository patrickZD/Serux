import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import type { RollbackOpen } from "./useRollback";

/**
 * The rollback question of one user message: what comes after the point, and
 * that the device keeps what it ran (RL-25). Numbers are text; nothing here is
 * rendered as HTML (RL-15).
 */
export function RollbackPopover({
  open,
  onConfirm,
  onClose,
}: {
  open: RollbackOpen;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector<HTMLButtonElement>("button")?.focus();
  }, []);
  const n = open.impact;
  return (
    <div
      ref={ref}
      className="srx-ai__rb"
      role="dialog"
      aria-label={t("ai.rollback.title")}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          onClose();
        }
      }}
    >
      <div className="srx-ai__rb-title">{t("ai.rollback.title")}</div>
      {n !== null && (
        <ul className="srx-ai__rb-rows">
          <li>{t("ai.rollback.messages", { count: n.messages })}</li>
          <li>{t("ai.rollback.toolCalls", { count: n.toolCalls })}</li>
          <li>{t("ai.rollback.bytes", { count: n.deviceBytesSent })}</li>
          <li>{t("ai.rollback.pending", { count: n.pendingActions })}</li>
        </ul>
      )}
      <div className="srx-ai__rb-kept">{t("ai.rollback.kept")}</div>
      {open.failed && (
        <div role="alert" className="srx-ai__error">
          {t("ai.rollback.failed")}
        </div>
      )}
      <div className="srx-ai__rb-acts">
        <button type="button" className="srx-ai__act" onClick={onClose}>
          {t("ai.rollback.cancel")}
        </button>
        <button
          type="button"
          className="srx-ai__act srx-ai__act--stop"
          disabled={n === null || open.busy}
          onClick={onConfirm}
        >
          {t("ai.rollback.confirm")}
        </button>
      </div>
    </div>
  );
}
