import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { DELAY_MAX_MS, parseDelay, type Newline, type SendOptionsValue } from "./api";

const NEWLINES: readonly Newline[] = ["cr", "lf", "crlf"];

/**
 * Send settings for a serial session (mockup figure 7, F-SER-06). Line ending,
 * local echo, and character/line delays. Delays carry their own text, so a
 * half-typed value is not rounded away; a value outside 0 to `DELAY_MAX_MS` is
 * flagged but not sent to `onChange`. Renders the grid cells only, so the caller
 * decides the group heading.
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

  const labels: Record<Newline, string> = {
    cr: t("serial.newlineCr"),
    lf: t("serial.newlineLf"),
    crlf: t("serial.newlineCrLf"),
  };

  return (
    <>
      <div className="srx-nf__g">
        <span className="srx-nf__lb" id={`${ids}-newline`}>
          {t("serial.newline")}
        </span>
        <div className="srx-nf__seg" role="group" aria-labelledby={`${ids}-newline`}>
          {NEWLINES.map((n) => (
            <button
              key={n}
              type="button"
              aria-pressed={value.newline === n}
              onClick={() => change({ newline: n })}
            >
              {labels[n]}
            </button>
          ))}
        </div>

        <label className="srx-nf__lb" htmlFor={`${ids}-echo`}>
          {t("serial.localEcho")}
        </label>
        <label className="srx-nf__chk">
          <input
            id={`${ids}-echo`}
            type="checkbox"
            checked={value.localEcho}
            onChange={(e) => change({ localEcho: e.target.checked })}
          />
        </label>

        <label className="srx-nf__lb" htmlFor={`${ids}-char`}>
          {t("serial.charDelay")}
        </label>
        <span className="srx-nf__unit">
          <input
            id={`${ids}-char`}
            type="text"
            inputMode="numeric"
            aria-invalid={charInvalid}
            value={charText}
            onChange={onDelay("charDelayMs", setCharText, setCharInvalid)}
          />
          <span aria-hidden="true">{t("serial.delayUnit")}</span>
        </span>

        <label className="srx-nf__lb" htmlFor={`${ids}-line`}>
          {t("serial.lineDelay")}
        </label>
        <span className="srx-nf__unit">
          <input
            id={`${ids}-line`}
            type="text"
            inputMode="numeric"
            aria-invalid={lineInvalid}
            value={lineText}
            onChange={onDelay("lineDelayMs", setLineText, setLineInvalid)}
          />
          <span aria-hidden="true">{t("serial.delayUnit")}</span>
        </span>
      </div>
      {(charInvalid || lineInvalid) && (
        <p role="alert" className="srx-nf__alert">
          {t("serial.delayRange", { max: DELAY_MAX_MS })}
        </p>
      )}
    </>
  );
}
