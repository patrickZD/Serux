import "../theme/dialog.css";

import { useId } from "react";
import { useTranslation } from "react-i18next";

import { Select } from "../theme/Select";
import type { EndpointView } from "../settings/endpointsApi";

/**
 * The "AI egress" section of the device window (F-DEV-07): which endpoint the
 * device uses. Since 2026-11-24 every redaction category is always on and
 * custom words are not applied (DESIGN.md 4.11), so there is nothing else to
 * set and no cloud notice. Controlled: `null` means the global default.
 *
 * Only dialog classes are used. The AI sidebar's `srx-ai` classes carry its
 * fixed width and would push the section past the dialog.
 */
export function AiEgress({
  endpoint,
  endpoints,
  onChange,
}: {
  endpoint: string | null;
  endpoints: EndpointView[];
  onChange: (next: string | null) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();

  return (
    <fieldset className="srx-nf__group" aria-labelledby={`${ids}-title`}>
      <div className="srx-nf__st">
        <h3 id={`${ids}-title`}>{t("aiEgress.title")}</h3>
      </div>

      <div className="srx-nf__g srx-nf__g--one">
        <label className="srx-nf__lb" htmlFor={`${ids}-endpoint`}>
          {t("aiEgress.endpoint")}
        </label>
        <Select
          id={`${ids}-endpoint`}
          value={endpoint ?? ""}
          onChange={(e) => onChange(e.target.value === "" ? null : e.target.value)}
        >
          <option value="">{t("aiEgress.defaultEndpoint")}</option>
          {endpoints.map((e) => (
            <option key={e.id} value={e.id}>
              {e.name}
            </option>
          ))}
        </Select>
      </div>
    </fieldset>
  );
}
