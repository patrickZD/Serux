import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ConversationStore } from "../ai/conversationStore";
import { readWidth, writeWidth } from "../shell/paneLayout";
import { Splitter } from "../shell/Splitter";
import { MirrorStrip, type Reveal } from "./MirrorStrip";
import type { MirrorApi } from "./mirrorApi";
import "./bottomPanel.css";

// DESIGN.md 3.1.20: the height is kept in the window's localStorage like the side bars' widths.
export const BOTTOM_HEIGHT_KEY = "serux.layout.bottomHeight";
export const BOTTOM_RANGE = { min: 80, max: 480, def: 160 } as const;

export interface BottomPanelProps {
  /** The connection id of the SSH tab. */
  connectionId: string;
  store: ConversationStore;
  api: MirrorApi;
  /** The same command as the sidebar's stop (`ai.stop`, RL-05). */
  onStop: () => void;
  /** "View in mirror bar" of the task timeline: open the panel and show this call (DESIGN.md 3.6.4). */
  reveal?: Reveal | null;
}

/**
 * The panel under the terminal of an SSH tab. It has one page, "AI", the mirror strip. It starts
 * folded, opens when a command starts to run or wait, and stays where the person put it after
 * that. Folded, the strip stays mounted so it keeps what arrives.
 */
export function BottomPanel({ connectionId, store, api, onStop, reveal = null }: BottomPanelProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [height, setHeight] = useState(() => readWidth(BOTTOM_HEIGHT_KEY, BOTTOM_RANGE));
  const wasBusy = useRef(false);
  useEffect(() => {
    if (reveal !== null) setOpen(true);
  }, [reveal]);

  const onActive = useCallback((busy: boolean) => {
    if (busy && !wasBusy.current) {
      setOpen(true);
    }
    wasBusy.current = busy;
  }, []);
  const onHeight = useCallback((value: number) => {
    setHeight(value);
    writeWidth(BOTTOM_HEIGHT_KEY, value);
  }, []);

  return (
    <section className="srx-bottom" aria-label={t("mirror.title")}>
      {open && (
        <Splitter
          value={height}
          min={BOTTOM_RANGE.min}
          max={BOTTOM_RANGE.max}
          defaultValue={BOTTOM_RANGE.def}
          direction={-1}
          orientation="horizontal"
          onChange={onHeight}
          label={t("mirror.resize")}
        />
      )}
      <button
        type="button"
        className="srx-bottom__head"
        aria-expanded={open}
        aria-label={open ? t("mirror.collapse") : t("mirror.expand")}
        onClick={() => setOpen(!open)}
      >
        {t("mirror.title")}
      </button>
      <div className="srx-bottom__body" hidden={!open} style={{ height }}>
        <MirrorStrip connectionId={connectionId} store={store} api={api} onStop={onStop} onActive={onActive} reveal={reveal} />
      </div>
    </section>
  );
}
