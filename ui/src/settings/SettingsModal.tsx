import "./settings.css";

import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Binding } from "../keys/api";
import { Select } from "../theme/Select";
import { Shortcuts } from "./Shortcuts";
import { Storage } from "./Storage";
import type { CleanedView, UsageView } from "./storageApi";
import {
  asSettingsError,
  FONT_SIZE_MAX,
  FONT_SIZE_MIN,
  RETENTIONS,
  SCROLLBACK_MAX,
  SCROLLBACK_MIN,
  type Settings,
  type SettingsLanguage,
  type SettingsTheme,
} from "./api";

const SECTIONS = ["appearance", "storage", "terminal", "keys"] as const;
type Section = (typeof SECTIONS)[number];

/** A whole number inside the accepted range, or null. Rejects "12.5", "-1", "1e4", "". */
export function parseScrollback(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d+$/.test(trimmed)) {
    return null;
  }
  const value = Number(trimmed);
  return value >= SCROLLBACK_MIN && value <= SCROLLBACK_MAX ? value : null;
}

/**
 * The settings window (DESIGN.md 4.13.1, mockup figure 4). A change is saved as
 * soon as it is made, except the two that are typed or dragged, which are saved
 * when the person lets go. If a save fails the control goes back to the saved
 * value and the reason is shown: the panel never shows a setting that was not kept.
 *
 * v0.1 has four sections. The model, Skill, Hook, MCP and update sections of the
 * mockup do not exist yet and are not listed.
 */
