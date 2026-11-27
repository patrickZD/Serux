import { createContext, useContext, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ClickReply, Offer } from "./modeApi";

// The "run" button of one code block (T141, ADR-0042). It sends the id of the offer and nothing
// else: the backend keeps the command text.

export interface Offered {
  offers: readonly Offer[];
  run: (id: string) => Promise<ClickReply>;
}

/** What the answer being drawn offers; `null` where there are no buttons (not `observe`). */
export const OffersContext = createContext<Offered | null>(null);

/** The command a code block holds when it is one command line, as the backend cuts it out. */
export function commandOf(blockText: string): string | null {
  const lines = blockText
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l !== "");
  if (lines.length !== 1) {
    return null;
  }
  const line = lines[0] ?? "";
  return (line.startsWith("$ ") ? line.slice(2) : line).trim();
}

/** The button of one code block, or nothing when the backend offered no command for it. */
export function SuggestRun({ blockText }: { blockText: string }) {
  const offered = useContext(OffersContext);
  const command = commandOf(blockText);
  const offer = command === null ? undefined : offered?.offers.find((o) => o.command === command);
  if (offered === null || offer === undefined) {
    return null;
  }
  return <RunButton offer={offer} run={offered.run} />;
}

function RunButton({ offer, run }: { offer: Offer; run: (id: string) => Promise<ClickReply> }) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const used = !offer.open && offer.blocked === null;
  const reason = offer.blocked !== null ? t(`ai.suggest.blocked.${offer.blocked}`) : null;
  const click = async () => {
    setBusy(true);
    setNote(null);
    const reply = await run(offer.id);
    setBusy(false);
    // A "no" on the card needs no words: the person gave it.
    if (!reply.ok && reply.code !== "rejected") {
      setNote(t(`ai.suggest.failed.${reply.code}`, { defaultValue: t("ai.suggest.failed.unavailable") }));
    }
  };
  const label = used ? t("ai.suggest.done") : t("ai.suggest.run");
  return (
    <>
      {note !== null && (
        <span role="status" className="srx-md__sugnote">
          {note}
        </span>
      )}
      <button
        type="button"
        className="srx-md__run"
        disabled={busy || used || offer.blocked !== null}
        title={reason ?? undefined}
        aria-label={reason === null ? label : `${label}, ${reason}`}
        onClick={() => void click()}
      >
        {label}
      </button>
    </>
  );
}
