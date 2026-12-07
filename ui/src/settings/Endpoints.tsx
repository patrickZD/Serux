import "./search.css";

import { endpointReason } from "./endpointReason";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";

import { PlatformHint } from "../ai/PlatformHint";
import { Icon } from "../theme/Icon";
import { EndpointForm } from "./EndpointForm";
import {
  asEndpointFailure,
  type EndpointFailure,
  type EndpointInput,
  type EndpointList,
  type EndpointsApi,
  type EndpointView,
  type TestEvent,
} from "./endpointsApi";

/** Failure codes the window has words for. Anything else gets the plain one. */
const KNOWN_CODES = new Set([
  "auth",
  "network",
  "networkDisabled",
  "networkRefused",
  "server",
  "timeout",
  "rateLimited",
  "invalidRequest",
  "addressNotFound",
  "protocol",
  "refusal",
  "notFound",
  "credentialStore",
  "notPersistent",
  "storage",
]);

/**
 * The window's words for a failure. The backend message is shown only for the
 * two codes whose message names a setting the person can fix; for the rest it
 * may carry what the server sent back, so it stays out of the window.
 */
export function failureText(t: TFunction, failure: EndpointFailure): string {
  if (failure.code === "invalid" || failure.code === "fileProblem") {
    // The backend's reason is an English sentence; the window says it in its own words.
    return t(`endpoints.errors.${failure.code}`, { message: endpointReason(t, failure.message) });
  }
  if (failure.code === "protocol") {
    // The detail from the adapter tells the person what went wrong (e.g. "sse data is not json").
    const base = t("endpoints.errors.protocol");
    return failure.message ? `${base}（${failure.message}）` : base;
  }
  return t(`endpoints.errors.${KNOWN_CODES.has(failure.code) ? failure.code : "unknown"}`);
}

/** What one test shows: the answer so far, what was learned about tools, how it ended. */
interface TestState {
  running: boolean;
  text: string;
  tools: "yes" | "no" | null;
  done: boolean;
  /** How long the request took, from the backend's `done`. */
  elapsedMs: number | null;
  failure: EndpointFailure | null;
}

const IDLE: TestState = { running: false, text: "", tools: null, done: false, elapsedMs: null, failure: null };

function applyEvent(state: TestState, event: TestEvent): TestState {
  switch (event.kind) {
    case "text":
      return { ...state, text: state.text + event.text };
    case "toolsProbed":
      return { ...state, tools: event.tools };
    case "done":
      return { ...state, done: true, elapsedMs: event.elapsedMs };
  }
}

/**
 * Under model and address: how the last test went, in the quiet text of a web search
 * service. A line of its own, because after a long address it wrapped mid-sentence.
 */
function ConnectedIn({ state }: { state: TestState }) {
  const { t } = useTranslation();
  if (!state.done || state.failure !== null) {
    return null;
  }
  return (
    <span aria-live="polite" className="srx-ws__line">
      <span className="srx-ws__ok">
        {state.elapsedMs === null ? t("endpoints.test.connected") : t("endpoints.test.connectedIn", { ms: state.elapsedMs })}
      </span>
    </span>
  );
}

function TestResult({ state }: { state: TestState }) {
  const { t } = useTranslation();
  if (state.failure !== null) {
    return (
      <p role="alert" className="srx-set__err">
        {failureText(t, state.failure)}
      </p>
    );
  }
  if (!state.running && !state.done) {
    return null;
  }
  return (
    <div className="srx-ep__result" aria-live="polite">
      {state.tools === "no" && <p>{t("endpoints.test.toolsNo")}</p>}
    </div>
  );
}

