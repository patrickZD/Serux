import { useEffect, useId, useRef, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { EndpointBrief, EndpointOption } from "./api";

/**
 * The model picker above the chat box (DESIGN.md 3.6, spec Q5): the model and
 * the endpoint in use; it opens a list of the configured endpoints. An endpoint
 * of the other protocol is marked, because choosing it opens a new conversation
 * (the thinking blocks of one protocol cannot be sent to the other). It is off
 * while a turn runs: the backend switches only when idle.
 */
export function ModelPicker(props: {
  options: readonly EndpointOption[];
  current: EndpointBrief | null;
  open: boolean;
  disabled: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (id: string) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const root = useRef<HTMLDivElement>(null);
  const { open, onOpenChange } = props;
  const currentProtocol = props.options.find((o) => o.id === props.current?.id)?.protocol;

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
        {`${props.current.model} · ${props.current.name}`}
        <Icon name="chevronDown" size={12} />
      </button>
      {open && (
        <div id={`${ids}-list`} role="listbox" aria-label={t("ai.model.label")} className="srx-ai__picklist">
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
              {currentProtocol !== undefined && o.protocol !== currentProtocol && (
                <span className="srx-ai__badge">{t("ai.model.newConversation")}</span>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
