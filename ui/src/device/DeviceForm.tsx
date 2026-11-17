import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { TagPicker } from "../tags/TagPicker";
import { TagPill } from "../tags/TagPill";
import type { Catalog, DeviceForm as DeviceFormData, DeviceView } from "./api";

/**
 * New or edit device (mockup figure 5, F-DEV-01, AC-60). Only the name is
 * required: model, software version and tags may stay empty. The backend owns
 * the cleaning rules (trimming, length, duplicate tags), so this form sends what
 * was typed and shows the backend's refusal if there is one.
 */
export function DeviceForm({
  catalog,
  initial,
  onSubmit,
  onCancel,
}: {
  catalog: Catalog;
  initial?: DeviceView;
  onSubmit: (form: DeviceFormData) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const [name, setName] = useState(initial?.name ?? "");
  const [modelNo, setModelNo] = useState(initial?.modelNo ?? "");
  const [softwareVersion, setSoftwareVersion] = useState(initial?.softwareVersion ?? "");
  const [tags, setTags] = useState<string[]>(initial?.tags ?? []);
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const tagById = new Map(catalog.tags.map((tag) => [tag.id, tag]));

  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    if (busy) {
      return;
    }
    if (name.trim() === "") {
      setError(t("device.nameRequired"));
      return;
    }
    setError(null);
    setBusy(true);
    // Blank optional fields go as null, so "left empty" means one thing everywhere.
    onSubmit({
      name,
      modelNo: modelNo.trim() === "" ? null : modelNo,
      softwareVersion: softwareVersion.trim() === "" ? null : softwareVersion,
      tags,
    })
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => setBusy(false));
  };

  return (
    <form onSubmit={submit} noValidate>
      <h2>{initial === undefined ? t("device.newTitle") : t("device.editTitle")}</h2>

      <label htmlFor={`${ids}-name`}>{t("device.name")}</label>
      <input
        id={`${ids}-name`}
        required
        value={name}
        onChange={(e) => setName(e.target.value)}
      />

      <label htmlFor={`${ids}-model`}>
        {t("device.model")} <span>{t("device.optional")}</span>
      </label>
      <input
        id={`${ids}-model`}
        list={`${ids}-models`}
        value={modelNo}
        onChange={(e) => setModelNo(e.target.value)}
      />
      <datalist id={`${ids}-models`}>
        {catalog.modelSuggestions.map((m) => (
          <option key={m} value={m} />
        ))}
      </datalist>

      <label htmlFor={`${ids}-sw`}>
        {t("device.software")} <span>{t("device.optional")}</span>
      </label>
      <input
        id={`${ids}-sw`}
        list={`${ids}-sws`}
        value={softwareVersion}
        onChange={(e) => setSoftwareVersion(e.target.value)}
      />
      <datalist id={`${ids}-sws`}>
        {catalog.softwareVersionSuggestions.map((v) => (
          <option key={v} value={v} />
        ))}
      </datalist>

      <div>
        <span>
          {t("device.tagsLabel")} <span>{t("device.optional")}</span>
        </span>
        <div>
          {tags.map((id) => {
            const tag = tagById.get(id);
            return tag === undefined ? null : (
              <TagPill
                key={id}
                tag={tag}
                onRemove={(removed) => setTags(tags.filter((x) => x !== removed))}
              />
            );
          })}
          <button type="button" onClick={() => setPicking(!picking)}>
            + {t("device.addTag")}
          </button>
        </div>
        {picking && (
          <TagPicker
            exclude={tags}
            onClose={() => setPicking(false)}
            onPick={(id) => {
              setTags(tags.includes(id) ? tags : [...tags, id]);
              setPicking(false);
            }}
          />
        )}
      </div>

      {error !== null && <div role="alert">{error}</div>}

      <div>
        <button type="button" onClick={onCancel}>
          {t("device.cancel")}
        </button>
        <button type="submit" disabled={busy}>
          {t("device.save")}
        </button>
      </div>
    </form>
  );
}
