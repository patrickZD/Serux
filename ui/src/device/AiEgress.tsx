import "../theme/dialog.css";
import "./device.css";

import { useId } from "react";
import { useTranslation } from "react-i18next";

import { Select } from "../theme/Select";
import type { EndpointView } from "../settings/endpointsApi";
import { CustomWords } from "./CustomWords";

/** What the section edits. Mirrors the AI fields of a device (DESIGN.md F-DEV-07). */
export interface AiValue {
  /** Chosen endpoint id; `null` means the global default. */
  endpoint: string | null;
  /** Names of the categories switched off. */
  redactionOff: string[];
  customTerms: string[];
}

/** Built-in redaction categories and whether they can be switched off (DESIGN.md 4.11). */
export const REDACTION_CATEGORIES: readonly { name: string; canDisable: boolean }[] = [
  { name: "credential", canDisable: false },
  { name: "private_key", canDisable: false },
  { name: "auth_header", canDisable: true },
  { name: "url_password", canDisable: true },
  { name: "sensitive_key", canDisable: true },
  { name: "known_token", canDisable: true },
];

/** The endpoint that would be used: the chosen one, else the default. */
function endpointInUse(value: AiValue, endpoints: EndpointView[]): EndpointView | undefined {
  return value.endpoint === null
    ? endpoints.find((e) => e.isDefault)
    : endpoints.find((e) => e.id === value.endpoint);
}

/**
 * The "AI egress" section of the device window (F-DEV-07, F-LLM-04, F-LLM-05):
 * which endpoint, which redaction categories stay on, and the custom words.
 * Controlled: the parent holds the value and saves it with the device.
 */
export function AiEgress({
  value,
  endpoints,
  onChange,
}: {
  value: AiValue;
  endpoints: EndpointView[];
  onChange: (next: AiValue) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const inUse = endpointInUse(value, endpoints);

  const toggle = (name: string, on: boolean) => {
    const off = value.redactionOff.filter((n) => n !== name);
    onChange({ ...value, redactionOff: on ? off : [...off, name] });
  };

  return (
    <fieldset className="srx-nf__group srx-ai" aria-labelledby={`${ids}-title`}>
      <div className="srx-nf__st">
        <h3 id={`${ids}-title`}>{t("aiEgress.title")}</h3>
      </div>

      <div className="srx-nf__g srx-nf__g--one">
        <label className="srx-nf__lb" htmlFor={`${ids}-endpoint`}>
          {t("aiEgress.endpoint")}
        </label>
        <Select
          id={`${ids}-endpoint`}
          value={value.endpoint ?? ""}
          onChange={(e) => onChange({ ...value, endpoint: e.target.value === "" ? null : e.target.value })}
        >
          <option value="">{t("aiEgress.defaultEndpoint")}</option>
          {endpoints.map((e) => (
            <option key={e.id} value={e.id}>
              {e.name}
            </option>
          ))}
        </Select>
      </div>

      {inUse?.location === "cloud" && (
        <p className="srx-nf__notice srx-ai__notice">{t("aiEgress.cloudNotice")}</p>
      )}

      <p className="srx-ai__sub">{t("aiEgress.categoriesTitle")}</p>
      <ul className="srx-ai__list">
        {REDACTION_CATEGORIES.map((c) => (
          <li key={c.name}>
            <label>
              <input
                type="checkbox"
                checked={!value.redactionOff.includes(c.name)}
                disabled={!c.canDisable}
                onChange={(e) => toggle(c.name, e.target.checked)}
              />
              {t(`aiEgress.categories.${c.name}`)}
            </label>
            {!c.canDisable && <span className="srx-ai__locked">{t("aiEgress.locked")}</span>}
          </li>
        ))}
      </ul>

      <p className="srx-ai__sub">{t("aiEgress.words")}</p>
      <CustomWords
        terms={value.customTerms}
        onChange={(customTerms) => onChange({ ...value, customTerms })}
      />
    </fieldset>
  );
}
