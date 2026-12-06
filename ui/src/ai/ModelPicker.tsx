import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type ChangeEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { EndpointBrief, EndpointOption } from "./api";
import { deriveProvider, lookupModelInfo } from "./modelInfo";
import type { SkillView } from "./skills";

function formatTokens(n: number): string {
  if (n >= 1000) return `${Math.round(n / 1000)}K`;
  return String(n);
}

function ModelTooltip({ modelId }: { modelId: string }) {
  const { t } = useTranslation();
  const info = lookupModelInfo(modelId);
  if (info === null) return null;
  return (
    <div className="srx-ai__picktip" role="tooltip">
      <div>{t("ai.model.context", { tokens: formatTokens(info.contextWindow) })}</div>
      <div>{info.vision ? t("ai.model.vision") : t("ai.model.noVision")}</div>
      <div>{info.thinking ? t("ai.model.thinking") : t("ai.model.noThinking")}</div>
    </div>
  );
}

function SkillGroup({ skills, onPick }: { skills: readonly SkillView[]; onPick: (name: string) => void }) {
  const { t } = useTranslation();
  const ids = useId();
  if (skills.length === 0) return null;
  return (
    <div role="group" aria-labelledby={`${ids}-label`} className="srx-ai__pickskills">
      <div id={`${ids}-label`} className="srx-ai__slashgroup">{t("ai.skill.group")}</div>
      {skills.map((s) => (
        <button key={`${s.source}-${s.name}`} type="button"
          className={s.problem === null ? "srx-ai__pickitem" : "srx-ai__pickitem srx-ai__pickitem--off"}
          disabled={s.problem !== null} onClick={() => onPick(s.name)}>
          <b>{s.name}</b>
          <span>{s.version === null ? "" : `v${s.version} · `}{t(`ai.skill.source.${s.source}`)}</span>
          {s.problem !== null && <span className="srx-ai__pickwhy">{t(`ai.skill.problem.${s.problem}`)}</span>}
        </button>
      ))}
    </div>
  );
}

/** Group options by provider, preserving order within each group. */
function groupByProvider(options: readonly EndpointOption[]): Map<string, EndpointOption[]> {
  const groups = new Map<string, EndpointOption[]>();
  for (const o of options) {
    const provider = deriveProvider(o.model, o.name);
    const list = groups.get(provider);
    if (list !== undefined) {
      list.push(o);
    } else {
      groups.set(provider, [o]);
    }
  }
  return groups;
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
  skills?: readonly SkillView[];
  onPickSkill?: (name: string) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const root = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const { open, onOpenChange } = props;
  const skills = props.skills ?? [];
  const [query, setQuery] = useState("");

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    const away = (e: MouseEvent) => {
      if (root.current !== null && !root.current.contains(e.target as Node)) {
        onOpenChange(false);
      }
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open, onOpenChange]);

  // Auto-focus search when dropdown opens.
  useEffect(() => {
    if (open && searchRef.current !== null) {
      searchRef.current.focus();
    }
  }, [open]);

  const filtered = useMemo(() => {
    if (query === "") return props.options;
    const q = query.toLowerCase();
    return props.options.filter(
      (o) => o.model.toLowerCase().includes(q) || o.name.toLowerCase().includes(q),
    );
  }, [props.options, query]);

  const groups = useMemo(() => groupByProvider(filtered), [filtered]);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape" && open) {
      onOpenChange(false);
    }
  };

  if (props.current === null) return null;

  return (
    <div className="srx-ai__picker" ref={root} onKeyDown={onKeyDown}>
      <button type="button" className="srx-ai__pickbtn"
        aria-haspopup="listbox" aria-expanded={open}
        aria-controls={open ? `${ids}-list` : undefined}
        disabled={props.disabled} onClick={() => onOpenChange(!open)}>
        {props.current.model}
        <Icon name="chevronDown" size={12} />
      </button>
      {open && (
        <div id={`${ids}-list`} className="srx-ai__picklist">
          <input ref={searchRef} type="text" className="srx-ai__picksearch"
            placeholder={t("ai.model.search")} value={query}
            onChange={(e: ChangeEvent<HTMLInputElement>) => setQuery(e.target.value)} />
          <div role="listbox" aria-label={t("ai.model.label")}>
            {[...groups.entries()].map(([provider, items]) => (
              <div key={provider} role="group" aria-label={provider}>
                <div className="srx-ai__pickgroup">{provider}</div>
                {items.map((o) => (
                  <div key={o.id} role="option" tabIndex={0}
                    aria-selected={o.id === props.current?.id}
                    className={o.id === props.current?.id
                      ? "srx-ai__pickitem srx-ai__pickitem--on" : "srx-ai__pickitem"}
                    onClick={() => props.onPick(o.id)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        props.onPick(o.id);
                      }
                    }}>
                    <b>{o.model}</b>
                    <span>{o.name}</span>
                    {o.analysisOnly && <span className="srx-ai__badge">{t("ai.model.analysisOnly")}</span>}
                    <ModelTooltip modelId={o.model} />
                  </div>
                ))}
              </div>
            ))}
          </div>
          <SkillGroup skills={skills} onPick={(name) => props.onPickSkill?.(name)} />
        </div>
      )}
    </div>
  );
}
