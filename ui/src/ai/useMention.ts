import { useCallback, useEffect, useState, type KeyboardEvent } from "react";

import type { ExportSession } from "../export/api";
import {
  mentionAt,
  quoteRange,
  quoteRecent,
  RECENT_PRESETS,
  type MentionApi,
  type MentionFailure,
  type MentionResult,
  type MentionTrigger,
} from "./mention";
import type { ReferenceCard } from "./references";

/** One row of the `@` menu. `label` is already translated by the caller. */
export interface MentionOption {
  id: string;
  kind: "connection" | "recent" | "range" | "link" | "unlink";
  /** The number of lines of a `recent` row. */
  lines?: number;
  /** The text of a `connection` row. */
  name?: string;
  /** A `connection` row whose tab is gone: its record can still be quoted. */
  closed?: boolean;
  /** A `connection` row already linked to the chat (ADR-0069). */
  linked?: boolean;
  /** A `link` row that cannot be picked: the chat has the most links already. */
  disabled?: boolean;
}

/** What the `@` menu needs to link another tab to the chat (ADR-0069); absent: no linking. */
export interface LinkInfo {
  /** The open serial and SSH tabs other than the chat's own. */
  candidates: readonly { id: string; name: string }[];
  linked: readonly string[];
  max: number;
  link: (id: string) => Promise<boolean>;
  unlink: (id: string) => Promise<boolean>;
}

type Stage = { step: "connection" } | { step: "how"; connection: string } | { step: "time"; connection: string };

/** What the menu is showing: why there is nothing to pick, a list, or the time form. */
export type MentionView =
  | { kind: "closed" }
  | { kind: "note"; note: "noDevice" | "noRecord" | "loading" }
  | { kind: "list"; options: readonly MentionOption[]; active: number; error: MentionFailure | null }
  | { kind: "time"; error: MentionFailure | null; busy: boolean };

type Sessions = { state: "loading" } | { state: "ready"; session: ExportSession | null };

/** The device's open session, which holds the connections the person may quote. */
function useSession(api: MentionApi, device: string | null, open: boolean): Sessions {
  const [found, setFound] = useState<Sessions>({ state: "loading" });
  useEffect(() => {
    if (!open || device === null) {
      return;
    }
    let alive = true;
    setFound({ state: "loading" });
    api
      .list()
      .then((all) => alive && setFound({ state: "ready", session: all.find((s) => s.deviceId === device && s.inUse) ?? null }))
      .catch(() => alive && setFound({ state: "ready", session: null }));
    return () => {
      alive = false;
    };
  }, [api, device, open]);
  return found;
}

function optionsOf(
  stage: Stage,
  session: ExportSession | null,
  query: string,
  isOpen: (id: string) => boolean,
  links?: LinkInfo,
): MentionOption[] {
  const own = session?.connections ?? [];
  if (stage.step === "connection") {
    const word = query.toLowerCase();
    // A session keeps a row for every connection it opened, so a reconnected tab appears twice.
    // The open ones go first; the closed ones stay, since their record is still worth quoting.
    const rows = own
      .filter((c) => c.displayName.toLowerCase().includes(word) || c.id.toLowerCase().includes(word))
      .map((c) => ({ id: c.id, kind: "connection" as const, name: c.displayName, closed: !isOpen(c.id) }));
    // Tabs of other devices have no record to quote here; they can only be linked (ADR-0069).
    const foreign = (links?.candidates ?? [])
      .filter((c) => !own.some((o) => o.id === c.id) && c.name.toLowerCase().includes(word))
      .map((c) => ({ id: c.id, kind: "connection" as const, name: c.name, closed: false }));
    const all = [...rows.filter((r) => !r.closed), ...foreign, ...rows.filter((r) => r.closed)];
    return all.map((r) => ({ ...r, linked: links?.linked.includes(r.id) === true }));
  }
  const canLink = links?.candidates.some((c) => c.id === stage.connection) === true;
  const linkRows: MentionOption[] = !canLink
    ? []
    : links?.linked.includes(stage.connection) === true
      ? [{ id: "unlink", kind: "unlink" }]
      : [{ id: "link", kind: "link", disabled: (links?.linked.length ?? 0) >= (links?.max ?? 0) }];
  if (!own.some((c) => c.id === stage.connection)) {
    return linkRows;
  }
  const recent = RECENT_PRESETS.map((n) => ({ id: `recent-${n}`, kind: "recent" as const, lines: n }));
  return [...recent, { id: "range", kind: "range" as const }, ...linkRows];
}

/**
 * The `@` menu of the chat box. The box keeps the focus, so keys arrive through
 * `handleKey`. Choosing a connection and then a size or a time range makes a
 * reference card; `onCard` gets it with the `@` word to take out of the draft.
 */
