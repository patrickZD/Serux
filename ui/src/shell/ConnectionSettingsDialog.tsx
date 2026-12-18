import "../theme/dialog.css";
import "./closeConfirm.css";

import { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { parseCustomBaud } from "../serial/NewSerialDialog";
import {
  BAUD_MAX,
  BAUD_MIN,
  COMMON_BAUDS,
  type DataBits,
  type FlowControl,
  type Parity,
  type SendOptionsValue,
  type StopBits,
} from "../serial/api";
import { SendOptions } from "../serial/SendOptions";
import { parsePort } from "../ssh/api";
import { Icon } from "../theme/Icon";
import { Select } from "../theme/Select";
import { useDraggable } from "../theme/useDraggable";
import type { ConnectionSettings, SessionView } from "./api";

const CUSTOM = "custom";

type Serial = Extract<ConnectionSettings, { kind: "serial" }>;
type Ssh = Extract<ConnectionSettings, { kind: "ssh" }>;

/**
 * The settings of one open connection (DESIGN.md 3.1.6, F-SER-12). It shows what
 * the connection was opened with. Settings are not changed on a running
 * connection: Apply first asks to disconnect, and only after the person confirms
 * does `onApply` run, which closes the connection and opens it again.
 *
 * There is no password, key or passphrase field. A reopened SSH connection asks
 * for its secret the way a new one does (RL-03). Names are text nodes (RL-15).
 */
export function ConnectionSettingsDialog({
  view,
  deviceName,
  load,
  onApply,
  onClose,
}: {
  view: SessionView;
  deviceName: string;
  load: (connectionId: string) => Promise<ConnectionSettings | null>;
  /** Closes the connection and opens it again with `next`. Rejects with the reason it could not. */
  onApply: (next: ConnectionSettings) => Promise<void>;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const [loaded, setLoaded] = useState<ConnectionSettings | null | undefined>(undefined);
  const [draft, setDraft] = useState<ConnectionSettings | null>(null);
  const [baudChoice, setBaudChoice] = useState("");
  const [customBaud, setCustomBaud] = useState("");
  const [portText, setPortText] = useState("");
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    load(view.connectionId)
      .catch(() => null)
      .then((found) => {
        if (!alive) {
          return;
        }
        setLoaded(found);
        setDraft(found);
        if (found?.kind === "serial") {
          const common = COMMON_BAUDS.includes(found.baudRate);
          setBaudChoice(common ? String(found.baudRate) : CUSTOM);
          setCustomBaud(common ? "" : String(found.baudRate));
        }
        if (found?.kind === "ssh") {
          setPortText(String(found.port));
        }
      });
    return () => {
      alive = false;
    };
  }, [load, view.connectionId]);

  const changed = (): boolean => {
    if (loaded === null || loaded === undefined || draft === null) {
      return false;
    }
    return JSON.stringify(withBaud(draft)) !== JSON.stringify(loaded);
  };

  // The baud rate and the SSH port are typed as text; fold them into the draft.
  const withBaud = (d: ConnectionSettings): ConnectionSettings => {
    if (d.kind === "serial" && baudChoice === CUSTOM) {
      const parsed = parseCustomBaud(customBaud);
      return { ...d, baudRate: parsed ?? Number.NaN };
    }
    if (d.kind === "ssh") {
      const parsed = parsePort(portText);
      return { ...d, port: parsed ?? Number.NaN };
    }
    return d;
  };

  const problem = (d: ConnectionSettings): string | null => {
    if (d.kind === "serial") {
      return Number.isNaN(d.baudRate) ? t("serial.baudRange", { min: BAUD_MIN, max: BAUD_MAX }) : null;
    }
    if (d.host.trim() === "") {
      return t("ssh.needHost");
    }
    if (Number.isNaN(d.port)) {
      return t("ssh.portRange");
    }
    return d.user.trim() === "" ? t("ssh.needUser") : null;
  };

  const apply = () => {
    if (draft === null) {
      return;
    }
    const next = withBaud(draft);
    const bad = problem(next);
    if (bad !== null) {
      setError(bad);
      return;
    }
    setError(null);
    setAsking(true);
  };

  const confirm = () => {
    if (draft === null) {
      return;
    }
    const next = withBaud(draft);
    setAsking(false);
    setBusy(true);
    onApply(next)
      .catch(() => setError(t("connSettings.applyFailed")))
      .finally(() => setBusy(false));
  };

  const patchSerial = (change: Partial<Serial>) =>
    setDraft((d) => (d?.kind === "serial" ? { ...d, ...change } : d));
  const patchSsh = (change: Partial<Ssh>) => setDraft((d) => (d?.kind === "ssh" ? { ...d, ...change } : d));

  return (
    <div className="srx-dialog-backdrop">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        className="srx-nf"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={(e) => {
          if (e.key === "Escape" && !asking) {
            e.preventDefault();
            onClose();
          }
        }}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name={view.kind === "ssh" ? "ssh" : "serial"} size={16} />
          <h2 id={`${ids}-title`}>{t("connSettings.title")}</h2>
          <button type="button" className="srx-nf__x" aria-label={t("app.close")} onClick={onClose}>
            <Icon name="close" size={14} />
          </button>
        </div>

        <div className="srx-nf__bd">
          <fieldset className="srx-nf__group">
            <h3 className="srx-nf__st">{t("serial.groupConnection")}</h3>
            <div className="srx-nf__g">
              <span className="srx-nf__lb">{t("serial.device")}</span>
              <span>{deviceName}</span>
              <span className="srx-nf__lb">{t("serial.connectionName")}</span>
              <span>{view.name}</span>
            </div>
          </fieldset>

          {loaded === undefined && <p className="srx-nf__hint">{t("connSettings.loading")}</p>}
          {loaded === null && <p className="srx-nf__hint">{t("connSettings.unavailable")}</p>}
          {draft?.kind === "serial" && (
            <SerialFields
              ids={ids}
              value={draft}
              baudChoice={baudChoice}
              customBaud={customBaud}
              onBaudChoice={(v) => {
                setBaudChoice(v);
                if (v !== CUSTOM) {
                  patchSerial({ baudRate: Number(v) });
                }
              }}
              onCustomBaud={setCustomBaud}
              onPatch={patchSerial}
            />
          )}
          {draft?.kind === "ssh" && (
            <SshFields ids={ids} value={draft} portText={portText} onPortText={setPortText} onPatch={patchSsh} />
          )}

          {error !== null && (
            <p role="alert" className="srx-nf__alert">
              {error}
            </p>
          )}
        </div>

        <div className="srx-nf__ft">
          {draft !== null && (
            <button
              type="button"
              className="srx-nf__primary"
              disabled={busy || !changed()}
              onClick={apply}
            >
              {t("connSettings.apply")}
            </button>
          )}
          <button type="button" onClick={onClose}>
            {t("app.close")}
          </button>
        </div>
      </div>

      {asking && (
        <div className="srx-dialog-backdrop">
          <div
            role="alertdialog"
            aria-modal="true"
            aria-labelledby={`${ids}-ask-title`}
            aria-describedby={`${ids}-ask-msg`}
            className="srx-nf srx-nf--narrow"
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                setAsking(false);
              }
            }}
          >
            <div className="srx-nf__hd">
              <Icon name="warning" size={16} />
              <h2 id={`${ids}-ask-title`}>{t("connSettings.askTitle")}</h2>
            </div>
            <div className="srx-nf__bd">
              <p id={`${ids}-ask-msg`} className="srx-close__msg">
                {t("connSettings.askMessage")}
              </p>
            </div>
            <div className="srx-nf__ft">
              <button type="button" className="srx-nf__primary" onClick={confirm}>
                {t("connSettings.askConfirm")}
              </button>
              <button type="button" autoFocus onClick={() => setAsking(false)}>
                {t("closeConfirm.cancel")}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

function SerialFields({
  ids,
  value,
  baudChoice,
  customBaud,
  onBaudChoice,
  onCustomBaud,
  onPatch,
}: {
  ids: string;
  value: Serial;
  baudChoice: string;
  customBaud: string;
  onBaudChoice: (v: string) => void;
  onCustomBaud: (v: string) => void;
  onPatch: (change: Partial<Serial>) => void;
}) {
  const { t } = useTranslation();
  const send: SendOptionsValue = {
    newline: value.newline,
    localEcho: value.localEcho,
    charDelayMs: value.charDelayMs,
    lineDelayMs: value.lineDelayMs,
  };
  return (
    <>
      <fieldset className="srx-nf__group">
        <h3 className="srx-nf__st">{t("serial.groupPort")}</h3>
        <div className="srx-nf__g">
          <span className="srx-nf__lb">{t("serial.colPort")}</span>
          <span className="srx-nf__mono">{value.port}</span>
        </div>
      </fieldset>
      <fieldset className="srx-nf__group">
        <h3 className="srx-nf__st">{t("serial.groupSettings")}</h3>
        <div className="srx-nf__g">
          <label className="srx-nf__lb" htmlFor={`${ids}-baud`}>
            {t("serial.baud")}
          </label>
          <Select id={`${ids}-baud`} value={baudChoice} onChange={(e) => onBaudChoice(e.target.value)}>
            {COMMON_BAUDS.map((b) => (
              <option key={b} value={String(b)}>
                {b}
              </option>
            ))}
            <option value={CUSTOM}>{t("serial.baudCustom")}</option>
          </Select>
          {baudChoice === CUSTOM && (
            <>
              <span className="srx-nf__lb" />
              <input
                type="text"
                aria-label={t("serial.baudCustomInput")}
                inputMode="numeric"
                value={customBaud}
                onChange={(e) => onCustomBaud(e.target.value)}
              />
            </>
          )}
          <label className="srx-nf__lb" htmlFor={`${ids}-bits`}>
            {t("serial.dataBits")}
          </label>
          <Select
            id={`${ids}-bits`}
            value={String(value.dataBits)}
            onChange={(e) => onPatch({ dataBits: Number(e.target.value) as DataBits })}
          >
            {[8, 7, 6, 5].map((n) => (
              <option key={n} value={String(n)}>
                {n}
              </option>
            ))}
          </Select>
          <label className="srx-nf__lb" htmlFor={`${ids}-parity`}>
            {t("serial.parity")}
          </label>
          <Select
            id={`${ids}-parity`}
            value={value.parity}
            onChange={(e) => onPatch({ parity: e.target.value as Parity })}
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
            value={String(value.stopBits)}
            onChange={(e) => onPatch({ stopBits: Number(e.target.value) as StopBits })}
          >
            <option value="1">1</option>
            <option value="2">2</option>
          </Select>
          <label className="srx-nf__lb" htmlFor={`${ids}-flow`}>
            {t("serial.flow")}
          </label>
          <Select
            id={`${ids}-flow`}
            value={value.flowControl}
            onChange={(e) => {
              const flowControl = e.target.value as FlowControl;
              // RTS/CTS owns the RTS line, so a hand-set level would be refused.
              onPatch(flowControl === "rtsCts" ? { flowControl, rtsOnOpen: false } : { flowControl });
            }}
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
                checked={value.dtrOnOpen}
                onChange={(e) => onPatch({ dtrOnOpen: e.target.checked })}
              />
              {t("serial.dtrOnOpen")}
            </label>
            <label className="srx-nf__chk">
              <input
                type="checkbox"
                checked={value.rtsOnOpen}
                disabled={value.flowControl === "rtsCts"}
                onChange={(e) => onPatch({ rtsOnOpen: e.target.checked })}
              />
              {t("serial.rtsOnOpen")}
            </label>
          </div>
        </div>
      </fieldset>
      <fieldset className="srx-nf__group">
        <h3 className="srx-nf__st">{t("serial.groupSend")}</h3>
        <SendOptions value={send} onChange={(next) => onPatch(next)} />
      </fieldset>
    </>
  );
}

function SshFields({
  ids,
  value,
  portText,
  onPortText,
  onPatch,
}: {
  ids: string;
  value: Ssh;
  portText: string;
  onPortText: (v: string) => void;
  onPatch: (change: Partial<Ssh>) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <fieldset className="srx-nf__group">
        <h3 className="srx-nf__st">{t("ssh.groupServer")}</h3>
        <div className="srx-nf__g">
          <label className="srx-nf__lb" htmlFor={`${ids}-host`}>
            {t("ssh.host")}
          </label>
          <input
            id={`${ids}-host`}
            type="text"
            autoComplete="off"
            spellCheck={false}
            value={value.host}
            onChange={(e) => onPatch({ host: e.target.value })}
          />
          <label className="srx-nf__lb" htmlFor={`${ids}-port`}>
            {t("ssh.port")}
          </label>
          <input
            id={`${ids}-port`}
            type="text"
            inputMode="numeric"
            value={portText}
            onChange={(e) => onPortText(e.target.value)}
          />
          <label className="srx-nf__lb" htmlFor={`${ids}-user`}>
            {t("ssh.user")}
          </label>
          <input
            id={`${ids}-user`}
            type="text"
            autoComplete="off"
            spellCheck={false}
            value={value.user}
            onChange={(e) => onPatch({ user: e.target.value })}
          />
        </div>
      </fieldset>
      <fieldset className="srx-nf__group">
        <h3 className="srx-nf__st">{t("ssh.groupAuth")}</h3>
        <div className="srx-nf__g">
          <label className="srx-nf__lb" htmlFor={`${ids}-method`}>
            {t("ssh.authMethod")}
          </label>
          <Select
            id={`${ids}-method`}
            value={value.auth}
            onChange={(e) => onPatch({ auth: e.target.value as Ssh["auth"] })}
          >
            <option value="password">{t("ssh.authPassword")}</option>
            <option value="publicKey">{t("ssh.authKey")}</option>
            <option value="keyboardInteractive">{t("ssh.authKeyboard")}</option>
          </Select>
        </div>
        {value.auth === "publicKey" && <p className="srx-nf__hint">{t("connSettings.keyAskedAgain")}</p>}
      </fieldset>
    </>
  );
}
