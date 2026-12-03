import { useEffect, useId, useRef, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { EndpointBrief, EndpointOption } from "./api";
import type { SkillView } from "./skills";

/** The Skills below the models: name, version and source, greyed with the reason when not loaded. */
function SkillGroup({ skills, onPick }: { skills: readonly SkillView[]; onPick: (name: string) => void }) {
  const { t } = useTranslation();
  const ids = useId();
  if (skills.length === 0) {
    return null;
  }
  return (
    <div role="group" aria-labelledby={`${ids}-label`} className="srx-ai__pickskills">
      <div id={`${ids}-label`} className="srx-ai__slashgroup">
        {t("ai.skill.group")}
      </div>
      {skills.map((s) => (
        <button
          key={`${s.source}-${s.name}`}
          type="button"
          className={s.problem === null ? "srx-ai__pickitem" : "srx-ai__pickitem srx-ai__pickitem--off"}
          disabled={s.problem !== null}
          onClick={() => onPick(s.name)}
        >
          <b>{s.name}</b>
          <span>
            {s.version === null ? "" : `v${s.version} · `}
            {t(`ai.skill.source.${s.source}`)}
          </span>
          {s.problem !== null && <span className="srx-ai__pickwhy">{t(`ai.skill.problem.${s.problem}`)}</span>}
        </button>
      ))}
    </div>
  );
}

/**
 * The model picker above the chat box (DESIGN.md 3.6, spec Q5): the model in use and how many
 * Skills can be loaded; it opens a list of the configured endpoints and, below it, the Skills.
 * It is off while a turn runs, except while an ask_user card is waiting: that
 * switch is remembered and applied after the card has a result (DESIGN.md 3.6.3).
 */
export function ModelPicker(props: {
  options: readonly EndpointOption[];
  current: EndpointBrief | null;
  open: boolean;
  disabled: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (id: string) => void;
  /** The Skills on disk, loadable or not (T163). */
  skills?: readonly SkillView[];
  /** A Skill was picked: its `/<name>` goes into the box. */
  onPickSkill?: (name: string) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const root = useRef<HTMLDivElement>(null);
  const { open, onOpenChange } = props;
  const skills = props.skills ?? [];

  useEffect(() => {
    if (!open) {
      return;
    }
    // A press outside the picker closes it; the list keeps no focus of its own.
    const away = (e: MouseEvent) => {
      if (root.current !== null && !root.current.contains(e.target as Node)) {
        onOpenChange(false);
      }
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open, onOpenChange]);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape" && open) {
      onOpenChange(false);
    }
  };
  if (props.current === null) {
    return null;
  }
  return (
    <div className="srx-ai__picker" ref={root} onKeyDown={onKeyDown}>
      <button
        type="button"
        className="srx-ai__pickbtn"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? `${ids}-list` : undefined}
        disabled={props.disabled}
        onClick={() => onOpenChange(!open)}
      >
        {props.current.model}
        <Icon name="chevronDown" size={12} />
      </button>
      {open && (
        <div id={`${ids}-list`} className="srx-ai__picklist">
          <div role="listbox" aria-label={t("ai.model.label")}>
            {props.options.map((o) => (
              <div
                key={o.id}
                role="option"
                tabIndex={0}
                aria-selected={o.id === props.current?.id}
                className={o.id === props.current?.id ? "srx-ai__pickitem srx-ai__pickitem--on" : "srx-ai__pickitem"}
                onClick={() => props.onPick(o.id)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    props.onPick(o.id);
                  }
                }}
              >
                <b>{o.model}</b>
                <span>{o.name}</span>
                {o.analysisOnly && <span className="srx-ai__badge">{t("ai.model.analysisOnly")}</span>}
              </div>
            ))}
          </div>
          <SkillGroup skills={skills} onPick={(name) => props.onPickSkill?.(name)} />
        </div>
      )}
    </div>
  );
}
