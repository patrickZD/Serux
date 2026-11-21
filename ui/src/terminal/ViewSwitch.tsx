import { useTranslation } from "react-i18next";

export type ViewMode = "text" | "hex";
export type Charset = "utf8" | "gbk";

/** What the user picked. The charset is kept while in hex, for the way back. */
export interface ViewChoice {
  mode: ViewMode;
  charset: Charset;
}

/** The shape `terminal_set_view` reads (`ViewRequest` in src-tauri/src/terminal.rs). */
export type ViewRequest = { kind: "text"; charset: Charset } | { kind: "hex" };

export function viewRequest(choice: ViewChoice): ViewRequest {
  return choice.mode === "hex" ? { kind: "hex" } : { kind: "text", charset: choice.charset };
}

/**
 * Text or HEX, and the display encoding (F-SER-04). Changes only what is shown;
 * the stored bytes stay as received (RL-16).
 */
export function ViewSwitch({
  value,
  onChange,
}: {
  value: ViewChoice;
  onChange: (next: ViewChoice) => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="srx-vsw" role="group" aria-label={t("view.view")}>
      <button
        type="button"
        className="srx-vsw__btn"
        aria-pressed={value.mode === "text"}
        onClick={() => onChange({ ...value, mode: "text" })}
      >
        {t("view.text")}
      </button>
      <button
        type="button"
        className="srx-vsw__btn"
        aria-pressed={value.mode === "hex"}
        onClick={() => onChange({ ...value, mode: "hex" })}
      >
        {t("view.hex")}
      </button>
      <label className="srx-vsw__enc">
        <span>{t("view.encoding")}</span>
        <select
          className="srx-vsw__select"
          value={value.charset}
          disabled={value.mode === "hex"}
          onChange={(e) => onChange({ ...value, charset: e.target.value as Charset })}
        >
          <option value="utf8">{t("view.utf8")}</option>
          <option value="gbk">{t("view.gbk")}</option>
        </select>
      </label>
    </div>
  );
}
