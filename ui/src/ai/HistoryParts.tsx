import "../theme/dialog.css";

import type { TFunction } from "i18next";
import type { KeyboardEvent, ReactNode } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";
import type { ConversationListItem, EndpointBrief } from "./api";
import { agoLabel, hueOf } from "./history";

/**
 * What the row's tooltip and its accessible name say (DESIGN.md 4.9.13): the title, every
 * device, the model and the full local time, one per line. The visible row has only the
 * time and the title, so this is where a reader finds the rest.
 */
function rowDetails(
  item: ConversationListItem,
  title: string,
  deviceName: (id: string) => string | null,
  t: TFunction,
): string {
  const lines = [title];
  if (item.unreadable) {
    lines.push(t("history.unreadable"));
  } else {
    if (item.deviceIds.length > 0) {
      const names = item.deviceIds.map((id) => deviceName(id) ?? t("history.deletedDevice"));
      lines.push(t("history.tipDevices", { names: names.join(", ") }));
    }
    if (item.lastModel !== null) {
      lines.push(t("history.tipModel", { model: item.lastModel }));
    }
  }
  const at = new Date(item.updatedAt);
  if (!Number.isNaN(at.getTime())) {
    lines.push(at.toLocaleString());
  }
  return lines.join("\n");
}

/** One conversation on one line: time, then title. Title, snippet and names are text nodes only (RL-15). */
export function HistoryRow(props: {
  id: string;
  item: ConversationListItem;
  selected: boolean;
  now: Date;
  deviceName: (id: string) => string | null;
  onOpen: () => void;
  onDelete: () => void;
  /** The pointer moved onto the row: it takes the selection, so only one row is lit. */
  onHover: () => void;
}) {
  const { t } = useTranslation();
  const { item } = props;
  const ago = agoLabel(item.updatedAt, props.now);
  const title = item.unreadable ? item.id : item.title === "" ? t("history.untitled") : item.title;
  const details = rowDetails(item, title, props.deviceName, t);
  // Every readable row has the hue of its own conversation id, so neighbours of one device differ
  // (maintainer 2026-12-05). The device is in the tooltip. A row that cannot be read keeps the plain colour.
  const titleClass = item.unreadable ? "srx-hist__title" : `srx-hist__title srx-hist__hue-${hueOf(item.id)}`;
  return (
    <div
      id={props.id}
      role="option"
      aria-selected={props.selected}
      aria-label={details}
      title={details}
      className={props.selected ? "srx-hist__row srx-hist__row--sel" : "srx-hist__row"}
      onClick={props.onOpen}
      onMouseEnter={props.onHover}
    >
      <span className="srx-hist__time">{ago === null ? "" : t(ago.key, ago.options)}</span>
      <span className={titleClass}>{title}</span>
      {item.unreadable && <span className="srx-hist__flag">{t("history.unreadable")}</span>}
      <button
        type="button"
        className="srx-hist__del"
        title={t("history.delete")}
        aria-label={t("history.delete")}
        onClick={(e) => {
          e.stopPropagation();
          props.onDelete();
        }}
      >
        <Icon name="trash" size={14} />
      </button>
      {item.snippet !== undefined && <span className="srx-hist__snippet">{item.snippet}</span>}
    </div>
  );
}

/** Escape closes the dialog and goes no further, so the view behind it stays. */
function closeOnEscape(onCancel: () => void) {
  return (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      onCancel();
    }
  };
}

/**
 * A dialog goes to the page root. Inside the history view it would sit in that view's
 * own stacking layer, under anything the terminal draws in a higher one (the banner card).
 */
function onPage(dialog: ReactNode): ReactNode {
  return createPortal(dialog, document.body);
}

/** One line of a confirmation: what a number or a name is, and its value. */
export interface Fact {
  label: string;
  value: string;
}

/**
 * Delete and clear: nothing happens before the confirm button, which is the dangerous
 * one and looks it. Cancel has the focus. `facts` say what is about to go; they are left
 * out when they could not be read, and the question is asked all the same.
 */
export function ConfirmDialog(props: {
  title: string;
  subject?: string;
  facts?: readonly Fact[];
  note: string;
  confirm: string;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const drag = useDraggable<HTMLDivElement>();
  return onPage(
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-label={props.title}
        className="srx-nf srx-nf--narrow"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={closeOnEscape(props.onCancel)}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name="warning" size={16} />
          <h2>{props.title}</h2>
        </div>
        <div className="srx-nf__bd srx-hist__ask">
          {props.subject !== undefined && <p className="srx-hist__subject">{props.subject}</p>}
          {props.facts !== undefined && props.facts.length > 0 && (
            <dl className="srx-hist__facts">
              {props.facts.map((f) => (
                <div key={f.label}>
                  <dt>{f.label}</dt>
                  <dd>{f.value}</dd>
                </div>
              ))}
            </dl>
          )}
          <p className="srx-hist__keep">{props.note}</p>
        </div>
        <div className="srx-nf__ft">
          <button type="button" className="srx-hist__danger" disabled={props.busy} onClick={props.onConfirm}>
            {props.confirm}
          </button>
          <button type="button" autoFocus onClick={props.onCancel}>
            {t("history.cancel")}
          </button>
        </div>
      </div>
    </div>,
  );
}

/** The conversation's own endpoint is gone: pick one of the configured ones. */
export function EndpointChoice(props: {
  title: string;
  body: string;
  endpoints: EndpointBrief[];
  onPick: (id: string) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const drag = useDraggable<HTMLDivElement>();
  return onPage(
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
      <div
        role="dialog"
        aria-modal="true"
        aria-label={props.title}
        className="srx-nf srx-nf--narrow"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={closeOnEscape(props.onCancel)}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <h2>{props.title}</h2>
        </div>
        <div className="srx-nf__bd">
          <p className="srx-nf__notice">{props.body}</p>
          <div className="srx-hist__picks">
            {props.endpoints.map((e) => (
              <button type="button" key={e.id} className="srx-nf__act" onClick={() => props.onPick(e.id)}>
                {`${e.name} (${e.model})`}
              </button>
            ))}
          </div>
        </div>
        <div className="srx-nf__ft">
          <button type="button" autoFocus onClick={props.onCancel}>
            {t("history.cancel")}
          </button>
        </div>
      </div>
    </div>,
  );
}
