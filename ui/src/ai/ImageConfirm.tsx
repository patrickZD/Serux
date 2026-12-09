import "../theme/dialog.css";
import "../device/device.css";

import { useId, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { useDraggable } from "../theme/useDraggable";
import { ImagePreview, ImageThumb } from "./ImageThumb";

export interface ConfirmImage {
  id: string;
  name: string;
  mediaType?: string;
}

/**
 * The yes before images go out (ADR-0063 I2). An image cannot be redacted, so the person looks at
 * every image of this message and says yes to them. Nothing is remembered: the next message that
 * carries an image asks again. Cancel has the focus and Esc is Cancel, so a stray Enter sends
 * nothing. The backend refuses any image that is not in the list this answer gives.
 */
export function ImageConfirm({
  images,
  onSend,
  onCancel,
}: {
  images: readonly ConfirmImage[];
  onSend: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const [large, setLarge] = useState<ConfirmImage | null>(null);
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape" && large === null) {
      e.preventDefault();
      e.stopPropagation();
      onCancel();
    }
  };
  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        className="srx-nf srx-imgcfm"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={onKeyDown}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <h2 id={`${ids}-title`}>{t("ref.image.confirmTitle", { count: images.length })}</h2>
        </div>
        <ul className="srx-nf__bd srx-imgcfm__list" aria-label={t("ref.image.confirmList")}>
          {images.map((image) => (
            <li key={image.id} className="srx-imgcfm__item">
              <ImageThumb id={image.id} name={image.name} mediaType={image.mediaType} onOpen={() => setLarge(image)} />
              <span className="srx-imgcfm__name">{image.name}</span>
            </li>
          ))}
        </ul>
        <div className="srx-nf__ft">
          <button type="button" onClick={onSend}>
            {t("ref.image.send")}
          </button>
          <button type="button" autoFocus onClick={onCancel}>
            {t("ref.image.cancel")}
          </button>
        </div>
      </div>
      {large !== null && (
        <ImagePreview id={large.id} name={large.name} mediaType={large.mediaType} onClose={() => setLarge(null)} />
      )}
    </div>
  );
}
