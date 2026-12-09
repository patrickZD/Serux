import "../theme/dialog.css";
import "./serial.css";

import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Catalog, TagView } from "../device/api";
import { TagPicker } from "../tags/TagPicker";
import { TagPill } from "../tags/TagPill";
import { Icon } from "../theme/Icon";
import { Select } from "../theme/Select";
import {
  BAUD_MAX,
  BAUD_MIN,
  COMMON_BAUDS,
  DEFAULT_DISPLAY,
  DEFAULT_LINE,
  DEFAULT_SEND_OPTIONS,
  asOpenFailure,
  failureWords,
  lastSerial,
  listPorts,
  portWords,
  type DataBits,
  type DisplayOptions,
  type FlowControl,
  type LastSerial,
  type LineParams,
  type Parity,
  type PortView,
  type SendOptionsValue,
  type SerialSessionForm,
  type StopBits,
} from "./api";
import {
  defaultConnectionName,
  hasFingerprint,
  validateConnectionName,
  type SavedConnection,
} from "./rules";
import { SendOptions } from "./SendOptions";
import { useDraggable } from "../theme/useDraggable";

const CUSTOM = "custom";

/** A whole number inside the accepted range, or null. Rejects "9600.5", "-1", "1e3". */
export function parseCustomBaud(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d+$/.test(trimmed)) {
    return null;
  }
  const value = Number(trimmed);
  return value >= BAUD_MIN && value <= BAUD_MAX ? value : null;
}

/**
 * New serial session (mockup figure 7, F-SER-02, F-SER-03, F-SER-10, F-SER-11).
 * Five groups: connection, serial port, serial settings, display, send.
 * The line parameters are checked here for a fast message and again by the
 * backend before the port opens. DTR and RTS start low, so opening a port never
 * resets a board. `connections` maps a device id to its saved serial connections.
 */
