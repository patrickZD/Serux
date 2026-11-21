import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Select } from "../theme/Select";
import type { EndpointInput, EndpointView, KeyChange, Location, Protocol } from "./endpointsApi";

const EFFORTS = ["low", "medium", "high", "xhigh", "max"] as const;

/** What the person is typing. The key lives here only until Save or Cancel. */
interface Draft {
  name: string;
  protocol: Protocol;
  baseUrl: string;
  model: string;
  location: Location;
  effort: string;
  compat: string;
  fallbacksOn: boolean;
  contextTokens: string;
  proxy: string;
  /** For a saved endpoint with a key: what to do with it. */
  keyMode: "keep" | "replace" | "remove";
  key: string;
}

function draftOf(e: EndpointView | null): Draft {
  return {
    name: e?.name ?? "",
    protocol: e?.protocol ?? "anthropic",
    baseUrl: e?.baseUrl ?? "",
    model: e?.model ?? "",
    location: e?.location ?? "cloud",
    effort: e?.effort ?? "",
    compat: e?.compat ?? "",
    fallbacksOn: e?.fallbacks ?? true,
    contextTokens: e?.contextTokens === null || e?.contextTokens === undefined ? "" : String(e.contextTokens),
    proxy: e?.proxy ?? "",
    keyMode: "keep",
    key: "",
  };
}

/** A whole number from the field, or null when it is empty or not one. */
function wholeNumber(text: string): number | null {
  return /^\d+$/.test(text.trim()) ? Number(text.trim()) : null;
}

function keyChange(draft: Draft, hadKey: boolean): KeyChange {
  const typed = draft.key.trim();
  if (draft.keyMode === "remove" && hadKey) {
    return { kind: "remove" };
  }
  // An empty replacement leaves the saved key alone instead of wiping it.
  return typed === "" ? { kind: "keep" } : { kind: "set", value: typed };
}

/**
 * Turns the draft into what the backend takes. Settings that mean something to
 * the other protocol only are sent as null, so a switch of protocol does not
 * carry them along.
 */
function toInput(draft: Draft, saved: EndpointView | null): EndpointInput {
  const anthropic = draft.protocol === "anthropic";
  return {
    id: saved?.id ?? null,
    name: draft.name,
    protocol: draft.protocol,
    baseUrl: draft.baseUrl,
    model: draft.model,
    location: draft.location,
    effort: anthropic && draft.effort !== "" ? draft.effort : null,
    compat: anthropic && draft.compat !== "" ? draft.compat : null,
    proxy: draft.proxy.trim() === "" ? null : draft.proxy.trim(),
    fallbacks: anthropic && !draft.fallbacksOn ? false : null,
    contextTokens: anthropic ? null : wholeNumber(draft.contextTokens),
    key: keyChange(draft, saved?.hasKey ?? false),
  };
}

