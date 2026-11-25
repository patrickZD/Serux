import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";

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

function TestLine({ state }: { state: TestState }) {
  const { t } = useTranslation();
  if (state.failure !== null) {
    return (
      <p role="alert" className="srx-set__err">
        {failureText(t, state.failure)}
      </p>
    );
  }
  if (state.result === null) {
    return null;
  }
  const { status, ms } = state.result;
  // Only the status and the time: what came back, and how much, is not shown.
  return (
    <div className="srx-ep__result" aria-live="polite">
      {status === "ok" ? (
        <p className="srx-ep__ok">{t("webSearch.test.ok", { ms })}</p>
      ) : (
        <p role="alert" className="srx-set__err">
          {t(`webSearch.test.${status}`, { ms })}
        </p>
      )}
    </div>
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
  return (
    <li className="srx-ep__row" aria-label={provider.name}>
      <div className="srx-ep__head">
        <b>{provider.name}</b>
        <span className="srx-ep__badges">
          <span className="srx-ep__badge">{t(`webSearch.kinds.${provider.kind}`)}</span>
          <span className="srx-ep__badge">{provider.hasKey ? t("webSearch.keySaved") : t("webSearch.noKey")}</span>
          <span className="srx-ep__badge">{provider.enabled ? t("webSearch.enabled") : t("webSearch.disabled")}</span>
        </span>
      </div>
      <label className="srx-set__check">
        <input
          type="checkbox"
          checked={provider.enabled}
          aria-label={t("webSearch.toggle", { name: provider.name })}
          onChange={(e) => actions.toggle(e.target.checked)}
        />{" "}
        {t("webSearch.enabled")}
      </label>
      <div className="srx-ep__act">
        <button type="button" className="srx-set__btn" disabled={state.running} onClick={actions.test}>
          {state.running ? t("webSearch.test.running") : t("webSearch.test.button")}
        </button>
        <button type="button" className="srx-set__btn" onClick={actions.edit}>
          {t("webSearch.edit")}
        </button>
        <button type="button" className="srx-set__btn" onClick={actions.ask}>
          {t("webSearch.remove")}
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
      <TestLine state={state} />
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
  return (
    <div>
      <ul className="srx-ep__list" aria-label={label}>
        {items.map((item) => (
          <li key={item} className="srx-ep__row srx-ep__row--entry">
            <span className="srx-ep__entry">{item}</span>
            <button
              type="button"
              className="srx-set__btn"
              aria-label={t("webSearch.entryRemove", { item })}
              onClick={() => void submit(items.filter((i) => i !== item))}
            >
              {t("webSearch.remove")}
            </button>
          </li>
        ))}
      </ul>
      <div className="srx-set__row srx-set__add">
        <input
          aria-label={label}
          placeholder={placeholder}
          value={text}
          aria-invalid={error !== null}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              void add();
            }
          }}
        />
        <button type="button" className="srx-set__btn" disabled={text.trim() === ""} onClick={() => void add()}>
          {addLabel}
        </button>
      </div>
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
    <div className="srx-ep">
      <p className="srx-set__soon">{t("webSearch.intro")}</p>
      {(failure !== null || list?.problem) && (
        <p role="alert" className="srx-set__alert">
          {failure !== null ? failureText(t, failure) : t("webSearch.errors.fileProblem")}
        </p>
      )}
      {list !== null && list.providers.length === 0 && <p className="srx-set__soon">{t("webSearch.empty")}</p>}
      <ul className="srx-ep__list" aria-label={t("webSearch.listLabel")}>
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
      <button
        type="button"
        className="srx-set__btn"
        onClick={() => {
          setFormFailure(null);
          setEditing("new");
        }}
      >
        {t("webSearch.add")}
      </button>
      <h4>{t("webSearch.domains.title")}</h4>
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
