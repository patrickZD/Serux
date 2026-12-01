import { useCallback, useEffect, useRef, useState, type RefObject } from "react";

import type { ConvKey } from "./api";
import type { AttachApi, AttachResult } from "./attachApi";
import { mergeFiles, type AttachNote } from "./attachments";
import type { ReferenceCard } from "./references";

/**
 * Attaching files to the next message (DESIGN.md 3.6, 4.17.5): the attach button, and files
 * dropped on the AI panel. Rust picks and reads; this only turns what it reports into cards, so
 * no file byte and no path is here. A drop counts when the pointer is over `panelRef`; Rust
 * reports it in physical pixels. Files belong to the tab `convKey`: a pick names it, and a drop
 * reaches Rust without a key, so the hook tells Rust the shown tab whenever it changes.
 */
export function useAttach(opts: {
  api: AttachApi;
  cards: readonly ReferenceCard[];
  onCards: (next: ReferenceCard[]) => void;
  panelRef: RefObject<HTMLElement | null>;
  convKey: ConvKey;
}) {
  const { api, panelRef, convKey } = opts;
  const [dropping, setDropping] = useState(false);
  const [note, setNote] = useState<AttachNote | null>(null);
  // The listeners are set up once; they read the cards as they are now.
  const latest = useRef(opts.cards);
  latest.current = opts.cards;
  const change = useRef(opts.onCards);
  change.current = opts.onCards;

  const apply = useCallback(
    (result: AttachResult) => {
      const merged = mergeFiles(latest.current, result);
      setNote(merged.notes[0] ?? null);
      // An image that got no card (a duplicate, or one too many) is let go.
      for (const file of result.files) {
        if (file.kind === "image" && !merged.cards.some((c) => c.image?.id === file.id)) {
          void api.release(convKey, file.id);
        }
      }
      if (merged.cards.length !== latest.current.length) {
        change.current(merged.cards);
      }
    },
    [api, convKey],
  );

  const over = useCallback(
    (x: number, y: number): boolean => {
      const box = panelRef.current?.getBoundingClientRect();
      if (box === undefined) {
        return false;
      }
      const ratio = window.devicePixelRatio || 1;
      const [px, py] = [x / ratio, y / ratio];
      return px >= box.left && px <= box.right && py >= box.top && py <= box.bottom;
    },
    [panelRef],
  );

  useEffect(() => {
    const drag = api.onDrag((p) => setDropping(p.phase === "over" && over(p.x, p.y)));
    const drop = api.onDrop((d) => {
      setDropping(false);
      if (over(d.x, d.y)) {
        apply(d);
      }
    });
    return () => {
      void drag.then((off) => off());
      void drop.then((off) => off());
    };
  }, [api, apply, over]);

  useEffect(() => {
    void api.setTarget(convKey);
  }, [api, convKey]);

  const pick = useCallback(async () => {
    setNote(null);
    apply(await api.pick(convKey));
  }, [api, apply, convKey]);

  return { dropping, note, pick };
}
