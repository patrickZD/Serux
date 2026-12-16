import "./tags.css";

import { useEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { createTag, searchTags, type TagSearch, type TagView } from "../device/api";
import { TagPill } from "./TagPill";

/**
 * The backend's answer for `query`. Each search gets a number and an answer
 * that is not for the newest search is dropped, so a slow reply to "g" cannot
 * overwrite the reply to "glo".
 */
function useTagSearch(query: string, setError: (message: string) => void) {
  const [found, setFound] = useState<TagSearch>({ tags: [], offerCreate: false });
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
  }, [query, setError]);
  return found;
}

/** A mouse press outside `root` and outside `anchor` calls `onClose`. */
function useOutsidePress(
  root: RefObject<HTMLElement | null>,
  anchor: RefObject<HTMLElement | null> | undefined,
  onClose: (() => void) | undefined,
) {
  useEffect(() => {
    if (onClose === undefined) {
      return;
    }
    const away = (e: MouseEvent) => {
      const target = e.target as Node;
      // A press on the anchor is left to it: it opens and closes the picker itself.
      const inside = root.current?.contains(target) === true || anchor?.current?.contains(target) === true;
      if (!inside) {
        onClose();
      }
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [root, anchor, onClose]);
}

/**
 * Search the tag library, pick a tag, or create one that does not exist yet
 * (ADR-0041, AC-54). Ordering and the "offer create" decision come from the
 * backend, so there is one rule for both and the list is never re-sorted here.
 *
 * Closing (DESIGN.md 3.7, 2026-11-24): `onClose` is called after a tag is
 * picked or created, on Escape and on a mouse press outside the picker and its
 * `anchor`. After a pick, a create or Escape the focus goes back to `anchor`;
 * after a press outside it stays where the press put it.
 */
export function TagPicker({
  onPick,
  onClose,
  exclude = [],
  anchor,
}: {
  /** The picked tag, with its row so a caller with an older tag list can show it. */
  onPick: (id: string, tag: TagView) => void;
  onClose?: () => void;
  /** Tag ids the device already has. They are not listed again. */
  exclude?: readonly string[];
  /** The control that opened the picker. */
  anchor?: RefObject<HTMLElement | null>;
}) {
  const [query, setQueryText] = useState("");
  // The one row drawn lit and taken by Enter: the first row until the pointer moves it.
  const [lit, setLit] = useState(0);
  const setQuery = (next: string) => {
    setQueryText(next);
    setLit(0);
  };
  const [error, setError] = useState<string | null>(null);
  // "New tag" taken with nothing typed: the field asks for the name.
  const [asking, setAsking] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const found = useTagSearch(query, setError);
  const root = useRef<HTMLDivElement>(null);
  useOutsidePress(root, anchor, onClose);

  const rows: TagView[] = found.tags.filter((tag) => !exclude.includes(tag.id));
  const trimmed = query.trim();

  const pick = (tag: TagView) => {
    onPick(tag.id, tag);
    anchor?.current?.focus();
    onClose?.();
  };
  const create = () => {
    setError(null);
    createTag(trimmed)
      .then((catalog) => {
        // The backend made the id from the name. Find the tag it just stored.
        const made = catalog.tags.find((tag) => tag.name === trimmed);
        if (made !== undefined) {
          pick(made);
        }
      })
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
      });
  };
  const escape = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      // Used here: a page that also closes on Escape must leave this one alone.
      e.preventDefault();
      anchor?.current?.focus();
      onClose?.();
    }
  };

  return (
    <div className="srx-tagpick" ref={root} onKeyDown={escape}>
      <QueryBox
        query={query}
        onQuery={setQuery}
        onEnter={() => {
          const row = rows[lit] ?? rows[0];
          if (row !== undefined) pick(row);
        }}
        asking={asking && trimmed === ""}
        inputRef={field}
      />
      {error !== null && <div role="alert">{error}</div>}
      <TagRows
        rows={rows}
        lit={lit}
        onLight={setLit}
        create={trimmed === "" ? "" : found.offerCreate ? trimmed : null}
        onPick={pick}
        onCreate={
          trimmed === ""
            ? () => {
                setAsking(true);
                field.current?.focus();
              }
            : create
        }
      />
    </div>
  );
}

/** The search field. Enter picks the first row and never submits a form around the picker. */
function QueryBox(props: {
  query: string;
  onQuery: (q: string) => void;
  onEnter: () => void;
  asking: boolean;
  inputRef: RefObject<HTMLInputElement | null>;
}) {
  const { t } = useTranslation();
  return (
    <div className="srx-tagpick__query">
      <input
        ref={props.inputRef}
        type="search"
        autoFocus
        value={props.query}
        aria-label={t("tags.searchLabel")}
        placeholder={props.asking ? t("tags.newPlaceholder") : t("tags.searchPlaceholder")}
        onChange={(e) => props.onQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            props.onEnter();
          }
        }}
      />
    </div>
  );
}

/**
 * The matching tags, then "Create" when the backend offers it (`create` is the name). With
 * nothing typed (`create` is empty) the row reads "New tag", so it is plain where a tag is made.
 */
function TagRows(props: {
  rows: TagView[];
  lit: number;
  onLight: (index: number) => void;
  create: string | null;
  onPick: (tag: TagView) => void;
  onCreate: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div role="listbox">
      {props.rows.map((tag, index) => (
        <button
          key={tag.id}
          type="button"
          role="option"
          data-lit={index === props.lit ? "" : undefined}
          onMouseEnter={() => props.onLight(index)}
          className="srx-tagpick__item"
          onClick={() => props.onPick(tag)}
        >
          <TagPill tag={tag} />
          <span className="srx-tagpick__count">{t("tags.devices", { count: tag.devicesUsing })}</span>
        </button>
      ))}
      {props.create !== null && (
        <button type="button" className="srx-tagpick__item srx-tagpick__new" onClick={props.onCreate}>
          {props.create === "" ? t("tags.new") : t("tags.create", { name: props.create })}
        </button>
      )}
    </div>
  );
}
