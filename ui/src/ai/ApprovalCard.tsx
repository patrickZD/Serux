import { useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { LEVELS, type ApprovalAnswer, type ApprovalCardData, type Remember } from "./approval";

export interface ApprovalCardProps {
  card: ApprovalCardData;
  /** The tab name of the connection; the connection id when not given. */
  target?: string;
  onAnswer: (actionId: string, answer: ApprovalAnswer) => void;
}

/**
 * What the person is asked before a command goes to the device (DESIGN.md 3.2,
 * mockup figure 5): the command, why, what to expect, and the choices. The
 * level, the matched rule and the mode are not shown; they are in the audit.
 * R2 needs the tick first and no key approves it. Text is always text (RL-15).
 */
export function ApprovalCard({ card, target, onAnswer }: ApprovalCardProps) {
  const { t } = useTranslation();
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(card.command);
  const [acknowledged, setAcknowledged] = useState(false);
  const [reason, setReason] = useState("");
  const [sent, setSent] = useState(false);

  const answer = (a: ApprovalAnswer) => {
    if (sent) {
      return;
    }
    setSent(true);
    onAnswer(card.actionId, a);
  };
  const approve = (remember?: Remember) => {
    const changed = editing && text !== card.command ? text : null;
    answer({
      kind: "approve",
      nonce: card.nonce,
      acknowledged,
      edited: changed,
      ...(remember === undefined ? {} : { remember }),
    });
  };
  const level = (LEVELS as readonly string[]).includes(card.risk) ? card.risk : "U";
  const channel = ["exec", "terminal", "serial"].includes(card.channel) ? card.channel : "terminal";
  const blocked = sent || (card.strong && !acknowledged);

  return (
    <div
      className="srx-ai__ap"
      data-risk={level}
      role="group"
      aria-label={t("ai.approval.title")}
    >
      <div className="srx-ai__ap-hd">
        <Icon name="warning" size={14} />
        <span>{t("ai.approval.title")}</span>
        <span className="srx-ai__ap-rk">{level}</span>
      </div>
      <dl className="srx-ai__ap-kv">
        <dt>{t("ai.approval.target")}</dt>
        <dd>
          {target ?? card.connection} · {t(`ai.approval.channel.${channel}`)}
        </dd>
        {card.linkedDevice != null && (
          <>
            <dt>{t("ai.approval.device")}</dt>
            <dd>
              {card.linkedDevice} <span className="srx-ai__ap-cross">{t("ai.approval.crossDevice")}</span>
            </dd>
          </>
        )}
        <dt>{t("ai.approval.command")}</dt>
        <dd>
          {editing ? (
            <textarea
              className="srx-ai__ap-edit"
              value={text}
              rows={2}
              disabled={sent}
              aria-label={t("ai.approval.command")}
              onChange={(e) => setText(e.target.value)}
            />
          ) : (
            <div className="srx-ai__ap-cmd">{card.command}</div>
          )}
        </dd>
        <dt>{t("ai.approval.risk")}</dt>
        <dd>{t(`ai.approval.level.${level}`)}</dd>
        <dt>{t("ai.approval.purpose")}</dt>
        <dd>{card.purpose}</dd>
        <dt>{t("ai.approval.expected")}</dt>
        <dd>{card.expectedEffect}</dd>
        {card.rollback !== null && (
          <>
            <dt>{t("ai.approval.rollback")}</dt>
            <dd>{card.rollback}</dd>
          </>
        )}
      </dl>
      {card.dirty && <div className="srx-ai__ap-note">{t("ai.approval.dirty")}</div>}
      {card.strong && (
        <label className="srx-ai__ap-ack">
          <input type="checkbox" checked={acknowledged} disabled={sent} onChange={(e) => setAcknowledged(e.target.checked)} />
          <span>{t("ai.approval.ack")}</span>
        </label>
      )}
      <div className="srx-ai__stp-acts">
        <button type="button" className="srx-ai__stp-btn srx-ai__stp-btn--main" disabled={blocked} onClick={() => approve()}>
          {t("ai.approval.approve")}
        </button>
        {!editing && (
          <button type="button" className="srx-ai__stp-btn" disabled={sent} onClick={() => setEditing(true)}>
            {t("ai.approval.edit")}
          </button>
        )}
        <button
          type="button"
          className="srx-ai__stp-btn"
          disabled={sent}
          onClick={() => answer({ kind: "reject", reason: reason.trim() })}
        >
          {t("ai.approval.reject")}
        </button>
      </div>
      <input
        type="text"
        className="srx-ai__ap-why"
        value={reason}
        disabled={sent}
        placeholder={t("ai.approval.reason")}
        aria-label={t("ai.approval.reason")}
        onChange={(e) => setReason(e.target.value)}
      />
      {card.canRemember && (
        <div className="srx-ai__stp-acts">
          <button type="button" className="srx-ai__stp-btn" disabled={sent} onClick={() => approve("session")}>
            {t("ai.approval.rememberSession")}
          </button>
          <button type="button" className="srx-ai__stp-btn" disabled={sent} onClick={() => approve("device")}>
            {t("ai.approval.rememberDevice")}
          </button>
        </div>
      )}
    </div>
  );
}
