import "./search.css";

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";

import { Icon } from "../theme/Icon";
import { asEndpointFailure, type EndpointFailure } from "./endpointsApi";
import { SearchForm } from "./SearchForm";
import { searchReason } from "./searchReason";
import type { ProviderInput, ProviderView, SearchApi, SearchList, TestResult } from "./searchApi";

/** Failure codes the window has words for. Anything else gets the plain one. */
const KNOWN_CODES = new Set(["notFound", "credentialStore", "notPersistent", "storage"]);

function failureText(t: TFunction, failure: EndpointFailure): string {
  if (failure.code === "invalid") {
    return t("webSearch.errors.invalid", { message: searchReason(t, failure.message) });
  }
  if (failure.code === "fileProblem") {
    return t("webSearch.errors.fileProblem");
  }
  return t(`webSearch.errors.${KNOWN_CODES.has(failure.code) ? failure.code : "unknown"}`);
}

/** What one test shows. */
interface TestState {
  running: boolean;
  result: TestResult | null;
  failure: EndpointFailure | null;
}

const IDLE: TestState = { running: false, result: null, failure: null };

/** A failed test, under the row: it is an alert, so it gets its own line. */
function TestFailure({ state }: { state: TestState }) {
  const { t } = useTranslation();
  if (state.failure !== null) {
    return (
      <p role="alert" className="srx-set__err srx-ws__err">
        {failureText(t, state.failure)}
      </p>
    );
  }
  if (state.result === null || state.result.status === "ok") {
    return null;
  }
  return (
    <p role="alert" className="srx-set__err srx-ws__err">
      {t(`webSearch.test.${state.result.status}`, { ms: state.result.ms })}
    </p>
  );
}

/** Figure 14: the address in monospace, then " · " and a passed test. Only status and time. */
function AddressLine({ provider, state }: { provider: ProviderView; state: TestState }) {
  const { t } = useTranslation();
  const address = provider.baseUrl ?? (provider.kind === "searxng" ? "" : t(`webSearch.fixedAddress.${provider.kind}`));
  const ok = state.result?.status === "ok" ? t("webSearch.test.ok", { ms: state.result.ms }) : null;
  return (
    <div className="srx-ws__ds" aria-live="polite">
      <span className="srx-ws__addr">{address}</span>
      {ok !== null && (
        <>
          <span aria-hidden="true"> · </span>
          <span className="srx-ws__ok">{ok}</span>
        </>
      )}
    </div>
  );
}

/** The pills after the name: on or off, and the key (figure 14 `.pill`). */
function Pills({ provider }: { provider: ProviderView }) {
  const { t } = useTranslation();
  const key = provider.hasKey
    ? { text: t("webSearch.keySaved"), tone: "ok" }
    : provider.kind === "searxng"
      ? { text: t("webSearch.noKeyNeeded"), tone: "" }
      : { text: t("webSearch.noKeySaved"), tone: "warn" };
  const pill = (tone: string) => (tone === "" ? "srx-ws__pill" : `srx-ws__pill srx-ws__pill--${tone}`);
  return (
    <>
      <span className={pill(provider.enabled ? "ok" : "")}>
        {provider.enabled ? t("webSearch.enabled") : t("webSearch.disabled")}
      </span>
      <span className={pill(key.tone)}>{key.text}</span>
    </>
  );
}

function Row({
  provider,
  state,
  asking,
  actions,
}: {
  provider: ProviderView;
  state: TestState;
  asking: boolean;
  actions: {
    toggle: (on: boolean) => void;
    test: () => void;
    edit: () => void;
    ask: () => void;
    keep: () => void;
    remove: () => void;
  };
}) {
  const { t } = useTranslation();
  // Figure 14 `.prow`: name and pills, the address line under them, actions at the right.
  return (
    <li className="srx-ws__row" aria-label={provider.name}>
      <div className="srx-ws__nm">
        <b>{provider.name}</b>
        <Pills provider={provider} />
      </div>
      <AddressLine provider={provider} state={state} />
      <div className="srx-ws__ac">
        <button
          type="button"
          className="srx-ws__btn"
          disabled={state.running}
          aria-label={t("webSearch.test.button")}
          onClick={actions.test}
        >
          {state.running ? t("webSearch.test.running") : t("webSearch.test.short")}
        </button>
        <button
          type="button"
          role="switch"
          className="srx-ws__sw"
          aria-checked={provider.enabled}
          aria-label={t("webSearch.toggle", { name: provider.name })}
          onClick={() => actions.toggle(!provider.enabled)}
        >
          <i />
        </button>
        {/* Not in figure 14, which draws no way to edit or delete: kept as two quiet icons. */}
        <button type="button" className="srx-ws__icon" aria-label={t("webSearch.edit")} title={t("webSearch.edit")} onClick={actions.edit}>
          <Icon name="edit" size={14} />
        </button>
        <button type="button" className="srx-ws__icon" aria-label={t("webSearch.remove")} title={t("webSearch.remove")} onClick={actions.ask}>
          <Icon name="trash" size={14} />
        </button>
      </div>
      {asking && (
        <div className="srx-set__ask" role="alertdialog" aria-label={t("webSearch.removeTitle")}>
          <p>{t("webSearch.removeBody", { name: provider.name })}</p>
          <div className="srx-set__ask-act">
            <button type="button" onClick={actions.keep}>
              {t("webSearch.removeKeep")}
            </button>
            <button type="button" className="srx-set__danger" onClick={actions.remove}>
              {t("webSearch.removeConfirm")}
            </button>
          </div>
        </div>
      )}
      <TestFailure state={state} />
    </li>
  );
}

