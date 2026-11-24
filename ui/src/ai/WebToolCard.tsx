import { memo, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Item, WebAnswer } from "./api";
import { headAndTail } from "./SendPreview";
import {
  fetchHost,
  parseFetchSummary,
  parseSearchSummary,
  searchHits,
  searchQuery,
  webErrorKey,
} from "./webTool";

type ToolItem = Extract<Item, { kind: "tool_call" }>;

/**
 * The question on a card that waits for the person (DESIGN.md 4.9.14): one
 * sentence naming the service or the domain, and its buttons. Every button is
 * its own `<button>`. After one is pressed they are off, so one answer cannot be
 * sent twice. The text is the service name or the domain only: no query, no address.
 */
function AskBar({
  item,
  onAnswer,
}: {
  item: ToolItem;
  onAnswer: (callId: string, answer: WebAnswer) => void;
}) {
  const { t } = useTranslation();
  const [sent, setSent] = useState(false);
  const ask = item.ask;
  if (ask === undefined) {
    return null;
  }
  const answer = (value: WebAnswer) => {
    setSent(true);
    onAnswer(item.callId, value);
  };
  const first = ask.kind === "first_use";
  const question = first
    ? t("ai.web.ask.firstUse", { name: ask.subject })
    : t("ai.web.ask.domain", { domain: ask.subject });
  return (
    <div className="srx-ai__ask" role="group" aria-label={question}>
      <p className="srx-ai__ask-q">{question}</p>
      <div className="srx-ai__ask-act">
        {first ? (
          <button type="button" className="srx-ai__act" disabled={sent} onClick={() => answer("allow")}>
            {t("ai.web.ask.allow")}
          </button>
        ) : (
          <>
            <button type="button" className="srx-ai__act" disabled={sent} onClick={() => answer("allow_once")}>
              {t("ai.web.ask.once")}
            </button>
            <button type="button" className="srx-ai__act" disabled={sent} onClick={() => answer("allow_domain")}>
              {t("ai.web.ask.always")}
            </button>
          </>
        )}
        <button type="button" className="srx-ai__act" disabled={sent} onClick={() => answer("deny")}>
          {t("ai.web.ask.deny")}
        </button>
      </div>
    </div>
  );
}

/** What stands in the title: the words searched for, or the site read. */
function useTitle(item: ToolItem): string {
  const { t } = useTranslation();
  if (item.name === "web_search") {
    return searchQuery(item.input) ?? t("ai.web.tool.search");
  }
  return fetchHost(item.input) ?? t("ai.web.tool.fetch");
}

function Figures({ item }: { item: ToolItem }) {
  const { t } = useTranslation();
  if (item.state !== "done") {
    return null;
  }
  if (item.name === "web_search") {
    const found = parseSearchSummary(item.summary);
    return found === null ? null : (
      <>
        {found.service !== null && <span className="srx-ai__tool-conn">{found.service}</span>}
        <span className="srx-ai__tool-count">
          {found.count === 0 ? t("ai.web.tool.noResults") : t("ai.web.tool.results", { count: found.count })}
        </span>
      </>
    );
  }
  const read = parseFetchSummary(item.summary);
  return read === null ? null : (
    <span className="srx-ai__tool-count">
      {t("ai.web.tool.chars", { count: read.count })}
      {read.cut && ` ${t("ai.web.tool.cut")}`}
    </span>
  );
}

/**
 * The card of `web_search` and `web_fetch` (DESIGN.md 4.9.14, mockup figures
 * 14 and 15). A search shows the words searched for, its state, the service and
 * how many results came back, then one line per result: "site · title". A read
 * shows the site and how much text came back. A call that waits shows its
 * question. Nothing here shows what was hidden before sending: only the audit
 * record has that. Everything from the web is a text node, never markup (RL-15).
 */
export const WebToolCard = memo(function WebToolCard({
  item,
  onAnswer,
}: {
  item: ToolItem;
  onAnswer: (callId: string, answer: WebAnswer) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const bodyId = useId();
  const title = useTitle(item);
  const result = item.result ?? "";
  const hits = item.name === "web_search" && item.state === "done" ? searchHits(result) : [];
  const shown = open && result !== "" ? headAndTail(result) : null;
  const asking = item.state === "asking";
  return (
    <div className={`srx-ai__tool srx-ai__tool--${item.state}`} data-item={item.itemId}>
      <div className="srx-ai__tool-row">
        <span className="srx-ai__tool-name">{title}</span>
        <Figures item={item} />
        <span className="srx-ai__tool-state">
          {asking ? t("ai.web.tool.asking") : t(`ai.tool.${item.state}`)}
        </span>
        {result !== "" && (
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
      {asking && <AskBar item={item} onAnswer={onAnswer} />}
      {item.state === "failed" && (
        <p className="srx-ai__hint" role="status">
          {t(`ai.web.error.${webErrorKey(item.summary, item.result)}`)}
        </p>
      )}
      {hits.length > 0 && (
        <ul className="srx-ai__web-hits">
          {hits.map((hit, i) => (
            <li key={`${i}-${hit.host}`}>
              {hit.host} · {hit.title}
            </li>
          ))}
        </ul>
      )}
      {shown !== null && (
        <div id={bodyId}>
          {shown.cut && <p className="srx-ai__hint">{t("ai.tool.longCut")}</p>}
          <pre className="srx-ai__tool-body">{shown.shown}</pre>
        </div>
      )}
    </div>
  );
});
