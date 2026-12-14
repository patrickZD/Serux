import "../theme/dialog.css";

import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { SuggestInput } from "../theme/SuggestInput";

import type { EndpointView } from "../settings/endpointsApi";
import { TagPicker } from "../tags/TagPicker";
import { TagPill } from "../tags/TagPill";
import type {
  AiSettingsForm,
  Catalog,
  DeviceForm as DeviceFormData,
  DeviceView,
  TagView,
} from "./api";
import { useDraggable } from "../theme/useDraggable";
import { AiEgress } from "./AiEgress";
import { SavedLogins, type SavedLoginsApi } from "./SavedLogins";
import { SavedPasswords, type SavedPasswordsApi } from "./SavedPasswords";

/**
 * The AI settings a save sends: the chosen endpoint, and the stored redaction
 * fields exactly as they came. The window no longer edits those (DESIGN.md
 * F-DEV-07, 2026-11-24), so a save neither wipes them nor reports a change.
 */
function aiToSave(device: DeviceView, endpoint: string | null): AiSettingsForm {
  return {
    endpoint,
    redactionOff: device.redactionOff ?? [],
    customTerms: device.customTerms ?? [],
  };
}

/**
 * A free name for a device whose name is already used: `base-2`, `base-3`, ...
 * Comparison ignores case and surrounding spaces (DESIGN.md 3.7). Null when the
 * name is not taken. The device being edited is not compared with itself.
 */
export function uniqueNameSuggestion(
  name: string,
  devices: readonly DeviceView[],
  selfId?: string,
): string | null {
  const key = (s: string) => s.trim().toLowerCase();
  const others = devices.filter((d) => d.id !== selfId);
  const taken = new Set(others.map((d) => key(d.name)));
  const same = others.find((d) => key(d.name) === key(name));
  if (name.trim() === "" || same === undefined) {
    return null;
  }
  // Build on the existing device's own spelling, so the suggestion reads like its siblings.
  const base = same.name.trim();
  let n = 2;
  while (taken.has(key(`${base}-${n}`))) {
    n += 1;
  }
  return `${base}-${n}`;
}