/**
 * One list of text entries with a field to add to it: the allowed domains and
 * the private hosts. The whole list is sent on every change; the backend tidies
 * it and refuses what is not an entry.
 */
function EntryList({
  label,
  items,
  placeholder,
  addLabel,
  onChange,
}: {
  label: string;
  items: string[];
  placeholder: string;
  addLabel: string;
  /** Resolves to why the list was refused, or null when it was saved. */
  onChange: (next: string[]) => Promise<EndpointFailure | null>;
}) {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  // The reason is shown here, next to the field: at the top of the page it was out
  // of sight and the button looked as if it did nothing.
  const [error, setError] = useState<string | null>(null);
  const submit = async (next: string[]): Promise<boolean> => {
    const failure = await onChange(next);
    setError(failure === null ? null : failureText(t, failure));
    return failure === null;
  };
  const add = async () => {
    const entry = text.trim();
    if (entry === "") {
      return;
    }
    // What was typed stays when it is refused, so it can be corrected.
    if (await submit([...items, entry])) {
      setText("");
    }
  };
  // Figure 14 `.dom`: each entry a chip with its cross, then one chip to add.
  return (
    <div>
      <ul className="srx-ws__chips" aria-label={label}>
        {items.map((item) => (
          <li key={item} className="srx-ws__chip">
            <span>{item}</span>
            <button
              type="button"
              className="srx-ws__chip-x"
              aria-label={t("webSearch.entryRemove", { item })}
              title={t("webSearch.entryRemove", { item })}
              onClick={() => void submit(items.filter((i) => i !== item))}
            >
              <Icon name="close" size={10} />
            </button>
          </li>
        ))}
        <li className="srx-ws__chip srx-ws__chip--add">
          <button
            type="button"
            className="srx-ws__chip-plus"
            aria-label={addLabel}
            title={addLabel}
            disabled={text.trim() === ""}
            onClick={() => void add()}
          >
            <Icon name="plus" size={11} />
          </button>
          <input
            aria-label={label}
            placeholder={placeholder}
            value={text}
            size={Math.min(32, Math.max(text.length, placeholder.length) + 1)}
            aria-invalid={error !== null}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void add();
              }
            }}
          />
        </li>
      </ul>
      {error !== null && (
        <p role="alert" className="srx-set__err">
          {error}
        </p>
      )}
    </div>
  );
}

/**
 * Figure 14 `.pxy`: the proxy the web tools go through, one field. It is saved on
 * Enter and when the field is left, and only when the text changed; empty means
 * direct. A refused value stays in the field with the reason under it.
 */
function ProxyField({
  value,
  onSave,
}: {
  value: string | null;
  /** Resolves to why the proxy was refused, or null when it was saved. */
  onSave: (next: string) => Promise<EndpointFailure | null>;
}) {
  const { t } = useTranslation();
  const [text, setText] = useState(value ?? "");
  // What the backend holds as far as this field knows: the list may reload later.
  const [saved, setSaved] = useState(value ?? "");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setText(value ?? "");
    setSaved(value ?? "");
  }, [value]);
  const commit = async () => {
    const next = text.trim();
    if (next === saved) {
      return;
    }
    const failure = await onSave(next);
    setError(failure === null ? null : failureText(t, failure));
    if (failure === null) {
      setSaved(next);
    }
  };
  return (
    <div className="srx-ws__proxy">
      <h4 className="srx-ws__sec">{t("webSearch.proxy.title")}</h4>
      <input
        className="srx-ws__proxy-in"
        aria-label={t("webSearch.proxy.label")}
        placeholder={t("webSearch.proxy.placeholder")}
        value={text}
        spellCheck={false}
        aria-invalid={error !== null}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => void commit()}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void commit();
          }
        }}
      />
      {error !== null && (
        <p role="alert" className="srx-set__err">
          {error}
        </p>
      )}
    </div>
  );
}

/**
 * The "web search" part of the settings (DESIGN.md 4.10.4, T92): the services,
 * an add and edit form, test connection, the domains `web_fetch` may read, and
 * the private addresses it may reach. A key is typed once, sent with Save, and
 * never read back: the list says only whether one is saved.
 */
