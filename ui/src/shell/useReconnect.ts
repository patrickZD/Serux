import { useCallback, useRef, useState } from "react";

/**
 * Which disconnected tabs are reconnecting now, and why the last try failed
 * (DESIGN.md 3.1.18). The state is here, above the panel, because the button
 * and the R key do the same thing and must share one "already running" guard:
 * a state check alone would let two key presses in one tick both dial.
 *
 * `reconnect` resolves with a sentence for the person when it did not work, or
 * null when it worked or the person cancelled a question.
 */
export function useReconnect(reconnect: (connectionId: string) => Promise<string | null>) {
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  const [failures, setFailures] = useState<Readonly<Record<string, string>>>({});
  const running = useRef(new Set<string>());
  const doReconnect = useRef(reconnect);
  doReconnect.current = reconnect;

  const run = useCallback((connectionId: string) => {
    if (running.current.has(connectionId)) {
      return;
    }
    running.current.add(connectionId);
    setBusy(new Set(running.current));
    setFailures((f) => {
      const rest = { ...f };
      delete rest[connectionId];
      return rest;
    });
    doReconnect
      .current(connectionId)
      .then((failure) => {
        if (failure !== null) {
          setFailures((f) => ({ ...f, [connectionId]: failure }));
        }
      })
      .catch(() => {
        // A reconnect that threw something unexpected is reported by the caller's
        // wording, not here; the button must come back either way.
      })
      .finally(() => {
        running.current.delete(connectionId);
        setBusy(new Set(running.current));
      });
  }, []);

  return { busy, failures, run };
}
