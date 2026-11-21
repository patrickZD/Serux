import "../theme/dialog.css";

import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";

import type { EndpointView } from "../settings/endpointsApi";
import { TagPicker } from "../tags/TagPicker";
import { TagPill } from "../tags/TagPill";
import type { Catalog, DeviceForm as DeviceFormData, DeviceView } from "./api";
import { useDraggable } from "../theme/useDraggable";
import { AiEgress, type AiValue } from "./AiEgress";

/**
 * New or edit device (mockup figure 8, F-DEV-01, AC-60). Only the name is
 * required: model, software version and tags may stay empty. The backend owns
 * the cleaning rules (trimming, length, duplicate tags), so this form sends what
 * was typed and shows the backend's refusal if there is one.
 */
export function DeviceForm({
  catalog,
  initial,
  endpoints = [],
  onSubmit,
  onCancel,
}: {
  catalog: Catalog;
  initial?: DeviceView;
  /** Endpoints to choose from in the AI egress section (edit only). */
  endpoints?: EndpointView[];
  onSubmit: (form: DeviceFormData) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLFormElement>();
  const [name, setName] = useState(initial?.name ?? "");
  const [modelNo, setModelNo] = useState(initial?.modelNo ?? "");
  const [softwareVersion, setSoftwareVersion] = useState(
    initial?.softwareVersion ?? "",
  );
  const [tags, setTags] = useState<string[]>(initial?.tags ?? []);
  const [ai, setAi] = useState<AiValue>({
    endpoint: initial?.endpoint ?? null,
    redactionOff: initial?.redactionOff ?? [],
    customTerms: initial?.customTerms ?? [],
  });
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
      // A new device has no id yet, so its AI settings start empty and are edited later.
      ...(initial === undefined ? {} : { ai }),
    })
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => setBusy(false));
  };

  return (
    <div className="srx-dialog-backdrop">
      <form
        className="srx-nf srx-nf--narrow"
        ref={drag.cardRef}
        style={drag.cardStyle}
        onSubmit={submit}
        noValidate
        aria-labelledby={`${ids}-title`}
      >
        <div className="srx-nf__hd" {...drag.handleProps}>
          <Icon name="devices" size={16} />
          <h2 id={`${ids}-title`}>
            {initial === undefined
              ? t("device.newTitle")
              : t("device.editTitle")}
          </h2>
          <button type="button" className="srx-nf__x" aria-label={t("app.close")} onClick={onCancel}>
            <Icon name="close" size={14} />
          </button>
        </div>

        <div className="srx-nf__bd">
          <div className="srx-nf__g srx-nf__g--one">
            <label className="srx-nf__lb" htmlFor={`${ids}-name`}>
              {t("device.name")}
            </label>
            <input
              id={`${ids}-name`}
              type="text"
              required
              value={name}
              onChange={(e) => setName(e.target.value)}
            />

            <label className="srx-nf__lb" htmlFor={`${ids}-model`}>
              {t("device.model")}
              <span className="srx-nf__opt">{t("device.optional")}</span>
            </label>
            <input
              id={`${ids}-model`}
              type="text"
              list={`${ids}-models`}
              value={modelNo}
              onChange={(e) => setModelNo(e.target.value)}
            />
            <datalist id={`${ids}-models`}>
              {catalog.modelSuggestions.map((m) => (
                <option key={m} value={m} />
              ))}
            </datalist>

            <label className="srx-nf__lb" htmlFor={`${ids}-sw`}>
              {t("device.software")}
              <span className="srx-nf__opt">{t("device.optional")}</span>
            </label>
            <input
              id={`${ids}-sw`}
              type="text"
              list={`${ids}-sws`}
              value={softwareVersion}
              onChange={(e) => setSoftwareVersion(e.target.value)}
            />
            <datalist id={`${ids}-sws`}>
              {catalog.softwareVersionSuggestions.map((v) => (
                <option key={v} value={v} />
              ))}
            </datalist>

            <span className="srx-nf__lb">
              {t("device.tagsLabel")}
              <span className="srx-nf__opt">{t("device.optional")}</span>
            </span>
            <div className="srx-nf__tags">
              {tags.map((id) => {
                const tag = tagById.get(id);
                return tag === undefined ? null : (
                  <TagPill
                    key={id}
                    tag={tag}
                    onRemove={(removed) =>
                      setTags(tags.filter((x) => x !== removed))
                    }
                  />
                );
              })}
              <button
                type="button"
                className="srx-nf__add"
                onClick={() => setPicking(!picking)}
              >
                + {t("device.addTag")}
              </button>
            </div>
          </div>

          {picking && (
            <div className="srx-nf__picker">
              <TagPicker
                exclude={tags}
                onClose={() => setPicking(false)}
                onPick={(id) => {
                  setTags(tags.includes(id) ? tags : [...tags, id]);
                  setPicking(false);
                }}
              />
            </div>
          )}

          {initial !== undefined && (
            <AiEgress value={ai} endpoints={endpoints} onChange={setAi} />
          )}

          {error !== null && (
            <p role="alert" className="srx-nf__alert">
              {error}
            </p>
          )}
        </div>

        <div className="srx-nf__ft">
          <button type="button" onClick={onCancel}>
            {t("device.cancel")}
          </button>
          <button type="submit" disabled={busy}>
            {t("device.save")}
          </button>
        </div>
      </form>
    </div>
  );
}
