import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { Select } from "../theme/Select";
import type { KeyChange } from "./endpointsApi";
import type { ProviderInput, ProviderView, SearchKind } from "./searchApi";

const KINDS: readonly SearchKind[] = ["searxng", "deepseek", "brave"];

/** What the person is typing. The key lives here only until Save or Cancel. */
interface Draft {
  name: string;
  kind: SearchKind;
  baseUrl: string;
  enabled: boolean;
  /** For a saved service with a key: what to do with it. */
  keyMode: "keep" | "replace" | "remove";
  key: string;
}

function draftOf(p: ProviderView | null): Draft {
  return {
    name: p?.name ?? "",
    kind: p?.kind ?? "searxng",
    baseUrl: p?.baseUrl ?? "",
    enabled: p?.enabled ?? false,
    keyMode: "keep",
    key: "",
  };
}

function keyChange(draft: Draft, hadKey: boolean): KeyChange {
  const typed = draft.key.trim();
  if (draft.keyMode === "remove" && hadKey) {
    return { kind: "remove" };
  }
  // An empty replacement leaves the saved key alone instead of wiping it.
  return typed === "" ? { kind: "keep" } : { kind: "set", value: typed };
}

/** Only `searxng` has an address of its own; the other two are fixed. */
function toInput(draft: Draft, saved: ProviderView | null): ProviderInput {
  return {
    id: saved?.id ?? null,
    name: draft.name,
    kind: draft.kind,
    baseUrl: draft.kind === "searxng" && draft.baseUrl.trim() !== "" ? draft.baseUrl.trim() : null,
    enabled: draft.enabled,
    key: keyChange(draft, saved?.hasKey ?? false),
  };
}

/** A saved key is never shown: only that it exists, and how to replace or delete it. */
function KeyField({
  draft,
  saved,
  set,
}: {
  draft: Draft;
  saved: ProviderView | null;
  set: (patch: Partial<Draft>) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const showInput = !saved?.hasKey || draft.keyMode === "replace";
  return (
    <>
      <label htmlFor={`${id}-key`}>{t("webSearch.form.key")}</label>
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
            <span id={`${id}-key`}>{draft.keyMode === "remove" ? t("webSearch.keyWillGo") : t("webSearch.keySaved")}</span>{" "}
            <button type="button" className="srx-set__btn" onClick={() => set({ keyMode: "replace", key: "" })}>
              {t("webSearch.form.replaceKey")}
            </button>{" "}
            {draft.keyMode !== "remove" && (
              <button type="button" className="srx-set__btn" onClick={() => set({ keyMode: "remove", key: "" })}>
                {t("webSearch.form.deleteKey")}
              </button>
            )}
          </>
        )}
      </div>
      {draft.kind === "searxng" && (
        <>
          <span aria-hidden="true" />
          <p className="srx-set__soon srx-set__gridnote">{t("webSearch.form.keyOptional")}</p>
        </>
      )}
    </>
  );
}

/**
 * The add and edit form (DESIGN.md 4.10.4). The key is typed into a password
 * field, sent once with Save, and gone from the window after Save or Cancel.
 */
export function SearchForm({
  saved,
  failure,
  busy,
  onSave,
  onCancel,
}: {
  /** The service being edited, or `null` for a new one. */
  saved: ProviderView | null;
  failure: string | null;
  busy: boolean;
  onSave: (input: ProviderInput) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const [draft, setDraft] = useState<Draft>(() => draftOf(saved));
  const set = (patch: Partial<Draft>) => setDraft((d) => ({ ...d, ...patch }));
  return (
    <form
      className="srx-ep__form"
      onSubmit={(e) => {
        e.preventDefault();
        onSave(toInput(draft, saved));
      }}
    >
      <div className="srx-set__grid">
        <label htmlFor={`${id}-name`}>{t("webSearch.form.name")}</label>
        <input id={`${id}-name`} value={draft.name} onChange={(e) => set({ name: e.target.value })} />
        <label htmlFor={`${id}-kind`}>{t("webSearch.form.kind")}</label>
        <Select
          id={`${id}-kind`}
          value={draft.kind}
          disabled={saved !== null}
          onChange={(e) => set({ kind: e.target.value as SearchKind })}
        >
          {KINDS.map((kind) => (
            <option key={kind} value={kind}>
              {t(`webSearch.kinds.${kind}`)}
            </option>
          ))}
        </Select>
        {draft.kind === "searxng" ? (
          <>
            <label htmlFor={`${id}-url`}>{t("webSearch.form.baseUrl")}</label>
            <input id={`${id}-url`} value={draft.baseUrl} onChange={(e) => set({ baseUrl: e.target.value })} />
          </>
        ) : (
          <>
            <span>{t("webSearch.form.address")}</span>
            <span>{t(`webSearch.fixedAddress.${draft.kind}`)}</span>
          </>
        )}
        <KeyField draft={draft} saved={saved} set={set} />
        <label htmlFor={`${id}-on`}>{t("webSearch.form.enabled")}</label>
        <input
          id={`${id}-on`}
          type="checkbox"
          checked={draft.enabled}
          onChange={(e) => set({ enabled: e.target.checked })}
        />
      </div>
      {failure !== null && (
        <p role="alert" className="srx-set__err">
          {failure}
        </p>
      )}
      <div className="srx-ep__act">
        <button type="submit" className="srx-set__btn" disabled={busy}>
          {t("webSearch.form.save")}
        </button>
        <button type="button" className="srx-set__btn" onClick={onCancel}>
          {t("webSearch.form.cancel")}
        </button>
      </div>
    </form>
  );
}
