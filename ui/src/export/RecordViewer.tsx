import "./export.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { asSettingsError } from "../settings/api";
import { NO_OPTIONS, SearchToggles, type SearchOptionsState, type ToggleField } from "../terminal/SearchToggles";
import { patternErrorCode, type RecordApi, type RecordHits, type RecordLine } from "./api";
import { useDraggable } from "../theme/useDraggable";

/** Lines shown on each side of the chosen hit. */
export const CONTEXT = 5;

/** `2026-11-20T16:30:00.123+08:00` as `2026-11-20 16:30:00.123`. */
const clock = (time: string) => time.replace("T", " ").slice(0, 23);

/**
 * The record viewer (DESIGN.md 3.1.9, T41d). It searches the session record on
 * disk for the text the person had typed in the terminal's find bar, lists the
 * lines, and shows the chosen one with what is around it. Read only: it has no
 * way to write, export or delete.
 *
 * Everything shown is text, so a line from the device is never read as markup
 * (RL-15).
 */
export function RecordViewer({
  api,
  connectionId,
  initialQuery,
  initialOptions = NO_OPTIONS,
  onClose,
}: {
  api: RecordApi;
  connectionId: string;
  initialQuery: string;
  /** The case and whole-word options the find bar had; the person may change them here. */
  initialOptions?: SearchOptionsState;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const drag = useDraggable<HTMLDivElement>();
  const [query, setQuery] = useState(initialQuery);
  const [options, setOptions] = useState<SearchOptionsState>(initialOptions);
  // `undefined` while it is being looked up, `null` when there is none.
  const [session, setSession] = useState<string | null | undefined>(undefined);
  const [result, setResult] = useState<RecordHits | null>(null);
  const [chosen, setChosen] = useState<number | null>(null);
  const [around, setAround] = useState<RecordLine[]>([]);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const alive = useRef(true);
  // Only the newest search and the newest window are shown.
  const searchNo = useRef(0);
  const windowNo = useRef(0);
  const inputRef = useRef<HTMLInputElement>(null);

  const fail = (reason: unknown) => {
    if (alive.current) {
      // A refused pattern gets its own sentence; the engine's text is never shown.
      const code = patternErrorCode(reason);
      setProblem(code === null ? asSettingsError(reason).message : t(`record.${code}`));
    }
  };

  const search = async (name: string, text: string, how: SearchOptionsState) => {
    const mine = (searchNo.current += 1);
    windowNo.current += 1;
    setBusy(true);
    setProblem(null);
    setChosen(null);
    setAround([]);
    try {
      const out = await api.search(name, connectionId, text, {
        caseSensitive: how.caseSensitive,
        wholeWord: how.wholeWord,
        regex: how.regex,
      });
      if (alive.current && searchNo.current === mine) {
        setResult(out);
      }
    } catch (reason) {
      if (searchNo.current === mine) {
        setResult(null);
        fail(reason);
      }
    } finally {
      if (alive.current && searchNo.current === mine) {
        setBusy(false);
      }
    }
  };

  useEffect(() => {
    alive.current = true;
    inputRef.current?.focus();
    api
      .list()
      .then((list) => {
        if (!alive.current) {
          return;
        }
        // The session this connection is writing to now.
        const mine = list.find((s) => s.inUse && s.connections.some((c) => c.id === connectionId));
        setSession(mine?.sessionName ?? null);
        if (mine !== undefined && initialQuery.trim() !== "") {
          void search(mine.sessionName, initialQuery, initialOptions);
        }
      })
      .catch((reason) => {
        if (alive.current) {
          setSession(null);
          fail(reason);
        }
      });
    return () => {
      alive.current = false;
    };
    // Looked up and searched once when it opens.
  }, []);

  const choose = async (hit: RecordLine) => {
    if (session === null || session === undefined) {
      return;
    }
    const mine = (windowNo.current += 1);
    setChosen(hit.line);
    setAround([]);
    try {
      const from = Math.max(0, hit.line - CONTEXT);
      const lines = await api.window(session, connectionId, from, CONTEXT * 2 + 1);
      if (alive.current && windowNo.current === mine) {
        setAround(lines);
      }
    } catch (reason) {
      if (windowNo.current === mine) {
        fail(reason);
      }
    }
  };

  const canSearch = session !== null && session !== undefined && query.trim() !== "" && !busy;

  return (
    <div className="srx-dialog-backdrop">
      <div
        className="srx-exp srx-rec"
        ref={drag.cardRef}
        style={drag.cardStyle}
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            onClose();
          }
        }}
      >
        <div className="srx-exp__hd" {...drag.handleProps}>
          <h2 id={`${ids}-title`}>{t("record.title")}</h2>
          <button type="button" className="srx-exp__x" aria-label={t("app.close")} onClick={onClose}>
            ✕
          </button>
        </div>
        <div className="srx-exp__bd">
          <form
            className="srx-rec__form"
            onSubmit={(e) => {
              e.preventDefault();
              if (canSearch && session !== null && session !== undefined) {
                void search(session, query, options);
              }
            }}
          >
            <input
              ref={inputRef}
              aria-label={t("record.query")}
              value={query}
              maxLength={200}
              onChange={(e) => setQuery(e.target.value)}
            />
            <SearchToggles
              options={options}
              onToggle={(field: ToggleField) => setOptions((o) => ({ ...o, [field]: !o[field] }))}
            />
            <button type="submit" className="srx-exp__btn" disabled={!canSearch}>
              {t("record.search")}
            </button>
          </form>
          {session === undefined && <p className="srx-exp__muted">{t("export.loading")}</p>}
          {session === null && <p className="srx-exp__muted">{t("record.noSession")}</p>}
          {problem !== null && (
            <p role="alert" className="srx-exp__err">
              {problem}
            </p>
          )}
          {result !== null && result.hits.length === 0 && <p className="srx-exp__muted">{t("record.none")}</p>}
          {result !== null && result.hits.length > 0 && (
            <>
              <p className="srx-exp__muted" role="status">
                {result.truncated
                  ? t("record.truncated", { count: result.hits.length })
                  : result.hits.length === 1
                    ? t("record.foundOne")
                    : t("record.found", { count: result.hits.length })}
              </p>
              <ul className="srx-rec__hits" aria-label={t("record.hits")}>
                {result.hits.map((h) => (
                  <li key={h.line}>
                    <button
                      type="button"
                      className="srx-rec__line"
                      aria-pressed={chosen === h.line}
                      onClick={() => void choose(h)}
                    >
                      <span className="srx-exp__when">{clock(h.time)}</span>
                      <span aria-label={t(h.dir === "rx" ? "record.received" : "record.sent")}>
                        {h.dir === "rx" ? "<" : ">"}
                      </span>
                      <span className="srx-rec__text">{h.text}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </>
          )}
          {chosen !== null && around.length > 0 && (
            <div className="srx-rec__around" role="region" aria-label={t("record.around")}>
              {around.map((l) => (
                <div key={l.line} className="srx-rec__row" aria-current={l.line === chosen ? "true" : undefined}>
                  <span className="srx-exp__when">{clock(l.time)}</span>
                  <span>{l.dir === "rx" ? "<" : ">"}</span>
                  <span className="srx-rec__text">{l.text}</span>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