/** The key part of the form: a field for a new key, or what is saved and how to change it. */
function KeyField({
  draft,
  saved,
  set,
}: {
  draft: Draft;
  saved: EndpointView | null;
  set: (patch: Partial<Draft>) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const showInput = !saved?.hasKey || draft.keyMode === "replace";
  return (
    <>
      <label htmlFor={`${id}-key`}>{t("endpoints.form.key")}</label>
      <div>
        {showInput ? (
          <input
            id={`${id}-key`}
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={draft.key}
            onChange={(e) => set({ key: e.target.value })}
          />
        ) : (
          <>
            <span id={`${id}-key`}>{draft.keyMode === "remove" ? t("endpoints.keyWillGo") : t("endpoints.keySaved")}</span>{" "}
            <button type="button" className="srx-set__btn" onClick={() => set({ keyMode: "replace", key: "" })}>
              {t("endpoints.form.replaceKey")}
            </button>{" "}
            {draft.keyMode !== "remove" && (
              <button type="button" className="srx-set__btn" onClick={() => set({ keyMode: "remove", key: "" })}>
                {t("endpoints.form.deleteKey")}
              </button>
            )}
          </>
        )}
      </div>
    </>
  );
}

/** Settings that only one protocol reads. */
function ProtocolFields({ draft, set }: { draft: Draft; set: (patch: Partial<Draft>) => void }) {
  const { t } = useTranslation();
  const id = useId();
  if (draft.protocol === "openai") {
    return (
      <>
        <label htmlFor={`${id}-ctx`}>{t("endpoints.form.contextTokens")}</label>
        <input
          id={`${id}-ctx`}
          className="srx-set__num"
          inputMode="numeric"
          value={draft.contextTokens}
          onChange={(e) => set({ contextTokens: e.target.value })}
        />
      </>
    );
  }
  return (
    <>
      <label htmlFor={`${id}-effort`}>{t("endpoints.form.effort")}</label>
      <Select id={`${id}-effort`} value={draft.effort} onChange={(e) => set({ effort: e.target.value })}>
        <option value="">{t("endpoints.form.effortDefault")}</option>
        {EFFORTS.map((level) => (
          <option key={level} value={level}>
            {t(`endpoints.form.efforts.${level}`)}
          </option>
        ))}
      </Select>
      <label htmlFor={`${id}-compat`}>{t("endpoints.form.compat")}</label>
      <Select id={`${id}-compat`} value={draft.compat} onChange={(e) => set({ compat: e.target.value })}>
        <option value="">{t("endpoints.form.compatAuto")}</option>
        <option value="minimal">{t("endpoints.form.compatMinimal")}</option>
      </Select>
      <label htmlFor={`${id}-fb`}>{t("endpoints.form.fallbacks")}</label>
      <input
        id={`${id}-fb`}
        type="checkbox"
        checked={draft.fallbacksOn}
        onChange={(e) => set({ fallbacksOn: e.target.checked })}
      />
    </>
  );
}

/**
 * The add and edit form (DESIGN.md 4.10.3). The key is typed into a password
 * field, sent once with Save, and gone from the window after Save or Cancel. A
 * saved key is never shown: only that it exists, and how to replace or delete it.
 */
export function EndpointForm({
  saved,
  failure,
  busy,
  onSave,
  onCancel,
}: {
  /** The endpoint being edited, or `null` for a new one. */
  saved: EndpointView | null;
  failure: string | null;
  busy: boolean;
  onSave: (input: EndpointInput) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const [draft, setDraft] = useState<Draft>(() => draftOf(saved));
  const set = (patch: Partial<Draft>) => setDraft((d) => ({ ...d, ...patch }));
  const text = (key: "name" | "baseUrl" | "model" | "proxy", label: string) => (
    <>
      <label htmlFor={`${id}-${key}`}>{label}</label>
      <input id={`${id}-${key}`} value={draft[key]} onChange={(e) => set({ [key]: e.target.value })} />
    </>
  );
  return (
    <form
      className="srx-ep__form"
      onSubmit={(e) => {
        e.preventDefault();
        onSave(toInput(draft, saved));
      }}
    >
      <div className="srx-set__grid">
        {text("name", t("endpoints.form.name"))}
        <label htmlFor={`${id}-protocol`}>{t("endpoints.form.protocol")}</label>
        <Select
          id={`${id}-protocol`}
          value={draft.protocol}
          onChange={(e) => set({ protocol: e.target.value as Protocol })}
        >
          <option value="anthropic">{t("endpoints.protocol.anthropic")}</option>
          <option value="openai">{t("endpoints.protocol.openai")}</option>
        </Select>
        {text("baseUrl", t("endpoints.form.baseUrl"))}
        {text("model", t("endpoints.form.model"))}
        <label htmlFor={`${id}-location`}>{t("endpoints.form.location")}</label>
        <Select
          id={`${id}-location`}
          value={draft.location}
          onChange={(e) => set({ location: e.target.value as Location })}
        >
          <option value="cloud">{t("endpoints.location.cloud")}</option>
          <option value="private">{t("endpoints.location.private")}</option>
        </Select>
        <KeyField draft={draft} saved={saved} set={set} />
        <ProtocolFields draft={draft} set={set} />
        {text("proxy", t("endpoints.form.proxy"))}
      </div>
      {failure !== null && (
        <p role="alert" className="srx-set__err">
          {failure}
        </p>
      )}
      <div className="srx-ep__act">
        <button type="submit" className="srx-set__btn" disabled={busy}>
          {t("endpoints.form.save")}
        </button>
        <button type="button" className="srx-set__btn" onClick={onCancel}>
          {t("endpoints.form.cancel")}
        </button>
      </div>
    </form>
  );
}
