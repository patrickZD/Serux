import { useTranslation } from "react-i18next";

import type { SlashCommand } from "./slashCommands";

/** The DOM id of one option, so the box can point at it with `aria-activedescendant`. */
export function slashOptionId(prefix: string, name: string): string {
  return `${prefix}-${name}`;
}

/**
 * The command list above the box. Focus never leaves the box; the box names the
 * highlighted option instead. A mouse click runs the command like Enter does.
 */
export function SlashMenu(props: {
  idPrefix: string;
  items: readonly SlashCommand[];
  active: number;
  onPick: (command: SlashCommand) => void;
}) {
  const { t } = useTranslation();
  return (
    <div id={`${props.idPrefix}-list`} role="listbox" aria-label={t("ai.slash.label")} className="srx-ai__slash">
      {props.items.map((c, i) => (
        <div
          key={c.name}
          id={slashOptionId(props.idPrefix, c.name)}
          role="option"
          aria-selected={i === props.active}
          className={i === props.active ? "srx-ai__slashitem srx-ai__slashitem--on" : "srx-ai__slashitem"}
          // The box keeps the focus: a press on an option must not take it.
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => props.onPick(c)}
        >
          <b>{`/${c.name}`}</b>
          <span>{t(c.descKey)}</span>
        </div>
      ))}
    </div>
  );
}
