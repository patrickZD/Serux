import { useTranslation } from "react-i18next";

import { actionDetail, type ActionState } from "./actionStatus";
import type { Item } from "./api";
import { headAndTail } from "./headAndTail";

type ToolItem = Extract<Item, { kind: "tool_call" }>;

/** The reason as words; a reason this window does not know is shown as the backend wrote it. */
function reasonText(t: (key: string) => string, reason: string): string {
  const known = ["write_failed", "link_closed", "no_prompt_after_interrupt", "output_limit", "timeout", "taken_over", "reboot_detected"];
  return known.includes(reason) ? t(`ai.action.reasons.${reason}`) : reason;
}

/**
 * What an opened action row shows (DESIGN.md 3.6.1, T140): the command as
 * approved, the level and where the decision came from, the exit code and time,
 * and the start and end of the output. All of it is text (RL-15). A command that
 * was not sent has no figures, only what went back to the model.
 */
export function ActionBody({ item, id, state }: { item: ToolItem; id: string; state: ActionState }) {
  const { t } = useTranslation();
  const d = actionDetail(item);
  const ran = d.durationMs !== null;
  const shown = headAndTail(d.output ?? item.result ?? "");
  return (
    <div id={id} className="srx-ai__stp-body srx-ai__stp-act">
      <dl className="srx-ai__stp-kv">
        {d.command !== "" && (
          <>
            <dt>{t("ai.approval.command")}</dt>
            <dd>
              <code>{d.command}</code>
            </dd>
          </>
        )}
        {d.risk !== null && (
          <>
            <dt>{t("ai.approval.risk")}</dt>
            <dd>{d.risk}</dd>
          </>
        )}
        {d.decision !== null && (
          <>
            <dt>{t("ai.action.decision")}</dt>
            <dd>{d.decision}</dd>
          </>
        )}
        {d.reason !== null && (
          <>
            <dt>{t("ai.action.reason")}</dt>
            <dd>{reasonText(t, d.reason)}</dd>
          </>
        )}
        {ran && d.expectsExit && (
          <>
            <dt>{t("ai.action.exit")}</dt>
            <dd>{d.exitCode === null ? t("ai.action.noExit") : d.exitCode}</dd>
          </>
        )}
        {ran && (
          <>
            <dt>{t("ai.action.time")}</dt>
            <dd>{`${d.durationMs} ms`}</dd>
          </>
        )}
      </dl>
      {state !== "running" && shown.shown !== "" && (
        <>
          {shown.cut && <p className="srx-ai__hint">{t("ai.tool.longCut")}</p>}
          <pre>{shown.shown}</pre>
        </>
      )}
    </div>
  );
}