export function NewSerialDialog({
  catalog,
  connections,
  onSubmit,
  onCancel,
  onDisconnect,
  onTagsChange,
  openPorts,
  initialDeviceId,
  loadPorts = listPorts,
  loadLast = lastSerial,
  notice,
}: {
  catalog: Catalog;
  connections: Readonly<Record<string, readonly SavedConnection[]>>;
  onSubmit: (form: SerialSessionForm) => Promise<void>;
  onCancel: () => void;
  /**
   * Disconnects the serial connection that blocks this device (F-SER-10). Only
   * the user's click calls it: Serux never disconnects by itself. Without it
   * the notice still shows but offers no button.
   */
  onDisconnect?: (deviceId: string, connectionName: string) => Promise<void>;
  /**
   * Saves a new tag list for a device. Tags belong to the device, so changing
   * them here changes them everywhere. Without it the tags are shown, not edited.
   */
  onTagsChange?: (deviceId: string, tags: string[]) => Promise<void>;
  /** Port name to the name of the open connection that holds it, shown beside the port. Display only. */
  openPorts?: Readonly<Record<string, string>>;
  /** The device the dialog starts on, when it was opened from a device. Falls back to the first. */
  initialDeviceId?: string;
  /** Where the port list comes from. The default asks the system; the dev preview passes fixed data. */
  loadPorts?: () => Promise<PortView[]>;
  /** Where the device's last serial settings come from (F-SER-11). */
  loadLast?: (deviceId: string) => Promise<LastSerial | null>;
  /** Why the dialog opened by itself, for example when the last port is gone. */
  notice?: string;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLFormElement>();
  const [ports, setPorts] = useState<PortView[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [deviceId, setDeviceId] = useState(
    catalog.devices.find((d) => d.id === initialDeviceId)?.id ?? catalog.devices[0]?.id ?? "",
  );
  const [nameEdited, setNameEdited] = useState(false);
  const [name, setName] = useState("");
  const [line, setLine] = useState<LineParams>(DEFAULT_LINE);
  const [display, setDisplay] = useState<DisplayOptions>(DEFAULT_DISPLAY);
  const [send, setSend] = useState<SendOptionsValue>(DEFAULT_SEND_OPTIONS);
  const [baudChoice, setBaudChoice] = useState(String(DEFAULT_LINE.baudRate));
  const [customBaud, setCustomBaud] = useState("");
  const [busy, setBusy] = useState(false);
  const [picking, setPicking] = useState(false);
  // The tag picker gives the focus back here and leaves presses on it alone (DESIGN.md 3.7).
  const addTag = useRef<HTMLButtonElement>(null);
  const [error, setError] = useState<string | null>(null);

  // A connection name is unique among all open connections (F-SER-10): the id
  // is made from it. Several serial connections of one device are fine.
  const takenNames = useMemo(
    () => Object.values(connections).flatMap((list) => list.map((c) => c.name)),
    [connections],
  );
  const device = catalog.devices.find((d) => d.id === deviceId);
  const deviceTags: TagView[] = (device?.tags ?? [])
    .map((id) => catalog.tags.find((tag) => tag.id === id))
    .filter((tag): tag is TagView => tag !== undefined);

  // Offer the default name for the chosen device until the user types their own.
  useEffect(() => {
    if (!nameEdited) {
      setName(defaultConnectionName(deviceId, takenNames));
    }
  }, [deviceId, takenNames, nameEdited]);

  async function changeTags(next: string[]) {
    if (onTagsChange === undefined) {
      return;
    }
    try {
      await onTagsChange(deviceId, next);
      setError(null);
    } catch (reason: unknown) {
      setError(failureText(reason));
    }
  }

  const refresh = useCallback(() => {
    setError(null);
    loadPorts()
      .then((found) => {
        setPorts(found);
        // Keep the choice only while that port is still listed.
        setSelected((current) => (found.some((p) => p.name === current) ? current : null));
      })
      .catch((reason: unknown) => {
        setPorts([]);
        setError(failureText(reason));
      });
  }, [loadPorts]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const patch = (change: Partial<LineParams>) => setLine((current) => ({ ...current, ...change }));

  const changeFlow = (flowControl: FlowControl) => {
    // RTS/CTS owns the RTS line, so a hand-set level would be refused.
    patch(flowControl === "rtsCts" ? { flowControl, rtsOnOpen: false } : { flowControl });
  };

  const changeDevice = (id: string) => {
    setDeviceId(id);
    // A new device gets its own default name, unless the user already chose one.
  };

  // The device's last serial settings (F-SER-11). Applied once per device, when
  // both the port list and the settings are known, so a choice the person
  // makes meanwhile is not overwritten later.
  const [last, setLast] = useState<{ deviceId: string; settings: LastSerial | null } | null>(null);
  const appliedFor = useRef<string | null>(null);
  useEffect(() => {
    let alive = true;
    appliedFor.current = null;
    setLast(null);
    if (deviceId !== "") {
      loadLast(deviceId)
        // A failure here only means no preselection: the dialog works without it.
        .catch(() => null)
        .then((settings) => alive && setLast({ deviceId, settings }));
    }
    return () => {
      alive = false;
    };
  }, [deviceId, loadLast]);
  useEffect(() => {
    if (ports === null || last === null || last.deviceId !== deviceId || appliedFor.current === deviceId) {
      return;
    }
    appliedFor.current = deviceId;
    const s = last.settings;
    if (s === null) {
      return;
    }
    setSelected(ports.some((p) => p.name === s.port) ? s.port : null);
    setLine((current) => ({
      ...current,
      baudRate: s.baudRate,
      dataBits: s.dataBits,
      parity: s.parity,
      stopBits: s.stopBits,
      flowControl: s.flowControl,
      rtsOnOpen: s.flowControl === "rtsCts" ? false : current.rtsOnOpen,
    }));
    if (COMMON_BAUDS.includes(s.baudRate)) {
      setBaudChoice(String(s.baudRate));
    } else {
      setBaudChoice(CUSTOM);
      setCustomBaud(String(s.baudRate));
    }
  }, [ports, last, deviceId]);

  const selectedPort = ports?.find((p) => p.name === selected);
  // The port the last open found taken, and by which of our connections, if one.
  const [portTaken, setPortTaken] = useState<{ port: string; by: string | null } | null>(null);
  useEffect(() => setPortTaken(null), [selected]);

  const nameProblem = (): string | null => {
    const problem = validateConnectionName(name, takenNames);
    if (problem === null) {
      return null;
    }
    return t(`serial.name.${problem}`);
  };

  /** Words for a failed call. Never the backend's own text: only its `kind` is used. */
  const failureText = (reason: unknown): string => {
    const f = asOpenFailure(reason);
    if (f.kind === "nameTaken") {
      return t("serial.name.taken");
    }
    return failureWords(f.kind, t);
  };

  // Why Open cannot be pressed yet. `submit` still checks everything: this only
  // keeps the button off until the two required choices exist (mockup figure 7).
  const openBlocked: string | null =
    device === undefined ? t("serial.chooseDevice") : selected === null ? t("serial.choosePort") : null;

  // `portName` is a port chosen by double-click, which cannot wait for the
  // state of the click that came first.
  const submit = (event?: React.FormEvent, portName?: string) => {
    event?.preventDefault();
    const port = portName ?? selected;
    if (busy) {
      return;
    }
    if (device === undefined) {
      setError(t("serial.chooseDevice"));
      return;
    }
    const problem = nameProblem();
    if (problem !== null) {
      setError(problem);
      return;
    }
    if (port === null) {
      setError(t("serial.choosePort"));
      return;
    }
    let baudRate = line.baudRate;
    if (baudChoice === CUSTOM) {
      const parsed = parseCustomBaud(customBaud);
      if (parsed === null) {
        setError(t("serial.baudRange", { min: BAUD_MIN, max: BAUD_MAX }));
        return;
      }
      baudRate = parsed;
    }
    setError(null);
    setBusy(true);
    onSubmit({
      deviceId: device.id,
      connectionName: name.trim(),
      port,
      line: { ...line, baudRate },
      display,
      send,
    })
      .catch((reason: unknown) => {
        const f = asOpenFailure(reason);
        if (f.kind === "portInUse") {
          setPortTaken({ port, by: f.blockedBy });
          return;
        }
        setError(failureText(reason));
      })
      .finally(() => setBusy(false));
  };

  // Close the connection that holds the port, then open again: one click for
  // "move this port to the device I am setting up now".
  async function takeOver(connectionName: string) {
    if (onDisconnect === undefined) {
      return;
    }
    setBusy(true);
    try {
      await onDisconnect(deviceId, connectionName);
    } catch (reason: unknown) {
      setError(failureText(reason));
      setBusy(false);
      return;
    }
    setBusy(false);
    setPortTaken(null);
    submit();
  }

  return (
    <div className="srx-dialog-backdrop">
      <form
        className="srx-nf"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onSubmit={submit}
        noValidate
        aria-labelledby={`${ids}-title`}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name="serial" size={16} />
          <h2 id={`${ids}-title`}>{t("serial.title")}</h2>
          <button type="button" className="srx-nf__x" aria-label={t("app.close")} onClick={onCancel}>
            <Icon name="close" size={14} />
          </button>
        </div>

        <div className="srx-nf__bd">
          {notice !== undefined && notice !== "" && <p className="srx-nf__hint">{notice}</p>}
          <fieldset className="srx-nf__group" aria-labelledby={`${ids}-g-conn`}>
            <h3 className="srx-nf__st" id={`${ids}-g-conn`}>
              {t("serial.groupConnection")}
            </h3>
            <div className="srx-nf__g">
              <label className="srx-nf__lb" htmlFor={`${ids}-device`}>
                {t("serial.device")}
              </label>
              <Select
                id={`${ids}-device`}
                value={deviceId}
                onChange={(e) => changeDevice(e.target.value)}
              >
                {catalog.devices.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name}
                  </option>
                ))}
              </Select>

              <label className="srx-nf__lb" htmlFor={`${ids}-name`}>
                {t("serial.connectionName")}
              </label>
              <input
                id={`${ids}-name`}
                type="text"
                value={name}
                onChange={(e) => {
                  setNameEdited(true);
                  setName(e.target.value);
                }}
              />

              <span className="srx-nf__lb">{t("serial.tags")}</span>
              <div className="srx-nf__span">
                {deviceTags.map((tag) => (
                  <TagPill
                    key={tag.id}
                    tag={tag}
                    onRemove={
                      onTagsChange === undefined
                        ? undefined
                        : (removed) => void changeTags(deviceTags.filter((x) => x.id !== removed).map((x) => x.id))
                    }
                  />
                ))}
                {onTagsChange !== undefined && device !== undefined && (
                  <button type="button" ref={addTag} className="srx-nf__add" onClick={() => setPicking(!picking)}>
                    + {t("device.addTag")}
                  </button>
                )}
              </div>
              {picking && onTagsChange !== undefined && (
                <div className="srx-nf__picker srx-nf__span">
                  <TagPicker
                    exclude={deviceTags.map((x) => x.id)}
                    anchor={addTag}
                    onClose={() => setPicking(false)}
                    onPick={(id) => {
                      setPicking(false);
                      void changeTags([...deviceTags.map((x) => x.id), id]);
                    }}
                  />
                </div>
              )}
            </div>
          </fieldset>

          <fieldset className="srx-nf__group" aria-labelledby={`${ids}-g-port`}>
            <div className="srx-nf__st">
              <h3 id={`${ids}-g-port`}>{t("serial.groupPort")}</h3>
              <button type="button" className="srx-nf__act" onClick={refresh}>
                {t("serial.refresh")}
              </button>
            </div>
            {ports !== null && ports.length === 0 && (
              <p className="srx-nf__hint">{t("serial.noPorts")}</p>
            )}
            <div className="srx-nf__ports" role="group" aria-label={t("serial.groupPort")}>
              <div className="srx-nf__port srx-nf__port--head" aria-hidden="true">
                <span>{t("serial.colPort")}</span>
                <span>{t("serial.colDescription")}</span>
              </div>
              {(ports ?? []).map((p) => (
                <button
                  key={p.name}
                  type="button"
                  className="srx-nf__port"
                  aria-pressed={p.name === selected}
                  onClick={() => setSelected(p.name)}
                  onDoubleClick={() => {
                    setSelected(p.name);
                    submit(undefined, p.name);
                  }}
                >
                  <span className="srx-nf__mono">{p.name}</span>
                  <span>
                    {portWords(p, t)}
                    {openPorts?.[p.name] !== undefined && (
                      <>
                        {" · "}
                        <span>{t("serial.portHeldBy", { name: openPorts[p.name] })}</span>
                      </>
                    )}
                  </span>
                </button>
              ))}
            </div>
            {selectedPort !== undefined && selectedPort.kind === "usb" && !hasFingerprint(selectedPort) && (
              <p className="srx-nf__hint">{t("serial.noSerialNumber")}</p>
            )}
            {portTaken !== null && (
              <div role="status" className="srx-nf__notice">
                <Icon name="warning" />
                <div>
                  <div className="srx-nf__notice-t">{t("serial.portTakenTitle", { port: portTaken.port })}</div>
                  <div className="srx-nf__notice-d">
                    {portTaken.by === null
                      ? t("serial.portTakenOther", { port: portTaken.port })
                      : t("serial.portTakenOurs", { port: portTaken.port, name: portTaken.by })}
                  </div>
                </div>
                {portTaken.by !== null && onDisconnect !== undefined && (
                  <button
                    type="button"
                    className="srx-nf__notice-a"
                    disabled={busy}
                    onClick={() => void takeOver(portTaken.by ?? "")}
                  >
                    <Icon name="unplug" size={14} />
                    {t("serial.takeOver", { name: portTaken.by })}
                  </button>
                )}
              </div>
            )}
          </fieldset>

          <fieldset className="srx-nf__group" aria-labelledby={`${ids}-g-settings`}>
            <h3 className="srx-nf__st" id={`${ids}-g-settings`}>
              {t("serial.groupSettings")}
            </h3>
            <div className="srx-nf__g">
              <label className="srx-nf__lb" htmlFor={`${ids}-baud`}>
                {t("serial.baud")}
              </label>
              <Select
                id={`${ids}-baud`}
                value={baudChoice}
                onChange={(e) => {
                  setBaudChoice(e.target.value);
                  if (e.target.value !== CUSTOM) {
                    patch({ baudRate: Number(e.target.value) });
                  }
                }}
              >
                {COMMON_BAUDS.map((b) => (
                  <option key={b} value={String(b)}>
                    {b}
                  </option>
                ))}
                <option value={CUSTOM}>{t("serial.baudCustom")}</option>
              </Select>

              <label className="srx-nf__lb" htmlFor={`${ids}-bits`}>
                {t("serial.dataBits")}
              </label>
              <Select
                id={`${ids}-bits`}
                value={String(line.dataBits)}
                onChange={(e) => patch({ dataBits: Number(e.target.value) as DataBits })}
              >
                {[8, 7, 6, 5].map((n) => (
                  <option key={n} value={String(n)}>
                    {n}
                  </option>
                ))}
              </Select>

              {baudChoice === CUSTOM && (
                <>
                  <span className="srx-nf__lb" />
                  <input
                    type="text"
                    aria-label={t("serial.baudCustomInput")}
                    inputMode="numeric"
                    value={customBaud}
                    onChange={(e) => setCustomBaud(e.target.value)}
                  />
                  <span className="srx-nf__lb" />
                  <span />
                </>
              )}

              <label className="srx-nf__lb" htmlFor={`${ids}-parity`}>
                {t("serial.parity")}
              </label>
              <Select
                id={`${ids}-parity`}
                value={line.parity}
                onChange={(e) => patch({ parity: e.target.value as Parity })}
              >
                <option value="none">{t("serial.parityNone")}</option>
                <option value="even">{t("serial.parityEven")}</option>
                <option value="odd">{t("serial.parityOdd")}</option>
              </Select>

              <label className="srx-nf__lb" htmlFor={`${ids}-stop`}>
                {t("serial.stopBits")}
              </label>
              <Select
                id={`${ids}-stop`}
                value={String(line.stopBits)}
                onChange={(e) => patch({ stopBits: Number(e.target.value) as StopBits })}
              >
                <option value="1">1</option>
                <option value="2">2</option>
              </Select>

              <label className="srx-nf__lb" htmlFor={`${ids}-flow`}>
                {t("serial.flow")}
              </label>
              <Select
                id={`${ids}-flow`}
                value={line.flowControl}
                onChange={(e) => changeFlow(e.target.value as FlowControl)}
              >
                <option value="none">{t("serial.flowNone")}</option>
                <option value="rtsCts">{t("serial.flowRtsCts")}</option>
                <option value="xonXoff">{t("serial.flowXonXoff")}</option>
              </Select>

              <span className="srx-nf__lb">{t("serial.dtrRts")}</span>
              <div className="srx-nf__chk-row">
                <label className="srx-nf__chk">
                  <input
                    type="checkbox"
                    checked={line.dtrOnOpen}
                    onChange={(e) => patch({ dtrOnOpen: e.target.checked })}
                  />
                  {t("serial.dtrOnOpen")}
                </label>
                <label className="srx-nf__chk">
                  <input
                    type="checkbox"
                    checked={line.rtsOnOpen}
                    disabled={line.flowControl === "rtsCts"}
                    onChange={(e) => patch({ rtsOnOpen: e.target.checked })}
                  />
                  {t("serial.rtsOnOpen")}
                </label>
              </div>
            </div>
          </fieldset>

          <fieldset className="srx-nf__group" aria-labelledby={`${ids}-g-display`}>
            <h3 className="srx-nf__st" id={`${ids}-g-display`}>
              {t("serial.groupDisplay")}
            </h3>
            <div className="srx-nf__g">
              <span className="srx-nf__lb" id={`${ids}-view`}>
                {t("view.view")}
              </span>
              <div className="srx-nf__seg" role="group" aria-labelledby={`${ids}-view`}>
                <button
                  type="button"
                  aria-pressed={display.mode === "text"}
                  onClick={() => setDisplay({ ...display, mode: "text" })}
                >
                  {t("view.text")}
                </button>
                <button
                  type="button"
                  aria-pressed={display.mode === "hex"}
                  onClick={() => setDisplay({ ...display, mode: "hex" })}
                >
                  {t("view.hex")}
                </button>
              </div>

              <label className="srx-nf__lb" htmlFor={`${ids}-enc`}>
                {t("view.encoding")}
              </label>
              <Select
                id={`${ids}-enc`}
                value={display.charset}
                disabled={display.mode === "hex"}
                onChange={(e) =>
                  setDisplay({ ...display, charset: e.target.value as DisplayOptions["charset"] })
                }
              >
                <option value="utf8">{t("view.utf8")}</option>
                <option value="gbk">{t("view.gbk")}</option>
              </Select>

              <label className="srx-nf__lb" htmlFor={`${ids}-ts`}>
                {t("serial.timestamp")}
              </label>
              <label className="srx-nf__chk">
                <input
                  id={`${ids}-ts`}
                  type="checkbox"
                  checked={display.perLineTimestamp}
                  onChange={(e) => setDisplay({ ...display, perLineTimestamp: e.target.checked })}
                />
                {t("serial.timestampPerLine")}
              </label>
            </div>
          </fieldset>

          <fieldset className="srx-nf__group" aria-labelledby={`${ids}-g-send`}>
            <h3 className="srx-nf__st" id={`${ids}-g-send`}>
              {t("serial.groupSend")}
            </h3>
            <SendOptions value={send} onChange={setSend} />
          </fieldset>

          {error !== null && (
            <p role="alert" className="srx-nf__alert">
              {error}
            </p>
          )}
        </div>

        <div className="srx-nf__ft">
          <button
            type="submit"
            disabled={busy || openBlocked !== null}
            title={openBlocked ?? undefined}
            aria-describedby={openBlocked === null ? undefined : `${ids}-open-why`}
          >
            {t("serial.open")}
          </button>
          <button type="button" onClick={onCancel}>
            {t("serial.cancel")}
          </button>
          {openBlocked !== null && (
            <span id={`${ids}-open-why`} hidden>
              {openBlocked}
            </span>
          )}
        </div>
      </form>
    </div>
  );
}
