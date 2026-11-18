import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { DELAY_MAX_MS, parseDelay, type Newline, type SendOptionsValue } from "./api";

/**
 * Send settings for a serial session (mockup figure 4, F-SER-06). Line ending,
 * local echo, and character/line delays. Delays carry their own text, so a
 * half-typed value is not rounded away; a value outside 0 to `DELAY_MAX_MS` is
 * flagged but not sent to `onChange`.
 */
export function SendOptions({
  value,
  onChange,
}: {
  value: SendOptionsValue;
  onChange: (next: SendOptionsValue) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const [charText, setCharText] = useState(String(value.charDelayMs));
  const [lineText, setLineText] = useState(String(value.lineDelayMs));
  const [charInvalid, setCharInvalid] = useState(false);
  const [lineInvalid, setLineInvalid] = useState(false);

  const change = (patch: Partial<SendOptionsValue>) => onChange({ ...value, ...patch });

  const onDelay =
    (field: "charDelayMs" | "lineDelayMs", setText: (s: string) => void, setInvalid: (b: boolean) => void) =>
    (event: React.ChangeEvent<HTMLInputElement>) => {
      const text = event.target.value;
      setText(text);
      const parsed = parseDelay(text);
      if (parsed === null) {
        setInvalid(true);
        return;
      }
      setInvalid(false);
      change({ [field]: parsed } as Partial<SendOptionsValue>);
    };

  const outOfRange = t("serial.delayRange", { max: DELAY_MAX_MS });

  return (
    <div>
      <label htmlFor={`${ids}-newline`}>{t("serial.newline")}</label>
      <select
        id={`${ids}-newline`}
        value={value.newline}
        onChange={(e) => change({ newline: e.target.value as Newline })}
      >
        <option value="cr">{t("serial.newlineCr")}</option>
        <option value="lf">{t("serial.newlineLf")}</option>
        <option value="crlf">{t("serial.newlineCrLf")}</option>
      </select>

      <label>
        <input
          type="checkbox"
          checked={value.localEcho}
          onChange={(e) => change({ localEcho: e.target.checked })}
        />
        {t("serial.localEcho")}
      </label>

      <label htmlFor={`${ids}-char`}>{t("serial.charDelay")}</label>
      <input
        id={`${ids}-char`}
        inputMode="numeric"
        aria-invalid={charInvalid}
        value={charText}
        onChange={onDelay("charDelayMs", setCharText, setCharInvalid)}
      />

      <label htmlFor={`${ids}-line`}>{t("serial.lineDelay")}</label>
      <input
        id={`${ids}-line`}
        inputMode="numeric"
        aria-invalid={lineInvalid}
        value={lineText}
        onChange={onDelay("lineDelayMs", setLineText, setLineInvalid)}
      />

      {(charInvalid || lineInvalid) && <div role="alert">{outOfRange}</div>}
    </div>
  );
}
