import "../theme/dialog.css";
import "./ssh.css";

import { useEffect, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";

import type { Catalog } from "../device/api";
import { Select } from "../theme/Select";
import { defaultConnectionName, validateConnectionName } from "../serial/rules";
import { asFailure, DEFAULT_PORT, parsePort, type SshAuthForm, type SshSessionForm } from "./api";
import { useDraggable } from "../theme/useDraggable";

type Method = SshAuthForm["kind"];

/** Reads a chosen key file. The default reads it in the page; tests pass their own. */
export type ReadKey = (file: File) => Promise<string | null>;

const readInPage: ReadKey = async (file) => {
  try {
    return await file.text();
  } catch {
    return null;
  }
};

/**
 * New SSH session (F-SSH-01). Host, port, user and the way to prove who you are.
 * No credential is collected here: a password or a key passphrase is asked for
 * by the backend when it is needed and typed into `SecureInput`, so nothing
 * secret is in this form or in the page state behind it (DESIGN.md 4.14.2).
 *
 * The private key file is read in the page and sent as text. Only the key, not
 * its passphrase, is here: the key is useless without the passphrase, and the
 * backend asks for the passphrase itself. v0.1 keeps no SSH parameters between
 * sessions (t35-split section 5), so every open fills this in.
 *
 * `takenNames` maps a device id to the SSH connection names it already has.
 */
export function NewSshDialog({
  catalog,
  takenNames,
  size,
  initialDeviceId,
  onSubmit,
  onCancel,
  readKey = readInPage,
}: {
  catalog: Catalog;
  /** The device the dialog starts on, when it was opened from a device. Falls back to the first. */
  initialDeviceId?: string;
  takenNames: Readonly<Record<string, readonly string[]>>;
  /** The terminal's size now, so the shell starts at the right size. */
  size: { cols: number; rows: number };
  onSubmit: (form: SshSessionForm) => Promise<void>;
  onCancel: () => void;
  readKey?: ReadKey;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLFormElement>();
  const picker = useRef<HTMLInputElement>(null);
  const [deviceId, setDeviceId] = useState(
    catalog.devices.find((d) => d.id === initialDeviceId)?.id ?? catalog.devices[0]?.id ?? "",
  );
  const [nameEdited, setNameEdited] = useState(false);
  const [name, setName] = useState("");
  const [host, setHost] = useState("");
  const [port, setPort] = useState(String(DEFAULT_PORT));
  const [user, setUser] = useState("");
  const [method, setMethod] = useState<Method>("password");
  const [key, setKey] = useState<{ file: string; text: string } | null>(null);
  const [hasPassphrase, setHasPassphrase] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // State is async, so two submits in one tick would both see `busy` as false.
  const submitting = useRef(false);

  const taken = useMemo(() => takenNames[deviceId] ?? [], [takenNames, deviceId]);

  // Offer the default name for the chosen device until the person types their own.
  useEffect(() => {
    if (!nameEdited) {
      setName(defaultConnectionName(deviceId, taken, "ssh"));
    }
  }, [deviceId, taken, nameEdited]);

  const chooseKey = async (file: File | undefined) => {
    if (file === undefined) {
      return;
    }
    // A reader that throws is the same as one that cannot read: say so, do not
    // leave an unhandled rejection and a form that looks as if nothing happened.
    const text = await readKey(file).catch(() => null);
    if (text === null || text.trim() === "") {
      setKey(null);
      setError(t("ssh.keyUnreadable"));
      return;
    }
    setError(null);
    setKey({ file: file.name, text });
  };

  const problem = (): string | null => {
    if (host.trim() === "") {
      return t("ssh.needHost");
    }
    if (parsePort(port) === null) {
      return t("ssh.portRange");
    }
    if (user.trim() === "") {
      return t("ssh.needUser");
    }
    if (method === "publicKey" && key === null) {
      return t("ssh.needKey");
    }
    const bad = validateConnectionName(name, taken);
    return bad === null ? null : t(`serial.name.${bad}`);
  };

  const authForm = (): SshAuthForm => {
    if (method === "publicKey" && key !== null) {
      return { kind: "publicKey", keyText: key.text, hasPassphrase };
    }
    return method === "keyboardInteractive" ? { kind: "keyboardInteractive" } : { kind: "password" };
  };

  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    if (submitting.current) {
      return;
    }
    if (deviceId === "") {
      setError(t("ssh.chooseDevice"));
      return;
    }
    const bad = problem();
    if (bad !== null) {
      setError(bad);
      return;
    }
    const portNumber = parsePort(port);
    if (portNumber === null) {
      return;
    }
    setError(null);
    submitting.current = true;
    setBusy(true);
    onSubmit({
      deviceId,
      connectionName: name.trim(),
      host: host.trim(),
      port: portNumber,
      user: user.trim(),
      auth: authForm(),
      cols: size.cols,
      rows: size.rows,
    })
      .catch((reason: unknown) => {
        const failure = asFailure(reason);
        // The person closed a question themselves: nothing went wrong.
        setError(failure.kind === "cancelled" ? null : t([`ssh.failed.${failure.kind}`, "ssh.failed.error"]));
      })
      .finally(() => {
        submitting.current = false;
        setBusy(false);
      });
  };

  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
      <form
        className="srx-nf"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onSubmit={submit}
        noValidate
        aria-labelledby={`${ids}-title`}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name="ssh" size={16} />
          <h2 id={`${ids}-title`}>{t("ssh.title")}</h2>
          <button type="button" className="srx-nf__x" aria-label={t("app.close")} onClick={onCancel}>
            <Icon name="close" size={14} />
          </button>
        </div>

        <div className="srx-nf__bd">
          <fieldset className="srx-nf__group" aria-labelledby={`${ids}-g-conn`}>
            <h3 className="srx-nf__st" id={`${ids}-g-conn`}>
              {t("ssh.groupConnection")}
            </h3>
            <div className="srx-nf__g">
              <label className="srx-nf__lb" htmlFor={`${ids}-device`}>
                {t("ssh.device")}
              </label>
              <Select
                id={`${ids}-device`}
                value={deviceId}
                onChange={(e) => setDeviceId(e.target.value)}
              >
                {catalog.devices.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name}
                  </option>
                ))}
              </Select>

              <label className="srx-nf__lb" htmlFor={`${ids}-name`}>
                {t("ssh.connectionName")}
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
            </div>
          </fieldset>

          <fieldset className="srx-nf__group" aria-labelledby={`${ids}-g-server`}>
            <h3 className="srx-nf__st" id={`${ids}-g-server`}>
              {t("ssh.groupServer")}
            </h3>
            <div className="srx-nf__g">
              <label className="srx-nf__lb" htmlFor={`${ids}-host`}>
                {t("ssh.host")}
              </label>
              <input
                id={`${ids}-host`}
                type="text"
                autoComplete="off"
                spellCheck={false}
                value={host}
                onChange={(e) => setHost(e.target.value)}
              />

              <label className="srx-nf__lb" htmlFor={`${ids}-port`}>
                {t("ssh.port")}
              </label>
              <input
                id={`${ids}-port`}
                type="text"
                inputMode="numeric"
                value={port}
                onChange={(e) => setPort(e.target.value)}
              />

              <label className="srx-nf__lb" htmlFor={`${ids}-user`}>
                {t("ssh.user")}
              </label>
              <input
                id={`${ids}-user`}
                type="text"
                autoComplete="off"
                spellCheck={false}
                value={user}
                onChange={(e) => setUser(e.target.value)}
              />
            </div>
          </fieldset>

          <fieldset className="srx-nf__group" aria-labelledby={`${ids}-g-auth`}>
            <h3 className="srx-nf__st" id={`${ids}-g-auth`}>
              {t("ssh.groupAuth")}
            </h3>
            <div className="srx-nf__g">
              <label className="srx-nf__lb" htmlFor={`${ids}-method`}>
                {t("ssh.authMethod")}
              </label>
              <Select
                id={`${ids}-method`}
                value={method}
                onChange={(e) => setMethod(e.target.value as Method)}
              >
                <option value="password">{t("ssh.authPassword")}</option>
                <option value="publicKey">{t("ssh.authKey")}</option>
                <option value="keyboardInteractive">{t("ssh.authKeyboard")}</option>
              </Select>

              {method === "publicKey" && (
                <>
                  <span className="srx-nf__lb">{t("ssh.keyFile")}</span>
                  <div className="srx-ssh__key">
                    <button
                      type="button"
                      className="srx-nf__act"
                      onClick={() => picker.current?.click()}
                    >
                      {t("ssh.keyChoose")}
                    </button>
                    <span className="srx-ssh__keyname">{key?.file ?? t("ssh.keyNone")}</span>
                    <input
                      ref={picker}
                      type="file"
                      hidden
                      aria-label={t("ssh.keyFile")}
                      onChange={(e) => void chooseKey(e.target.files?.[0])}
                    />
                  </div>
                  <span className="srx-nf__lb" />
                  <label className="srx-nf__chk">
                    <input
                      type="checkbox"
                      checked={hasPassphrase}
                      onChange={(e) => setHasPassphrase(e.target.checked)}
                    />
                    {t("ssh.keyHasPassphrase")}
                  </label>
                </>
              )}
            </div>
          </fieldset>

          {error !== null && (
            <p role="alert" className="srx-nf__alert">
              {error}
            </p>
          )}
        </div>

        <div className="srx-nf__ft">
          <button type="submit" disabled={busy}>
            {busy ? t("ssh.connecting") : t("ssh.open")}
          </button>
          <button type="button" onClick={onCancel}>
            {t("ssh.cancel")}
          </button>
        </div>
      </form>
    </div>
  );
}
