import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Binding } from "../keys/api";
import { ALSO_IN_COMPOSER, findConflict, keysOfEvent, normalizeKeys } from "../keys/keymap";
import { asSettingsError } from "./api";

const SCOPE_LABEL: Readonly<Record<Binding["when"], string>> = {
  "focus:terminal": "terminal",
  "focus:app": "app",
  "focus:ai": "ai",
};

/** The key of the "Where" column. `ai.send_to_chat` also runs in the AI input box. */
function scopeLabel(b: Binding): string {
  return b.when === "focus:terminal" && ALSO_IN_COMPOSER.has(b.command) ? "terminalAndInput" : SCOPE_LABEL[b.when];
}

/**
 * The shortcuts section of the settings (DESIGN.md 4.19.1). A command is changed
 * by pressing the new keys. A key that clashes with another command in the same
 * scope is shown in red at once and cannot be saved (RL-27); the same key in
 * another scope is fine. While keys are being recorded the window's own shortcuts
 * are paused, or pressing Ctrl+W would close the tab instead of being recorded.
 *
 * A command whose feature does not exist yet is listed but cannot be changed:
 * its key would do nothing.
 */
export function Shortcuts({
  bindings,
  problem,
  available,
  save,
  reset,
  pause,
}: {
  bindings: readonly Binding[];
  /** Why the file was not used, when it was not. */
  problem: string | null;
  /** The commands that have something to run today. */
  available: ReadonlySet<string>;
  save: (command: string, keys: string) => Promise<void>;
  reset: () => Promise<void>;
  pause: (on: boolean) => void;
}) {
  const { t } = useTranslation();
  const ids = useId();
  const [editing, setEditing] = useState<string | null>(null);
  const [candidate, setCandidate] = useState("");
  const [failure, setFailure] = useState<string | null>(null);
  const fieldRef = useRef<HTMLInputElement>(null);
  const pauseRef = useRef(pause);
  pauseRef.current = pause;

  // The shortcuts stay paused for exactly as long as a key is being recorded,
  // including if the panel goes away in the middle of it.
  useEffect(() => {
    if (editing === null) {
      return;
    }
    pauseRef.current(true);
    fieldRef.current?.focus();
    return () => pauseRef.current(false);
  }, [editing]);

  const start = (command: string) => {
    setEditing(command);
    setCandidate("");
    setFailure(null);
  };
  const stop = () => {
    setEditing(null);
    setCandidate("");
  };

  const nameOf = (command: string) => t(`shortcuts.commands.${command}`);

  // The check the person sees while pressing keys. The backend checks again.
  const problemFor = (command: string, keys: string): string | null => {
    if (keys === "") {
      return null;
    }
    const scope = bindings.find((b) => b.command === command)?.when;
    const normalized = normalizeKeys(keys, scope);
    if (normalized === null) {
      return t("shortcuts.needsModifier");
    }
    const trial = bindings.map((b) => (b.command === command ? { ...b, keys: normalized } : b));
    const clash = findConflict(trial);
    if (clash !== null && clash.commands.includes(command)) {
      const other = clash.commands.find((c) => c !== command) ?? command;
      return t("shortcuts.conflict", { keys: clash.keys, name: nameOf(other) });
    }
    return null;
  };

  const bad = editing === null ? null : problemFor(editing, candidate);
  const canSave = editing !== null && candidate !== "" && bad === null;
  const differs = bindings.some((b) => b.keys !== b.defaultKeys);

  const submit = async () => {
    if (editing === null || !canSave) {
      return;
    }
    try {
      await save(editing, candidate);
      stop();
    } catch (reason) {
      setFailure(asSettingsError(reason).message);
    }
  };

  const restore = async () => {
    try {
      await reset();
      setFailure(null);
    } catch (reason) {
      setFailure(asSettingsError(reason).message);
    }
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    e.preventDefault();
    // Escape leaves the recording and nothing else: it must not close the window.
    if (e.key === "Escape") {
      e.stopPropagation();
      stop();
      return;
    }
    const keys = keysOfEvent(e.nativeEvent);
    if (keys !== null) {
      setCandidate(keys);
      setFailure(null);
    }
  };

  return (
    <>
      {(problem !== null || failure !== null) && (
        <p role="alert" className="srx-set__alert">
          {failure ?? problem}
        </p>
      )}
      <table className="srx-keys">
        <thead>
          <tr>
            <th scope="col">{t("shortcuts.columns.command")}</th>
            <th scope="col">{t("shortcuts.columns.keys")}</th>
            <th scope="col">{t("shortcuts.columns.scope")}</th>
            <th scope="col">
              <span className="srx-visually-hidden">{t("shortcuts.columns.change")}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {bindings.map((b) => {
            const name = nameOf(b.command);
            const changed = b.keys !== b.defaultKeys;
            const live = available.has(b.command);
            const here = editing === b.command;
            return (
              <tr key={b.command}>
                <td>{name}</td>
                <td>
                  {here ? (
                    <>
                      <input
                        ref={fieldRef}
                        className="srx-keys__field"
                        aria-label={t("shortcuts.field", { name })}
                        aria-invalid={bad !== null}
                        aria-describedby={bad !== null ? `${ids}-bad` : undefined}
                        value={candidate}
                        readOnly
                        onKeyDown={onKeyDown}
                      />
                      {bad !== null && (
                        <span id={`${ids}-bad`} role="alert" className="srx-set__err">
                          {bad}
                        </span>
                      )}
                    </>
                  ) : (
                    <>
                      <kbd data-changed={changed ? "true" : undefined}>{b.keys}</kbd>
                      {changed && (
                        <span className="srx-keys__default">
                          {t("shortcuts.defaultKeys", { keys: b.defaultKeys })}
                        </span>
                      )}
                    </>
                  )}
                </td>
                <td>{t(`shortcuts.scope.${scopeLabel(b)}`)}</td>
                <td className="srx-keys__act">
                  {!live ? (
                    <span className="srx-set__soon">{t("shortcuts.unavailable")}</span>
                  ) : here ? (
                    <>
                      <button type="button" disabled={!canSave} onClick={() => void submit()}>
                        {t("shortcuts.save")}
                      </button>
                      <button type="button" onClick={stop}>
                        {t("shortcuts.cancel")}
                      </button>
                    </>
                  ) : (
                    <button type="button" aria-label={t("shortcuts.change", { name })} onClick={() => start(b.command)}>
                      <span aria-hidden="true">{"✎"}</span>
                    </button>
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <div className="srx-keys__foot">
        <button type="button" disabled={!differs} onClick={() => void restore()}>
          {t("shortcuts.reset")}
        </button>
      </div>
    </>
  );
}
