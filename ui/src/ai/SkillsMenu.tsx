import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { SkillView } from "./skills";

/** The DOM id of one row, so the box can point at it with `aria-activedescendant`. */
export function skillsRowId(prefix: string, index: number): string {
  return `${prefix}-skills-${index}`;
}

/** Rows of the `/skills` menu: the draft entry first, then one row per Skill. */
export function skillsRowCount(skills: readonly SkillView[]): number {
  return skills.length + 1;
}

/**
 * The list the `/skills` command opens (DESIGN.md 4.9.5, 4.9.7): first the
 * entry that drafts a Skill from this conversation, greyed with its reason when
 * there is no finished answer yet; then every Skill with its one-line
 * description, version and source. A Skill that cannot load is greyed with its
 * reason. A personal Skill has an export action. All texts are file content,
 * drawn as plain text (RL-15). Focus stays in the box.
 */
export function SkillsMenu(props: {
  idPrefix: string;
  skills: readonly SkillView[];
  active: number;
  onHover: (index: number) => void;
  onPick: (skill: SkillView) => void;
  draftReady: boolean;
  onGenerate: () => void;
  onExport: (skill: SkillView) => void;
}) {
  const { t } = useTranslation();
  const generateCls = [
    "srx-ai__slashitem",
    "srx-ai__skillgen",
    props.active === 0 ? "srx-ai__slashitem--on" : "",
    props.draftReady ? "" : "srx-ai__skillrow--off",
  ];
  return (
    <div id={`${props.idPrefix}-skills`} role="listbox" aria-label={t("ai.skill.list")} className="srx-ai__slash">
      <div
        id={skillsRowId(props.idPrefix, 0)}
        role="option"
        aria-selected={props.active === 0}
        aria-disabled={!props.draftReady}
        className={generateCls.filter(Boolean).join(" ")}
        onMouseDown={(e) => e.preventDefault()}
        onMouseEnter={() => props.onHover(0)}
        onClick={() => props.draftReady && props.onGenerate()}
      >
        <b>{t("ai.skill.draft.entry")}</b>
      </div>
      {!props.draftReady && <div className="srx-ai__skillhint">{t("ai.skill.draft.notReady")}</div>}
      {props.skills.length === 0 && <div className="srx-ai__skillsempty">{t("ai.skill.none")}</div>}
      {props.skills.map((s, i) => {
        const off = s.problem !== null;
        const where = t(`ai.skill.source.${s.source}`);
        const canExport = s.source === "personal" && !off;
        const cls = [
          "srx-ai__slashitem",
          i + 1 === props.active ? "srx-ai__slashitem--on" : "",
          off ? "srx-ai__skillrow--off" : "",
        ];
        return (
          <div
            key={`${s.source}-${s.name}`}
            id={skillsRowId(props.idPrefix, i + 1)}
            role="option"
            aria-selected={i + 1 === props.active}
            aria-disabled={off}
            className={cls.filter(Boolean).join(" ")}
            // The box keeps the focus: a press on a row must not take it.
            onMouseDown={(e) => e.preventDefault()}
            onMouseEnter={() => props.onHover(i + 1)}
            onClick={() => props.onPick(s)}
          >
            <b>{s.name}</b>
            <span className="srx-ai__slashdesc" title={s.description ?? undefined}>
              {off ? t(`ai.skill.problem.${s.problem}`) : (s.description ?? "")}
            </span>
            {canExport && (
              <button
                type="button"
                className="srx-ai__skillexport"
                aria-label={t("ai.skill.export.action")}
                title={t("ai.skill.export.action")}
                onMouseDown={(e) => e.preventDefault()}
                onClick={(e) => {
                  e.stopPropagation();
                  props.onExport(s);
                }}
              >
                <Icon name="download" size={12} />
              </button>
            )}
            <span className="srx-ai__slashmeta">{s.version === null ? where : `v${s.version} · ${where}`}</span>
          </div>
        );
      })}
    </div>
  );
}
