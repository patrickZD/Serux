import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ChangeEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { EndpointBrief, EndpointOption } from "./api";
import { deriveProvider, lookupModelInfo } from "./modelInfo";
import type { SkillView } from "./skills";

function formatTokens(n: number): string {
  if (n >= 1000) return `${Math.round(n / 1000)}K`;
  return String(n);
}

function ModelTooltip({ modelId, at }: { modelId: string; at: { left: number; top: number } | null }) {
  const { t } = useTranslation();
  const info = lookupModelInfo(modelId);
  if (info === null) return null;
  return (
    <div className="srx-ai__picktip" role="tooltip" style={at === null ? undefined : { left: at.left, top: at.top }}>
      <div>{t("ai.model.context", { tokens: formatTokens(info.contextWindow) })}</div>
      <div>{info.vision ? t("ai.model.vision") : t("ai.model.noVision")}</div>
      <div>{info.thinking ? t("ai.model.thinking") : t("ai.model.noThinking")}</div>
    </div>
  );
}

function SkillGroup(props: {
  skills: readonly SkillView[];
  lit: string | null;
  onLight: (key: string) => void;
  onPick: (name: string) => void;
}) {
  const { skills, onPick } = props;
  const { t } = useTranslation();
  const ids = useId();
  if (skills.length === 0) return null;
  return (
    <div role="group" aria-labelledby={`${ids}-label`} className="srx-ai__pickskills">
      <div id={`${ids}-label`} className="srx-ai__slashgroup">{t("ai.skill.group")}</div>
      {skills.map((s) => (
        <button key={`${s.source}-${s.name}`} type="button"
          className={s.problem === null ? "srx-ai__pickitem" : "srx-ai__pickitem srx-ai__pickitem--off"}
          data-lit={props.lit === `skill:${s.name}` ? "" : undefined}
          onMouseEnter={() => props.onLight(`skill:${s.name}`)} onFocus={() => props.onLight(`skill:${s.name}`)}
          disabled={s.problem !== null} onClick={() => onPick(s.name)}>
          <b>{s.name}</b>
          {s.description !== null && <span className="srx-ai__pickdesc" title={s.description}>{s.description}</span>}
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

/** One model row; the same in the submenu and in the flat search result. */
function ModelOption(props: {
  o: EndpointOption;
  currentId: string | undefined;
  lit: string | null;
  onLight: (key: string) => void;
  onPick: (id: string) => void;
}) {
  const { t } = useTranslation();
  const { o } = props;
  const on = o.id === props.currentId;
  // Where the tooltip sits (fixed, so it is outside the list's scroll area): beside the row.
  const [tip, setTip] = useState<{ left: number; top: number } | null>(null);
  const place = (el: HTMLElement) => {
    const r = el.getBoundingClientRect();
    setTip({ left: r.right + 6, top: r.top + r.height / 2 });
  };
  return (
    <div role="option" tabIndex={0} aria-selected={on}
      data-lit={props.lit === `model:${o.id}` ? "" : undefined}
      onMouseEnter={(e) => {
        props.onLight(`model:${o.id}`);
        place(e.currentTarget);
      }}
      onFocus={() => props.onLight(`model:${o.id}`)}
      className={on ? "srx-ai__pickitem srx-ai__pickitem--on" : "srx-ai__pickitem"}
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
      <ModelTooltip modelId={o.model} at={tip} />
    </div>
  );
}

/**
 * The model picker above the chat box (DESIGN.md 3.6, spec Q5): the model in use and how many
 * Skills can be loaded; it opens a list of the configured endpoints and, below it, the Skills.
 * The list has two levels (2026-12-08): providers first, the models of one provider beside it.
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
  // The provider whose models show beside the list; it stays until another is entered.
  const [active, setActive] = useState<string | null>(null);
  // The one row drawn lit: it opens on the current model, follows the pointer or focus, and
  // stays on the last row when the pointer leaves, so two rows never look chosen.
  const [lit, setLit] = useState<string | null>(null);
  // Set by the keyboard: the submenu takes focus once it has rendered.
  const [focusSub, setFocusSub] = useState(false);
  const rowRefs = useRef(new Map<string, HTMLElement>());
  const subRef = useRef<HTMLDivElement>(null);
  const wrapRef = useRef<HTMLDivElement>(null);
  const [flip, setFlip] = useState(false);
  const [subTop, setSubTop] = useState<number | null>(null);

  useEffect(() => {
    if (!open) {
      setQuery("");
      setActive(null);
      return;
    }
    setLit(props.current === null ? null : `model:${props.current.id}`);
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
  const currentProvider = useMemo(() => {
    const cur = props.options.find((o) => o.id === props.current?.id);
    return cur === undefined ? null : deriveProvider(cur.model, cur.name);
  }, [props.options, props.current?.id]);
  // A query, or a single provider, lays the models out flat: no row to open first.
  const flat = query !== "" || groups.size <= 1;
  const shown = active !== null && groups.has(active) ? active : null;

  // The submenu opens on the right of the list; when the window has no room, on the left.
  useLayoutEffect(() => {
    const wrap = wrapRef.current;
    const sub = subRef.current;
    if (wrap === null || sub === null) {
      setFlip(false);
      return;
    }
    // Judged from the widths and the list's left edge, not from where the submenu sits now,
    // so flipping does not change the answer.
    // Line the submenu up with the row it belongs to, kept inside the list's height.
    const row = shown === null ? undefined : rowRefs.current.get(shown);
    const list = wrap.firstElementChild as HTMLElement | null;
    if (row !== undefined && list !== null) {
      const top = row.offsetTop - list.scrollTop;
      setSubTop(Math.max(0, Math.min(top, wrap.offsetHeight - sub.offsetHeight)));
    }
    const need = wrap.offsetWidth + sub.offsetWidth + 4;
    setFlip(sub.offsetWidth > 0 && wrap.getBoundingClientRect().left + need > window.innerWidth);
  }, [shown, open]);

  useEffect(() => {
    if (!focusSub || shown === null) return;
    subRef.current?.querySelector<HTMLElement>('[role="option"]')?.focus();
    setFocusSub(false);
  }, [focusSub, shown]);

  const openByKey = (provider: string) => {
    setActive(provider);
    setFocusSub(true);
  };

  const closeSub = () => {
    const back = shown === null ? undefined : rowRefs.current.get(shown);
    setActive(null);
    back?.focus();
  };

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
        <div ref={wrapRef} className="srx-ai__pickwrap">
        <div id={`${ids}-list`} className="srx-ai__picklist">
          <input ref={searchRef} type="text" className="srx-ai__picksearch"
            placeholder={t("ai.model.search")} value={query}
            onChange={(e: ChangeEvent<HTMLInputElement>) => setQuery(e.target.value)} />
          {flat ? (
            <div role="listbox" aria-label={t("ai.model.label")}>
              {[...groups.entries()].map(([provider, items]) => (
                <div key={provider} role="group" aria-label={provider}>
                  <div className="srx-ai__pickgroup">{provider}</div>
                  {items.map((o) => (
                    <ModelOption key={o.id} o={o} currentId={props.current?.id} lit={lit} onLight={setLit} onPick={props.onPick} />
                  ))}
                </div>
              ))}
            </div>
          ) : (
            <div role="menu" aria-label={t("ai.model.label")}>
              {[...groups.keys()].map((provider) => (
                <div key={provider} role="menuitem" tabIndex={0}
                  ref={(el) => {
                    if (el === null) rowRefs.current.delete(provider);
                    else rowRefs.current.set(provider, el);
                  }}
                  aria-haspopup="listbox" aria-expanded={shown === provider}
                  data-current={provider === currentProvider ? "true" : undefined}
                  className={shown === provider ? "srx-ai__pickrow srx-ai__pickrow--open" : "srx-ai__pickrow"}
                  onMouseEnter={() => setActive(provider)}
                  onClick={() => setActive(provider)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " " || e.key === "ArrowRight") {
                      e.preventDefault();
                      openByKey(provider);
                    }
                  }}>
                  <b>{provider}</b>
                  <Icon name="chevronRight" size={12} />
                </div>
              ))}
            </div>
          )}
          <SkillGroup skills={skills} lit={lit} onLight={setLit} onPick={(name) => props.onPickSkill?.(name)} />
        </div>
        {!flat && shown !== null && (
          <div ref={subRef} role="listbox" aria-label={t("ai.model.label")}
            className={flip ? "srx-ai__picksub srx-ai__picksub--left" : "srx-ai__picksub"}
            style={subTop === null ? undefined : { top: subTop, bottom: "auto" }}
            onKeyDown={(e) => {
              if (e.key === "ArrowLeft") {
                e.preventDefault();
                closeSub();
              }
            }}>
            {(groups.get(shown) ?? []).map((o) => (
              <ModelOption key={o.id} o={o} currentId={props.current?.id} lit={lit} onLight={setLit} onPick={props.onPick} />
            ))}
          </div>
        )}
        </div>
      )}
    </div>
  );
}
