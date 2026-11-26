import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { leaseApi, type LeaseApi, type LeaseView } from "./lease";

/** How long the "key not sent" notice stays. */
const NOTICE_MS = 3000;

/** The lease of one connection, kept in step with the backend. */
export function useLease(connectionId: string, api: LeaseApi) {
  const [lease, setLease] = useState<{ view: LeaseView; seenAt: number } | null>(null);
  const [rejected, setRejected] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const apiRef = useRef(api);
  apiRef.current = api;

  useEffect(() => {
    let alive = true;
    const stops: Array<() => void> = [];
    const keep = (unlisten: () => void) => (alive ? stops.push(unlisten) : unlisten());
    const show = (view: LeaseView | null) =>
      setLease(view === null || view.holder === "user" ? null : { view, seenAt: Date.now() });
    // A backend that cannot be asked leaves the banner hidden; it never throws here.
    const ignore = () => undefined;
    void apiRef.current
      .get(connectionId)
      .then((view) => alive && show(view))
      .catch(ignore);
    void apiRef.current
      .onChanged((e) => alive && e.connectionId === connectionId && show(e.lease))
      .then(keep)
      .catch(ignore);
    void apiRef.current
      .onRejected((e) => alive && e.connectionId === connectionId && setRejected(true))
      .then(keep)
      .catch(ignore);
    return () => {
      alive = false;
      stops.forEach((stop) => stop());
    };
  }, [connectionId]);

  // The notice goes by itself, and each new refused key keeps it a little longer.
  useEffect(() => {
    if (!rejected) {
      return undefined;
    }
    const timer = setTimeout(() => setRejected(false), NOTICE_MS);
    return () => clearTimeout(timer);
  }, [rejected]);

  // The elapsed time moves while an action runs.
  const running = lease?.view.holder === "ai_action";
  useEffect(() => {
    if (!running) {
      return undefined;
    }
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running]);

  return { lease, rejected, now };
}

/**
 * The strip above the terminal while an AI action holds the connection: what it
 * runs, for how long, and the way to take the connection back (DESIGN.md 3.3).
 * The person's keys are not sent meanwhile, and a key says so instead of vanishing.
 */
export function LeaseBanner({
  connectionId,
  api = leaseApi,
  onTakeover,
}: {
  connectionId: string;
  api?: LeaseApi;
  /** Called with the function that takes over, so the hotkey can use it too. */
  onTakeover?: (takeover: (() => void) | null) => void;
}) {
  const { t } = useTranslation();
  const { lease, rejected, now } = useLease(connectionId, api);
  const holder = lease?.view.holder;

  const takeOver = (sendInterrupt: boolean) => {
    void api.takeover(connectionId, sendInterrupt);
  };
  const takeOverRef = useRef(takeOver);
  takeOverRef.current = takeOver;
  useEffect(() => {
    onTakeover?.(holder === "ai_action" ? () => takeOverRef.current(false) : null);
    return () => onTakeover?.(null);
  }, [holder, onTakeover]);

  if (lease === null) {
    return null;
  }
  if (lease.view.holder === "system") {
    return (
      <div role="status" className="srx-lease">
        <span className="srx-lease__text">{t("terminal.lease.stopping")}</span>
      </div>
    );
  }
  // `now` can be older than the moment the lease arrived (it is read once at mount),
  // so the time since then is never negative.
  const sinceSeen = Math.max(0, now - lease.seenAt);
  const seconds = Math.floor(((lease.view.elapsedMs ?? 0) + sinceSeen) / 1000);
  return (
    <div role="status" className="srx-lease">
      <span className="srx-lease__text">
        {t("terminal.lease.running")}
        <code className="srx-lease__cmd">{lease.view.command ?? ""}</code>
        {t("terminal.lease.elapsed", { seconds })}
      </span>
      {rejected && (
        <span className="srx-lease__notice">{t("terminal.lease.keyNotSent")}</span>
      )}
      <button type="button" className="srx-lease__btn" onClick={() => takeOver(false)}>
        {t("terminal.lease.takeover")}
      </button>
      <button type="button" className="srx-lease__btn" onClick={() => takeOver(true)}>
        {t("terminal.lease.takeoverInterrupt")}
      </button>
    </div>
  );
}
