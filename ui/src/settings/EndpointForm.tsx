import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { Select } from "../theme/Select";
import type { EndpointInput, EndpointView, KeyChange, Location, Protocol } from "./endpointsApi";

/** Every level the window has words for, lowest first. */
const EFFORTS = ["low", "medium", "high", "xhigh", "max"] as const;
/** How long the model field stays unchanged before the backend is asked again. */
const EFFORT_LOOKUP_DELAY_MS = 300;

/** Asks the backend which effort levels a model name accepts (`endpoint_efforts`). */
export type EffortLookup = (model: string, protocol: string) => Promise<string[]>;

/** What the backend said about one model name. */
interface EffortAnswer {
  model: string;
  levels: readonly string[];
}

/** What the person is typing. The key lives here only until Save or Cancel. */
interface Draft {
  name: string;
  protocol: Protocol;
  baseUrl: string;
  model: string;
  location: Location;
  effort: string;
  contextTokens: string;
  maxOutputTokens: string;
  vision: boolean;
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
    contextTokens: e?.contextTokens === null || e?.contextTokens === undefined ? "" : String(e.contextTokens),
    maxOutputTokens:
      e?.maxOutputTokens === null || e?.maxOutputTokens === undefined ? "" : String(e.maxOutputTokens),
    vision: e?.vision ?? false,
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

/** The levels to offer: the ones the model accepts that the window has words for. */
function offeredEfforts(answer: EffortAnswer | null): string[] {
  return EFFORTS.filter((level) => answer?.levels.includes(level) ?? false);
}

/**
 * The effort to save (DESIGN.md 4.10.3 `effort`). A level the model does not
 * accept becomes the default. While the answer for the name now in the field
 * is still on its way the draft is kept: a quick Save must not lose a saved
 * level, and the adapter steps an unsupported one down anyway (`clamp_effort`).
 */
function effortToSend(draft: Draft, answer: EffortAnswer | null): string | null {
  if (draft.effort === "") {
    return null;
  }
  if (answer === null || answer.model !== draft.model.trim()) {
    return draft.effort;
  }
  return offeredEfforts(answer).includes(draft.effort) ? draft.effort : null;
}

/**
 * Turns the draft into what the backend takes. Settings that mean something to
 * the other protocol only are sent as null, so a switch of protocol does not
 * carry them along.
 */
function toInput(draft: Draft, saved: EndpointView | null, answer: EffortAnswer | null): EndpointInput {
  const anthropic = draft.protocol === "anthropic";
  return {
    id: saved?.id ?? null,
    name: draft.name,
    protocol: draft.protocol,
    baseUrl: draft.baseUrl,
    model: draft.model,
    location: draft.location,
    effort: anthropic ? effortToSend(draft, answer) : null,
    proxy: draft.proxy.trim() === "" ? null : draft.proxy.trim(),
    contextTokens: anthropic ? null : wholeNumber(draft.contextTokens),
    maxOutputTokens: wholeNumber(draft.maxOutputTokens),
    vision: draft.vision,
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
  const [visible, setVisible] = useState(false);
  const showInput = !saved?.hasKey || draft.keyMode === "replace";
  return (
    <>
      <label htmlFor={`${id}-key`}>{t("endpoints.form.key")}</label>
      <div>
        {showInput ? (
          <span className="srx-set__key-row">
            <input
              id={`${id}-key`}
              type={visible ? "text" : "password"}
              autoComplete="off"
              spellCheck={false}
              value={draft.key}
              onChange={(e) => set({ key: e.target.value })}
            />
            <button
              type="button"
              className="srx-set__icon srx-set__key-eye"
              aria-label={t(visible ? "endpoints.form.hideKey" : "endpoints.form.showKey")}
              title={t(visible ? "endpoints.form.hideKey" : "endpoints.form.showKey")}
              onClick={() => setVisible((v) => !v)}
            >
              <Icon name={visible ? "eyeOff" : "eye"} size={14} />
            </button>
          </span>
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

/**
 * Asks which effort levels the model in the field accepts. The first question
 * goes at once; after that, `EFFORT_LOOKUP_DELAY_MS` after the field last
 * changed. An answer for a name that is no longer in the field is dropped. A
 * failed lookup counts as "no levels". `null` until the first answer.
 */
function useEffortAnswer(model: string, protocol: Protocol, lookup: EffortLookup): EffortAnswer | null {
  const [answer, setAnswer] = useState<EffortAnswer | null>(null);
  const asked = useRef(false);
  useEffect(() => {
    const name = model.trim();
    let current = true;
    const ask = () => {
      asked.current = true;
      const settle = (levels: readonly string[]) => {
        if (current) {
          setAnswer({ model: name, levels });
        }
      };
      void lookup(name, protocol).then(settle, () => settle([]));
    };
    const timer = setTimeout(ask, asked.current ? EFFORT_LOOKUP_DELAY_MS : 0);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [model, protocol, lookup]);
  return answer;
}

/** Thinking effort: only the levels the model accepts, and nothing when it accepts none. */
function EffortField({
  draft,
  levels,
  set,
}: {
  draft: Draft;
  levels: readonly string[];
  set: (patch: Partial<Draft>) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  if (levels.length === 0) {
    return null;
  }
  // A saved level the model does not accept shows, and is saved, as the default.
  const value = levels.includes(draft.effort) ? draft.effort : "";
  return (
    <>
      <label htmlFor={`${id}-effort`}>{t("endpoints.form.effort")}</label>
      <Select id={`${id}-effort`} value={value} onChange={(e) => set({ effort: e.target.value })}>
        <option value="">{t("endpoints.form.effortDefault")}</option>
        {levels.map((level) => (
          <option key={level} value={level}>
            {t(`endpoints.form.efforts.${level}`)}
          </option>
        ))}
      </Select>
    </>
  );
}

/** Settings that depend on the protocol. Effort is shown for both; context size for OpenAI only. */
function ProtocolFields({
  draft,
  levels,
  set,
}: {
  draft: Draft;
  levels: readonly string[];
  set: (patch: Partial<Draft>) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  return (
    <>
      {draft.protocol === "openai" && (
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
      )}
      <label htmlFor={`${id}-out`}>{t("endpoints.form.maxOutputTokens")}</label>
      <input
        id={`${id}-out`}
        className="srx-set__num"
        inputMode="numeric"
        value={draft.maxOutputTokens}
        onChange={(e) => set({ maxOutputTokens: e.target.value })}
      />
      <EffortField draft={draft} levels={levels} set={set} />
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
  efforts,
  onSave,
  onCancel,
}: {
  /** The endpoint being edited, or `null` for a new one. */
  saved: EndpointView | null;
  failure: string | null;
  busy: boolean;
  /** Keep it the same function between renders, or the model is asked about again. */
  efforts: EffortLookup;
  onSave: (input: EndpointInput) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const [draft, setDraft] = useState<Draft>(() => draftOf(saved));
  const answer = useEffortAnswer(draft.model, draft.protocol, efforts);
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
        onSave(toInput(draft, saved, answer));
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
        <ProtocolFields draft={draft} levels={offeredEfforts(answer)} set={set} />
        <label htmlFor={`${id}-vision`}>{t("endpoints.form.vision")}</label>
        <input
          id={`${id}-vision`}
          type="checkbox"
          checked={draft.vision}
          onChange={(e) => set({ vision: e.target.checked })}
        />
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
