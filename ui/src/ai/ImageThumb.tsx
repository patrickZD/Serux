import "../theme/dialog.css";

import { createContext, useContext, useEffect, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import type { Reference } from "./api";

import { Icon } from "../theme/Icon";
import { useDraggable } from "../theme/useDraggable";

/**
 * Where the window gets the pixels of an attached image (ADR-0063 I7): a command that returns
 * the bytes of the token's own image, or `null` when the app no longer holds it. The window
 * shows them from a `blob:` URL; it never loads an address and never renders them as HTML (RL-15).
 */
export interface ImageSource {
  load: (id: string) => Promise<ArrayBuffer | null>;
}

const NO_IMAGES: ImageSource = { load: async () => null };

export const ImageSourceContext = createContext<ImageSource>(NO_IMAGES);

export type ImageUrl = { state: "loading" } | { state: "gone" } | { state: "ready"; url: string };

/** A `blob:` URL for the image `id`, released when the component goes. */
export function useImageUrl(id: string, mediaType: string | undefined): ImageUrl {
  const source = useContext(ImageSourceContext);
  const [shown, setShown] = useState<ImageUrl>({ state: "loading" });
  useEffect(() => {
    let url: string | null = null;
    let cancelled = false;
    void source.load(id).then((bytes) => {
      if (cancelled) {
        return;
      }
      if (bytes === null) {
        setShown({ state: "gone" });
        return;
      }
      url = URL.createObjectURL(new Blob([bytes], { type: mediaType ?? "" }));
      setShown({ state: "ready", url });
    });
    return () => {
      cancelled = true;
      if (url !== null) {
        URL.revokeObjectURL(url);
      }
    };
  }, [source, id, mediaType]);
  return shown;
}

/**
 * The small picture of an image card. A click opens the large preview (`onOpen`). An image the
 * app no longer holds, such as one of a resumed conversation, is the one fixed line.
 */
export function ImageThumb({
  id,
  name,
  mediaType,
  onOpen,
}: {
  id: string;
  name: string;
  mediaType?: string;
  onOpen?: () => void;
}) {
  const { t } = useTranslation();
  const image = useImageUrl(id, mediaType);
  if (image.state === "gone") {
    return <span className="srx-ref__gone">{t("ref.image.gone")}</span>;
  }
  if (image.state === "loading") {
    return <span className="srx-ref__thumb srx-ref__thumb--wait" aria-hidden="true" />;
  }
  return (
    <button
      type="button"
      className="srx-ref__thumb"
      aria-label={t("ref.image.open", { name })}
      title={name}
      onClick={onOpen}
    >
      <img src={image.url} alt="" />
    </button>
  );
}

/** The large preview of one image. Esc and the close button close it. */
export function ImagePreview({
  id,
  name,
  mediaType,
  onClose,
}: {
  id: string;
  name: string;
  mediaType?: string;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const image = useImageUrl(id, mediaType);
  const drag = useDraggable<HTMLDivElement>();
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    }
  };
  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t("ref.image.preview", { name })}
        className="srx-nf srx-imgprev"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onKeyDown={onKeyDown}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <h2>{name}</h2>
          <button type="button" className="srx-nf__x" autoFocus onClick={onClose} aria-label={t("ref.image.close")}>
            <Icon name="close" size={14} />
          </button>
        </div>
        <div className="srx-nf__bd srx-imgprev__bd">
          {image.state === "ready" ? (
            <img src={image.url} alt={name} className="srx-imgprev__img" />
          ) : (
            <span className="srx-ref__gone">{t("ref.image.gone")}</span>
          )}
        </div>
      </div>
    </div>
  );
}

/**
 * The images a sent message carried, under its text. The app holds the pixels while it runs; a
 * message of a resumed conversation has none, and shows the fixed line instead (ADR-0063 I4).
 */
export function SentImages({ refs }: { refs: readonly Reference[] }) {
  const { t } = useTranslation();
  const [large, setLarge] = useState<string | null>(null);
  const images = refs.filter((r): r is Extract<Reference, { kind: "image" }> => "kind" in r && r.kind === "image");
  if (images.length === 0) {
    return null;
  }
  return (
    <ul className="srx-ai__sentimgs" aria-label={t("ref.image.sentList")}>
      {images.map((image) => (
        <li key={image.id}>
          <ImageThumb id={image.id} name={t("ref.image.sent")} onOpen={() => setLarge(image.id)} />
        </li>
      ))}
      {large !== null && <ImagePreview id={large} name={t("ref.image.sent")} onClose={() => setLarge(null)} />}
    </ul>
  );
}
