import "./rules.css";

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { asRuleError, type RuleLayer, type RuleRow, type RulesApi, type RulesView } from "./rulesApi";

const LAYERS: readonly RuleLayer[] = ["user", "device", "session"];

/**
 * The rules a person can delete, by layer (DESIGN.md 4.8.3, F-PERM-07). The
 * built-in layer is only counted. There is no way to add a rule here. Deleting
 * takes a second click, because removing a deny rule makes the device less safe.
 */
export function Rules({ api }: { api: RulesApi }) {
  const { t } = useTranslation();
  const [view, setView] = useState<RulesView | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  // The list could not be read at all: a quiet line, not an alert.
  const [unread, setUnread] = useState(false);

  useEffect(() => {
    let live = true;
    api
      .list()
      .then((v) => live && (Array.isArray(v?.rows) ? setView(v) : setUnread(true)))
      .catch(() => live && setUnread(true));
    return () => {
      live = false;
    };
  }, [api]);

  const remove = (row: RuleRow) => {
    setAsking(null);
    setFailed(null);
    api
      .remove(row.layer, row.device, row.id)
      .then(setView)
      .catch((reason: unknown) => setFailed(asRuleError(reason)));
  };

  if (view === null) {
    return unread ? <div className="srx-rules__builtin">{t("rules.unread")}</div> : null;
  }
  return (
    <div className="srx-rules">
      {view.problem !== null && <Problem text={t("rules.problem")} />}
      {failed !== null && <Problem text={t(`rules.errors.${failed}`)} />}
      {LAYERS.map((layer) => {
        const rows = view.rows.filter((r) => r.layer === layer);
        return rows.length === 0 ? null : (
          <section key={layer} className="srx-rules__layer">
            <h4>{`${t(`rules.layer.${layer}`)} · ${rows.length}`}</h4>
            <ul>
              {rows.map((row) => (
                <RuleItem
                  key={`${row.layer}:${row.device ?? ""}:${row.id}`}
                  row={row}
                  confirming={asking === `${row.layer}:${row.device ?? ""}:${row.id}`}
                  onAsk={() => setAsking(`${row.layer}:${row.device ?? ""}:${row.id}`)}
                  onCancel={() => setAsking(null)}
                  onConfirm={() => remove(row)}
                />
              ))}
            </ul>
          </section>
        );
      })}
      <div className="srx-rules__builtin">{t("rules.builtin", { count: view.builtin })}</div>
    </div>
  );
}

function Problem({ text }: { text: string }) {
  return (
    <p role="alert" className="srx-set__err">
      {text}
    </p>
  );
}

function RuleItem({
  row,
  confirming,
  onAsk,
  onCancel,
  onConfirm,
}: {
  row: RuleRow;
  confirming: boolean;
  onAsk: () => void;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  return (
    <li className="srx-rules__row">
      <span className={`srx-rules__dec srx-rules__dec--${row.decision}`}>{t(`rules.decision.${row.decision}`)}</span>
      <code className="srx-rules__pat">{row.pattern}</code>
      {row.deviceName !== null && <span className="srx-rules__dev">{row.deviceName}</span>}
      <span className="srx-rules__gap" />
      {confirming ? (
        <>
          <button type="button" className="srx-rules__yes" aria-label={t("rules.confirm", { pattern: row.pattern })} onClick={onConfirm}>
            {t("rules.confirmShort")}
          </button>
          <button type="button" className="srx-rules__no" onClick={onCancel}>
            {t("rules.cancel")}
          </button>
        </>
      ) : (
        <button
          type="button"
          className="srx-rules__del"
          aria-label={t("rules.delete", { pattern: row.pattern })}
          title={t("rules.delete", { pattern: row.pattern })}
          onClick={onAsk}
        >
          <Icon name="trash" size={13} />
        </button>
      )}
    </li>
  );
}