/** The tags row: the pills, "+ Add", and the picker under them (DESIGN.md 3.7). */
function TagField({
  catalog,
  tags,
  onChange,
}: {
  catalog: Catalog;
  tags: string[];
  onChange: (next: string[]) => void;
}) {
  const { t } = useTranslation();
  const [picking, setPicking] = useState(false);
  // Tags created in the picker since the form opened: `catalog` predates them.
  const [created, setCreated] = useState<TagView[]>([]);
  const add = useRef<HTMLButtonElement>(null);
  const tagById = new Map([...catalog.tags, ...created].map((tag) => [tag.id, tag]));

  const pick = (id: string, tag: TagView) => {
    if (!tagById.has(id)) {
      setCreated([...created, tag]);
    }
    onChange(tags.includes(id) ? tags : [...tags, id]);
  };

  return (
    <>
      <span className="srx-nf__lb">
        {t("device.tagsLabel")}
        <span className="srx-nf__opt">{t("device.optional")}</span>
      </span>
      <div className="srx-nf__tags">
        {tags.map((id) => {
          const tag = tagById.get(id);
          return tag === undefined ? null : (
            <TagPill key={id} tag={tag} onRemove={(removed) => onChange(tags.filter((x) => x !== removed))} />
          );
        })}
        <button type="button" ref={add} className="srx-nf__add" onClick={() => setPicking(!picking)}>
          + {t("device.addTag")}
        </button>
      </div>
      {picking && (
        <div className="srx-nf__picker">
          <TagPicker exclude={tags} anchor={add} onClose={() => setPicking(false)} onPick={pick} />
        </div>
      )}
    </>
  );
}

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
  savedPasswordsApi,
  savedLoginsApi,
  onSubmit,
  onCancel,
}: {
  catalog: Catalog;
  initial?: DeviceView;
  /** Endpoints to choose from in the AI egress section (edit only). */
  endpoints?: EndpointView[];
  /** Where the saved SSH passwords come from (edit only). Tests put in their own. */
  savedPasswordsApi?: SavedPasswordsApi;
  savedLoginsApi?: SavedLoginsApi;
  onSubmit: (form: DeviceFormData) => Promise<void>;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLFormElement>();
  const [name, setName] = useState(initial?.name ?? "");
  const [modelNo, setModelNo] = useState(initial?.modelNo ?? "");
  const [hardwareVersion, setHardwareVersion] = useState(initial?.hardwareVersion ?? "");
  const [softwareVersion, setSoftwareVersion] = useState(
    initial?.softwareVersion ?? "",
  );
  const [tags, setTags] = useState<string[]>(initial?.tags ?? []);
  const [endpoint, setEndpoint] = useState<string | null>(initial?.endpoint ?? null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // A light hint only: the backend has no uniqueness rule, so saving is never blocked.
  const suggestion = uniqueNameSuggestion(name, catalog.devices, initial?.id);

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
      hardwareVersion: hardwareVersion.trim() === "" ? null : hardwareVersion,
      softwareVersion: softwareVersion.trim() === "" ? null : softwareVersion,
      tags,
      // A new device has no id yet, so its AI settings start empty and are edited later.
      ...(initial === undefined ? {} : { ai: aiToSave(initial, endpoint) }),
    })
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => setBusy(false));
  };

  return (
    <div className="srx-dialog-backdrop srx-dialog-backdrop--center">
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
            {suggestion !== null && (
              <p className="srx-nf__dup" data-testid="name-dup-hint">
                {t("device.nameTaken")}{" "}
                <button type="button" className="srx-nf__dupuse" onClick={() => setName(suggestion)}>
                  {t("device.useName", { name: suggestion })}
                </button>
              </p>
            )}

            <label className="srx-nf__lb" htmlFor={`${ids}-model`}>
              {t("device.model")}
              <span className="srx-nf__opt">{t("device.optional")}</span>
            </label>
            <SuggestInput
              id={`${ids}-model`}
              value={modelNo}
              onChange={setModelNo}
              suggestions={catalog.modelSuggestions}
              placeholder={t("device.modelExample")}
              toggleLabel={t("device.suggestions")}
              create={{
                label: (name) => (name === "" ? t("device.newModel") : t("device.newModelNamed", { name })),
                placeholder: t("device.newModelHint"),
              }}
            />

            <label className="srx-nf__lb" htmlFor={`${ids}-hw`}>
              {t("device.hardware")}
              <span className="srx-nf__opt">{t("device.optional")}</span>
            </label>
            <SuggestInput
              id={`${ids}-hw`}
              value={hardwareVersion}
              onChange={setHardwareVersion}
              suggestions={catalog.hardwareVersionSuggestions ?? []}
              placeholder={t("device.hardwareExample")}
              toggleLabel={t("device.suggestions")}
              create={{
                label: (name) => (name === "" ? t("device.newHardware") : t("device.newHardwareNamed", { name })),
                placeholder: t("device.newHardwareHint"),
              }}
            />

            <label className="srx-nf__lb" htmlFor={`${ids}-sw`}>
              {t("device.software")}
              <span className="srx-nf__opt">{t("device.optional")}</span>
            </label>
            <SuggestInput
              id={`${ids}-sw`}
              value={softwareVersion}
              onChange={setSoftwareVersion}
              suggestions={catalog.softwareVersionSuggestions}
              toggleLabel={t("device.suggestions")}
              create={{
                label: (name) => (name === "" ? t("device.newSoftware") : t("device.newSoftwareNamed", { name })),
                placeholder: t("device.newSoftwareHint"),
              }}
            />

            <TagField catalog={catalog} tags={tags} onChange={setTags} />
          </div>

          {initial !== undefined && (
            <AiEgress endpoint={endpoint} endpoints={endpoints} onChange={setEndpoint} />
          )}
          {initial !== undefined && (
            <SavedPasswords deviceId={initial.id} api={savedPasswordsApi} />
          )}
          {initial !== undefined && <SavedLogins deviceId={initial.id} api={savedLoginsApi} />}

          {error !== null && (
            <p role="alert" className="srx-nf__alert">
              {error}
            </p>
          )}
        </div>

        <div className="srx-nf__ft">
          <button type="submit" disabled={busy}>
            {t("device.save")}
          </button>
          <button type="button" onClick={onCancel}>
            {t("device.cancel")}
          </button>
        </div>
      </form>
    </div>
  );
}
