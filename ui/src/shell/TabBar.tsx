import "./shell.css";

import { useRef, useSyncExternalStore, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import type { SessionView } from "./api";
import { Icon } from "../theme/Icon";
import { kindIcon } from "./kindIcon";
import { StatusDot } from "./StatusDot";
import { useTabDrag } from "./useTabDrag";

type Drag = ReturnType<typeof useTabDrag>;

/** The state of a tab's AI conversation (ADR-0062 B7); `null` when it neither runs nor waits. */
export type AiMark = "running" | "waiting" | null;

/** Where the tabs read their AI state: each tab reads its own, so one change draws one tab. */
export interface AiMarks {
  subscribe: (listener: () => void) => () => void;
  markOf: (connectionId: string) => AiMark;
}

const NO_MARKS: AiMarks = { subscribe: () => () => undefined, markOf: () => null };

/**
 * The tabs of the open connections (mockup figure 5). One tab per connection,
 * named by what the person called it, with a status dot and an icon for the
 * kind (DESIGN.md 3.1.14); the word COM or SSH is there for screen readers. Follows the ARIA tab list pattern: `aria-selected`, and the arrow keys
 * move between tabs, wrapping at the ends. The close button sits inside the
 * drawn tab, at its right end, but it is a sibling of the element with the tab
 * role, not inside it: a click on it never also selects the tab, and a tab holds
 * no other control (ARIA). The bar is not drawn when there is no tab.
 * A tab can be dragged sideways, or moved with Ctrl+Shift+Left/Right while it
 * has focus (DESIGN.md 3.1.19). Names are text in text nodes (RL-15).
 */
export function TabBar({
  tabs,
  selected,
  onSelect,
  onClose,
  onNew,
  onMove,
  aiMarks = NO_MARKS,
  timelineLabel,
  timelineSelected = false,
  onSelectTimeline,
}: {
  tabs: readonly SessionView[];
  selected: string | null;
  onSelect: (connectionId: string) => void;
  onClose: (connectionId: string) => void;
  /** Opens the session type dialog, and gets the button to return the focus to (DESIGN.md 3.1.17). */
  onNew: (anchor: HTMLElement) => void;
  /** Put a tab at a new place. Absent, tabs cannot be moved. */
  onMove?: (connectionId: string, toIndex: number) => void;
  /** The state of each tab's AI conversation, for the dot after its name. Absent, no tab has a dot. */
  aiMarks?: AiMarks;
  /** Label for the fixed timeline tab (DESIGN.md 3.1.21). Absent when there is no device. */
  timelineLabel?: string;
  /** Whether the timeline tab is selected. */
  timelineSelected?: boolean;
  /** Called when the timeline tab is clicked. */
  onSelectTimeline?: () => void;
}) {
  const { t } = useTranslation();
  const bar = useRef<HTMLDivElement>(null);
  const order = tabs.map((x) => x.connectionId);
  const boxes = () => {
    const all = new Map<string, DOMRect>();
    bar.current?.querySelectorAll<HTMLElement>(".srx-tab").forEach((el) => {
      all.set(el.dataset.id ?? "", el.getBoundingClientRect());
    });
    return all;
  };
  const drag = useTabDrag(order, boxes, onMove);
  const marks = dropMarks(order, drag.drop);

  const keys = (index: number, e: KeyboardEvent<HTMLElement>) => {
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (step === 0) {
      return;
    }
    e.preventDefault();
    const id = order[index];
    if (e.ctrlKey && e.shiftKey) {
      const to = index + step;
      if (onMove !== undefined && id !== undefined && to >= 0 && to < order.length) {
        onMove(id, to);
      }
      return;
    }
    const next = order[(index + step + order.length) % order.length];
    if (next !== undefined) {
      onSelect(next);
    }
  };

  if (tabs.length === 0) {
    return null;
  }
  return (
    <div ref={bar} className="srx-tabs" role="tablist" aria-label={t("shell.tabs")}>
      {tabs.map((tab, index) => (
        <Tab
          key={tab.connectionId}
          tab={tab}
          index={index}
          selected={tab.connectionId === selected}
          drag={drag}
          mark={marks.get(tab.connectionId)}
          aiMarks={aiMarks}
          onSelect={onSelect}
          onClose={onClose}
          onKey={keys}
        />
      ))}
      {timelineLabel !== undefined && onSelectTimeline !== undefined && (
        <span
          className="srx-tab srx-tab--fixed"
          data-selected={timelineSelected ? "true" : undefined}
        >
          <span
            role="tab"
            className="srx-tab__main"
            aria-selected={timelineSelected}
            tabIndex={timelineSelected ? 0 : -1}
            onClick={onSelectTimeline}
          >
            <Icon name="clock" size={14} />
            <span className="srx-tab__name">{timelineLabel}</span>
          </span>
        </span>
      )}
      <button
        type="button"
        className="srx-tabs__add"
        aria-label={t("shell.newSession")}
        title={t("shell.newSession")}
        aria-haspopup="dialog"
        onClick={(e) => onNew(e.currentTarget)}
      >
        <Icon name="plus" size={14} />
      </button>
    </div>
  );
}

function Tab({
  tab,
  index,
  selected,
  drag,
  mark,
  aiMarks,
  onSelect,
  onClose,
  onKey,
}: {
  tab: SessionView;
  index: number;
  selected: boolean;
  drag: Drag;
  /** Where the drop line is drawn on this tab while another one is dragged. */
  mark: "before" | "after" | undefined;
  aiMarks: AiMarks;
  onSelect: (connectionId: string) => void;
  onClose: (connectionId: string) => void;
  onKey: (index: number, e: KeyboardEvent<HTMLElement>) => void;
}) {
  const { t } = useTranslation();
  const id = tab.connectionId;
  const dragged = drag.drop?.id === id;
  const ai = useSyncExternalStore(aiMarks.subscribe, () => aiMarks.markOf(id));
  return (
    <span
      data-id={id}
      className={tab.kind === "local" ? "srx-tab srx-tab--local" : "srx-tab"}
      data-selected={selected ? "true" : undefined}
      data-dragging={dragged ? "true" : undefined}
      data-drop={mark}
    >
      <span
        role="tab"
        className="srx-tab__main"
        aria-selected={selected}
        tabIndex={selected ? 0 : -1}
        onPointerDown={(e) => drag.down(id, e)}
        onPointerMove={drag.move}
        onPointerUp={drag.up}
        onPointerCancel={drag.up}
        onClick={() => !drag.takeClick() && onSelect(id)}
        onKeyDown={(e) => onKey(index, e)}
      >
        <StatusDot status={tab.status} />
        <span className="srx-tab__kind" title={t(`shell.kind.${tab.kind}`)}>
          <Icon name={kindIcon(tab.kind)} size={14} />
          <span className="srx-vh">{t(`shell.kind.${tab.kind}`)}</span>
        </span>
        <span className="srx-tab__name">{tab.name}</span>
        <AiDot mark={ai} />
      </span>
      <button
        type="button"
        className="srx-tab__x"
        aria-label={t("shell.closeTab", { name: tab.name })}
        onClick={() => onClose(id)}
      >
        <Icon name="close" size={12} />
      </button>
    </span>
  );
}

/**
 * The dot after a tab's name (ADR-0062 B7): its conversation runs, or waits for the person. The
 * dot is drawn only; the word is for screen readers, so the tab's name says the state.
 */
function AiDot({ mark }: { mark: AiMark }) {
  const { t } = useTranslation();
  if (mark === null) {
    return null;
  }
  return (
    <>
      <span className="srx-tab__ai" data-state={mark} aria-hidden="true" />
      <span className="srx-vh">{t(`shell.aiMark.${mark}`)}</span>
    </>
  );
}

/**
 * Which tab edge shows the drop line. `drop.at` is a place among the other tabs:
 * the line goes before the other tab at that place, or after the last one.
 */
function dropMarks(order: readonly string[], drop: Drag["drop"]): Map<string, "before" | "after"> {
  const marks = new Map<string, "before" | "after">();
  if (drop === null) {
    return marks;
  }
  const others = order.filter((o) => o !== drop.id);
  const before = others[drop.at];
  const last = others[others.length - 1];
  if (before !== undefined) {
    marks.set(before, "before");
  } else if (last !== undefined) {
    marks.set(last, "after");
  }
  return marks;
}
