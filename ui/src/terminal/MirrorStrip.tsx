import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";

import { stateTone, type ActionState } from "../ai/actionStatus";
import type { ConversationStore } from "../ai/conversationStore";
import type { MirrorApi } from "./mirrorApi";
import { mirrorTurnsOf, summaryOf, type MirrorRow, type MirrorTurn } from "./mirrorRows";
import { TailBuffer } from "./tailLines";

export interface MirrorStripProps {
  /** The connection id of the SSH tab. */
  connectionId: string;
  store: ConversationStore;
  api: MirrorApi;
  /** The same command as the sidebar's stop (`ai.stop`, RL-05). */
  onStop: () => void;
  /** Tells the panel whether a command runs or waits, so it can open itself. */
  onActive?: (active: boolean) => void;
  /** Show this call: open its turn and scroll to its row. A new `nonce` asks again (DESIGN.md 3.6.4). */
  reveal?: Reveal | null;
}

export interface Reveal {
  callId: string;
  nonce: number;
}

/** The text of a running row lives in the DOM only: frames write it, React never sees it. */
function useTails(connectionId: string, api: MirrorApi) {
  const buffers = useRef(new Map<string, TailBuffer>());
  const nodes = useRef(new Map<string, HTMLElement>());
  const dirty = useRef(new Set<string>());
  const frame = useRef<number | null>(null);
  const paint = useCallback(() => {
    frame.current = null;
    for (const callId of dirty.current) {
      const node = nodes.current.get(callId);
      if (node !== undefined) {
        node.textContent = buffers.current.get(callId)?.lines().join("\n") ?? "";
      }
    }
    dirty.current.clear();
  }, []);

  useEffect(() => {
    let live = true;
    let off: (() => void) | null = null;
    void api
      .onOutput((event) => {
        if (event.connectionId !== connectionId || event.callId === "") {
          return;
        }
        let buffer = buffers.current.get(event.callId);
        if (buffer === undefined) {
          buffer = new TailBuffer();
          buffers.current.set(event.callId, buffer);
        }
        buffer.push(event.text);
        dirty.current.add(event.callId);
        if (frame.current === null) {
          frame.current = requestAnimationFrame(paint);
        }
      })
      .then((unlisten) => {
        if (live) {
          off = unlisten;
        } else {
          unlisten();
        }
      });
    return () => {
      live = false;
      off?.();
      if (frame.current !== null) {
        cancelAnimationFrame(frame.current);
        frame.current = null;
      }
    };
  }, [api, connectionId, paint]);

  /** A callback ref: a row that appears is drawn from what the buffer already has. */
  const attach = useCallback((callId: string) => {
    return (node: HTMLElement | null) => {
      if (node === null) {
        nodes.current.delete(callId);
        return;
      }
      nodes.current.set(callId, node);
      node.textContent = buffers.current.get(callId)?.lines().join("\n") ?? "";
    };
  }, []);

  return { attach };
}

function seconds(ms: number): number {
  return Math.round(ms / 100) / 10;
}

function RowView({ row, tail, waiting }: { row: MirrorRow; tail: ((n: HTMLElement | null) => void) | null; waiting: boolean }) {
  const { t } = useTranslation();
  return (
    <li className="srx-mirror__row" data-call={row.callId}>
      <div className="srx-mirror__line">
        <span className={`srx-mirror__state srx-mirror__state--${stateTone(row.state)}`}>{t(`ai.action.state.${row.state}`)}</span>
        <code className="srx-mirror__cmd">{row.command}</code>
        {row.durationMs !== null && <span className="srx-mirror__time">{t("mirror.seconds", { value: seconds(row.durationMs) })}</span>}
      </div>
      {waiting && <p className="srx-mirror__wait">{t("mirror.waiting")}</p>}
      {tail !== null && !waiting && <pre className="srx-mirror__tail" ref={tail} />}
    </li>
  );
}

function TurnView({ turn, attach, awaiting, reveal }: { turn: MirrorTurn; attach: (id: string) => (n: HTMLElement | null) => void; awaiting: ReadonlySet<string>; reveal: Reveal | null }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const holds = reveal !== null && turn.rows.some((row) => row.callId === reveal.callId);
  // A finished turn is a summary line; showing one of its calls opens it first.
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (holds) setOpen(true);
  }, [holds, reveal?.nonce]);
  // Once the row is drawn, bring it into view (optional call: jsdom has none).
  useEffect(() => {
    if (holds && reveal !== null && (open || !turn.done)) {
      box.current?.querySelector(`[data-call="${CSS.escape(reveal.callId)}"]`)?.scrollIntoView?.({ block: "nearest" });
    }
  }, [holds, open, reveal, turn.done]);
  const summary = useMemo(() => summaryOf(turn.rows), [turn.rows]);
  if (!turn.done) {
    return (
      <div ref={box}>
        <ul className="srx-mirror__rows">
          {turn.rows.map((row) => (
            <RowView key={row.callId} row={row} tail={row.state === "running" ? attach(row.callId) : null} waiting={awaiting.has(row.callId)} />
          ))}
        </ul>
      </div>
    );
  }
  const parts = (Object.entries(summary.counts) as Array<[ActionState, number]>).map(([state, n]) => `${n} ${t(`ai.action.state.${state}`)}`);
  return (
    <div className="srx-mirror__turn" ref={box}>
      <button type="button" className="srx-mirror__sum" aria-expanded={open} aria-label={open ? t("mirror.closeTurn") : t("mirror.openTurn")} onClick={() => setOpen(!open)}>
        <span>{t("mirror.summary", { total: summary.total })}</span>
        <span className="srx-mirror__parts">{parts.join(" · ")}</span>
      </button>
      {open && (
        <ul className="srx-mirror__rows">
          {turn.rows.map((row) => (
            <RowView key={row.callId} row={row} tail={null} waiting={false} />
          ))}
        </ul>
      )}
    </div>
  );
}

/** The AI page of the bottom panel: the exec actions of one SSH tab (DESIGN.md 3.1.20, AC-212). */
export function MirrorStrip({ connectionId, store, api, onStop, onActive, reveal }: MirrorStripProps) {
  const { t } = useTranslation();
  const view = useSyncExternalStore(store.subscribe, () => store.get(connectionId));
  const { attach } = useTails(connectionId, api);
  const chat = view.chat;
  const live = chat !== null && chat.phase !== "idle";
  const awaiting = useMemo(() => new Set(view.approvals.map((card) => card.callId)) as ReadonlySet<string>, [view.approvals]);
  const turns = useMemo(
    () => (chat === null ? [] : mirrorTurnsOf(chat.items, { connection: connectionId, live, awaiting })),
    [chat, connectionId, live, awaiting],
  );
  const busy = turns.some((turn) => turn.rows.some((row) => row.state === "running" || row.state === "awaiting_approval"));
  useEffect(() => {
    onActive?.(busy);
  }, [busy, onActive]);

  if (turns.length === 0) {
    return null;
  }
  return (
    <div className="srx-mirror">
      {busy && (
        <button type="button" className="srx-mirror__stop" onClick={onStop}>
          {t("ai.currentTask.stop")}
        </button>
      )}
      {turns.map((turn) => (
        <TurnView key={turn.id} turn={turn} attach={attach} awaiting={awaiting} reveal={reveal ?? null} />
      ))}
    </div>
  );
}
