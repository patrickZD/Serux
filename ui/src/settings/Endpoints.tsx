import { endpointReason } from "./endpointReason";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";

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
      {state.done && (
        <p className="srx-ep__ok">
          {state.elapsedMs === null
            ? t("endpoints.test.connected")
            : t("endpoints.test.connectedIn", { ms: state.elapsedMs })}
        </p>
      )}
      {state.tools === "yes" && <p>{t("endpoints.test.toolsYes")}</p>}
      {state.tools === "no" && <p>{t("endpoints.test.toolsNo")}</p>}
    </div>
  );
}

function Badges({ endpoint }: { endpoint: EndpointView }) {
  const { t } = useTranslation();
  return (
    <span className="srx-ep__badges">
      {endpoint.isDefault && <span className="srx-ep__badge">{t("endpoints.defaultBadge")}</span>}
      {endpoint.tools === "no" && <span className="srx-ep__badge">{t("endpoints.analysisOnly")}</span>}
      <span className="srx-ep__badge">{endpoint.hasKey ? t("endpoints.keySaved") : t("endpoints.noKey")}</span>
    </span>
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
  return (
    <li className="srx-ep__row" aria-label={endpoint.name}>
      <div className="srx-ep__head">
        <b>{endpoint.name}</b>
        <Badges endpoint={endpoint} />
      </div>
      <div className="srx-set__soon">
        <span>{endpoint.model}</span> · <span>{endpoint.baseUrl}</span>
      </div>
      {endpoint.protocol === "openai" && endpoint.tools === "unknown" && (
        <p className="srx-set__soon">{t("endpoints.toolsUnknownHint")}</p>
      )}
      <div className="srx-ep__act">
        <button type="button" className="srx-set__btn" disabled={state.running} onClick={actions.test}>
          {state.running ? t("endpoints.test.running") : t("endpoints.test.button")}
        </button>
        <button type="button" className="srx-set__btn" onClick={actions.edit}>
          {t("endpoints.edit")}
        </button>
        {!endpoint.isDefault && (
          <button type="button" className="srx-set__btn" onClick={actions.makeDefault}>
            {t("endpoints.makeDefault")}
          </button>
        )}
        <button type="button" className="srx-set__btn" onClick={actions.ask}>
          {t("endpoints.remove")}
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
  const efforts = useCallback((model: string) => apiRef.current.efforts(model), []);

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
  return (
    <div className="srx-ep">
      {(failure !== null || list?.problem) && (
        <p role="alert" className="srx-set__alert">
          {failure !== null
            ? failureText(t, failure)
            : t("endpoints.errors.fileProblem", { message: list?.problem ?? "" })}
        </p>
      )}
      {list !== null && list.endpoints.length === 0 && <p className="srx-set__soon">{t("endpoints.empty")}</p>}
      <ul className="srx-ep__list" aria-label={t("endpoints.listLabel")}>
        {(list?.endpoints ?? []).map((endpoint) => (
          <Row
            key={endpoint.id}
            endpoint={endpoint}
            state={tests[endpoint.id] ?? IDLE}
            asking={asking === endpoint.id}
            actions={{
              test: () => void runTest(endpoint.id),
              edit: () => {
                setFormFailure(null);
                setEditing(endpoint);
              },
              makeDefault: () => void attempt(() => apiRef.current.setDefault(endpoint.id)),
              ask: () => setAsking(endpoint.id),
              keep: () => setAsking(null),
              remove: () => {
                setAsking(null);
                void attempt(() => apiRef.current.remove(endpoint.id));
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
        {t("endpoints.add")}
      </button>
    </div>
  );
}
