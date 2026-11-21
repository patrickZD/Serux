import "../device/device.css";
import "./tags.css";

import { useState } from "react";
import { useTranslation } from "react-i18next";

import {
  deleteTag,
  renameTag,
  setTagColor,
  setTagTerms,
  tagDeleteImpact,
  TAG_COLORS,
  type Catalog,
  type TagColor,
  type TagView,
} from "../device/api";
import { CustomWords } from "../device/CustomWords";
import { Icon } from "../theme/Icon";
import { DraggableCard } from "../theme/DraggableCard";
import { Select } from "../theme/Select";
import { TagPill } from "./TagPill";

/**
 * The tag library: rename, recolour, delete (F-DEV-06, AC-54). Deleting a tag
 * that devices still carry asks first and says how many are affected.
 */
export function TagManager({
  catalog,
  onChange,
}: {
  catalog: Catalog;
  onChange: (next: Catalog) => void;
}) {
  const { t } = useTranslation();
  const [error, setError] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  const [wordsOf, setWordsOf] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<{ tag: TagView; count: number } | null>(null);

  const run = (action: Promise<Catalog>) => {
    setError(null);
    action.then(onChange).catch((reason: unknown) => {
      setError(reason instanceof Error ? reason.message : String(reason));
    });
  };

  const askDelete = (tag: TagView) => {
    setError(null);
    tagDeleteImpact(tag.id)
      .then((count) => {
        if (count === 0) {
          run(deleteTag(tag.id));
        } else {
          setConfirm({ tag, count });
        }
      })
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
      });
  };

  if (catalog.tags.length === 0) {
    return <p className="srx-panel__empty">{t("tags.empty")}</p>;
  }

  return (
    <div>
      {error !== null && (
        <div role="alert" className="srx-panel__alert">
          {error}
        </div>
      )}
      <ul className="srx-panel__list">
        {catalog.tags.map((tag) => (
          <li key={tag.id} className="srx-tagmgr__row">
            {renaming?.id === tag.id ? (
              <input
                autoFocus
                aria-label={t("tags.renameTag", { name: tag.name })}
                value={renaming.name}
                onChange={(e) => setRenaming({ id: tag.id, name: e.target.value })}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    run(renameTag(tag.id, renaming.name));
                    setRenaming(null);
                  } else if (e.key === "Escape") {
                    setRenaming(null);
                  }
                }}
              />
            ) : (
              <>
                <TagPill tag={tag} />
                <button
                  type="button"
                  className="srx-panel__icon"
                  aria-label={t("tags.renameTag", { name: tag.name })}
                  onClick={() => setRenaming({ id: tag.id, name: tag.name })}
                >
                  <Icon name="edit" />
                </button>
              </>
            )}
            <Select
              aria-label={t("tags.colorOf", { name: tag.name })}
              value={tag.color}
              onChange={(e) => run(setTagColor(tag.id, e.target.value as TagColor))}
            >
              {TAG_COLORS.map((color) => (
                <option key={color} value={color}>
                  {t(`tags.colors.${color}`)}
                </option>
              ))}
            </Select>
            <span className="srx-tagpick__count srx-tagmgr__count">
              {t("tags.devices", { count: tag.devicesUsing })}
            </span>
            <button
              type="button"
              className="srx-tagmgr__words"
              aria-label={t("tags.wordsOf", { name: tag.name })}
              aria-expanded={wordsOf === tag.id}
              onClick={() => setWordsOf(wordsOf === tag.id ? null : tag.id)}
            >
              {t("tags.words", { count: (tag.customTerms ?? []).length })}
            </button>
            <button
              type="button"
              className="srx-panel__icon"
              aria-label={t("tags.deleteTag", { name: tag.name })}
              onClick={() => askDelete(tag)}
            >
              <Icon name="trash" />
            </button>
            {wordsOf === tag.id && (
              <div className="srx-tagmgr__editor">
                <CustomWords
                  terms={tag.customTerms ?? []}
                  onChange={(terms) => run(setTagTerms(tag.id, terms))}
                />
              </div>
            )}
          </li>
        ))}
      </ul>
      {confirm !== null && (
        <div className="srx-dialog-backdrop">
          <DraggableCard role="alertdialog" aria-modal="true" className="srx-panel__confirm">
            <p>{t("tags.deleteWarning", { count: confirm.count })}</p>
            <div className="srx-panel__confirm-actions">
              <button type="button" onClick={() => setConfirm(null)}>
                {t("tags.cancel")}
              </button>
              <button
                type="button"
                className="srx-panel__danger"
                onClick={() => {
                  run(deleteTag(confirm.tag.id));
                  setConfirm(null);
                }}
              >
                {t("tags.confirmDelete")}
              </button>
            </div>
          </DraggableCard>
        </div>
      )}
    </div>
  );
}
