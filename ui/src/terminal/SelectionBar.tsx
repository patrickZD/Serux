import { useTranslation } from "react-i18next";

// ADR-0034: the three buttons that float by a selection in a serial or SSH
// terminal. The bar is drawn over the terminal and pushes no row. Only the text
// and the place of the selection are state; no terminal byte goes through here.

/** Size the placement assumes; the CSS gives the bar the same height and a width near it. */
export const BAR_WIDTH_PX = 236;
export const BAR_HEIGHT_PX = 28;
const GAP_PX = 6;

/** Where the selection is, in terminal cells counted from the top left of the screen. */
export interface BarGeometry {
  startRow: number;
  startCol: number;
  endRow: number;
  endCol: number;
  cellW: number;
  cellH: number;
  /** Left edge of the screen inside the panel (the time column is to its left). */
  originX: number;
  boxW: number;
  boxH: number;
}

export interface BarPlace {
  left: number;
  top: number;
  flipped: boolean;
}

/**
 * Right of the end of the selection on the same line; above the first selected
 * row when the right side is too narrow; below the last row when the first row
 * is at the top edge and there is no room above.
 */
export function placeBar(g: BarGeometry): BarPlace {
  const rowTop = g.endRow * g.cellH;
  const right = g.originX + g.endCol * g.cellW + GAP_PX;
  if (right + BAR_WIDTH_PX <= g.boxW) {
    return { left: right, top: Math.max(0, rowTop - (BAR_HEIGHT_PX - g.cellH) / 2), flipped: false };
  }
  const left = Math.max(0, Math.min(g.originX + g.startCol * g.cellW, g.boxW - BAR_WIDTH_PX));
  const above = g.startRow * g.cellH - BAR_HEIGHT_PX - GAP_PX / 2;
  if (above >= 0) {
    return { left, top: above, flipped: true };
  }
  return { left, top: (g.endRow + 1) * g.cellH + GAP_PX / 2, flipped: true };
}

/**
 * "Ask AI", "Send to chat" and "Copy". `canAsk` is false when nothing can take a
 * reference (no sidebar wired), which leaves Copy only. `hint` says why a
 * selection could not be quoted.
 */
export function SelectionBar({
  left,
  top,
  canAsk,
  hint,
  onAsk,
  onSend,
  onCopy,
}: {
  left: number;
  top: number;
  canAsk: boolean;
  hint: string | null;
  onAsk: () => void;
  onSend: () => void;
  onCopy: () => void;
}) {
  const { t } = useTranslation();
  // A press must not move the focus off the terminal: that would end the selection.
  const keep = (e: React.MouseEvent) => e.preventDefault();
  return (
    <div className="srx-selbar" style={{ left, top }} role="toolbar" aria-label={t("selbar.label")} onMouseDown={keep}>
      {canAsk && (
        <>
          <button type="button" className="srx-selbar__btn srx-selbar__btn--main" onMouseDown={keep} onClick={onAsk}>
            {t("selbar.ask")}
          </button>
          <button type="button" className="srx-selbar__btn" onMouseDown={keep} onClick={onSend}>
            {t("selbar.send")}
          </button>
        </>
      )}
      <button type="button" className="srx-selbar__btn" onMouseDown={keep} onClick={onCopy}>
        {t("selbar.copy")}
      </button>
      {hint !== null && (
        <span role="status" className="srx-selbar__hint">
          {hint}
        </span>
      )}
    </div>
  );
}