export function SettingsModal({
  settings,
  problem,
  sessionsPath,
  keymap,
  availableCommands,
  storage,
  onChange,
  onClose,
}: {
  settings: Settings;
  /** The key bindings and what the shortcuts section can do with them. */
  keymap: {
    bindings: readonly Binding[];
    problem: string | null;
    save: (command: string, keys: string) => Promise<void>;
    reset: () => Promise<void>;
    pause: (on: boolean) => void;
  };
  /** The commands that have something to run today. */
  availableCommands: ReadonlySet<string>;
  /** What the records take and how to clean them (DESIGN.md 4.13.2). */
  storage: { readUsage: () => Promise<UsageView>; clean: () => Promise<CleanedView> };
  /** Why the file was not used, when it was not. */
  problem: string | null;
  sessionsPath: string;
  onChange: (patch: Partial<Settings>) => Promise<void>;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const ids = useId();
  const [active, setActive] = useState<Section>("appearance");
  const [failure, setFailure] = useState<string | null>(null);
  // What the slider and the number field show while they are being edited.
  const [size, setSize] = useState(String(settings.fontSize));
  const [lines, setLines] = useState(String(settings.scrollbackLines));
  const [linesBad, setLinesBad] = useState(false);
  const closeRef = useRef<HTMLButtonElement>(null);
  const sectionRefs = useRef<Partial<Record<Section, HTMLElement | null>>>({});

  useEffect(() => {
    closeRef.current?.focus();
  }, []);
  // A saved value that changes under the panel (a failed save putting it back)
  // is what the controls show.
  useEffect(() => setSize(String(settings.fontSize)), [settings.fontSize]);
  useEffect(() => {
    setLines(String(settings.scrollbackLines));
    setLinesBad(false);
  }, [settings.scrollbackLines]);

  const save = async (patch: Partial<Settings>) => {
    try {
      await onChange(patch);
      setFailure(null);
    } catch (reason) {
      setFailure(asSettingsError(reason).message);
      // The saved values did not change, so an effect keyed on them will not
      // fire: put the typed ones back by hand.
      setSize(String(settings.fontSize));
      setLines(String(settings.scrollbackLines));
    }
  };

  const goTo = (section: Section) => {
    setActive(section);
    sectionRefs.current[section]?.scrollIntoView({ block: "start" });
  };

  const saveSize = () => {
    const value = Number(size);
    if (value !== settings.fontSize) {
      void save({ fontSize: value });
    }
  };

  const saveLines = () => {
    const value = parseScrollback(lines);
    if (value === null) {
      setLinesBad(true);
      return;
    }
    setLinesBad(false);
    if (value !== settings.scrollbackLines) {
      void save({ scrollbackLines: value });
    }
  };

  const language: SettingsLanguage = settings.language ?? (i18n.language === "zh" ? "zh" : "en");
  const theme: SettingsTheme = settings.theme ?? "dark";
  const section = (id: Section) => (el: HTMLElement | null) => {
    sectionRefs.current[id] = el;
  };

  return (
    <div className="srx-dialog-backdrop">
      <div
        className="srx-set"
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${ids}-title`}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            onClose();
          }
        }}
      >
        <div className="srx-set__hd">
          <h2 id={`${ids}-title`}>{t("settings.title")}</h2>
          <button type="button" className="srx-set__x" ref={closeRef} aria-label={t("app.close")} onClick={onClose}>
            ✕
          </button>
        </div>
        <div className="srx-set__body">
          <nav className="srx-set__nav" aria-label={t("settings.nav")}>
            {SECTIONS.map((id) => (
              <button
                key={id}
                type="button"
                aria-current={active === id ? "true" : undefined}
                onClick={() => goTo(id)}
              >
                {t(`settings.sections.${id}`)}
              </button>
            ))}
          </nav>
          <div className="srx-set__main">
            {(problem !== null || failure !== null) && (
              <p role="alert" className="srx-set__alert">
                {failure ?? problem}
              </p>
            )}

            <section ref={section("appearance")} aria-labelledby={`${ids}-s-appearance`}>
              <h3 id={`${ids}-s-appearance`}>{t("settings.sections.appearance")}</h3>
              <div className="srx-set__grid">
                <label htmlFor={`${ids}-lang`}>{t("settings.language")}</label>
                <Select
                  id={`${ids}-lang`}
                  value={language}
                  onChange={(e) => void save({ language: e.target.value as SettingsLanguage })}
                >
                  <option value="zh">{t("language.chinese")}</option>
                  <option value="en">{t("language.english")}</option>
                </Select>
                <label htmlFor={`${ids}-theme`}>{t("settings.theme")}</label>
                <Select
                  id={`${ids}-theme`}
                  value={theme}
                  onChange={(e) => void save({ theme: e.target.value as SettingsTheme })}
                >
                  <option value="dark">{t("theme.dark")}</option>
                  <option value="light">{t("theme.light")}</option>
                  <option value="system">{t("theme.system")}</option>
                </Select>
                <label htmlFor={`${ids}-size`}>{t("settings.fontSize")}</label>
                <div className="srx-set__range">
                  <input
                    id={`${ids}-size`}
                    type="range"
                    min={FONT_SIZE_MIN}
                    max={FONT_SIZE_MAX}
                    step={1}
                    value={size}
                    onChange={(e) => setSize(e.target.value)}
                    onPointerUp={saveSize}
                    onKeyUp={saveSize}
                  />
                  <span>{t("settings.fontValue", { size })}</span>
                </div>
              </div>
            </section>

            <section ref={section("storage")} aria-labelledby={`${ids}-s-storage`}>
              <h3 id={`${ids}-s-storage`}>{t("settings.sections.storage")}</h3>
              <div className="srx-set__grid">
                <label htmlFor={`${ids}-path`}>{t("settings.path")}</label>
                <input id={`${ids}-path`} className="srx-set__path" readOnly value={sessionsPath} />
                <label htmlFor={`${ids}-keep`}>{t("settings.keep")}</label>
                <Select
                  id={`${ids}-keep`}
                  value={settings.retention}
                  onChange={(e) => void save({ retention: e.target.value as Settings["retention"] })}
                >
                  {RETENTIONS.map((r) => (
                    <option key={r} value={r}>
                      {t(`settings.retention.${r}`)}
                    </option>
                  ))}
                </Select>
              </div>
              <Storage retention={settings.retention} readUsage={storage.readUsage} clean={storage.clean} />
            </section>

            <section ref={section("terminal")} aria-labelledby={`${ids}-s-terminal`}>
              <h3 id={`${ids}-s-terminal`}>{t("settings.sections.terminal")}</h3>
              <div className="srx-set__grid">
                <label htmlFor={`${ids}-lines`}>{t("settings.scrollback")}</label>
                <div>
                  <input
                    id={`${ids}-lines`}
                    className="srx-set__num"
                    inputMode="numeric"
                    value={lines}
                    aria-invalid={linesBad}
                    aria-describedby={linesBad ? `${ids}-lines-err` : undefined}
                    onChange={(e) => setLines(e.target.value)}
                    onBlur={saveLines}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        saveLines();
                      }
                    }}
                  />
                  {linesBad && (
                    <p id={`${ids}-lines-err`} className="srx-set__err">
                      {t("settings.scrollbackInvalid", { min: SCROLLBACK_MIN, max: SCROLLBACK_MAX })}
                    </p>
                  )}
                </div>
              </div>
            </section>

            <section
              ref={section("keys")}
              role="region"
              aria-labelledby={`${ids}-s-keys`}
            >
              <h3 id={`${ids}-s-keys`}>{t("settings.sections.keys")}</h3>
              <Shortcuts
                bindings={keymap.bindings}
                problem={keymap.problem}
                available={availableCommands}
                save={keymap.save}
                reset={keymap.reset}
                pause={keymap.pause}
              />
            </section>
          </div>
        </div>
      </div>
    </div>
  );
}
