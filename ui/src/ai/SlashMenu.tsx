import { Fragment } from "react";
import { useTranslation } from "react-i18next";

import type { SkillView } from "./skills";
import type { SlashCommand } from "./slashCommands";

/** A line of the menu: a local command, or a Skill (listed below the commands). */
export type MenuEntry = { kind: "command"; command: SlashCommand } | { kind: "skill"; skill: SkillView };

export function entryName(entry: MenuEntry): string {
  return entry.kind === "command" ? entry.command.name : entry.skill.name;
}

/** The DOM id of one option, so the box can point at it with `aria-activedescendant`. */
export function slashOptionId(prefix: string, name: string): string {
  return `${prefix}-${name}`;
}

/** What a Skill line says after its name: the description, then the version and where it is from. */
function SkillLine({ skill }: { skill: SkillView }) {
  const { t } = useTranslation();
  const where = t(`ai.skill.source.${skill.source}`);
  return (
    <>
      <b>{`/${skill.name}`}</b>
      <span className="srx-ai__slashdesc" title={skill.description ?? undefined}>{skill.description ?? ""}</span>
      <span className="srx-ai__slashmeta">
        {skill.version === null ? where : `v${skill.version} · ${where}`}
      </span>
    </>
  );
}

/**
 * The command list above the box, with the Skills in a group of their own below the commands.
 * Focus never leaves the box; the box names the highlighted option instead. A mouse click on a
 * command runs it like Enter does; on a Skill it puts the name in the box, as Enter does.
 */
export function SlashMenu(props: {
  idPrefix: string;
  items: readonly MenuEntry[];
  active: number;
  onPick: (entry: MenuEntry) => void;
}) {
  const { t } = useTranslation();
  const firstSkill = props.items.findIndex((e) => e.kind === "skill");
  return (
    <div id={`${props.idPrefix}-list`} role="listbox" aria-label={t("ai.slash.label")} className="srx-ai__slash">
      {props.items.map((entry, i) => (
        <Fragment key={`${entry.kind}-${entryName(entry)}`}>
          {i === firstSkill && <div className="srx-ai__slashgroup">{t("ai.skill.group")}</div>}
          <div
            id={slashOptionId(props.idPrefix, entryName(entry))}
            role="option"
            aria-selected={i === props.active}
            className={i === props.active ? "srx-ai__slashitem srx-ai__slashitem--on" : "srx-ai__slashitem"}
            // The box keeps the focus: a press on an option must not take it.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => props.onPick(entry)}
          >
            {entry.kind === "command" ? (
              <>
                <b>{`/${entry.command.name}`}</b>
                <span>{t(entry.command.descKey)}</span>
              </>
            ) : (
              <SkillLine skill={entry.skill} />
            )}
          </div>
        </Fragment>
      ))}
    </div>
  );
}
