import { useTranslation } from "react-i18next";

import { MODE_NAMES, type ModeName } from "./modeApi";

/**
 * The permission mode as figure 5 draws it in the title row of the AI panel (`.pmode`): the
 * three modes in one pill, the current one lit in its own colour. It sets the same thing as the
 * toolstrip's permission button (DESIGN.md 3.7, 4.8.1); picking the current mode does nothing.
 */
export function ModePill({ mode, onPick }: { mode: ModeName | null; onPick: (mode: ModeName) => void }) {
  const { t } = useTranslation();
  return (
    <span className="srx-pmode" role="radiogroup" aria-label={t("shell.mode.label")} title={t(mode === null ? "shell.mode.noDevice" : "ai.modeTip")}>
      {MODE_NAMES.map((m) => (
        <button
          key={m}
          type="button"
          disabled={mode === null}
          role="radio"
          aria-checked={m === mode}
          data-mode={m}
          className={m === mode ? "srx-pmode__pm srx-pmode__pm--on" : "srx-pmode__pm"}
          onClick={() => m !== mode && onPick(m)}
        >
          <span className="srx-pmode__dot" aria-hidden="true" />
          {t(`shell.mode.${m}`)}
        </button>
      ))}
    </span>
  );
}