function Badges({ endpoint }: { endpoint: EndpointView }) {
  const { t } = useTranslation();
  return (
    <>
      {endpoint.isDefault && <span className="srx-ws__pill">{t("endpoints.defaultBadge")}</span>}
      {endpoint.tools === "no" && <span className="srx-ws__pill">{t("endpoints.analysisOnly")}</span>}
      <span className={`srx-ws__pill${endpoint.hasKey ? " srx-ws__pill--ok" : ""}`}>
        {endpoint.hasKey ? t("endpoints.keySaved") : t("endpoints.noKey")}
      </span>
    </>
  );
}

function Row({
  endpoint,
  state,
  asking,
  actions,
}: {
  endpoint: EndpointView;
  state: TestState;
  asking: boolean;
  actions: {
    test: () => void;
    edit: () => void;
    makeDefault: () => void;
    ask: () => void;
    keep: () => void;
    remove: () => void;
  };
}) {
  const { t } = useTranslation();
  // The row of the web search services: name and pills, the address line under them, actions at the right.
  return (
    <li className="srx-ws__row" aria-label={endpoint.name}>
      <div className="srx-ws__nm">
        <b>{endpoint.name}</b>
        <Badges endpoint={endpoint} />
      </div>
      <div className="srx-ws__ds">
        <span className="srx-ws__addr">
          <span>{endpoint.model}</span> · <span>{endpoint.baseUrl}</span>
        </span>
        <ConnectedIn state={state} />
      </div>
      <div className="srx-ws__ac">
        <button
          type="button"
          className="srx-ws__btn"
          disabled={state.running}
          aria-label={state.running ? undefined : t("endpoints.test.button")}
          onClick={actions.test}
        >
          {state.running ? t("endpoints.test.running") : t("endpoints.test.short")}
        </button>
        {!endpoint.isDefault && (
          <button type="button" className="srx-ws__btn" onClick={actions.makeDefault}>
            {t("endpoints.makeDefault")}
          </button>
        )}
        <button type="button" className="srx-ws__icon" aria-label={t("endpoints.edit")} title={t("endpoints.edit")} onClick={actions.edit}>
          <Icon name="edit" size={14} />
        </button>
        <button type="button" className="srx-ws__icon" aria-label={t("endpoints.remove")} title={t("endpoints.remove")} onClick={actions.ask}>
          <Icon name="trash" size={14} />
        </button>
      </div>
      {asking && (
        <div className="srx-set__ask" role="alertdialog" aria-label={t("endpoints.removeTitle")}>
          <p>{t("endpoints.removeBody", { name: endpoint.name })}</p>
          <div className="srx-set__ask-act">
            <button type="button" onClick={actions.keep}>
              {t("endpoints.removeKeep")}
            </button>
            <button type="button" className="srx-set__danger" onClick={actions.remove}>
              {t("endpoints.removeConfirm")}
            </button>
          </div>
        </div>
      )}
      <TestResult state={state} />
    </li>
  );
}

interface EndpointSearchActions {
  test: (id: string) => void;
  edit: (ep: EndpointView) => void;
  makeDefault: (id: string) => void;
  ask: (id: string) => void;
  keep: () => void;
  remove: (id: string) => void;
}

