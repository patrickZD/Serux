import { memo, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Item, WebAnswer } from "./api";
import { headAndTail } from "./SendPreview";
import { parseToolSummary, toolConnection } from "./toolSummary";
import { isWebTool } from "./webTool";
import { WebToolCard } from "./WebToolCard";

type ToolItem = Extract<Item, { kind: "tool_call" }>;

/**
 * One tool call: the tool, the connection, how much it read, its state. A
 * finished call opens to show what went back to the model, as the backend
 * redacted it. The text is a text node, never markup (RL-15); a long result
 * shows its start and end and says so. The card is neutral: reading is not a
 * risk, so no risk color is used.
 */
export const ToolCard = memo(function ToolCard({
  item,
  onAnswerWeb,
}: {
  item: ToolItem;
  onAnswerWeb?: (callId: string, answer: WebAnswer) => void;
}) {
  if (isWebTool(item.name)) {
    return <WebToolCard item={item} onAnswer={onAnswerWeb ?? (() => {})} />;
  }
  return <ReadToolCard item={item} />;
});

function ReadToolCard({ item }: { item: ToolItem }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const bodyId = useId();
  const connection = toolConnection(item.input);
  const count = item.state === "done" ? parseToolSummary(item.summary) : null;
  const result = item.result ?? "";
  const canOpen = result !== "";
  const shown = open && canOpen ? headAndTail(result) : null;
  return (
    <div className={`srx-ai__tool srx-ai__tool--${item.state}`} data-item={item.itemId}>
      <div className="srx-ai__tool-row">
        <span className="srx-ai__tool-name">{item.name}</span>
        {connection !== null && <span className="srx-ai__tool-conn">{connection}</span>}
        {count !== null && (
          <span className="srx-ai__tool-count">
            {t(`ai.tool.count.${count.unit}`, { count: count.count })}
            {count.cut && ` ${t("ai.tool.cut")}`}
          </span>
        )}
        <span className="srx-ai__tool-state">{t(`ai.tool.${item.state}`)}</span>
        {canOpen && (
          <button
            type="button"
            className="srx-ai__tool-toggle"
            aria-expanded={open}
            aria-controls={bodyId}
            onClick={() => setOpen((v) => !v)}
          >
            {t(open ? "ai.tool.collapse" : "ai.tool.expand")}
          </button>
        )}
      </div>
      {shown !== null && (
        <div id={bodyId}>
          {shown.cut && <p className="srx-ai__hint">{t("ai.tool.longCut")}</p>}
          <pre className="srx-ai__tool-body">{shown.shown}</pre>
        </div>
      )}
    </div>
  );
}
