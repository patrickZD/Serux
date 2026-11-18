import { useCallback, useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import {
  BAUD_MAX,
  BAUD_MIN,
  COMMON_BAUDS,
  DEFAULT_LINE,
  DEFAULT_SEND_OPTIONS,
  listPorts,
  type DataBits,
  type FlowControl,
  type LineParams,
  type Parity,
  type PortView,
  type SendOptionsValue,
  type SerialSessionForm,
  type StopBits,
} from "./api";
import { SendOptions } from "./SendOptions";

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
 * New serial session (mockup figure 4, F-SER-02, F-SER-03). The line parameters
 * are checked here for a fast message and again by the backend before the port
 * opens. DTR and RTS start low, so opening a port never resets a board.
 */
export function NewSerialDialog({
  onSubmit,
  onCancel,
}: {
  onSubmit: (form: SerialSessionForm) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const [ports, setPorts] = useState<PortView[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [line, setLine] = useState<LineParams>(DEFAULT_LINE);
  const [send, setSend] = useState<SendOptionsValue>(DEFAULT_SEND_OPTIONS);
  const [baudChoice, setBaudChoice] = useState(String(DEFAULT_LINE.baudRate));
  const [customBaud, setCustomBaud] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(() => {
    setError(null);
    listPorts()
      .then((found) => {
        setPorts(found);
        // Keep the choice only while that port is still listed.
        setSelected((current) => (found.some((p) => p.name === current) ? current : null));
      })
      .catch((reason: unknown) => {
        setPorts([]);
        setError(reason instanceof Error ? reason.message : String(reason));
      });
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const patch = (change: Partial<LineParams>) => setLine((current) => ({ ...current, ...change }));

  const changeFlow = (flowControl: FlowControl) => {
    // RTS/CTS owns the RTS line, so a hand-set level would be refused.
    patch(flowControl === "rtsCts" ? { flowControl, rtsOnOpen: false } : { flowControl });
  };

  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    if (busy) {
      return;
    }
    if (selected === null) {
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
    onSubmit({ port: selected, line: { ...line, baudRate }, send })
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => setBusy(false));
  };

  return (
    <form onSubmit={submit} noValidate>
      <h2>{t("serial.title")}</h2>

      <div>
        <span>{t("serial.portsHeading")}</span>
        <button type="button" onClick={refresh}>
          {t("serial.refresh")}
        </button>
        {ports !== null && ports.length === 0 && <p>{t("serial.noPorts")}</p>}
        <div role="group" aria-label={t("serial.portsHeading")}>
          {(ports ?? []).map((p) => (
            <button
              key={p.name}
              type="button"
              aria-pressed={p.name === selected}
              onClick={() => setSelected(p.name)}
            >
              <span>{p.name}</span>
              <span>{p.description}</span>
              <span>{p.vidPid ?? "-"}</span>
              <span>{p.serialNumber ?? "-"}</span>
            </button>
          ))}
        </div>
      </div>

      <label htmlFor={`${ids}-baud`}>{t("serial.baud")}</label>
      <select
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
      </select>
      {baudChoice === CUSTOM && (
        <input
          aria-label={t("serial.baudCustomInput")}
          inputMode="numeric"
          value={customBaud}
          onChange={(e) => setCustomBaud(e.target.value)}
        />
      )}

      <label htmlFor={`${ids}-bits`}>{t("serial.dataBits")}</label>
      <select
        id={`${ids}-bits`}
        value={String(line.dataBits)}
        onChange={(e) => patch({ dataBits: Number(e.target.value) as DataBits })}
      >
        {[8, 7, 6, 5].map((n) => (
          <option key={n} value={String(n)}>
            {n}
          </option>
        ))}
      </select>

      <label htmlFor={`${ids}-parity`}>{t("serial.parity")}</label>
      <select
        id={`${ids}-parity`}
        value={line.parity}
        onChange={(e) => patch({ parity: e.target.value as Parity })}
      >
        <option value="none">{t("serial.parityNone")}</option>
        <option value="even">{t("serial.parityEven")}</option>
        <option value="odd">{t("serial.parityOdd")}</option>
      </select>

      <label htmlFor={`${ids}-stop`}>{t("serial.stopBits")}</label>
      <select
        id={`${ids}-stop`}
        value={String(line.stopBits)}
        onChange={(e) => patch({ stopBits: Number(e.target.value) as StopBits })}
      >
        <option value="1">1</option>
        <option value="2">2</option>
      </select>

      <label htmlFor={`${ids}-flow`}>{t("serial.flow")}</label>
      <select
        id={`${ids}-flow`}
        value={line.flowControl}
        onChange={(e) => changeFlow(e.target.value as FlowControl)}
      >
        <option value="none">{t("serial.flowNone")}</option>
        <option value="rtsCts">{t("serial.flowRtsCts")}</option>
        <option value="xonXoff">{t("serial.flowXonXoff")}</option>
      </select>

      <label>
        <input
          type="checkbox"
          checked={line.dtrOnOpen}
          onChange={(e) => patch({ dtrOnOpen: e.target.checked })}
        />
        {t("serial.dtrOnOpen")}
      </label>
      <label>
        <input
          type="checkbox"
          checked={line.rtsOnOpen}
          disabled={line.flowControl === "rtsCts"}
          onChange={(e) => patch({ rtsOnOpen: e.target.checked })}
        />
        {t("serial.rtsOnOpen")}
      </label>

      <SendOptions value={send} onChange={setSend} />

      {error !== null && <div role="alert">{error}</div>}

      <div>
        <button type="button" onClick={onCancel}>
          {t("serial.cancel")}
        </button>
        <button type="submit" disabled={busy}>
          {t("serial.open")}
        </button>
      </div>
    </form>
  );
}