export function Search({ api }: { api: SearchApi }) {
  const { t } = useTranslation();
  const [list, setList] = useState<SearchList | null>(null);
  const [failure, setFailure] = useState<EndpointFailure | null>(null);
  const [editing, setEditing] = useState<ProviderView | "new" | null>(null);
  const [saving, setSaving] = useState(false);
  const [formFailure, setFormFailure] = useState<EndpointFailure | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [tests, setTests] = useState<Record<string, TestState>>({});
  const apiRef = useRef(api);
  apiRef.current = api;

  const reload = async () => {
    try {
      setList(await apiRef.current.list());
      setFailure(null);
    } catch (reason) {
      setFailure(asEndpointFailure(reason));
    }
  };
  useEffect(() => {
    void reload();
  }, []);

  const attempt = async (work: () => Promise<unknown>) => {
    try {
      await work();
      setFailure(null);
    } catch (reason) {
      setFailure(asEndpointFailure(reason));
    }
    await reload();
  };

  /** Like `attempt`, for a list with its own message: the reason goes back to it. */
  const attemptList = async (work: () => Promise<unknown>): Promise<EndpointFailure | null> => {
    let failure: EndpointFailure | null = null;
    try {
      await work();
    } catch (reason) {
      failure = asEndpointFailure(reason);
    }
    await reload();
    return failure;
  };

  const save = async (input: ProviderInput) => {
    setSaving(true);
    setFormFailure(null);
    try {
      await apiRef.current.save(input);
      setEditing(null);
      await reload();
    } catch (reason) {
      setFormFailure(asEndpointFailure(reason));
    } finally {
      setSaving(false);
    }
  };

  const runTest = async (id: string) => {
    const patch = (change: (s: TestState) => TestState) =>
      setTests((all) => ({ ...all, [id]: change(all[id] ?? IDLE) }));
    patch(() => ({ ...IDLE, running: true }));
    try {
      const result = await apiRef.current.test(id);
      patch(() => ({ running: false, result, failure: null }));
    } catch (reason) {
      patch(() => ({ running: false, result: null, failure: asEndpointFailure(reason) }));
    }
  };

  if (editing !== null) {
    return (
      <SearchForm
        saved={editing === "new" ? null : editing}
        failure={formFailure === null ? null : failureText(t, formFailure)}
        busy={saving}
        onSave={(input) => void save(input)}
        onCancel={() => {
          setEditing(null);
          setFormFailure(null);
        }}
      />
    );
  }
  return (
    <div className="srx-ws">
      <p className="srx-set__soon">{t("webSearch.intro")}</p>
      {(failure !== null || list?.problem) && (
        <p role="alert" className="srx-set__alert">
          {failure !== null ? failureText(t, failure) : t("webSearch.errors.fileProblem")}
        </p>
      )}
      {list !== null && list.providers.length === 0 && <p className="srx-set__soon">{t("webSearch.empty")}</p>}
      <ul className="srx-ws__list" aria-label={t("webSearch.listLabel")}>
        {(list?.providers ?? []).map((provider) => (
          <Row
            key={provider.id}
            provider={provider}
            state={tests[provider.id] ?? IDLE}
            asking={asking === provider.id}
            actions={{
              toggle: (on) => void attempt(() => apiRef.current.setEnabled(provider.id, on)),
              test: () => void runTest(provider.id),
              edit: () => {
                setFormFailure(null);
                setEditing(provider);
              },
              ask: () => setAsking(provider.id),
              keep: () => setAsking(null),
              remove: () => {
                setAsking(null);
                void attempt(() => apiRef.current.remove(provider.id));
              },
            }}
          />
        ))}
      </ul>
      <div>
        <button
          type="button"
          className="srx-ws__btn srx-ws__btn--pri"
          onClick={() => {
            setFormFailure(null);
            setEditing("new");
          }}
        >
          {t("webSearch.add")}
        </button>
      </div>
      <ProxyField value={list?.proxy ?? null} onSave={(next) => attemptList(() => apiRef.current.setProxy(next))} />
      <h4 className="srx-ws__sec">{t("webSearch.domains.title")}</h4>
      <p className="srx-set__soon">{t("webSearch.domains.intro")}</p>
      <EntryList
        label={t("webSearch.domains.label")}
        items={list?.allowedDomains ?? []}
        placeholder={t("webSearch.domains.placeholder")}
        addLabel={t("webSearch.domains.add")}
        onChange={(next) => attemptList(() => apiRef.current.setDomains(next))}
      />
      <details>
        <summary>{t("webSearch.hosts.title")}</summary>
        <p className="srx-set__alert">{t("webSearch.hosts.warning")}</p>
        <EntryList
          label={t("webSearch.hosts.label")}
          items={list?.allowPrivateHosts ?? []}
          placeholder={t("webSearch.hosts.placeholder")}
          addLabel={t("webSearch.hosts.add")}
          onChange={(next) => attemptList(() => apiRef.current.setPrivateHosts(next))}
        />
      </details>
    </div>
  );
}
