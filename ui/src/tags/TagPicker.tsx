import "./tags.css";

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { createTag, searchTags, type TagSearch, type TagView } from "../device/api";
import { TagPill } from "./TagPill";

/**
 * Search the tag library, pick a tag, or create one that does not exist yet
 * (ADR-0041, AC-54). Ordering and the "offer create" decision come from the
 * backend, so there is one rule for both and the list is never re-sorted here.
 */
export function TagPicker({
  onPick,
  onClose,
  exclude = [],
}: {
  onPick: (id: string) => void;
  onClose?: () => void;
  /** Tag ids the device already has. They are not listed again. */
  exclude?: readonly string[];
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<TagSearch>({ tags: [], offerCreate: false });
  const [error, setError] = useState<string | null>(null);
  // Each search gets a number. An answer that is not for the newest search is
  // dropped, so a slow reply to "g" cannot overwrite the reply to "glo".
  const latest = useRef(0);

  useEffect(() => {
    const mine = ++latest.current;
    searchTags(query)
      .then((result) => {
        if (mine === latest.current) {
          setFound(result);
        }
      })
      .catch((reason: unknown) => {
        if (mine === latest.current) {
          setError(reason instanceof Error ? reason.message : String(reason));
        }
      });
  }, [query]);

  const rows: TagView[] = found.tags.filter((tag) => !exclude.includes(tag.id));
  const trimmed = query.trim();

  const create = () => {
    setError(null);
    createTag(trimmed)
      .then((catalog) => {
        // The backend made the id from the name. Find the tag it just stored.
        const made = catalog.tags.find((tag) => tag.name === trimmed);
        if (made !== undefined) {
          onPick(made.id);
        }
      })
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
      });
  };

  return (
    <div className="srx-tagpick">
      <div className="srx-tagpick__query">
        <input
          type="search"
          autoFocus
          value={query}
          aria-label={t("tags.searchLabel")}
          placeholder={t("tags.searchPlaceholder")}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              onClose?.();
            } else if (e.key === "Enter" && rows[0] !== undefined) {
              onPick(rows[0].id);
            }
          }}
        />
      </div>
      {error !== null && <div role="alert">{error}</div>}
      <div role="listbox">
        {rows.map((tag, index) => (
          <button
            key={tag.id}
            type="button"
            role="option"
            aria-selected={index === 0}
            className="srx-tagpick__item"
            onClick={() => onPick(tag.id)}
          >
            <TagPill tag={tag} />
            <span className="srx-tagpick__count">
              {t("tags.devices", { count: tag.devicesUsing })}
            </span>
          </button>
        ))}
        {found.offerCreate && trimmed !== "" && (
          <button
            type="button"
            className="srx-tagpick__item srx-tagpick__new"
            onClick={create}
          >
            {t("tags.create", { name: trimmed })}
          </button>
        )}
      </div>
    </div>
  );
}