export function useMention(o: {
  api: MentionApi;
  device: string | null;
  draft: string;
  cursor: number;
  /** Off while another menu owns the box. */
  enabled: boolean;
  onCard: (card: ReferenceCard, trigger: MentionTrigger) => void;
  /** Whether a connection still has its tab; absent means every one does. */
  isOpen?: (connection: string) => boolean;
  /** The tabs that may be linked to the chat, and the links so far (ADR-0069). */
  links?: LinkInfo;
  /** A link changed: the `@` word is taken out of the draft. */
  onLinked?: (trigger: MentionTrigger) => void;
}) {
  const { api, device, draft, cursor, enabled, onCard, isOpen = () => true, links, onLinked } = o;
  const [stage, setStage] = useState<Stage>({ step: "connection" });
  const [active, setActive] = useState(0);
  const [closedOn, setClosedOn] = useState<string | null>(null);
  const [error, setError] = useState<MentionFailure | null>(null);
  const [busy, setBusy] = useState(false);
  const trigger = enabled ? mentionAt(draft, cursor) : null;
  const open = trigger !== null && closedOn !== draft;
  const sessions = useSession(api, device, open);

  const none = trigger === null;
  useEffect(() => {
    if (none) {
      setStage({ step: "connection" });
      setActive(0);
      setError(null);
    }
  }, [none]);

  const session = sessions.state === "ready" ? sessions.session : null;
  const options = optionsOf(stage, session, stage.step === "connection" ? (trigger?.query ?? "") : "", isOpen, links);
  const at = Math.min(active, Math.max(options.length - 1, 0));
  const current: MentionOption | undefined = options[at];

  const finish = useCallback(
    (result: MentionResult) => {
      setBusy(false);
      if (result.ok && trigger !== null) {
        setError(null);
        setStage({ step: "connection" });
        onCard(result.card, trigger);
      } else if (!result.ok) {
        setError(result.reason);
      }
    },
    [onCard, trigger],
  );

  const pick = (option: MentionOption) => {
    setError(null);
    setActive(0);
    if (option.kind === "connection") {
      setStage({ step: "how", connection: option.id });
    } else if (option.kind === "link" || option.kind === "unlink") {
      linkPick(option);
    } else if (stage.step === "how" && session !== null && option.kind === "range") {
      setStage({ step: "time", connection: stage.connection });
    } else if (stage.step === "how" && session !== null && option.lines !== undefined) {
      setBusy(true);
      void quoteRecent(api, session, stage.connection, option.lines).then(finish);
    }
  };

  /** Link or unlink the connection of the second level; the `@` word goes out of the draft. */
  const linkPick = (option: MentionOption) => {
    if (stage.step !== "how" || links === undefined || trigger === null || option.disabled === true) {
      return;
    }
    const act = option.kind === "link" ? links.link : links.unlink;
    setBusy(true);
    void act(stage.connection).then((done) => {
      setBusy(false);
      if (done) {
        setError(null);
        setStage({ step: "connection" });
        onLinked?.(trigger);
      } else {
        setError("link_failed");
      }
    });
  };

  const quoteTimes = (from: string, to: string) => {
    if (stage.step !== "time" || session === null) {
      return;
    }
    setBusy(true);
    // `datetime-local` text is in this computer's time zone, which is what `Date` reads.
    void quoteRange(api, session, stage.connection, new Date(from).getTime(), new Date(to).getTime()).then(finish);
  };

  const close = () => setClosedOn(draft);

  const handleKey = (e: KeyboardEvent<HTMLTextAreaElement>): boolean => {
    if (!open) {
      return false;
    }
    if (e.key === "Escape") {
      // The menu closes first; the panel's own Esc (stop the turn) must not also fire.
      e.preventDefault();
      e.stopPropagation();
      close();
      return true;
    }
    if (stage.step === "time" || options.length === 0 || sessions.state !== "ready") {
      return false;
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const step = e.key === "ArrowDown" ? 1 : -1;
      setActive((at + step + options.length) % options.length);
      return true;
    }
    if (e.key === "Enter" && !e.nativeEvent.isComposing && current !== undefined) {
      e.preventDefault();
      pick(current);
      return true;
    }
    return false;
  };

  return { trigger, open, view: viewOf(), current, handleKey, pick, quoteTimes, close, session };

  function viewOf(): MentionView {
    if (!open) {
      return { kind: "closed" };
    }
    if (device === null) {
      return { kind: "note", note: "noDevice" };
    }
    if (sessions.state === "loading") {
      return { kind: "note", note: "loading" };
    }
    if ((session === null || session.connections.length === 0) && (links?.candidates.length ?? 0) === 0) {
      return { kind: "note", note: "noRecord" };
    }
    if (stage.step === "time") {
      return { kind: "time", error, busy };
    }
    return { kind: "list", options, active: at, error };
  }
}
