import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { ImagePreview, ImageThumb } from "./ImageThumb";
import type { ReferenceCard as Card } from "./references";

/** `2026-11-20T16:30:00.123+08:00` as `2026-11-20 16:30:00.123`. */
const full = (time: string) => time.replace("T", " ").slice(0, 23);

/** The end of the range: the time alone when it is the same day as the start. */
function endOf(from: string, to: string): string {
  return from.slice(0, 10) === to.slice(0, 10) ? full(to).slice(11) : full(to);
}

/**
 * One quoted piece of the terminal (F-CTX-03): where it came from and how much,
 * with the quoted lines on demand. The lines are the record's text and are shown
 * as text only (RL-15); the text that goes out is redacted and read by the
 * backend, not taken from here (RL-03, RL-08).
 */
export function ReferenceCard({
  card,
  onRemove,
  onJump,
}: {
  card: Card;
  onRemove: (id: string) => void;
  onJump: (card: Card) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const bodyId = useId();
  if (card.image !== undefined) {
    return <ImageCard card={card} image={card.image} onRemove={onRemove} />;
  }
  if (card.pdf !== undefined) {
    return <PdfCard card={card} onRemove={onRemove} />;
  }
  // An attached file has no record and no time (DESIGN.md 4.17.5).
  const fromRecord = card.file === undefined;
  return (
    <li className="srx-ref">
      <div className="srx-ref__head">
        <span className="srx-ref__src">
          {card.file !== undefined
            ? `${card.deviceName} · ${t("ref.quoteLines", { count: card.count })}`
            : `${card.deviceName} · ${card.connection}`}
        </span>
        <button
          type="button"
          className="srx-ref__btn"
          aria-expanded={open}
          aria-controls={open ? bodyId : undefined}
          onClick={() => setOpen((v) => !v)}
        >
          {t(open ? "ref.hidePreview" : "ref.preview")}
        </button>
        {card.file === undefined && (
          <button type="button" className="srx-ref__btn" onClick={() => onJump(card)}>
            {t("ref.jump")}
          </button>
        )}
        <button
          type="button"
          className="srx-ref__icon"
          title={t("ref.remove")}
          aria-label={t("ref.remove")}
          onClick={() => onRemove(card.id)}
        >
          <Icon name="close" size={12} />
        </button>
      </div>
      {/* An attached file card has no meta row: name, lines, preview and Remove only. */}
      {card.file === undefined && (
        <div className="srx-ref__meta">
          {fromRecord && (
            <>
              <span>
                {full(card.fromTime)} {t("ref.to")} {endOf(card.fromTime, card.toTime)}
              </span>
              <span>
                {t("ref.lines")} {card.count}
              </span>
            </>
          )}
          <span>
            {t("ref.bytes")} {card.bytes}
          </span>
        </div>
      )}
      {open && (
        <pre id={bodyId} className="srx-ref__text" aria-label={t("ref.previewOf")}>
          {card.lines.join("\n")}
        </pre>
      )}
    </li>
  );
}

/** The card of an attached PDF (ADR-0070): the name, a PDF label and Remove. Nothing else is written. */
function PdfCard({ card, onRemove }: { card: Card; onRemove: (id: string) => void }) {
  const { t } = useTranslation();
  return (
    <li className="srx-ref">
      <div className="srx-ref__head">
        <span className="srx-ref__src">{`${card.deviceName} · ${t("ref.pdfLabel")}`}</span>
        <button
          type="button"
          className="srx-ref__icon"
          title={t("ref.remove")}
          aria-label={t("ref.remove")}
          onClick={() => onRemove(card.id)}
        >
          <Icon name="close" size={12} />
        </button>
      </div>
    </li>
  );
}

/**
 * The card of an attached image (ADR-0063, figure 27): the thumbnail, the name and Remove. Nothing
 * else is written on it. Clicking the thumbnail opens the large preview.
 */
function ImageCard({
  card,
  image,
  onRemove,
}: {
  card: Card;
  image: { id: string; mediaType: string };
  onRemove: (id: string) => void;
}) {
  const { t } = useTranslation();
  const [large, setLarge] = useState(false);
  return (
    <li className="srx-ref srx-ref--image">
      <ImageThumb id={image.id} name={card.deviceName} mediaType={image.mediaType} onOpen={() => setLarge(true)} />
      <span className="srx-ref__src">{card.deviceName}</span>
      <button
        type="button"
        className="srx-ref__icon"
        title={t("ref.remove")}
        aria-label={t("ref.remove")}
        onClick={() => onRemove(card.id)}
      >
        <Icon name="close" size={12} />
      </button>
      {large && (
        <ImagePreview id={image.id} name={card.deviceName} mediaType={image.mediaType} onClose={() => setLarge(false)} />
      )}
    </li>
  );
}
