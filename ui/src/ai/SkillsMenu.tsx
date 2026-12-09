import { useTranslation } from "react-i18next";

import type { SkillView } from "./skills";

/** The DOM id of one row, so the box can point at it with `aria-activedescendant`. */
export function skillsRowId(prefix: string, index: number): string {
  return `${prefix}-skills-${index}`;
}

/**
 * The list the `/skills` command opens (DESIGN.md 4.9.5): every Skill with its one-line
 * description, version and source. A Skill that cannot load is greyed with its reason. All texts
 * are file content, drawn as plain text (RL-15). Focus stays in the box.
 */
export function SkillsMenu(props: {
  idPrefix: string;
  skills: readonly SkillView[];
  active: number;
  onHover: (index: number) => void;
  onPick: (skill: SkillView) => void;
}) {
  const { t } = useTranslation();
  return (
    <div id={`${props.idPrefix}-skills`} role="listbox" aria-label={t("ai.skill.list")} className="srx-ai__slash">
      {props.skills.length === 0 && <div className="srx-ai__skillsempty">{t("ai.skill.none")}</div>}
      {props.skills.map((s, i) => {
        const off = s.problem !== null;
        const where = t(`ai.skill.source.${s.source}`);
        const cls = ["srx-ai__slashitem", i === props.active ? "srx-ai__slashitem--on" : "", off ? "srx-ai__skillrow--off" : ""];
        return (
          <div
            key={`${s.source}-${s.name}`}
            id={skillsRowId(props.idPrefix, i)}
            role="option"
            aria-selected={i === props.active}
            aria-disabled={off}
            className={cls.filter(Boolean).join(" ")}
            // The box keeps the focus: a press on a row must not take it.
            onMouseDown={(e) => e.preventDefault()}
            onMouseEnter={() => props.onHover(i)}
            onClick={() => props.onPick(s)}
          >
            <b>{s.name}</b>
            <span className="srx-ai__slashdesc" title={s.description ?? undefined}>
              {off ? t(`ai.skill.problem.${s.problem}`) : (s.description ?? "")}
            </span>
            <span className="srx-ai__slashmeta">{s.version === null ? where : `v${s.version} · ${where}`}</span>
          </div>
        );
      })}
    </div>
  );
}