/** The endpoint list with a search input and a scrollable container. */
function EndpointSearch({ endpoints, tests, asking, actions }: {
  endpoints: readonly EndpointView[];
  tests: Record<string, TestState>;
  asking: string | null;
  actions: EndpointSearchActions;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const filtered = useMemo(() => {
    if (query === "") return endpoints;
    const q = query.toLowerCase();
    return endpoints.filter(
      (e) => e.name.toLowerCase().includes(q) || e.model.toLowerCase().includes(q)
        || (e.baseUrl ?? "").toLowerCase().includes(q),
    );
  }, [endpoints, query]);
  return (
    <>
      {endpoints.length > 4 && (
        <input
          type="text"
          className="srx-ep__search"
          placeholder={t("endpoints.search")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      )}
      <ul className="srx-ep__list" aria-label={t("endpoints.listLabel")}>
        {filtered.map((endpoint) => (
          <Row
            key={endpoint.id}
            endpoint={endpoint}
            state={tests[endpoint.id] ?? IDLE}
            asking={asking === endpoint.id}
            actions={{
              test: () => void actions.test(endpoint.id),
              edit: () => actions.edit(endpoint),
              makeDefault: () => void actions.makeDefault(endpoint.id),
              ask: () => actions.ask(endpoint.id),
              keep: actions.keep,
              remove: () => actions.remove(endpoint.id),
            }}
          />
        ))}
      </ul>
    </>
  );
}

/**
 * The "model endpoints" part of the settings (DESIGN.md 4.10.3, T52): a list, an
 * add and edit form, delete with a question, default, and test connection. All
 * of it goes through the injected `api`. A key is typed once, sent with Save,
 * and never read back: the list says only whether one is saved.
 */
export function Endpoints({ api }: { api: EndpointsApi }) {
  const { t } = useTranslation();
  const [list, setList] = useState<EndpointList | null>(null);
  const [failure, setFailure] = useState<EndpointFailure | null>(null);
  const [editing, setEditing] = useState<EndpointView | "new" | null>(null);
  const [saving, setSaving] = useState(false);
  const [formFailure, setFormFailure] = useState<EndpointFailure | null>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [tests, setTests] = useState<Record<string, TestState>>({});
  const apiRef = useRef(api);
  apiRef.current = api;
  // Stable, so the form does not ask about the same model on every render.
  const efforts = useCallback((model: string, protocol: string) => apiRef.current.efforts(model, protocol), []);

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

  const attempt = async (work: () => Promise<void>) => {
    try {
      await work();
      setFailure(null);
    } catch (reason) {
      setFailure(asEndpointFailure(reason));
    }
    await reload();
  };

  const save = async (input: EndpointInput) => {
    setSaving(true);
    setFormFailure(null);
    try {
      await apiRef.current.save(input);
      // Clear stale test results: the config changed, so the old result no longer applies.
      if (input.id) {
        setTests((all) => {
          const next = { ...all };
          delete next[input.id as string];
          return next;
        });
      }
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
      await apiRef.current.test(id, (event) => patch((s) => applyEvent(s, event)));
      patch((s) => ({ ...s, running: false }));
    } catch (reason) {
      patch((s) => ({ ...s, running: false, failure: asEndpointFailure(reason) }));
    }
    // The test may have learned whether the endpoint calls tools.
    await reload();
  };

  if (editing !== null) {
    return (
      <EndpointForm
        saved={editing === "new" ? null : editing}
        failure={formFailure === null ? null : failureText(t, formFailure)}
        busy={saving}
        efforts={efforts}
        onSave={(input) => void save(input)}
        onCancel={() => {
          setEditing(null);
          setFormFailure(null);
        }}
      />
    );
  }

  const all = list?.endpoints ?? [];

  return (
    <div className="srx-ep">
      {(failure !== null || list?.problem) && (
        <p role="alert" className="srx-set__alert">
          {failure !== null
            ? failureText(t, failure)
            : t("endpoints.errors.fileProblem", { message: list?.problem ?? "" })}
        </p>
      )}
      {list !== null && all.length === 0 && (
        <>
          <p className="srx-set__soon">{t("endpoints.empty")}</p>
          <PlatformHint />
        </>
      )}
      {all.length > 0 && (
        <EndpointSearch endpoints={all} tests={tests} asking={asking} actions={{
          test: runTest,
          edit: (ep) => { setFormFailure(null); setEditing(ep); },
          makeDefault: (id) => void attempt(() => apiRef.current.setDefault(id)),
          ask: setAsking,
          keep: () => setAsking(null),
          remove: (id) => { setAsking(null); void attempt(() => apiRef.current.remove(id)); },
        }} />
      )}
      <button
        type="button"
        className="srx-ws__btn srx-ws__btn--pri"
        onClick={() => {
          setFormFailure(null);
          setEditing("new");
        }}
      >
        {t("endpoints.add")}
      </button>
    </div>
  );
}
