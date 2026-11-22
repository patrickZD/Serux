import {
  DEFAULT_DISPLAY,
  DEFAULT_LINE,
  DEFAULT_SEND_OPTIONS,
  asOpenFailure,
  failureWords,
  type LastSerial,
  type PortView,
  type SerialSessionForm,
} from "../serial/api";

export interface ReopenDeps {
  listPorts: () => Promise<PortView[]>;
  lastSerial: (deviceId: string) => Promise<LastSerial | null>;
  /** Closes the old connection in the backend; the tab stays. */
  closeSession: (connectionId: string) => Promise<void>;
  /** Opens the connection and takes over its tab. Rejects with an open failure. */
  open: (form: SerialSessionForm) => Promise<void>;
}

/** What `reopenSerial` needs to know about the tab. `target` is the port name. */
export interface EndedSerialTab {
  connectionId: string;
  deviceId: string;
  name: string;
  target: string;
}

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/**
 * Reopen a disconnected serial tab on its saved port and line, under the same
 * connection name (DESIGN.md 3.1.18). There is no backend command for it: the
 * line comes from the device's latest session record, the same source as
 * F-SER-11. It does not guess: a record of another port is not used.
 *
 * Resolves with a sentence for the person when it did not work, or null. Nothing
 * is closed until the port is known to be listed and the line is known, so a
 * refusal leaves the tab as it was. The backend's `message` is never returned.
 */
export async function reopenSerial(
  tab: EndedSerialTab,
  deps: ReopenDeps,
  t: (key: string) => string,
): Promise<string | null> {
  const ports = await deps.listPorts().catch(() => null);
  if (ports === null) {
    return failureWords("other", t);
  }
  if (!ports.some((p) => same(p.name, tab.target))) {
    return failureWords("portGone", t);
  }
  const saved = await deps.lastSerial(tab.deviceId).catch(() => null);
  if (saved === null || !same(saved.port, tab.target)) {
    return t("shell.ended.fail.paramsUnknown");
  }
  try {
    await deps.closeSession(tab.connectionId);
  } catch {
    return failureWords("other", t);
  }
  const { port, ...settings } = saved;
  try {
    await deps.open({
      deviceId: tab.deviceId,
      connectionName: tab.name,
      port,
      line: { ...DEFAULT_LINE, ...settings },
      display: DEFAULT_DISPLAY,
      send: DEFAULT_SEND_OPTIONS,
    });
  } catch (reason) {
    return failureWords(asOpenFailure(reason).kind, t);
  }
  return null;
}
