import "./tags.css";

import { useTranslation } from "react-i18next";

import type { TagColor } from "../device/api";
import { Icon } from "../theme/Icon";
import { hueColor } from "./hue";

/** A row shows at most this many tags and folds the rest into "+N" (F-DEV-06). */
export const MAX_VISIBLE_TAGS = 3;

export interface PillTag {
  id: string;
  name: string;
  color: TagColor;
}

/** One capsule. The colour is a variable reference, so no colour value is written here. */
export function TagPill({
  tag,
  onRemove,
}: {
  tag: PillTag;
  onRemove?: (id: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <span
      className="srx-tagpill"
      style={{ "--tc": hueColor(tag.color) } as React.CSSProperties}
    >
      {tag.name}
      {onRemove !== undefined && (
        <button
          type="button"
          className="srx-tagpill__x"
          aria-label={t("tags.remove", { name: tag.name })}
          onClick={() => onRemove(tag.id)}
        >
          <Icon name="close" size={10} />
        </button>
      )}
    </span>
  );
}

/** The first three tags, then "+N" with the hidden names in its tooltip. */
export function TagPillRow({ tags }: { tags: readonly PillTag[] }) {
  if (tags.length === 0) {
    return null;
  }
  const hidden = tags.slice(MAX_VISIBLE_TAGS);
  return (
    <span className="srx-tagrow">
      {tags.slice(0, MAX_VISIBLE_TAGS).map((tag) => (
        <TagPill key={tag.id} tag={tag} />
      ))}
      {hidden.length > 0 && (
        <span
          className="srx-tagpill srx-tagpill--more"
          title={hidden.map((tag) => tag.name).join(", ")}
        >
          +{hidden.length}
        </span>
      )}
    </span>
  );
}
